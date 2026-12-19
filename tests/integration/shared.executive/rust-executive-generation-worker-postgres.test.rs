//! Native Executive generation drain worker on disposable PostgreSQL:
//! claim -> prepare -> provider -> settle per Company (OC58 §5 Option A),
//! with injected `read_metrics` and provider seams. Covers end-to-end
//! ready/failed settlement with receipts and usage, legacy-lane and
//! foreign-company isolation, empty pass, cancel during the provider gap,
//! prepare-refusal stranding followed by the interruption sweep, and
//! two-Company pass isolation. Settle replay/conflict semantics are proven
//! by `rust-executive-generation-queue-postgres.test.rs`.
#![allow(dead_code)]
#[path = "../../support/rust-account-revocation.rs"]
mod account;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use erpx_agent_server::public::guided_intake_ports::AiProviderEnv;
use erpx_identity_access_server::public::effective_authority::{
    AuthorizedWorkContext, HoldingWorkAuthorizer, PgQueuedWorkAuthorizer,
};
use erpx_platform_composition::{
    executive_generation::{
        ExecutiveGenerationDispatch, ExecutiveGenerationFailure, ExecutiveGenerationTarget,
        ExecutiveProviderOutcome, PreparedExecutiveGeneration, executive_generation_router,
    },
    executive_generation_worker::{
        ExecutiveGenerationWorkerOutcome, ExecutiveProviderFuture, RunOncePoolsInput,
        run_once_pools,
    },
    finance_journal_detail_http::FinanceJournalReadScopeHeaders,
};
use erpx_platform_runtime_server::public::{
    executive_generation::{
        ExecutiveGenerationProposal, ExecutiveMetricBinding, ExecutiveMetricBreakdown,
    },
    native_command::FeaturePredicateConfig,
    postgres::{DatabasePool, PgWorkFuture},
};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, HoldingId};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::{
    collections::BTreeSet,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use tower::ServiceExt;

const HOST: &str = "acme.example.test";
const ORIGIN: &str = "https://acme.example.test";

struct GenerationRequest<'a> {
    cookie: &'a str,
    company: &'a str,
    assignment: &'a str,
    report: &'a str,
    key: &'a str,
    body: Value,
}

async fn send(router: &Router, input: GenerationRequest<'_>) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("POST")
        .uri(format!(
            "/api/v1/holdings/acme/executive/{}/generate",
            input.report
        ))
        .header("host", HOST)
        .header("origin", ORIGIN)
        .header("content-type", "application/json")
        .header("idempotency-key", input.key)
        .header("x-erpx-context-company", input.company)
        .header("x-erpx-context-assignment", input.assignment)
        .header("x-erpx-context-assignment-version", "3")
        .header("x-erpx-context-revision", "7")
        .header("cookie", input.cookie);
    let response = router
        .clone()
        .oneshot(request.body(Body::from(input.body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 8192).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

fn development_policy() -> FeaturePredicateConfig {
    FeaturePredicateConfig {
        production: false,
        rollout_active_sql: String::new(),
        engineering_sql: None,
        engineering_modules: Vec::new(),
        release_modules: Vec::new(),
    }
}

struct Fixture {
    router: Router,
    cookie: String,
    holding: HoldingId,
    clock: Arc<account::fixture::MutableClock>,
    queued: PgQueuedWorkAuthorizer,
    provider_env: Arc<AiProviderEnv>,
    pool: DatabasePool,
}

async fn fixture(system: &account::System) -> Fixture {
    let central = account::login(system, "a@example.test", None).await;
    let child = account::child(system, &central, account::ACME).await;
    let cookie = format!("__Host-erpx-product={}", child.token.expose());
    let pool = &system.holdings[0];
    let clock = system.scenario.clock.clone();
    let now = clock.now().get();
    let mut transaction = pool.raw().begin().await.unwrap();
    sqlx::raw_sql(r#"
            INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)
            VALUES('company','company','acme','Synthetic Acme',NULL,'company',NULL,'active');
            INSERT INTO executive_reports(id,company_id,owner_id,definition_json,filters_json,version,created_at,updated_at)
            VALUES('own-report','company','fixture-a','{"title":"Saved dashboard","widgets":[{"id":"widget-1","title":"Original learning chart","metric":"learning-completions"},{"id":"widget-2","title":"Keep this widget","metric":"overdue-required-learning"}]}','{"currency":"THB","from":"2026-01-01","to":"2026-01-31"}',5,0,0);
        "#).execute(&mut *transaction).await.unwrap();
    sqlx::query(
            r#"INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)
            VALUES('executive-assignment','fixture-a','holding_owner','["operations","agent"]','company',$1,$2,3,'holding')"#,
        ).bind(now - 1000).bind(now + 3_600_000).execute(&mut *transaction).await.unwrap();
    sqlx::query(
            "INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at)
             VALUES($1,'fixture-a','company','executive-assignment',3,7,$2,$3)",
        ).bind(&child.result.session_id).bind(now + 3_600_000).bind(now).execute(&mut *transaction).await.unwrap();
    transaction.commit().await.unwrap();

    let policy = account::fixture::account::policy();
    let holding = HoldingId::new("h001").unwrap();
    let authorizer = Arc::new(
        HoldingWorkAuthorizer::new(
            system.control.clone(),
            pool.clone(),
            holding.clone(),
            policy.clone(),
            clock.clone(),
            account::fixture::account::holding_registry(),
        )
        .unwrap(),
    );
    let queued = PgQueuedWorkAuthorizer::new(
        system.control.clone(),
        pool.clone(),
        holding.clone(),
        clock.clone(),
        account::fixture::account::holding_registry(),
    );
    let provider_env = Arc::new(AiProviderEnv {
        production: false,
        deployment_base_url: Some("https://synthetic-provider.example.test/v1".into()),
        deployment_model: Some("synthetic-model".into()),
        deployment_api_key: Some("fixture-provider-key".into()),
        simulation_enabled: false,
    });
    let target = |company: &'static str| ExecutiveGenerationTarget {
        host: HOST.into(),
        holding_slug: "acme".into(),
        holding: holding.clone(),
        company: CompanyId::new(company).unwrap(),
        policy: Arc::new(policy.clone()),
        scopes: Arc::new(FinanceJournalReadScopeHeaders),
        authorizer: authorizer.clone(),
        clock: clock.clone(),
        provider: provider_env.clone(),
    };
    let router = executive_generation_router(vec![target("company"), target("company2")]).unwrap();
    Fixture {
        router,
        cookie,
        holding,
        clock,
        queued,
        provider_env,
        pool: pool.clone(),
    }
}

async fn queue(
    fixture: &Fixture,
    company: &'static str,
    assignment: &'static str,
    report: &'static str,
    key: &'static str,
) {
    let (status, body) = send(
        &fixture.router,
        GenerationRequest {
            cookie: &fixture.cookie,
            company,
            assignment,
            report,
            key,
            body: json!({"question":"Summarize completed Learning", "selectedWidget":"widget-1"}),
        },
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    fixture.clock.0.fetch_add(1, Ordering::SeqCst);
}

fn ready_outcome() -> ExecutiveProviderOutcome {
    let proposal = json!({
        "message":"Updated the selected Learning widget",
        "definition":{
            "title":"Provider attempted to replace this title",
            "widgets":[
                {"id":"widget-1","title":"Training completed","metric":"learning-completions","breakdown":"month"},
            ],
        },
    });
    ExecutiveProviderOutcome::Ready {
        proposal: Box::new(ExecutiveGenerationProposal::parse(proposal.to_string().as_bytes()).unwrap()),
        input_tokens: 12,
        output_tokens: 34,
    }
}

fn read_metrics() -> impl for<'c> Fn(
    &'c mut PgConnection,
    &'c AuthorizedWorkContext,
    &'c ExecutiveGenerationDispatch,
) -> PgWorkFuture<
    'c,
    (BTreeSet<ExecutiveMetricBinding>, Value),
    BusinessError,
> + Clone
+ Send
+ Sync
+ 'static {
    move |_connection, current, _dispatch| {
        assert_eq!(current.user_id().as_str(), "fixture-a");
        Box::pin(async move {
            Ok((
                BTreeSet::from([ExecutiveMetricBinding {
                    metric: "learning-completions".into(),
                    breakdown: ExecutiveMetricBreakdown::Month,
                }]),
                json!({"catalog": []}),
            ))
        })
    }
}

async fn run_worker<F>(fixture: &Fixture, provider: F) -> ExecutiveGenerationWorkerOutcome
where
    F: Fn(
            Arc<PreparedExecutiveGeneration>,
            Value,
        )
            -> erpx_platform_composition::executive_generation_worker::ExecutiveProviderFuture
        + Clone
        + Send
        + Sync
        + 'static,
{
    run_once_pools(RunOncePoolsInput {
        holding_pool: &fixture.pool,
        holding_id: fixture.holding.clone(),
        holding_slug: "acme",
        queued: &fixture.queued,
        clock: fixture.clock.clone(),
        policy: Arc::new(development_policy()),
        provider_env: fixture.provider_env.clone(),
        read_metrics: read_metrics(),
        provider,
    })
    .await
    .unwrap()
}

async fn job_row(pool: &DatabasePool, id: &str) -> (String, Option<String>, Option<String>) {
    sqlx::query_as("SELECT state,proposal_json,error FROM executive_generation_jobs WHERE id=$1")
        .bind(id)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

#[tokio::test]
async fn worker_drains_ready_and_failed_and_leaves_legacy() {
    account::with_system(exercise_ready_failed).await;
}

#[tokio::test]
async fn worker_empty_cancel_gap_and_stranded_sweep() {
    account::with_system(exercise_cancel_stranded).await;
}

#[tokio::test]
async fn worker_two_companies_one_pass_isolated() {
    account::with_system(exercise_two_companies).await;
}

async fn exercise_ready_failed(system: account::System) {
    let fixture = fixture(&system).await;
    queue(
        &fixture,
        "company",
        "executive-assignment",
        "own-report",
        "queue-w1",
    )
    .await;
    queue(
        &fixture,
        "company",
        "executive-assignment",
        "own-report",
        "queue-w2",
    )
    .await;
    // A legacy-lane row in the same Company must stay untouched.
    let now = fixture.clock.now().get();
    sqlx::query(
        "INSERT INTO executive_generation_jobs(id,report_id,company_id,user_id,assignment_id,scope_key,question, \
         input_json,actor_json,provider_json,state,created_at,updated_at) \
         SELECT 'legacy-w1',report_id,company_id,user_id,assignment_id,scope_key,question, \
         input_json,'{\"userId\":\"fixture-a\",\"authority\":{\"revision\":7}}',provider_json,'queued',$1,$1 \
         FROM executive_generation_jobs WHERE id='queue-w1'",
    )
    .bind(now)
    .execute(fixture.pool.raw())
    .await
    .unwrap();

    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    let provider = move |attempt: Arc<PreparedExecutiveGeneration>,
                         _context: Value|
          -> ExecutiveProviderFuture {
        let counted = counted.clone();
        Box::pin(async move {
            counted.fetch_add(1, Ordering::SeqCst);
            if attempt.dispatch().job_id.as_str() == "queue-w2" {
                ExecutiveProviderOutcome::Failed(ExecutiveGenerationFailure::InvalidProposal)
            } else {
                ready_outcome()
            }
        })
    };

    let first = run_worker(&fixture, provider.clone()).await;
    assert_eq!(
        (first.processed, first.succeeded, first.failed),
        (1, 1, 0),
        "{first:?}"
    );
    let (state, proposal_json, _) = job_row(&fixture.pool, "queue-w1").await;
    assert_eq!(state, "ready");
    let proposal: Value = serde_json::from_str(proposal_json.as_ref().unwrap()).unwrap();
    assert_eq!(
        proposal["definition"]["widgets"][0]["title"],
        "Training completed"
    );
    assert_eq!(
        proposal["definition"]["widgets"][1]["title"],
        "Keep this widget"
    );
    let usage: (String, i64, i64) = sqlx::query_as(
        "SELECT status,input_tokens,output_tokens FROM ai_provider_usage WHERE id='queue-w1'",
    )
    .fetch_one(fixture.pool.raw())
    .await
    .unwrap();
    assert_eq!(usage, ("succeeded".into(), 12, 34));
    let complete_receipts: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM command_receipts WHERE operation='executive.generation.complete'",
    )
    .fetch_one(fixture.pool.raw())
    .await
    .unwrap();
    assert_eq!(complete_receipts, 1);
    assert_eq!(job_row(&fixture.pool, "legacy-w1").await.0, "queued");

    let second = run_worker(&fixture, provider).await;
    assert_eq!(
        (second.processed, second.succeeded, second.failed),
        (1, 0, 1),
        "{second:?}"
    );
    let (state, _, error) = job_row(&fixture.pool, "queue-w2").await;
    assert_eq!(state, "failed");
    assert!(error.unwrap().contains("Your saved report is unchanged"));
    let usage: (String, i64, i64) = sqlx::query_as(
        "SELECT status,input_tokens,output_tokens FROM ai_provider_usage WHERE id='queue-w2'",
    )
    .fetch_one(fixture.pool.raw())
    .await
    .unwrap();
    assert_eq!(usage, ("failed".into(), 0, 0));
    let failed_receipts: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM command_receipts WHERE operation='executive.generation.failed'",
    )
    .fetch_one(fixture.pool.raw())
    .await
    .unwrap();
    assert_eq!(failed_receipts, 1);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(job_row(&fixture.pool, "legacy-w1").await.0, "queued");
}

async fn exercise_cancel_stranded(system: account::System) {
    let fixture = fixture(&system).await;
    let never = Arc::new(AtomicUsize::new(0));
    let counted = never.clone();
    let provider = move |_attempt: Arc<PreparedExecutiveGeneration>,
                         _context: Value|
          -> ExecutiveProviderFuture {
        let counted = counted.clone();
        Box::pin(async move {
            counted.fetch_add(1, Ordering::SeqCst);
            ready_outcome()
        })
    };
    let empty = run_worker(&fixture, provider.clone()).await;
    assert_eq!(
        (empty.processed, empty.succeeded, empty.failed),
        (0, 0, 0),
        "{empty:?}"
    );
    assert_eq!(never.load(Ordering::SeqCst), 0);

    // Cancel during the provider gap: first writer wins on row state, the
    // worker reports lease_lost and never re-settles.
    queue(
        &fixture,
        "company",
        "executive-assignment",
        "own-report",
        "queue-w1",
    )
    .await;
    let pool = fixture.pool.clone();
    let cancel_now = fixture.clock.now().get();
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    let cancelling = move |attempt: Arc<PreparedExecutiveGeneration>,
                           _context: Value|
          -> ExecutiveProviderFuture {
        let counted = counted.clone();
        let pool = pool.clone();
        Box::pin(async move {
            counted.fetch_add(1, Ordering::SeqCst);
            sqlx::query(
                "UPDATE executive_generation_jobs SET state='cancelled',updated_at=$2 \
                 WHERE id=$1 AND state='running'",
            )
            .bind(attempt.dispatch().job_id.as_str().to_owned())
            .bind(cancel_now)
            .execute(pool.raw())
            .await
            .unwrap();
            ready_outcome()
        })
    };
    let cancelled = run_worker(&fixture, cancelling).await;
    assert_eq!(
        (
            cancelled.processed,
            cancelled.succeeded,
            cancelled.lease_lost
        ),
        (1, 0, 1),
        "{cancelled:?}"
    );
    assert_eq!(job_row(&fixture.pool, "queue-w1").await.0, "cancelled");
    let complete_receipts: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM command_receipts WHERE operation='executive.generation.complete'",
    )
    .fetch_one(fixture.pool.raw())
    .await
    .unwrap();
    assert_eq!(complete_receipts, 0);
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // Prepare refusal (report version bumped after queue): the row is
    // stranded running, then the next pass sweep fails it interrupted.
    queue(
        &fixture,
        "company",
        "executive-assignment",
        "own-report",
        "queue-w2",
    )
    .await;
    sqlx::query("UPDATE executive_reports SET version=6 WHERE id='own-report'")
        .execute(fixture.pool.raw())
        .await
        .unwrap();
    let refused = run_worker(&fixture, provider.clone()).await;
    assert_eq!(
        (refused.processed, refused.succeeded, refused.stranded),
        (1, 0, 1),
        "{refused:?}"
    );
    assert_eq!(job_row(&fixture.pool, "queue-w2").await.0, "running");
    assert_eq!(
        never.load(Ordering::SeqCst),
        0,
        "provider must not run after prepare refusal"
    );

    let later = fixture.clock.now().get() + 120_001;
    fixture.clock.0.store(later, Ordering::SeqCst);
    let swept = run_worker(&fixture, provider).await;
    assert_eq!(swept.processed, 0, "{swept:?}");
    let (state, _, error) = job_row(&fixture.pool, "queue-w2").await;
    assert_eq!(state, "failed");
    assert!(
        error.unwrap().contains("Generation was interrupted"),
        "{swept:?}"
    );
}

async fn exercise_two_companies(system: account::System) {
    let fixture = fixture(&system).await;
    let now = fixture.clock.now().get();
    sqlx::raw_sql(r#"
            INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)
            VALUES('company2','company','acme2','Synthetic Acme Two',NULL,'company2',NULL,'active');
            INSERT INTO executive_reports(id,company_id,owner_id,definition_json,filters_json,version,created_at,updated_at)
            VALUES('own-report-2','company2','fixture-a','{"title":"Second dashboard","widgets":[{"id":"widget-1","title":"Original learning chart","metric":"learning-completions"}]}','{"currency":"THB","from":"2026-01-01","to":"2026-01-31"}',5,0,0);
        "#).execute(fixture.pool.raw()).await.unwrap();
    sqlx::query(
            r#"INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)
            VALUES('executive-assignment-2','fixture-a','holding_owner','["operations","agent"]','company2',$1,$2,3,'holding')"#,
        ).bind(now - 1000).bind(now + 3_600_000).execute(fixture.pool.raw()).await.unwrap();
    // The fixture session id is recovered through its active context row.
    let session_id: String = sqlx::query_scalar(
        "SELECT session_id FROM active_work_contexts WHERE company_id='company' AND assignment_id='executive-assignment'",
    )
    .fetch_one(fixture.pool.raw())
    .await
    .unwrap();
    sqlx::query(
            "INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at)
             VALUES($1,'fixture-a','company2','executive-assignment-2',3,7,$2,$3)",
        ).bind(&session_id).bind(now + 3_600_000).bind(now).execute(fixture.pool.raw()).await.unwrap();

    queue(
        &fixture,
        "company",
        "executive-assignment",
        "own-report",
        "queue-w1",
    )
    .await;
    queue(
        &fixture,
        "company2",
        "executive-assignment-2",
        "own-report-2",
        "queue-w3",
    )
    .await;
    // Company 1 refuses at prepare (version bump); Company 2 must still drain.
    sqlx::query("UPDATE executive_reports SET version=6 WHERE id='own-report'")
        .execute(fixture.pool.raw())
        .await
        .unwrap();

    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    let provider = move |_attempt: Arc<PreparedExecutiveGeneration>,
                         _context: Value|
          -> ExecutiveProviderFuture {
        let counted = counted.clone();
        Box::pin(async move {
            counted.fetch_add(1, Ordering::SeqCst);
            ready_outcome()
        })
    };
    let outcome = run_worker(&fixture, provider).await;
    assert_eq!(outcome.companies, 2, "{outcome:?}");
    assert_eq!(
        (outcome.processed, outcome.succeeded, outcome.stranded),
        (2, 1, 1),
        "{outcome:?}"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(job_row(&fixture.pool, "queue-w1").await.0, "running");
    assert_eq!(job_row(&fixture.pool, "queue-w3").await.0, "ready");
}

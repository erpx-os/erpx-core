//! Executive generation captures current Account and Holding authority atomically.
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
    AuthorizedWorkContext, HoldingWorkAuthorizer, PgQueuedWorkAuthorizer, QueuedWorkBinding,
};
use erpx_platform_composition::{
    executive_generation::{
        ExecutiveGenerationDispatch, ExecutiveGenerationFailure, ExecutiveGenerationTarget,
        ExecutiveProviderOutcome, executive_generation_router, prepare_executive_generation,
        settle_executive_generation, with_current_executive_generation,
    },
    finance_journal_detail_http::FinanceJournalReadScopeHeaders,
};
use erpx_platform_runtime_server::public::{
    executive_generation::{
        ExecutiveGenerationLease, ExecutiveGenerationProposal, ExecutiveMetricBinding,
        ExecutiveMetricBreakdown, PgExecutiveGeneration,
    },
    native_command::{FeaturePredicateConfig, interruption_sql, lease_claim_sql},
    postgres::{DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions},
};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, HoldingId, RecordId};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgConnection};
use std::{
    collections::BTreeSet,
    sync::{Arc, atomic::Ordering},
};
use tower::ServiceExt;

const HOST: &str = "acme.example.test";
const ORIGIN: &str = "https://acme.example.test";

struct GenerationRequest<'a> {
    cookie: Option<&'a str>,
    company: &'a str,
    report: &'a str,
    key: &'a str,
    revision: &'a str,
    body: Value,
}

async fn send(router: &Router, input: GenerationRequest<'_>) -> (StatusCode, Value) {
    let mut request = Request::builder()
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
        .header("x-erpx-context-assignment", "executive-assignment")
        .header("x-erpx-context-assignment-version", "3")
        .header("x-erpx-context-revision", input.revision);
    if let Some(cookie) = input.cookie {
        request = request.header("cookie", cookie);
    }
    let response = router
        .clone()
        .oneshot(request.body(Body::from(input.body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 8192).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn send_cancel(
    router: &Router,
    cookie: &str,
    report: &str,
    key: &str,
    body: Value,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("POST")
        .uri(format!(
            "/api/v1/holdings/acme/executive/{report}/cancel"
        ))
        .header("host", HOST)
        .header("origin", ORIGIN)
        .header("content-type", "application/json")
        .header("idempotency-key", key)
        .header("x-erpx-context-company", "company")
        .header("x-erpx-context-assignment", "executive-assignment")
        .header("x-erpx-context-assignment-version", "3")
        .header("x-erpx-context-revision", "7")
        .header("cookie", cookie);
    let response = router
        .clone()
        .oneshot(request.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 8192).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn send_jobs(router: &Router, cookie: &str, report: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("GET")
        .uri(format!("/api/v1/holdings/acme/executive/{report}/jobs"))
        .header("host", HOST)
        .header("origin", ORIGIN)
        .header("x-erpx-context-company", "company")
        .header("x-erpx-context-assignment", "executive-assignment")
        .header("x-erpx-context-assignment-version", "3")
        .header("x-erpx-context-revision", "7")
        .header("cookie", cookie);
    let response = router
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 8192).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn enqueue_binds_the_authenticated_selection_and_workflow_receipt() {
    account::with_system(exercise).await;
}

#[tokio::test]
async fn cancel_and_history_bind_the_authenticated_selection_and_receipt() {
    account::with_system(exercise_cancel_history).await;
}

#[tokio::test]
async fn settlement_retains_owned_result_receipts_and_usage() {
    account::with_system(exercise_settlement).await;
}

struct QueueFixture {
    router: Router,
    cookie: String,
    session_id: String,
    holding: HoldingId,
    clock: Arc<account::fixture::MutableClock>,
    queued: PgQueuedWorkAuthorizer,
    provider_env: Arc<AiProviderEnv>,
}

async fn queue_fixture(system: &account::System) -> QueueFixture {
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
            VALUES('own-report','company','fixture-a','{"title":"Saved dashboard","widgets":[{"id":"widget-1","title":"Original learning chart","metric":"learning-completions"},{"id":"widget-2","title":"Keep this widget","metric":"overdue-required-learning"}]}','{"currency":"THB","from":"2026-01-01","to":"2026-01-31"}',5,0,0),
                   ('foreign-report','elsewhere','fixture-a','{"widgets":[]}','{}',3,0,0);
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
    let authorizer = HoldingWorkAuthorizer::new(
        system.control.clone(),
        pool.clone(),
        holding.clone(),
        policy.clone(),
        clock.clone(),
        account::fixture::account::holding_registry(),
    )
    .unwrap();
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
    let router = executive_generation_router(vec![ExecutiveGenerationTarget {
        host: HOST.into(),
        holding_slug: "acme".into(),
        holding: holding.clone(),
        company: CompanyId::new("company").unwrap(),
        policy: Arc::new(policy),
        scopes: Arc::new(FinanceJournalReadScopeHeaders),
        authorizer: Arc::new(authorizer),
        clock: clock.clone(),
        provider: provider_env.clone(),
    }])
    .unwrap();
    QueueFixture {
        router,
        cookie,
        session_id: child.result.session_id,
        holding,
        clock,
        queued,
        provider_env,
    }
}

async fn exercise(system: account::System) {
    let QueueFixture {
        router,
        cookie,
        session_id,
        holding,
        clock,
        queued,
        ..
    } = queue_fixture(&system).await;
    let pool = &system.holdings[0];
    let now = clock.now().get();
    let request = || GenerationRequest {
        cookie: Some(&cookie),
        company: "company",
        report: "own-report",
        key: "queue-fixture-01",
        revision: "7",
        body: json!({"question":"Summarize completed Learning", "selectedWidget":"widget-1"}),
    };
    let expected = json!({"data":{"id":"queue-fixture-01"}});
    for _ in 0..2 {
        let (status, body) = send(&router, request()).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body, expected);
    }
    let (revision, raw, provider, enqueued_state): (String, String, String, String) = sqlx::query_as(
            "SELECT input_json,actor_json,provider_json,state FROM executive_generation_jobs WHERE id='queue-fixture-01'",
        ).fetch_one(pool.raw()).await.unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&revision).unwrap()["version"],
        5
    );
    assert_eq!(enqueued_state, "queued");
    let binding = QueuedWorkBinding::parse(&raw).unwrap();
    assert_eq!(binding.user_id.as_str(), "fixture-a");
    assert_eq!(binding.holding_id.as_str(), "h001");
    assert_eq!(binding.company_id.as_str(), "company");
    assert_eq!(binding.assignment_id.as_str(), "executive-assignment");
    assert_eq!(binding.assignment_version, 3);
    assert_eq!(binding.selection_revision, 7);
    assert_eq!(binding.session_id.as_str(), session_id);
    assert!(!raw.contains(cookie.strip_prefix("__Host-erpx-product=").unwrap()));
    assert_eq!(
        serde_json::from_str::<Value>(&provider).unwrap()["model"],
        "synthetic-model"
    );
    assert!(!provider.contains("fixture-provider-key"));

    let mismatched = GenerationRequest {
        body: json!({"question":"Another report"}),
        ..request()
    };
    assert_eq!(send(&router, mismatched).await.0, StatusCode::CONFLICT);
    let stale = GenerationRequest {
        revision: "6",
        ..request()
    };
    assert_eq!(send(&router, stale).await.0, StatusCode::CONFLICT);
    let foreign = GenerationRequest {
        report: "foreign-report",
        key: "queue-fixture-02",
        ..request()
    };
    assert_eq!(send(&router, foreign).await.0, StatusCode::NOT_FOUND);
    let missing_widget = GenerationRequest {
        key: "queue-fixture-03",
        body: json!({"question":"Summarize completed Learning","selectedWidget":"removed"}),
        ..request()
    };
    assert_eq!(
        send(&router, missing_widget).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let unsigned = GenerationRequest {
        cookie: None,
        ..request()
    };
    assert_eq!(send(&router, unsigned).await.0, StatusCode::UNAUTHORIZED);

    // Finance counts the persisted business month even when the creation
    // clock is outside that month. One job and 99 Finance usage rows must
    // exhaust the default monthly allowance without opting into public beta.
    sqlx::raw_sql(r#"
            INSERT INTO finance_ai_proposals(id,company_id,kind,source_id,source_version,source_hash,source_json,
              source_query_json,company_revision,policy_version,provider_json,actor_json,state,created_at,updated_at)
            VALUES('finance-quota-fixture','company','today_brief','source',1,'synthetic','{}','{}',1,1,'{}','{}','ready',0,0);
            INSERT INTO finance_ai_usage(id,proposal_id,company_id,actor_id,month,business_date,state,lease_until,created_at)
            SELECT 'finance-usage-fixture-'||n,'finance-quota-fixture','company','fixture-a','2027-01','2027-01-01','succeeded',0,0
            FROM generate_series(1,99) n;
        "#).execute(pool.raw()).await.unwrap();
    let over_quota = GenerationRequest {
        key: "queue-fixture-04",
        ..request()
    };
    let (status, body) = send(&router, over_quota).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "AI_QUOTA_EXHAUSTED");

    let lease = prove_live_lease(pool, &queued, &holding, clock.clone()).await;

    sqlx::query("UPDATE assignments SET revoked_at=$1,version=4 WHERE id='executive-assignment'")
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
    let (status, _) = send(&router, request()).await;
    assert!(matches!(
        status,
        StatusCode::FORBIDDEN | StatusCode::CONFLICT
    ));

    let error = with_current_executive_generation(
        &queued,
        holding.clone(),
        lease.clone(),
        clock.clone(),
        read_snapshot,
    )
    .await
    .unwrap_err();
    assert_ne!(
        error_code(error),
        "REPORT_CHANGED",
        "revoked authority must stop before report access"
    );

    let expired = now + 120_001;
    clock.0.store(expired, Ordering::SeqCst);
    let error = with_current_executive_generation(&queued, holding, lease, clock, read_snapshot)
        .await
        .unwrap_err();
    assert_eq!(error_code(error), "EXECUTIVE_GENERATION_LEASE_CHANGED");
    sqlx::query(AssertSqlSafe(
        interruption_sql(&development_policy()).unwrap(),
    ))
    .bind(expired)
    .bind(expired)
    .execute(pool.raw())
    .await
    .unwrap();
    assert_eq!(job_state(pool).await, "running");
    assert!(
        claim_native(pool, "native-after-expiry", expired)
            .await
            .is_none()
    );
    assert_eq!(job_state(pool).await, "failed");

    let ledger: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM executive_generation_jobs WHERE id != 'legacy-queue-fixture'), \
             (SELECT count(*) FROM command_receipts WHERE operation='executive.generation.queue'), \
             (SELECT count(*) FROM audit_events WHERE action='executive.generation.queue'), \
             (SELECT count(*) FROM outbox_events WHERE event_type='executive.generation.queue')",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap();
    assert_eq!(ledger, (1, 1, 1, 1));
}

fn ready(metric: &str, input_tokens: i64) -> ExecutiveProviderOutcome {
    let proposal = json!({
        "message":"Updated the selected Learning widget",
        "definition":{
            "title":"Provider attempted to replace this title",
            "widgets":[
                {"id":"widget-1","title":"Training completed","metric":metric,"breakdown":"month"},
                {"id":"widget-replaced","title":"Provider extra widget","metric":"learning-completions","breakdown":"month"},
            ],
        },
    });
    ExecutiveProviderOutcome::Ready {
        proposal: Box::new(ExecutiveGenerationProposal::parse(proposal.to_string().as_bytes()).unwrap()),
        input_tokens,
        output_tokens: 34,
    }
}

async fn exercise_settlement(system: account::System) {
    let QueueFixture {
        router,
        cookie,
        holding,
        clock,
        queued,
        provider_env,
        ..
    } = queue_fixture(&system).await;
    let pool = &system.holdings[0];
    let now = clock.now().get();
    let request = |key| GenerationRequest {
        cookie: Some(&cookie),
        company: "company",
        report: "own-report",
        key,
        revision: "7",
        body: json!({"question":"Summarize completed Learning", "selectedWidget":"widget-1"}),
    };

    for key in ["queue-1-success", "queue-2-failed", "queue-3-stale"] {
        let (status, body) = send(&router, request(key)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        clock.0.fetch_add(1, Ordering::SeqCst);
    }

    let mut attempts = Vec::new();
    for token in ["settle-success", "settle-failed", "settle-stale"] {
        let lease = claim_native(pool, token, now + 3).await.unwrap();
        let (attempt, ()) = prepare_executive_generation(
            &queued,
            holding.clone(),
            lease,
            clock.clone(),
            Arc::new(development_policy()),
            |_, current, _| {
                Box::pin(async move {
                    assert_eq!(current.user_id().as_str(), "fixture-a");
                    Ok((
                        BTreeSet::from([ExecutiveMetricBinding {
                            metric: "learning-completions".into(),
                            breakdown: ExecutiveMetricBreakdown::Month,
                        }]),
                        (),
                    ))
                })
            },
        )
        .await
        .unwrap();
        attempts.push(Arc::new(attempt));
    }
    let [success, failed, stale]: [_; 3] = attempts.try_into().ok().unwrap();
    assert_eq!(success.dispatch().job_id.as_str(), "queue-1-success");
    assert_eq!(failed.dispatch().job_id.as_str(), "queue-2-failed");
    assert_eq!(stale.dispatch().job_id.as_str(), "queue-3-stale");

    let mut forged_provider = success.dispatch().provider.clone();
    forged_provider.revision += 1;
    let error = settle_executive_generation(
        &queued,
        success.clone(),
        &forged_provider,
        provider_env.clone(),
        "acme".into(),
        clock.clone(),
        ready("learning-completions", 12),
    )
    .await
    .unwrap_err();
    assert_eq!(error_code(error), "PROVIDER_CHANGED");
    let changed_env = Arc::new(AiProviderEnv {
        deployment_model: Some("other-model".into()),
        ..provider_env.as_ref().clone()
    });
    let error = settle_executive_generation(
        &queued,
        success.clone(),
        &success.dispatch().provider,
        changed_env,
        "acme".into(),
        clock.clone(),
        ready("learning-completions", 12),
    )
    .await
    .unwrap_err();
    assert_eq!(error_code(error), "PROVIDER_CHANGED");
    for (metric, tokens, code) in [
        ("overdue-required-learning", 12, "AI_METRIC_INVALID"),
        ("learning-completions", -1, "AI_USAGE_INVALID"),
    ] {
        let error = settle_executive_generation(
            &queued,
            success.clone(),
            &success.dispatch().provider,
            provider_env.clone(),
            "acme".into(),
            clock.clone(),
            ready(metric, tokens),
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(error), code);
    }
    for _ in 0..2 {
        settle_executive_generation(
            &queued,
            success.clone(),
            &success.dispatch().provider,
            provider_env.clone(),
            "acme".into(),
            clock.clone(),
            ready("learning-completions", 12),
        )
        .await
        .unwrap();
        settle_executive_generation(
            &queued,
            failed.clone(),
            &failed.dispatch().provider,
            provider_env.clone(),
            "acme".into(),
            clock.clone(),
            ExecutiveProviderOutcome::Failed(ExecutiveGenerationFailure::InvalidProposal),
        )
        .await
        .unwrap();
    }
    let error = settle_executive_generation(
        &queued,
        success.clone(),
        &success.dispatch().provider,
        provider_env.clone(),
        "acme".into(),
        clock.clone(),
        ready("learning-completions", 13),
    )
    .await
    .unwrap_err();
    assert_eq!(error_code(error), "IDEMPOTENCY_CONFLICT");

    sqlx::query(
        "INSERT INTO ai_provider_usage(id,company_id,model,feature,status,input_tokens,output_tokens,created_at) \
         VALUES('queue-3-stale','company','other-model','foreign-fixture','succeeded',999,0,0)",
    ).execute(pool.raw()).await.unwrap();
    let error = settle_executive_generation(
        &queued,
        stale.clone(),
        &stale.dispatch().provider,
        provider_env.clone(),
        "acme".into(),
        clock.clone(),
        ready("learning-completions", 12),
    )
    .await
    .unwrap_err();
    assert_eq!(error_code(error), "EXECUTIVE_GENERATION_USAGE_CHANGED");

    sqlx::query("UPDATE executive_reports SET version=6 WHERE id='own-report'")
        .execute(pool.raw())
        .await
        .unwrap();
    let error = settle_executive_generation(
        &queued,
        stale.clone(),
        &stale.dispatch().provider,
        provider_env,
        "acme".into(),
        clock,
        ready("learning-completions", 12),
    )
    .await
    .unwrap_err();
    assert_eq!(error_code(error), "REPORT_CHANGED");

    let rows: Vec<(String, String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT id,state,proposal_json,error FROM executive_generation_jobs ORDER BY id",
    )
    .fetch_all(pool.raw())
    .await
    .unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].1, "ready");
    let proposal: Value = serde_json::from_str(rows[0].2.as_ref().unwrap()).unwrap();
    assert_eq!(proposal["definition"]["title"], "Saved dashboard");
    assert_eq!(
        proposal["definition"]["widgets"][0]["title"],
        "Training completed"
    );
    assert_eq!(
        proposal["definition"]["widgets"][1]["title"],
        "Keep this widget"
    );
    assert_eq!(rows[1].1, "failed");
    assert!(rows[1].2.is_none());
    assert!(
        rows[1]
            .3
            .as_ref()
            .unwrap()
            .contains("Your saved report is unchanged")
    );
    assert_eq!(rows[2].1, "running");

    let usage: Vec<(String, String, i64, i64)> = sqlx::query_as(
        "SELECT id,status,input_tokens,output_tokens FROM ai_provider_usage WHERE feature='executive-canvas' ORDER BY id",
    ).fetch_all(pool.raw()).await.unwrap();
    assert_eq!(
        usage,
        [
            ("queue-1-success".into(), "succeeded".into(), 12, 34),
            ("queue-2-failed".into(), "failed".into(), 0, 0)
        ]
    );
    let ledger: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM command_receipts WHERE operation IN ('executive.generation.complete','executive.generation.failed')), \
         (SELECT count(*) FROM audit_events WHERE action IN ('executive.generation.complete','executive.generation.failed')), \
         (SELECT count(*) FROM outbox_events WHERE event_type IN ('executive.generation.complete','executive.generation.failed'))",
    ).fetch_one(pool.raw()).await.unwrap();
    assert_eq!(ledger, (2, 2, 2));
}

async fn exercise_cancel_history(system: account::System) {
    let QueueFixture {
        router, cookie, clock, ..
    } = queue_fixture(&system).await;
    let pool = &system.holdings[0];
    let now = clock.now().get();

    let (status, body) = send(
        &router,
        GenerationRequest {
            cookie: Some(&cookie),
            company: "company",
            report: "own-report",
            key: "cancel-fixture-01",
            revision: "7",
            body: json!({"question":"Summarize completed Learning", "selectedWidget":"widget-1"}),
        },
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // History is bound by report + user + assignment + scope key, newest
    // first from `source2`, reversed before mapping (TS `generationHistory`).
    let scope_key: String = sqlx::query_scalar(
        "SELECT scope_key FROM executive_generation_jobs WHERE id='cancel-fixture-01'",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO executive_generation_jobs(id,report_id,company_id,user_id,assignment_id,scope_key,question,input_json,actor_json,provider_json,state,proposal_json,error,lease_token,lease_until,attempts,created_at,updated_at) VALUES \
         ($1,'own-report','company','fixture-a','executive-assignment',$2,'Older direct question','{}','{}','{}','ready',$3,NULL,NULL,NULL,0,$4,$4),\
         ($5,'own-report','company','fixture-a','executive-assignment','[]','Foreign scope question','{}','{}','{}','queued',NULL,NULL,NULL,NULL,0,$6,$6),\
         ($7,'own-report','company','someone-else','executive-assignment',$2,'Foreign user question','{}','{}','{}','queued',NULL,NULL,NULL,NULL,0,$8,$8)",
    )
    .bind("cancel-fixture-older")
    .bind(&scope_key)
    .bind("{\"message\":\"Done\",\"definition\":{\"title\":\"T\",\"widgets\":[]},\"followUps\":[]}")
    .bind(now - 2000)
    .bind("cancel-fixture-foreign-scope")
    .bind(now - 1000)
    .bind("cancel-fixture-foreign-user")
    .bind(now - 500)
    .execute(pool.raw())
    .await
    .unwrap();

    let (status, body) = send_jobs(&router, &cookie, "own-report").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let jobs = body["data"].as_array().unwrap();
    assert_eq!(jobs.len(), 2, "{body}");
    assert_eq!(jobs[0]["id"], "cancel-fixture-older");
    assert_eq!(jobs[0]["state"], "ready");
    assert_eq!(jobs[0]["proposal"]["message"], "Done");
    assert_eq!(jobs[0]["proposal"]["definition"]["theme"], "midnight");
    assert_eq!(jobs[0]["proposal"]["followUps"], json!([]));
    assert_eq!(jobs[0]["createdAt"], now - 2000);
    assert_eq!(jobs[1]["id"], "cancel-fixture-01");
    assert_eq!(jobs[1]["state"], "queued");
    assert_eq!(jobs[1]["proposal"], Value::Null);
    assert_eq!(jobs[1]["error"], Value::Null);
    assert_eq!(jobs[1]["createdAt"], now);

    let missing_report = send_jobs(&router, &cookie, "foreign-report").await;
    assert_eq!(missing_report.0, StatusCode::NOT_FOUND, "{missing_report:?}");

    // Invalid cancel bodies are rejected before any receipt is written.
    let (status, body) = send_cancel(
        &router,
        &cookie,
        "own-report",
        "cancel-fixture-bad",
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "EXECUTIVE_GENERATION_CANCEL_INVALID");

    let cancelled = json!({"data":{"id":"cancel-fixture-01"}});
    for _ in 0..2 {
        let (status, body) = send_cancel(
            &router,
            &cookie,
            "own-report",
            "cancel-fixture-02",
            json!({"jobId":"cancel-fixture-01"}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body, cancelled);
    }
    let state: String = sqlx::query_scalar(
        "SELECT state FROM executive_generation_jobs WHERE id='cancel-fixture-01'",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap();
    assert_eq!(state, "cancelled");

    // The same key with a different job conflicts with the stored receipt.
    let (status, _) = send_cancel(
        &router,
        &cookie,
        "own-report",
        "cancel-fixture-02",
        json!({"jobId":"cancel-fixture-older"}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // A fresh key on the terminal job is the retained success-no-op.
    let (status, body) = send_cancel(
        &router,
        &cookie,
        "own-report",
        "cancel-fixture-03",
        json!({"jobId":"cancel-fixture-01"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, cancelled);
    let state: String = sqlx::query_scalar(
        "SELECT state FROM executive_generation_jobs WHERE id='cancel-fixture-01'",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap();
    assert_eq!(state, "cancelled");

    let (status, body) = send_jobs(&router, &cookie, "own-report").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let jobs = body["data"].as_array().unwrap();
    assert_eq!(jobs[1]["state"], "cancelled");

    let ledger: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM command_receipts WHERE operation='executive.generation.cancel'), \
         (SELECT count(*) FROM audit_events WHERE action='executive.generation.cancel'), \
         (SELECT count(*) FROM outbox_events WHERE event_type='executive.generation.cancel')",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap();
    assert_eq!(ledger, (2, 2, 2));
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

fn error_code(error: PgTransactionError<BusinessError>) -> &'static str {
    match error {
        PgTransactionError::Business(error) => error.code,
        PgTransactionError::Persistence(error) => panic!("unexpected persistence error: {error:?}"),
    }
}

fn read_snapshot<'c>(
    _: &'c mut PgConnection,
    current: &'c AuthorizedWorkContext,
    dispatch: &'c ExecutiveGenerationDispatch,
) -> PgWorkFuture<'c, String, BusinessError> {
    Box::pin(async move {
        assert_eq!(current.user_id().as_str(), "fixture-a");
        assert_eq!(dispatch.job_id.as_str(), "queue-fixture-01");
        assert_eq!(dispatch.report_id.as_str(), "own-report");
        assert_eq!(dispatch.snapshot.version, 5);
        assert_eq!(
            dispatch.snapshot.selected_widget.as_deref(),
            Some("widget-1")
        );
        assert_eq!(dispatch.provider.model, "synthetic-model");
        Ok(dispatch.snapshot.question.clone())
    })
}

async fn job_state(pool: &DatabasePool) -> String {
    sqlx::query_scalar("SELECT state FROM executive_generation_jobs WHERE id='queue-fixture-01'")
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn claim_native(
    pool: &DatabasePool,
    token: &'static str,
    now: i64,
) -> Option<ExecutiveGenerationLease> {
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            Box::pin(async move {
                PgExecutiveGeneration::new(connection)
                    .claim_native(
                        &development_policy(),
                        CompanyId::new("company")?,
                        RecordId::new(token)?,
                        now,
                    )
                    .await
            })
        })
        .await
        .unwrap()
}

async fn prove_live_lease(
    pool: &DatabasePool,
    queued: &PgQueuedWorkAuthorizer,
    holding: &HoldingId,
    clock: Arc<account::fixture::MutableClock>,
) -> ExecutiveGenerationLease {
    let now = clock.now().get();
    sqlx::query(
        "INSERT INTO executive_generation_jobs(id,report_id,company_id,user_id,assignment_id,scope_key,question, \
         input_json,actor_json,provider_json,state,created_at,updated_at) \
         SELECT 'legacy-queue-fixture',report_id,company_id,user_id,assignment_id,scope_key,question, \
         input_json,'{\"userId\":\"fixture-a\",\"authority\":{\"revision\":7}}',provider_json,'queued',$1,$1 \
         FROM executive_generation_jobs WHERE id='queue-fixture-01'",
    ).bind(now + 1).execute(pool.raw()).await.unwrap();
    let legacy: String = sqlx::query_scalar(AssertSqlSafe(
        lease_claim_sql(&development_policy()).unwrap(),
    ))
    .bind("legacy-lease")
    .bind(now + 120_000)
    .bind(now)
    .fetch_one(pool.raw())
    .await
    .unwrap();
    assert_eq!(legacy, "legacy-queue-fixture");
    assert_eq!(job_state(pool).await, "queued");

    // Make the legacy row the oldest queued job. Rust still selects its own row.
    sqlx::query("UPDATE executive_generation_jobs SET state='queued',created_at=0 WHERE id='legacy-queue-fixture'")
        .execute(pool.raw()).await.unwrap();
    let lease = claim_native(pool, "current-native-lease", now)
        .await
        .unwrap();
    assert_eq!(lease.job_id.as_str(), "queue-fixture-01");
    let replay = claim_native(pool, "current-native-lease", now + 1)
        .await
        .unwrap();
    assert_eq!(replay.job_id, lease.job_id);
    assert!(
        claim_native(pool, "second-native-lease", now)
            .await
            .is_none()
    );

    for invalid in [
        ExecutiveGenerationLease {
            token: RecordId::new("different-token").unwrap(),
            ..lease.clone()
        },
        ExecutiveGenerationLease {
            company_id: CompanyId::new("elsewhere").unwrap(),
            ..lease.clone()
        },
        ExecutiveGenerationLease {
            job_id: RecordId::new("legacy-queue-fixture").unwrap(),
            ..lease.clone()
        },
    ] {
        let error = with_current_executive_generation(
            queued,
            holding.clone(),
            invalid,
            clock.clone(),
            read_snapshot,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(error), "EXECUTIVE_GENERATION_LEASE_CHANGED");
    }
    let foreign_holding = with_current_executive_generation(
        queued,
        HoldingId::new("h002").unwrap(),
        lease.clone(),
        clock.clone(),
        read_snapshot,
    )
    .await
    .unwrap_err();
    assert_eq!(
        error_code(foreign_holding),
        "EXECUTIVE_GENERATION_SOURCE_CHANGED"
    );
    for _ in 0..2 {
        let question = with_current_executive_generation(
            queued,
            holding.clone(),
            lease.clone(),
            clock.clone(),
            read_snapshot,
        )
        .await
        .unwrap();
        assert_eq!(question, "Summarize completed Learning");
    }
    let error = with_current_executive_generation(
        queued, holding.clone(), lease.clone(), clock.clone(), |connection, _, _| Box::pin(async move {
            sqlx::query("UPDATE executive_generation_jobs SET lease_token='replaced-lease' WHERE id='queue-fixture-01'")
                .execute(connection).await?;
            Ok(())
        }),
    ).await.unwrap_err();
    assert_eq!(error_code(error), "EXECUTIVE_GENERATION_LEASE_CHANGED");
    with_current_executive_generation(
        queued,
        holding.clone(),
        lease.clone(),
        clock.clone(),
        read_snapshot,
    )
    .await
    .unwrap();

    sqlx::query("UPDATE executive_reports SET version=6 WHERE id='own-report'")
        .execute(pool.raw())
        .await
        .unwrap();
    let error = with_current_executive_generation(
        queued,
        holding.clone(),
        lease.clone(),
        clock,
        read_snapshot,
    )
    .await
    .unwrap_err();
    assert_eq!(error_code(error), "REPORT_CHANGED");
    lease
}

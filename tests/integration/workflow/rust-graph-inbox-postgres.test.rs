#[path = "../../support/rust-effective-authority.rs"]
mod auth;
#[path = "../../support/rust-postgres.rs"]
mod fixture;
use auth::*;
use erpx_identity_access_server::public::work_context::{
    ExpectedWorkSelection, HoldingWorkspaceRequest,
};
use erpx_platform_composition::graph_inbox_http::{
    GraphInboxConfiguration, GraphInboxService,
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, HoldingId, UserId,
};
use erpx_workflow_server::public::graph::GraphDocument;
use erpx_workflow_server::public::graph_approval::{
    ApprovalScope, ApprovalState, ApprovalStatus, PgGraphApprovalStore,
};
use erpx_workflow_server::public::graph_inbox::EnterArgs;
use erpx_workflow_server::public::graph_revision::{
    ActivateArgs, GraphRevision, GraphRevisionInsert, PgGraphRevisionStore,
};
use erpx_workflow_server::public::graph_run::{
    GraphRunScope, PgGraphRunStore, RunCompleteStepArgs,
};
use serde_json::{Value, json};
use sqlx::Connection;

type Error = PgTransactionError<BusinessError>;

const OWNER: &str = "owner-1-token-0001";
const HOST: &str = "acme.example.test";
const NODE: &str = "a";
const DOC: &str = "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"a\",\"kind\":\"approval\"},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"a\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"a\",\"to\":\"e\",\"kind\":\"next\"}]}";

fn business(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(error) => panic!("expected business error, got {error:?}"),
    }
}

fn run_scope(run_key: &str) -> GraphRunScope {
    GraphRunScope {
        company: CompanyId::new("company").unwrap(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        run_key: run_key.to_owned(),
    }
}

fn read_input() -> Result<HoldingWorkspaceRequest, BusinessError> {
    Ok(HoldingWorkspaceRequest {
        company_id: CompanyId::new("company").unwrap(),
        branch_slug: None,
        department_slug: None,
        expected: Some(ExpectedWorkSelection {
            revision: 7,
            assignment_id: AssignmentId::new("grant").unwrap(),
            assignment_version: 3,
        }),
        mutation: false,
    })
}

fn input() -> Result<HoldingWorkspaceRequest, BusinessError> {
    Ok(auth::input())
}

async fn db_now(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar("SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint")
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn seed_revision(pool: &DatabasePool) {
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_graph_revisions \
         WHERE company_id='company' AND product='finance' AND workflow='approve' AND version=1",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap();
    if count != 0 {
        return;
    }
    let company = CompanyId::new("company").unwrap();
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let revisions = PgGraphRevisionStore::new();
    let revision = GraphRevision {
        company: company.clone(),
        product: "finance".to_owned(),
        workflow: "approve".to_owned(),
        version: 1,
        document: GraphDocument::parse(DOC).unwrap(),
        created_by: UserId::new("user").unwrap(),
        created_at: 100,
    };
    assert_eq!(
        revisions
            .insert_revision(&mut *tx, &revision)
            .await
            .unwrap(),
        GraphRevisionInsert::Inserted
    );
    revisions
        .activate(
            &mut *tx,
            ActivateArgs {
                company: &company,
                product: "finance",
                workflow: "approve",
                target_version: 1,
                expected_pointer: 0,
                now: 100,
            },
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

struct SeedArgs {
    approver: String,
    pool: Vec<String>,
    requester: String,
    assignee: Option<String>,
    phase: String,
    suspended_at: i64,
    expires_at: i64,
}

async fn seed_at_approval(pool: &DatabasePool, run_key: &str, args: &SeedArgs) -> ApprovalState {
    seed_revision(pool).await;
    let scope = run_scope(run_key);
    let now = db_now(pool).await;
    {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        PgGraphRunStore::new()
            .start(&mut *tx, &scope, "s", now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let now = db_now(pool).await;
    let leased = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .acquire_lease(&mut *tx, &scope, OWNER, now, now + 600_000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let now = db_now(pool).await;
    let stepped = {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let run = PgGraphRunStore::new()
            .complete_step(
                &mut *tx,
                RunCompleteStepArgs {
                    scope: &scope,
                    owner_token: OWNER,
                    expected_revision: leased.checkpoint.revision(),
                    node_id: "s",
                    step_key: "k-s",
                    output: "out-s",
                    next_node: Some(NODE),
                    now,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    };
    let pool_refs: Vec<&str> = args.pool.iter().map(String::as_str).collect();
    let state = ApprovalState::enter(EnterArgs {
        scope: ApprovalScope::new("company", run_key, NODE, 0).unwrap(),
        checkpoint: &stepped.checkpoint,
        approver_user_id: &args.approver,
        approver_pool: &pool_refs,
        requester_user_id: &args.requester,
        assignee_user_id: args.assignee.as_deref(),
        phase: &args.phase,
        suspended_at: args.suspended_at,
        expires_at: args.expires_at,
    })
    .unwrap();
    {
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        PgGraphApprovalStore::new()
            .insert_pending(&mut *tx, &scope, &state)
            .await
            .unwrap();
        PgGraphRunStore::new()
            .release_lease(&mut *tx, &scope, OWNER, db_now(pool).await)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    state
}

async fn load_approval(pool: &DatabasePool, run_key: &str) -> ApprovalState {
    let scope = run_scope(run_key);
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let state = PgGraphApprovalStore::new()
        .load_locked(&mut *tx, &scope, NODE, 0)
        .await
        .unwrap()
        .unwrap();
    tx.commit().await.unwrap();
    state
}

async fn load_run(pool: &DatabasePool, run_key: &str) -> erpx_workflow_server::public::graph_run::GraphRun {
    let scope = run_scope(run_key);
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    let run = PgGraphRunStore::new()
        .load(&mut *tx, &scope)
        .await
        .unwrap()
        .unwrap();
    tx.commit().await.unwrap();
    run
}

fn decide_body(run_key: &str, revision: u64, action: &str, key: &str) -> std::sync::Arc<Vec<u8>> {
    let mut body = json!({
        "product": "finance",
        "workflow": "approve",
        "runKey": run_key,
        "nodeId": NODE,
        "iteration": 0,
        "expectedRevision": revision,
        "action": action,
        "idempotencyKey": key,
    });
    if action == "reject" {
        body.as_object_mut()
            .unwrap()
            .insert("note".to_owned(), json!("not approved"));
    }
    std::sync::Arc::new(serde_json::to_vec(&body).unwrap())
}

fn live_seed(approver: &str, requester: &str, assignee: Option<&str>) -> SeedArgs {
    SeedArgs {
        approver: approver.to_owned(),
        pool: vec!["pool-1".to_owned()],
        requester: requester.to_owned(),
        assignee: assignee.map(str::to_owned),
        phase: "start".to_owned(),
        suspended_at: NOW - 1000,
        expires_at: NOW + 3_600_000,
    }
}

#[tokio::test]
async fn list_and_approve_completes_checkpoint_with_current_authority() {
    fixture::with_database(2, |control| async move {
        fixture::with_database(3, move |holding| async move {
            let (authorizer, clock) = setup_with_permissions(
                &control,
                &holding,
                &["workflow.graph.decide", "workflow.graph.read"],
            )
            .await;
            let service = GraphInboxService::new(
                authorizer,
                GraphInboxConfiguration::new(
                    HoldingId::new("h001").unwrap(),
                    CompanyId::new("company").unwrap(),
                ),
                clock,
            );
            let seeded = seed_at_approval(
                &holding,
                "run-1",
                &live_seed("user", "requester-1", Some("assignee-1")),
            )
            .await;
            let listed = service
                .inbox_list(HOST, proof(), read_input)
                .await
                .unwrap();
            let items = listed["items"].as_array().unwrap();
            assert_eq!(items.len(), 1, "{listed}");
            assert_eq!(items[0]["runKey"], "run-1");
            assert_eq!(items[0]["product"], "finance");
            assert_eq!(items[0]["workflow"], "approve");
            assert_eq!(items[0]["nodeId"], NODE);
            assert_eq!(items[0]["status"], "pending");
            let body = decide_body("run-1", seeded.revision(), "approve", "key-1");
            let decided = service
                .inbox_decide(HOST, proof(), input, body.clone())
                .await
                .unwrap();
            assert_eq!(decided["status"], "approved", "{decided}");
            assert_eq!(decided["cursorNode"], "e");
            let approval = load_approval(&holding, "run-1").await;
            assert_eq!(approval.status(), ApprovalStatus::Approved);
            assert_eq!(approval.decided_by(), Some("user"));
            let run = load_run(&holding, "run-1").await;
            assert_eq!(run.checkpoint.current_node(), Some("e"));
            assert_eq!(run.status, "paused");
            assert!(run
                .checkpoint
                .steps()
                .iter()
                .any(|step| step.node_id() == NODE && step.output() == "approved"));
            let replayed = service
                .inbox_decide(HOST, proof(), input, body)
                .await
                .unwrap();
            assert_eq!(replayed["status"], "approved", "{replayed}");
            let repeated = service
                .inbox_decide(
                    HOST,
                    proof(),
                    input,
                    decide_body("run-1", seeded.revision(), "approve", "key-2"),
                )
                .await
                .unwrap_err();
            assert_eq!(business(repeated).code, "GRAPH_APPROVAL_REVISION_CONFLICT");
            assert_eq!(
                load_approval(&holding, "run-1").await.revision(),
                approval.revision()
            );
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn decide_rejects_self_assignee_expired_and_reject_keeps_cursor() {
    fixture::with_database(2, |control| async move {
        fixture::with_database(3, move |holding| async move {
            let (authorizer, clock) = setup_with_permissions(
                &control,
                &holding,
                &["workflow.graph.decide", "workflow.graph.read"],
            )
            .await;
            let service = GraphInboxService::new(
                authorizer,
                GraphInboxConfiguration::new(
                    HoldingId::new("h001").unwrap(),
                    CompanyId::new("company").unwrap(),
                ),
                clock.clone(),
            );
            let self_seeded = seed_at_approval(
                &holding,
                "run-self",
                &live_seed("user", "user", None),
            )
            .await;
            let self_error = service
                .inbox_decide(
                    HOST,
                    proof(),
                    input,
                    decide_body("run-self", self_seeded.revision(), "approve", "key-self"),
                )
                .await
                .unwrap_err();
            assert_eq!(business(self_error).code, "GRAPH_APPROVAL_SELF_DECISION");
            assert_eq!(
                load_approval(&holding, "run-self").await.status(),
                ApprovalStatus::Pending
            );
            let assignee_seeded = seed_at_approval(
                &holding,
                "run-assignee",
                &live_seed("user", "requester-1", Some("user")),
            )
            .await;
            let assignee_error = service
                .inbox_decide(
                    HOST,
                    proof(),
                    input,
                    decide_body(
                        "run-assignee",
                        assignee_seeded.revision(),
                        "approve",
                        "key-assignee",
                    ),
                )
                .await
                .unwrap_err();
            assert_eq!(
                business(assignee_error).code,
                "GRAPH_APPROVAL_SELF_DECISION"
            );
            let mut expired = live_seed("user", "requester-1", None);
            expired.suspended_at = NOW - 2000;
            expired.expires_at = NOW - 1000;
            let expired_seeded = seed_at_approval(&holding, "run-expired", &expired).await;
            let listed = service
                .inbox_list(HOST, proof(), read_input)
                .await
                .unwrap();
            let items = listed["items"].as_array().unwrap();
            assert!(items
                .iter()
                .all(|item| item["runKey"] != "run-expired"));
            let expired_error = service
                .inbox_decide(
                    HOST,
                    proof(),
                    input,
                    decide_body(
                        "run-expired",
                        expired_seeded.revision(),
                        "approve",
                        "key-expired",
                    ),
                )
                .await
                .unwrap_err();
            assert_eq!(business(expired_error).code, "GRAPH_APPROVAL_EXPIRED");
            assert_eq!(
                load_approval(&holding, "run-expired").await.status(),
                ApprovalStatus::Pending
            );
            let reject_seeded = seed_at_approval(
                &holding,
                "run-reject",
                &live_seed("user", "requester-1", None),
            )
            .await;
            let rejected = service
                .inbox_decide(
                    HOST,
                    proof(),
                    input,
                    decide_body(
                        "run-reject",
                        reject_seeded.revision(),
                        "reject",
                        "key-reject",
                    ),
                )
                .await
                .unwrap();
            assert_eq!(rejected["status"], "rejected", "{rejected}");
            assert_eq!(rejected["cursorNode"], NODE);
            let reject_run = load_run(&holding, "run-reject").await;
            assert_eq!(reject_run.checkpoint.current_node(), Some(NODE));
            assert!(reject_run
                .checkpoint
                .steps()
                .iter()
                .all(|step| step.node_id() != NODE));
            let authority_seeded = seed_at_approval(
                &holding,
                "run-authority",
                &live_seed("user", "requester-1", None),
            )
            .await;
            clock
                .0
                .store(NOW + 3_600_001, std::sync::atomic::Ordering::SeqCst);
            let authority_error = service
                .inbox_decide(
                    HOST,
                    proof(),
                    input,
                    decide_body(
                        "run-authority",
                        authority_seeded.revision(),
                        "approve",
                        "key-authority",
                    ),
                )
                .await
                .unwrap_err();
            assert_eq!(business(authority_error).code, "WORK_ROLE_UNAVAILABLE");
            clock.0.store(NOW, std::sync::atomic::Ordering::SeqCst);
            assert_eq!(
                load_approval(&holding, "run-authority").await.status(),
                ApprovalStatus::Pending
            );
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn list_finds_actionable_pending_after_first_page_of_others() {
    fixture::with_database(2, |control| async move {
        fixture::with_database(3, move |holding| async move {
            let (authorizer, clock) = setup_with_permissions(
                &control,
                &holding,
                &["workflow.graph.decide", "workflow.graph.read"],
            )
            .await;
            let service = GraphInboxService::new(
                authorizer,
                GraphInboxConfiguration::new(
                    HoldingId::new("h001").unwrap(),
                    CompanyId::new("company").unwrap(),
                ),
                clock,
            );
            for index in 0..120 {
                seed_at_approval(
                    &holding,
                    &format!("run-{index:03}"),
                    &live_seed("other-1", "requester-1", None),
                )
                .await;
            }
            seed_at_approval(
                &holding,
                "run-zzz",
                &live_seed("user", "requester-1", None),
            )
            .await;
            let listed = service
                .inbox_list(HOST, proof(), read_input)
                .await
                .unwrap();
            let items = listed["items"].as_array().unwrap();
            assert_eq!(items.len(), 1, "{listed}");
            assert_eq!(items[0]["runKey"], "run-zzz");
            assert_eq!(items[0]["status"], "pending");
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn list_orders_by_global_expiry_before_limiting() {
    fixture::with_database(2, |control| async move {
        fixture::with_database(3, move |holding| async move {
            let (authorizer, clock) = setup_with_permissions(
                &control,
                &holding,
                &["workflow.graph.decide", "workflow.graph.read"],
            )
            .await;
            let service = GraphInboxService::new(
                authorizer,
                GraphInboxConfiguration::new(
                    HoldingId::new("h001").unwrap(),
                    CompanyId::new("company").unwrap(),
                ),
                clock,
            );
            for index in 0..120 {
                seed_at_approval(
                    &holding,
                    &format!("run-{index:03}"),
                    &live_seed("user", "requester-1", None),
                )
                .await;
            }
            let mut seed = live_seed("user", "requester-1", None);
            seed.expires_at = NOW + 60_000;
            seed_at_approval(&holding, "run-zzz", &seed).await;
            let listed = service
                .inbox_list(HOST, proof(), read_input)
                .await
                .unwrap();
            let items = listed["items"].as_array().unwrap();
            let expiries: Vec<i64> = items
                .iter()
                .map(|item| item["expiresAt"].as_i64().unwrap())
                .collect();
            assert!(expiries.windows(2).all(|w| w[0] <= w[1]), "{expiries:?}");
            assert_eq!(items.len(), 100, "{listed}");
            assert_eq!(items[0]["runKey"], "run-zzz");
            assert_eq!(items[0]["expiresAt"].as_i64(), Some(NOW + 60_000));
            assert_eq!(items[1]["runKey"], "run-000");
            assert_eq!(items[99]["runKey"], "run-098");
        })
        .await;
    })
    .await;
}

async fn tamper(pool: &DatabasePool, off: &'static str, on: &'static str, sql: &'static str) {
    sqlx::raw_sql(off).execute(pool.raw()).await.unwrap();
    let changed = sqlx::raw_sql(sql).execute(pool.raw()).await;
    sqlx::raw_sql(on).execute(pool.raw()).await.unwrap();
    changed.unwrap();
}

#[tokio::test]
async fn list_finds_page_two_after_full_first_page_dropped_by_live_check_at_equal_expiry() {
    fixture::with_database(2, |control| async move {
        fixture::with_database(3, move |holding| async move {
            let (authorizer, clock) = setup_with_permissions(
                &control,
                &holding,
                &["workflow.graph.decide", "workflow.graph.read"],
            )
            .await;
            let service = GraphInboxService::new(
                authorizer,
                GraphInboxConfiguration::new(
                    HoldingId::new("h001").unwrap(),
                    CompanyId::new("company").unwrap(),
                ),
                clock,
            );
            for index in 0..100 {
                seed_at_approval(
                    &holding,
                    &format!("run-{index:03}"),
                    &live_seed("user", "requester-1", None),
                )
                .await;
            }
            let revision = GraphRevision {
                company: CompanyId::new("company").unwrap(),
                product: "finance".to_owned(),
                workflow: "approve".to_owned(),
                version: 2,
                document: GraphDocument::parse(DOC).unwrap(),
                created_by: UserId::new("user").unwrap(),
                created_at: 100,
            };
            {
                let mut connection = holding.raw().acquire().await.unwrap();
                let mut tx = connection.begin().await.unwrap();
                assert_eq!(
                    PgGraphRevisionStore::new()
                        .insert_revision(&mut *tx, &revision)
                        .await
                        .unwrap(),
                    GraphRevisionInsert::Inserted
                );
                tx.commit().await.unwrap();
            }
            tamper(
                &holding,
                "ALTER TABLE workflow_graph_runs DISABLE TRIGGER workflow_graph_run_guard",
                "ALTER TABLE workflow_graph_runs ENABLE TRIGGER workflow_graph_run_guard",
                "UPDATE workflow_graph_runs SET version=2 \
                 WHERE company_id='company' AND product='finance' AND workflow='approve' AND version=1",
            )
            .await;
            {
                let mut connection = holding.raw().acquire().await.unwrap();
                let mut tx = connection.begin().await.unwrap();
                match PgGraphApprovalStore::new()
                    .load_locked(&mut *tx, &run_scope("run-000"), NODE, 0)
                    .await
                {
                    Ok(_) => panic!("expected GRAPH_APPROVAL_REVISION_CONFLICT"),
                    Err(error) => assert_eq!(
                        business(error).code,
                        "GRAPH_APPROVAL_REVISION_CONFLICT"
                    ),
                }
                tx.rollback().await.unwrap();
            }
            for index in 100..102 {
                seed_at_approval(
                    &holding,
                    &format!("run-{index:03}"),
                    &live_seed("user", "requester-1", None),
                )
                .await;
            }
            let listed = service
                .inbox_list(HOST, proof(), read_input)
                .await
                .unwrap();
            let items = listed["items"].as_array().unwrap();
            assert_eq!(items.len(), 2, "{listed}");
            assert_eq!(items[0]["runKey"], "run-100");
            assert_eq!(items[1]["runKey"], "run-101");
            assert_eq!(items[0]["expiresAt"].as_i64(), Some(NOW + 3_600_000));
            assert_eq!(items[1]["expiresAt"].as_i64(), Some(NOW + 3_600_000));
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn list_skips_malformed_expiry_rows_without_blocking_inbox() {
    fixture::with_database(2, |control| async move {
        fixture::with_database(3, move |holding| async move {
            let (authorizer, clock) = setup_with_permissions(
                &control,
                &holding,
                &["workflow.graph.decide", "workflow.graph.read"],
            )
            .await;
            let service = GraphInboxService::new(
                authorizer,
                GraphInboxConfiguration::new(
                    HoldingId::new("h001").unwrap(),
                    CompanyId::new("company").unwrap(),
                ),
                clock,
            );
            for run_key in [
                "run-bad-expires",
                "run-bad-overflow",
                "run-bad-suspended",
                "run-good",
            ] {
                seed_at_approval(
                    &holding,
                    run_key,
                    &live_seed("user", "requester-1", None),
                )
                .await;
            }
            let off = "ALTER TABLE workflow_graph_approvals DISABLE TRIGGER workflow_graph_approval_guard";
            let on = "ALTER TABLE workflow_graph_approvals ENABLE TRIGGER workflow_graph_approval_guard";
            for sql in [
                "UPDATE workflow_graph_approvals \
                 SET state = state || jsonb_build_object('expiresAt', 'not-a-number') \
                 WHERE company_id='company' AND product='finance' AND workflow='approve' AND run_key='run-bad-expires'",
                "UPDATE workflow_graph_approvals \
                 SET state = state || jsonb_build_object('expiresAt', '9999999999999999999') \
                 WHERE company_id='company' AND product='finance' AND workflow='approve' AND run_key='run-bad-overflow'",
                "UPDATE workflow_graph_approvals \
                 SET state = state || jsonb_build_object('suspendedAt', 'junk') \
                 WHERE company_id='company' AND product='finance' AND workflow='approve' AND run_key='run-bad-suspended'",
            ] {
                tamper(&holding, off, on, sql).await;
            }
            let listed = service
                .inbox_list(HOST, proof(), read_input)
                .await
                .unwrap();
            let items = listed["items"].as_array().unwrap();
            assert_eq!(items.len(), 1, "{listed}");
            assert_eq!(items[0]["runKey"], "run-good");
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn list_finds_good_row_after_full_page_of_malformed_pending_rows() {
    fixture::with_database(2, |control| async move {
        fixture::with_database(3, move |holding| async move {
            let (authorizer, clock) = setup_with_permissions(
                &control,
                &holding,
                &["workflow.graph.decide", "workflow.graph.read"],
            )
            .await;
            let service = GraphInboxService::new(
                authorizer,
                GraphInboxConfiguration::new(
                    HoldingId::new("h001").unwrap(),
                    CompanyId::new("company").unwrap(),
                ),
                clock,
            );
            for index in 0..100 {
                seed_at_approval(
                    &holding,
                    &format!("run-bad-{index:03}"),
                    &live_seed("user", "requester-1", None),
                )
                .await;
            }
            let mut seed = live_seed("user", "requester-1", None);
            seed.expires_at = NOW + 60_000;
            seed_at_approval(&holding, "run-good", &seed).await;
            let off = "ALTER TABLE workflow_graph_approvals DISABLE TRIGGER workflow_graph_approval_guard";
            let on = "ALTER TABLE workflow_graph_approvals ENABLE TRIGGER workflow_graph_approval_guard";
            for sql in [
                "UPDATE workflow_graph_approvals \
                 SET state = state || jsonb_build_object('expiresAt', 'not-a-number') \
                 WHERE company_id='company' AND product='finance' AND workflow='approve' \
                 AND run_key BETWEEN 'run-bad-000' AND 'run-bad-033'",
                "UPDATE workflow_graph_approvals \
                 SET state = state || jsonb_build_object('expiresAt', '9999999999999999999') \
                 WHERE company_id='company' AND product='finance' AND workflow='approve' \
                 AND run_key BETWEEN 'run-bad-034' AND 'run-bad-066'",
                "UPDATE workflow_graph_approvals \
                 SET state = state || jsonb_build_object('suspendedAt', 'junk') \
                 WHERE company_id='company' AND product='finance' AND workflow='approve' \
                 AND run_key BETWEEN 'run-bad-067' AND 'run-bad-099'",
            ] {
                tamper(&holding, off, on, sql).await;
            }
            let pending: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM workflow_graph_approvals \
                 WHERE company_id='company' AND state->>'status'='pending'",
            )
            .fetch_one(holding.raw())
            .await
            .unwrap();
            assert_eq!(pending, 101);
            let listed = service
                .inbox_list(HOST, proof(), read_input)
                .await
                .unwrap();
            let items = listed["items"].as_array().unwrap();
            assert_eq!(items.len(), 1, "{listed}");
            assert_eq!(items[0]["runKey"], "run-good");
            assert_eq!(items[0]["status"], "pending");
            assert_eq!(items[0]["expiresAt"].as_i64(), Some(NOW + 60_000));
        })
        .await;
    })
    .await;
}

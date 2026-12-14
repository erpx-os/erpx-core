//! Leased-PostgreSQL integration test for the generic `flow.assign`
//! executor (`assign_flow_primary`): happy-path commit, exact replay
//! and a denied assign that writes nothing. Follow-up to the
//! planner-only unit tests in `adapters/flow_assign.rs`.
//!
//! The view and guard ports are test stubs bound to the executor's
//! public composition seams (`FlowAssignViewPort` /
//! `FlowAssignPorts`); everything else runs the real executor: the
//! live `PgCompanyAuthority` read, the record/route reads, the pure
//! planner and the wave3 guard/write/ledger statement family on a
//! migrated, leased database (see `tests/support/rust-postgres.rs`).

#[path = "../../../../tests/support/rust-postgres.rs"]
mod fixture;

use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PgWorkFuture,
    TransactionOptions, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use erpx_workflow_server::public::flow_assign::{
    FlowAssignPorts, FlowAssignScope, FlowAssignViewPort, assign_flow_primary,
};
use erpx_workflow_server::public::flow_http::AssignFlowInput;
use erpx_workflow_server::public::flow_resolution::{
    FlowCandidateFact, FlowResolutionActor, OrderFlowStepFact,
};
use erpx_workflow_server::public::flow_work::{EnrichedFlowFact, FlowViewFacts};
use erpx_workflow_server::public::native_command::NativeStatement;
use erpx_workflow_server::public::routing_attention::FlowKind;
use sqlx::PgConnection;
use std::path::Path;

type Error = PgTransactionError<BusinessError>;

const COMPANY: &str = "company";
const RECORD: &str = "count-assign-1";
const KEY: &str = "assign-key-0001";
const EVENT: &str = "assign-event-1";
const NOW: i64 = 1_700_000_000_000;

fn actor() -> FlowResolutionActor {
    FlowResolutionActor {
        user_id: "owner-user".into(),
        company_id: COMPANY.into(),
        assignment_id: "a-holding".into(),
        role: "owner".into(),
        branch_id: None,
        department_id: None,
        has_inventory_read: true,
        has_commerce_read: true,
        has_leave_evidence_read: false,
        has_authority_context: false,
        session_id: None,
        authority_revision: None,
        assignment_version: None,
        role_revision: None,
        identity_version: None,
        emergency_until: None,
        hr_appointment_version: None,
        permissions: None,
        display_name: None,
    }
}

fn candidate(user_id: &str, name: &str) -> FlowCandidateFact {
    FlowCandidateFact {
        user_id: user_id.into(),
        name: name.into(),
        team_id: None,
        team_name: "Sales".into(),
    }
}

fn step(
    key: &str,
    status: &str,
    primary: Option<&str>,
    candidates: Vec<FlowCandidateFact>,
) -> OrderFlowStepFact {
    OrderFlowStepFact {
        key: key.into(),
        primary_user_id: primary.map(str::to_owned),
        primary_name: primary.map(|_| "Primary Name".to_owned()),
        blocker: None,
        action: format!("Act {key}"),
        role: "sales_manager".into(),
        allowed_roles: vec!["sales_manager".into()],
        team_name: "Sales".into(),
        candidates,
        status: status.into(),
    }
}

fn steps() -> Vec<OrderFlowStepFact> {
    vec![
        step(
            "draft",
            "recorded",
            Some("u1"),
            vec![candidate("u1", "Person One")],
        ),
        step(
            "submitted",
            "current",
            Some("u1"),
            vec![candidate("u1", "Person One"), candidate("u2", "Person Two")],
        ),
        step(
            "confirmed",
            "upcoming",
            None,
            vec![candidate("u3", "Person Three")],
        ),
    ]
}

/// View stub: the executor discards the enriched fact, so only the
/// retained steps and scalar view facts (route version 2, record
/// version 1, defaults revision 5) drive the plan.
struct FixtureView;

impl FlowAssignViewPort for FixtureView {
    fn assign_view<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a FlowResolutionActor,
        _kind: FlowKind,
        _id: &'a str,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, (EnrichedFlowFact, Vec<OrderFlowStepFact>, FlowViewFacts), BusinessError>
    {
        Box::pin(async move {
            Ok((
                EnrichedFlowFact {
                    can_act: false,
                    has_current: true,
                    current_action: Some("Act submitted".into()),
                    current_team_name: None,
                    current_primary: None,
                    blocker: None,
                    step_primary_user_ids: vec!["u1".into()],
                    history_actor_names: Vec::new(),
                    history_actor_user_ids: Vec::new(),
                    can_manage: true,
                    current_key: Some("submitted".into()),
                    state: Some("draft".into()),
                    route_blocked_reason: None,
                },
                steps(),
                FlowViewFacts {
                    record_version: 1,
                    route_version: 2,
                    defaults_revision: 5,
                    history: Vec::new(),
                },
            ))
        })
    }
}

/// Port stub: no staged guard/notification statements, so the commit
/// family is exactly the executor's route/document guards, route
/// update, flow event and ledger rows. Production gates stay unbound
/// (fail-loud defaults) because every run uses `production = false`.
struct FixturePorts;

impl FlowAssignPorts for FixturePorts {
    fn context_guards<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a FlowResolutionActor,
        _key: &'a str,
    ) -> PgWorkFuture<'a, Vec<NativeStatement>, BusinessError> {
        Box::pin(async move { Ok(Vec::new()) })
    }

    fn authority_guard<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a FlowResolutionActor,
        _key: &'a str,
        _now: i64,
    ) -> PgWorkFuture<'a, Vec<NativeStatement>, BusinessError> {
        Box::pin(async move { Ok(Vec::new()) })
    }

    fn expense_authority_guard<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
        _key: &'a str,
    ) -> PgWorkFuture<'a, Vec<NativeStatement>, BusinessError> {
        Box::pin(async move { Ok(Vec::new()) })
    }

    #[allow(clippy::too_many_arguments)]
    fn notification_statement<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _scope: &'a FlowAssignScope,
        _user_id: &'a str,
        _kind: FlowKind,
        _id: &'a str,
        _record_version: i64,
        _message: &'a str,
        _notification_id: &'a str,
        _now: i64,
    ) -> PgWorkFuture<'a, Vec<NativeStatement>, BusinessError> {
        Box::pin(async move { Ok(Vec::new()) })
    }

    fn administrator_name<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
        _user_id: &'a str,
    ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
        Box::pin(async move { Ok(Some("Admin One".to_owned())) })
    }
}

async fn seed(pool: &DatabasePool) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let migrations = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
    // Authority seed mirrors the `pg_company_authority` unit test:
    // holding-scope `owner` assignment granting `organization.manage`.
    // The count row defaults to version 1; the saved route sits at
    // version 2 with revision-9 defaults on every step.
    sqlx::raw_sql(
        "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
         ('*','owner','Owner',true,1,'active'); \
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
         ('*','owner',1,'[\"organization.manage\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0); \
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
         ('a-holding','owner-user','owner','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL); \
         INSERT INTO organization_nodes(id,kind,slug,display_name,company_id) VALUES \
         ('company','company','company','Company','company') ON CONFLICT DO NOTHING; \
         INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES \
         ('branch','branch','branch','Branch','company','company','branch') ON CONFLICT DO NOTHING; \
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES \
         ('warehouse','company','branch','WH','Warehouse'); \
         INSERT INTO inventory_counts(id,company_id,branch_id,warehouse_id,number,count_date,reason,created_by,prepared_by,created_at,updated_at) VALUES \
         ('count-assign-1','company','branch','warehouse','COUNT-ASSIGN-1','2026-01-10','Actual count','maker','maker',1,1); \
         INSERT INTO flow_routes(company_id,kind,record_id,version,defaults_revision,steps_json,created_at) VALUES \
         ('company','stock_count','count-assign-1',2,5,'{\"draft\":{\"primaryUserId\":\"u1\",\"teamName\":\"Sales\",\"defaultRevision\":9},\"submitted\":{\"primaryUserId\":\"u1\",\"teamName\":\"Sales\",\"defaultRevision\":9},\"confirmed\":{\"primaryUserId\":null,\"teamName\":\"Sales\",\"defaultRevision\":9}}',1);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

/// Runs one `flow.assign` attempt for `user_id` in its own unit of
/// work. The input is built inside the closure (`FnMut` units of work
/// cannot move captured state into the future); every other field is
/// the happy-path fixture input.
async fn run_assign(
    pool: &DatabasePool,
    user_id: &'static str,
) -> Result<serde_json::Value, Error> {
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), |c| {
            Box::pin(async move {
                let actor = actor();
                let input = AssignFlowInput {
                    step_key: "submitted".into(),
                    user_id: user_id.into(),
                    expected_version: 2,
                    record_version: 1,
                    reason: "Approver left".into(),
                    save_default: false,
                };
                assign_flow_primary(
                    c,
                    &FixtureView,
                    &FixturePorts,
                    &actor,
                    "stock_count",
                    RECORD,
                    &input,
                    KEY,
                    TimestampMillis::new(NOW),
                    false,
                    EVENT,
                    "assign-notification-1",
                )
                .await
            })
        })
        .await
}

/// (receipts, flow events, audit rows, outbox rows, lingering
/// assertions) for the fixture command key.
async fn counts(pool: &DatabasePool) -> (i64, i64, i64, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM command_receipts WHERE command_id=$1),\
                (SELECT count(*) FROM flow_events WHERE command_id=$1),\
                (SELECT count(*) FROM audit_events WHERE command_id=$1),\
                (SELECT count(*) FROM outbox_events WHERE command_id=$1),\
                (SELECT count(*) FROM command_assertions WHERE command_id=$1)",
    )
    .bind(KEY)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn route(pool: &DatabasePool) -> (i64, serde_json::Value) {
    let (version, steps_json): (i64, String) = sqlx::query_as(
        "SELECT version,steps_json FROM flow_routes WHERE company_id=$1 AND kind='stock_count' AND record_id=$2",
    )
    .bind(COMPANY)
    .bind(RECORD)
    .fetch_one(pool.raw())
    .await
    .unwrap();
    (version, serde_json::from_str(&steps_json).unwrap())
}

#[tokio::test]
async fn assign_commits_route_event_and_ledger_then_replays() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;

        let first = run_assign(&pool, "u2").await.unwrap();
        assert_eq!(first, serde_json::json!({"id": RECORD, "version": 3}));

        let (version, saved) = route(&pool).await;
        assert_eq!(version, 3);
        assert_eq!(saved["submitted"]["primaryUserId"], "u2");
        assert_eq!(saved["submitted"]["defaultRevision"], 9);
        assert_eq!(saved["draft"]["primaryUserId"], "u1");

        let event: (String, String, String, String) = sqlx::query_as(
            "SELECT step_key,action,actor_user_id,actor_name FROM flow_events WHERE command_id=$1",
        )
        .bind(KEY)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            event,
            (
                "submitted".to_owned(),
                "assign".to_owned(),
                "owner-user".to_owned(),
                "Admin One".to_owned()
            )
        );

        let receipt: (String, String, String) = sqlx::query_as(
            "SELECT operation,record_id,result_json FROM command_receipts WHERE command_id=$1",
        )
        .bind(KEY)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipt.0, "flow.assign");
        assert_eq!(receipt.1, RECORD);
        assert_eq!(receipt.2, r#"{"id":"count-assign-1","version":3}"#);
        assert_eq!(counts(&pool).await, (1, 1, 1, 1, 0));

        // Exact replay: same key and input returns the stored result
        // without touching the route or duplicating any ledger row.
        let replay = run_assign(&pool, "u2").await.unwrap();
        assert_eq!(replay, first);
        assert_eq!(counts(&pool).await, (1, 1, 1, 1, 0));
        assert_eq!(route(&pool).await.0, 3);

        // Same key with a different input is an idempotency conflict
        // and writes nothing new.
        let conflict = run_assign(&pool, "u1").await;
        assert!(
            matches!(conflict, Err(PgTransactionError::Business(e)) if e.code == "IDEMPOTENCY_CONFLICT")
        );
        assert_eq!(counts(&pool).await, (1, 1, 1, 1, 0));
        assert_eq!(route(&pool).await.0, 3);
    })
    .await;
}

#[tokio::test]
async fn denied_candidate_writes_nothing() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;

        let result = run_assign(&pool, "ghost").await;
        assert!(
            matches!(result, Err(PgTransactionError::Business(e)) if e.code == "FLOW_STAFF_INELIGIBLE")
        );

        assert_eq!(counts(&pool).await, (0, 0, 0, 0, 0));
        let (version, saved) = route(&pool).await;
        assert_eq!(version, 2);
        assert_eq!(saved["submitted"]["primaryUserId"], "u1");
    })
    .await;
}

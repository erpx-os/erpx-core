//! Real migrated Holding PostgreSQL for the native owner approval vertical.
//!
//! The ports run directly on the caller's retained transaction and touch only
//! Workflow-owned `approval_instances`/`approval_steps`/`approval_decisions`
//! rows; `hr_people` is read only for display names. Expense, leave,
//! leave_cancellation and overtime cycles are isolated by record type.
#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PgWorkFuture,
    TransactionOptions, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::BusinessError;
use erpx_workflow_server::public::approval_decision_guards::{
    ApprovalDecisionGuardConditions, ApprovalDecisionGuardFacts, ApprovalDecisionGuardPort,
    execute_decision_notifications, plan_and_execute_decision_notifications,
    plan_decision_notifications, stage_and_execute_decision_guards, stage_decision_guards,
};
use erpx_workflow_server::public::approval_open_guards::{
    ApprovalGuardConditions, ApprovalOpenGuardFacts, ApprovalOpenGuardPort, RouteGuardCheck,
    execute_approval_open_statements, plan_open_approval_notifications, stage_open_approval_guards,
};
use erpx_workflow_server::public::approval_planning::{
    CloseOwnerApprovals, DecisionOverride, ExpenseApprovalBatchViews, OpenOwnerApproval,
    PrepareOwnerDecision, StaffApprovalStep, StaffApprovalView, StaffDecision, ViewOwnerApproval,
    close_owner_approvals, current_approval, expense_approval_batch_views, open_owner_approval,
    owner_approval_view, prepare_owner_decision, prepare_owner_decision_override,
    prepare_owner_decision_with_evidence,
};

type Error = PgTransactionError<BusinessError>;

struct OwnerArgs {
    key: String,
    phase: String,
    requester: String,
    assignee: Option<String>,
    steps: Vec<StaffApprovalStep>,
    kind: String,
    now: i64,
    blocked_reason: Option<String>,
}

fn step(user: &str, candidates: &[&str]) -> StaffApprovalStep {
    StaffApprovalStep {
        user_id: user.into(),
        authority: "named".into(),
        candidate_user_ids: candidates.iter().map(|id| (*id).to_string()).collect(),
        required_role: None,
        stage: None,
        snapshot_json: None,
    }
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        other => panic!("expected an owner business failure, got {other:?}"),
    }
}

async fn setup(pool: &DatabasePool) {
    let files = load_migrations(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres"),
        MigrationTrack::HoldingWrite,
    )
    .await
    .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO hr_people\
         (id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
         ('person-alice','alice','company','Alice Approver','TH','active',1,'system',1,1),\
         ('person-bob','bob','company','Bob Reviewer','TH','active',1,'system',1,1),\
         ('person-carol','carol','company','Carol Reviewer','TH','active',1,'system',1,1);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn open(pool: &DatabasePool, record: &str, request: OwnerArgs) -> Result<String, Error> {
    let record = record.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |c| {
            let record = record.clone();
            let key = request.key.clone();
            let phase = request.phase.clone();
            let requester = request.requester.clone();
            let assignee = request.assignee.clone();
            let steps = request.steps.clone();
            let kind = request.kind.clone();
            let now = request.now;
            let blocked_reason = request.blocked_reason.clone();
            Box::pin(async move {
                Ok(open_owner_approval(
                    c,
                    OpenOwnerApproval {
                        key: &key,
                        company_id: "company",
                        branch_id: None,
                        department_id: None,
                        record_id: &record,
                        phase: &phase,
                        requester_user_id: &requester,
                        assignee_user_id: assignee.as_deref(),
                        record_version: 1,
                        steps: &steps,
                        now,
                        kind: &kind,
                        blocked_reason: blocked_reason.as_deref(),
                    },
                )
                .await?)
            })
        })
        .await
}

async fn view(
    pool: &DatabasePool,
    user: &str,
    role: &str,
    record: &str,
    kind: &str,
) -> Result<StaffApprovalView, Error> {
    let user = user.to_owned();
    let role = role.to_owned();
    let record = record.to_owned();
    let kind = kind.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |c| {
            let user = user.clone();
            let role = role.clone();
            let record = record.clone();
            let kind = kind.clone();
            Box::pin(async move {
                Ok(owner_approval_view(
                    c,
                    ViewOwnerApproval {
                        company_id: "company",
                        user_id: &user,
                        role: &role,
                        record_id: &record,
                        kind: &kind,
                    },
                )
                .await?)
            })
        })
        .await
}

struct DecideCallArgs<'a> {
    user: &'a str,
    action: &'a str,
    note: &'a str,
    version: i64,
    key: &'a str,
    record: &'a str,
    kind: &'a str,
}

async fn decide(pool: &DatabasePool, args: DecideCallArgs<'_>) -> Result<StaffDecision, Error> {
    let DecideCallArgs {
        user,
        action,
        note,
        version,
        key,
        record,
        kind,
    } = args;
    let user = user.to_owned();
    let approve = action == "approve";
    let note = note.to_owned();
    let key = key.to_owned();
    let record = record.to_owned();
    let kind = kind.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |c| {
            let user = user.clone();
            let note = note.clone();
            let key = key.clone();
            let record = record.clone();
            let kind = kind.clone();
            Box::pin(async move {
                Ok(prepare_owner_decision(
                    c,
                    PrepareOwnerDecision {
                        company_id: "company",
                        user_id: &user,
                        role: "admin",
                        key: &key,
                        record_id: &record,
                        approve,
                        note: &note,
                        expected_version: version,
                        now: 200,
                        kind: &kind,
                    },
                )
                .await?)
            })
        })
        .await
}

async fn close(
    pool: &DatabasePool,
    key: &str,
    record: &str,
    reason: &str,
    version: i64,
    kind: &str,
) -> Result<(), Error> {
    let key = key.to_owned();
    let record = record.to_owned();
    let reason = reason.to_owned();
    let kind = kind.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |c| {
            let key = key.clone();
            let record = record.clone();
            let reason = reason.clone();
            let kind = kind.clone();
            Box::pin(async move {
                Ok(close_owner_approvals(
                    c,
                    CloseOwnerApprovals {
                        company_id: "company",
                        key: &key,
                        record_id: &record,
                        user_id: "requester",
                        reason: &reason,
                        expected_version: version,
                        now: 300,
                        kind: &kind,
                    },
                )
                .await?)
            })
        })
        .await
}

async fn instance(pool: &DatabasePool, id: &str) -> (String, i64, i64) {
    sqlx::query_as("SELECT state,current_step,version FROM approval_instances WHERE id=$1")
        .bind(id)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

fn request(key: &str, phase: &str, kind: &str, steps: Vec<StaffApprovalStep>) -> OwnerArgs {
    OwnerArgs {
        key: key.into(),
        phase: phase.into(),
        requester: "requester".into(),
        assignee: None,
        steps,
        kind: kind.into(),
        now: 100,
        blocked_reason: None,
    }
}

#[tokio::test]
async fn expense_open_view_decide_close_reaches_final_and_replays_idempotently() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let id = open(
            &pool,
            "expense-1",
            request(
                "open:expense:0001",
                "request",
                "expense",
                vec![step("alice", &[]), step("bob", &[])],
            ),
        )
        .await
        .unwrap();
        assert_eq!(id, "approval-open:expense:0001");
        assert_eq!(instance(&pool, &id).await, ("pending".into(), 0, 1));

        let missing = view(&pool, "alice", "admin", "expense-missing", "expense")
            .await
            .unwrap();
        assert_eq!(missing.state, "not_required");
        assert!(!missing.can_decide);

        let first = view(&pool, "alice", "admin", "expense-1", "expense")
            .await
            .unwrap();
        assert_eq!(first.state, "pending");
        assert_eq!(first.phase.as_deref(), Some("request"));
        assert!(first.can_decide);
        let steps = first.steps.as_array().unwrap();
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0]["id"], "approval-open:expense:0001-0");
        assert_eq!(steps[0]["approverUserId"], "alice");
        assert_eq!(steps[0]["approverName"], "Alice Approver");

        let first_decision = decide(
            &pool,
            DecideCallArgs {
                user: "alice",
                action: "approve",
                note: "",
                version: 1,
                key: "decision:expense:0001",
                record: "expense-1",
                kind: "expense",
            },
        )
        .await
        .unwrap();
        assert!(!first_decision.final_decision);
        assert_eq!(instance(&pool, &id).await, ("pending".into(), 1, 2));

        let final_decision = decide(
            &pool,
            DecideCallArgs {
                user: "bob",
                action: "approve",
                note: "",
                version: 2,
                key: "decision:expense:0002",
                record: "expense-1",
                kind: "expense",
            },
        )
        .await
        .unwrap();
        assert!(final_decision.final_decision);
        assert_eq!(instance(&pool, &id).await, ("approved".into(), 1, 3));

        let replay = decide(
            &pool,
            DecideCallArgs {
                user: "bob",
                action: "approve",
                note: "",
                version: 2,
                key: "decision:expense:0002",
                record: "expense-1",
                kind: "expense",
            },
        )
        .await
        .unwrap();
        assert!(replay.final_decision);
        let decisions: i64 =
            sqlx::query_scalar("SELECT count(*) FROM approval_decisions WHERE instance_id=$1")
                .bind(&id)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(decisions, 2);

        close(
            &pool,
            "close:expense:0001",
            "expense-1",
            "cancelled by requester",
            3,
            "expense",
        )
        .await
        .unwrap();
        assert_eq!(instance(&pool, &id).await, ("superseded".into(), 1, 4));
        close(
            &pool,
            "close:expense:0001",
            "expense-1",
            "cancelled by requester",
            3,
            "expense",
        )
        .await
        .unwrap();
        let cancel_rows: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM approval_decisions WHERE action='cancel' AND instance_id=$1",
        )
        .bind(&id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(cancel_rows, 1);
    })
    .await;
}

#[tokio::test]
async fn leave_overtime_and_leave_cancellation_cycles_are_isolated() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        for (kind, key) in [
            ("leave", "open:leave:0001"),
            ("overtime", "open:overtime:0001"),
            ("leave_cancellation", "open:cancellation:0001"),
        ] {
            let id = open(
                &pool,
                "record-shared",
                request(key, "request", kind, vec![step("alice", &[])]),
            )
            .await
            .unwrap();
            assert_eq!(id, format!("approval-{key}"));
            let stored: (String,) =
                sqlx::query_as("SELECT record_type FROM approval_instances WHERE id=$1")
                    .bind(&id)
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
            assert_eq!(stored.0, kind);

            let requester = view(&pool, "requester", "admin", "record-shared", kind)
                .await
                .unwrap();
            assert!(!requester.can_decide);
            assert_eq!(
                requester.blocked_reason.as_deref(),
                Some("Only the named approver of the current step can decide.")
            );

            let allowed = view(&pool, "alice", "admin", "record-shared", kind)
                .await
                .unwrap();
            assert!(allowed.can_decide);

            let decision = decide(
                &pool,
                DecideCallArgs {
                    user: "alice",
                    action: "approve",
                    note: "",
                    version: 1,
                    key: &format!("decision:{key}"),
                    record: "record-shared",
                    kind,
                },
            )
            .await
            .unwrap();
            assert!(decision.final_decision);
            assert_eq!(instance(&pool, &id).await, ("approved".into(), 0, 2));
        }
        let cycles: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM approval_instances WHERE record_id='record-shared'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(cycles, 3);

        // A requester placed on the owner route is still refused as self-approval.
        let self_id = open(
            &pool,
            "expense-self",
            request(
                "open:self:0001",
                "request",
                "expense",
                vec![step("requester", &[])],
            ),
        )
        .await
        .unwrap();
        let self_view = view(&pool, "requester", "admin", "expense-self", "expense")
            .await
            .unwrap();
        assert!(!self_view.can_decide);
        assert_eq!(
            self_view.blocked_reason.as_deref(),
            Some("This approval would be a self-approval.")
        );
        let self_decision = decide(
            &pool,
            DecideCallArgs {
                user: "requester",
                action: "approve",
                note: "",
                version: 1,
                key: "decision:self:0001",
                record: "expense-self",
                kind: "expense",
            },
        )
        .await
        .expect_err("self-approval must be refused");
        assert_eq!(business(self_decision).code, "SELF_APPROVAL");
        assert_eq!(instance(&pool, &self_id).await, ("pending".into(), 0, 1));
    })
    .await;
}

#[tokio::test]
async fn legal_and_unknown_kinds_are_refused_before_any_write() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let legal = open(
            &pool,
            "legal-1",
            request(
                "open:legal:0001",
                "request",
                "legal",
                vec![step("alice", &[])],
            ),
        )
        .await
        .expect_err("legal must stay in the Legal owner");
        assert_eq!(business(legal).code, "LEGAL_OWNER_REQUIRED");
        let unknown = open(
            &pool,
            "unknown-1",
            request(
                "open:unknown:0001",
                "request",
                "bogus",
                vec![step("alice", &[])],
            ),
        )
        .await
        .expect_err("unknown kinds must be refused");
        assert_eq!(business(unknown).code, "OWNER_APPROVAL_KIND_INVALID");
        let legal_view = view(&pool, "alice", "admin", "legal-1", "legal")
            .await
            .expect_err("legal view must stay in the Legal owner");
        assert_eq!(business(legal_view).code, "LEGAL_OWNER_REQUIRED");
        let rows: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM approval_instances WHERE company_id='company'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(rows, 0);
    })
    .await;
}

async fn open_in_company(
    pool: &DatabasePool,
    company: &str,
    record: &str,
    request: OwnerArgs,
) -> Result<String, Error> {
    let record = record.to_owned();
    let company = company.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |c| {
            let record = record.clone();
            let company = company.clone();
            let key = request.key.clone();
            let phase = request.phase.clone();
            let requester = request.requester.clone();
            let assignee = request.assignee.clone();
            let steps = request.steps.clone();
            let kind = request.kind.clone();
            let now = request.now;
            let blocked_reason = request.blocked_reason.clone();
            Box::pin(async move {
                Ok(open_owner_approval(
                    c,
                    OpenOwnerApproval {
                        key: &key,
                        company_id: &company,
                        branch_id: None,
                        department_id: None,
                        record_id: &record,
                        phase: &phase,
                        requester_user_id: &requester,
                        assignee_user_id: assignee.as_deref(),
                        record_version: 1,
                        steps: &steps,
                        now,
                        kind: &kind,
                        blocked_reason: blocked_reason.as_deref(),
                    },
                )
                .await?)
            })
        })
        .await
}

fn step_with_snapshot(
    user: &str,
    candidates: &[&str],
    snapshot_json: Option<&str>,
) -> StaffApprovalStep {
    StaffApprovalStep {
        snapshot_json: snapshot_json.map(str::to_owned),
        ..step(user, candidates)
    }
}

#[tokio::test]
async fn supersede_and_cycle_span_companies_per_retained_plans() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        // Retained plans are company-unscoped (`wf_openapproval` +
        // `wf_native_open_approval_previous`, byte-identical): the
        // second company's open supersedes the first company's
        // pending instance and its cycle continues the global max.
        let first = open_in_company(
            &pool,
            "company",
            "expense-shared",
            request(
                "open:shared:0001",
                "request",
                "expense",
                vec![step("alice", &[])],
            ),
        )
        .await
        .unwrap();
        let second = open_in_company(
            &pool,
            "other-company",
            "expense-shared",
            request(
                "open:shared:0002",
                "request",
                "expense",
                vec![step("bob", &[])],
            ),
        )
        .await
        .unwrap();
        assert_eq!(instance(&pool, &first).await.0, "superseded");
        let second_row: (String, i64) =
            sqlx::query_as("SELECT state,cycle FROM approval_instances WHERE id=$1")
                .bind(&second)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(second_row, ("pending".into(), 2));
    })
    .await;
}

#[tokio::test]
async fn pool_encoding_department_policy_rule_end_to_end() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let id = open(
            &pool,
            "expense-pool",
            request(
                "open:pool:0001",
                "request",
                "expense",
                vec![
                    step_with_snapshot("alice", &["alice"], None),
                    step_with_snapshot(
                        "bob",
                        &["bob", "carol"],
                        Some("{\"departmentPolicyVersion\":1}"),
                    ),
                    step_with_snapshot("carol", &[], None),
                    step_with_snapshot("alice", &["alice", "bob"], Some("{\"spendingPolicy\":1}")),
                ],
            ),
        )
        .await
        .unwrap();
        let pools: Vec<Option<String>> = sqlx::query_scalar(
            "SELECT approver_pool_json FROM approval_steps WHERE instance_id=$1 ORDER BY ordinal",
        )
        .bind(&id)
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            pools,
            vec![
                Some("[\"alice\"]".into()),
                None,
                None,
                Some("[\"alice\",\"bob\"]".into()),
            ]
        );
    })
    .await;
}

#[tokio::test]
async fn stale_version_and_missing_reason_leave_no_decision() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let id = open(
            &pool,
            "expense-2",
            request(
                "open:expense:0002",
                "request",
                "expense",
                vec![step("alice", &[])],
            ),
        )
        .await
        .unwrap();
        let stale = decide(
            &pool,
            DecideCallArgs {
                user: "alice",
                action: "approve",
                note: "",
                version: 99,
                key: "decision:stale:0001",
                record: "expense-2",
                kind: "expense",
            },
        )
        .await
        .expect_err("stale version must be refused");
        assert_eq!(business(stale).code, "TASK_APPROVAL_CHANGED");
        let missing_reason = decide(
            &pool,
            DecideCallArgs {
                user: "alice",
                action: "reject",
                note: " ",
                version: 1,
                key: "decision:empty:0001",
                record: "expense-2",
                kind: "expense",
            },
        )
        .await
        .expect_err("reject needs a reason");
        assert_eq!(business(missing_reason).code, "REASON_REQUIRED");
        assert_eq!(instance(&pool, &id).await, ("pending".into(), 0, 1));
        let decisions: i64 =
            sqlx::query_scalar("SELECT count(*) FROM approval_decisions WHERE instance_id=$1")
                .bind(&id)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(decisions, 0);
    })
    .await;
}

#[tokio::test]
async fn blocked_route_refuses_before_any_write_and_before_replay() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        // Blocked route: 409 APPROVAL_ROUTE_BLOCKED, zero writes,
        // and no supersede of the incumbent pending instance.
        let incumbent = open(
            &pool,
            "expense-blocked",
            request(
                "open:blocked:0001",
                "request",
                "expense",
                vec![step("alice", &[])],
            ),
        )
        .await
        .unwrap();
        let mut blocked = request(
            "open:blocked:0002",
            "request",
            "expense",
            vec![step("bob", &[])],
        );
        blocked.blocked_reason = Some("No manager is available.".into());
        let error = open(&pool, "expense-blocked", blocked)
            .await
            .expect_err("blocked route must be refused");
        let refused = business(error);
        assert_eq!(refused.code, "APPROVAL_ROUTE_BLOCKED");
        assert_eq!(
            refused.kind,
            erpx_platform_shared_server::public::FailureKind::Conflict
        );
        assert_eq!(refused.message, "The approval route is blocked.");
        assert_eq!(instance(&pool, &incumbent).await, ("pending".into(), 0, 1));
        let rows: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM approval_instances WHERE record_id='expense-blocked'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(rows, 1);

        // Precedence over idempotent replay: same key + blocked
        // reason refuses instead of replaying the committed open.
        let mut replay_blocked = request(
            "open:blocked:0001",
            "request",
            "expense",
            vec![step("alice", &[])],
        );
        replay_blocked.blocked_reason = Some("No manager is available.".into());
        let error = open(&pool, "expense-blocked", replay_blocked)
            .await
            .expect_err("blocked must win over replay");
        assert_eq!(business(error).code, "APPROVAL_ROUTE_BLOCKED");
        assert_eq!(instance(&pool, &incumbent).await, ("pending".into(), 0, 1));

        // Empty reason is the retained falsy arm: open proceeds.
        let mut empty = request(
            "open:blocked:0003",
            "request",
            "expense",
            vec![step("bob", &[])],
        );
        empty.blocked_reason = Some(String::new());
        let opened = open(&pool, "expense-blocked", empty).await.unwrap();
        assert_eq!(instance(&pool, &opened).await, ("pending".into(), 0, 1));
        assert_eq!(instance(&pool, &incumbent).await.0, "superseded");
    })
    .await;
}

/// Stub owner-registry conditions with retained arities: staff
/// EXISTS over hr_people on the first two binds (rest dummy-not-null),
/// role permission membership, appointed presence.
struct StubGuardPort;

impl ApprovalOpenGuardPort for StubGuardPort {
    fn guard_conditions<'a>(
        &'a self,
        _connection: &'a mut sqlx::PgConnection,
        _company_id: &'a str,
    ) -> PgWorkFuture<'a, ApprovalGuardConditions, BusinessError> {
        Box::pin(async move {
            Ok(ApprovalGuardConditions {
                staff: "EXISTS(SELECT 1 FROM hr_people WHERE user_id=? AND company_id=? AND status='active') AND ?::text IS NOT NULL AND ?::text IS NOT NULL AND ?::bigint IS NOT NULL AND ?::bigint IS NOT NULL".into(),
                role: "?::text IS NOT NULL AND ?::text IS NOT NULL AND ? IN ('people_manager','hr_admin','holding_owner') AND ?::bigint IS NOT NULL AND ?::bigint IS NOT NULL AND ?::text IS NOT NULL AND (?::text IS NULL OR TRUE) AND (?::text IS NULL OR TRUE)".into(),
                appointed: Some(
                    "?::text IS NOT NULL AND ?::text IS NOT NULL AND ?::text IS NOT NULL".into(),
                ),
            })
        })
    }
}

#[tokio::test]
async fn open_guards_and_notifications_stage_in_unit() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let steps = vec![
            step_with_snapshot("alice", &["alice", "bob"], None),
            StaffApprovalStep {
                authority: "hr_admin".into(),
                ..step_with_snapshot(
                    "bob",
                    &["bob"],
                    Some("{\"appointmentKind\":\"hr\",\"appointedPersonId\":\"person-bob\"}"),
                )
            },
        ];
        let checks = vec![RouteGuardCheck {
            query: "EXISTS(SELECT 1 FROM hr_people WHERE user_id=? AND company_id=?)".into(),
            args: vec![
                serde_json::Value::String("alice".into()),
                serde_json::Value::String("company".into()),
            ],
        }];
        let facts = ApprovalOpenGuardFacts {
            key: "open:guards:0001",
            company_id: "company",
            branch_id: None,
            department_id: None,
            kind: "expense",
            record_id: "expense-guarded",
            phase: "request",
            record_version: 1,
            now: 100,
            checks: &checks,
            steps: &steps,
        };
        let notifications = plan_open_approval_notifications(&facts, &["notice-1".into(), "notice-2".into()])
            .unwrap();
        assert_eq!(notifications.len(), 2);
        let steps_in = steps.clone();
        let checks_in = checks.clone();
        let opened = PgUnitOfWork::new(pool.clone())
            .run(TransactionOptions::default(), move |c| {
                let notifications = notifications.clone();
                let steps = steps_in.clone();
                let checks = checks_in.clone();
                let port = StubGuardPort;
                Box::pin(async move {
                    let facts = ApprovalOpenGuardFacts {
                        key: "open:guards:0001",
                        company_id: "company",
                        branch_id: None,
                        department_id: None,
                        kind: "expense",
                        record_id: "expense-guarded",
                        phase: "request",
                        record_version: 1,
                        now: 100,
                        checks: &checks,
                        steps: &steps,
                    };
                    let guards = stage_open_approval_guards(c, &port, &facts).await?;
                    execute_approval_open_statements(c, &guards).await?;
                    let id = open_owner_approval(
                        c,
                        OpenOwnerApproval {
                            key: facts.key,
                            company_id: "company",
                            branch_id: None,
                            department_id: None,
                            record_id: "expense-guarded",
                            phase: "request",
                            requester_user_id: "requester",
                            assignee_user_id: None,
                            record_version: 1,
                            steps: &steps,
                            now: 100,
                            kind: "expense",
                            blocked_reason: None,
                        },
                    )
                    .await?;
                    execute_approval_open_statements(c, &notifications).await?;
                    // Labels read in-unit: assertions are cleaned at commit.
                    let labels: Vec<String> = sqlx::query_scalar(
                        "SELECT step FROM command_assertions WHERE command_id='open:guards:0001' ORDER BY step",
                    )
                    .fetch_all(&mut *c)
                    .await?;
                    Ok((id, labels))
                })
            })
            .await
            .unwrap();
        let (opened, labels) = opened;
        assert_eq!(instance(&pool, &opened).await, ("pending".into(), 0, 1));
        assert_eq!(
            labels,
            [
                "route-role-1",
                "route-snapshot-0",
                "route-staff-0",
                "route-staff-1",
            ]
        );
        let notices: Vec<(String, String, i64, String)> = sqlx::query_as(
            "SELECT user_id,message,record_version,record_type FROM staff_notifications \
             WHERE id IN ('notice-1','notice-2') ORDER BY id",
        )
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(notices.len(), 2);
        assert_eq!(notices[0].2, 1);
        assert_eq!(notices[0].3, "expense");
        assert_eq!(notices[0].1, "Request approval needs your decision");

        // Denied staff guard (ghost user): the assertions trigger
        // raises 23514 in-unit — the retained denial mechanism.
        let ghost_steps = vec![step_with_snapshot("ghost", &["ghost"], None)];
        let ghost_steps_in = ghost_steps.clone();
        let denied = PgUnitOfWork::new(pool.clone())
            .run(TransactionOptions::default(), move |c| {
                let ghost_steps = ghost_steps_in.clone();
                let port = StubGuardPort;
                Box::pin(async move {
                    let ghost_facts = ApprovalOpenGuardFacts {
                        key: "open:guards:0002",
                        company_id: "company",
                        branch_id: None,
                        department_id: None,
                        kind: "expense",
                        record_id: "expense-guarded",
                        phase: "request",
                        record_version: 1,
                        now: 100,
                        checks: &[],
                        steps: &ghost_steps,
                    };
                    let guards = stage_open_approval_guards(c, &port, &ghost_facts).await?;
                    execute_approval_open_statements(c, &guards).await?;
                    Ok(())
                })
            })
            .await
            .expect_err("ghost staff guard must deny in-unit");
        match denied {
            PgTransactionError::Persistence(error) => {
                assert_eq!(error.sql_state(), Some("23514"), "{error:?}");
            }
            other => panic!("expected persistence denial, got {other:?}"),
        }
    })
    .await;
}

/// Stub decision-side owner conditions with retained arities
/// (dummy not-null chains; workflow-local guards stay real).
struct StubDecisionPort;

impl ApprovalDecisionGuardPort for StubDecisionPort {
    fn decision_conditions<'a>(
        &'a self,
        _connection: &'a mut sqlx::PgConnection,
        _company_id: &'a str,
    ) -> PgWorkFuture<'a, ApprovalDecisionGuardConditions, BusinessError> {
        Box::pin(async move {
            let texts = |n: usize| vec!["?::text IS NOT NULL"; n].join(" AND ");
            Ok(ApprovalDecisionGuardConditions {
                override_authority: texts(5),
                appointed_policy: texts(5),
                appointed_hr: texts(3),
                active_role: "?::text IS NOT NULL AND ?::text IS NOT NULL".into(),
                reporting_chain: texts(5),
                expense_preparer: texts(4),
                expense_separation: format!(
                    "{} AND ?::bigint IS NOT NULL AND ?::text IS NOT NULL",
                    texts(4)
                ),
                expense_role: "?::text IS NOT NULL AND ?::text IS NOT NULL AND ?::text IS NOT NULL AND ?::bigint IS NOT NULL AND ?::bigint IS NOT NULL AND (?::text IS NULL OR TRUE) AND (?::text IS NULL OR TRUE)".into(),
                organization_condition: texts(6),
            })
        })
    }

    fn organization_snapshot<'a>(
        &'a self,
        _connection: &'a mut sqlx::PgConnection,
        _company_id: &'a str,
    ) -> PgWorkFuture<'a, String, BusinessError> {
        Box::pin(async move { Ok("{\"org\":1}".into()) })
    }
}

#[tokio::test]
async fn decision_guards_and_notifications_stage_in_unit() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let id = open(
            &pool,
            "expense-decide",
            request(
                "open:decide:0001",
                "request",
                "expense",
                vec![step("alice", &[]), step("bob", &[])],
            ),
        )
        .await
        .unwrap();
        let step0 = step("alice", &[]);
        async fn run_decision_guards(
            pool: &DatabasePool,
            instance_id: String,
            instance_version: i64,
            step: StaffApprovalStep,
        ) -> Result<Vec<String>, Error> {
            PgUnitOfWork::new(pool.clone())
                .run(TransactionOptions::default(), move |c| {
                    let step = step.clone();
                    let instance_id = instance_id.clone();
                    Box::pin(async move {
                        let port = StubGuardPort;
                        let decision_port = StubDecisionPort;
                        let facts = ApprovalDecisionGuardFacts {
                            key: "decision:0001",
                            company_id: "company",
                            kind: "expense",
                            record_id: "expense-decide",
                            actor_user_id: "alice",
                            actor_assignment_id: "assignment",
                            actor_role: "admin",
                            approve: true,
                            is_override: false,
                            instance_id: &instance_id,
                            instance_version,
                            instance_requester_user_id: "requester",
                            instance_assignee_user_id: None,
                            instance_branch_id: None,
                            instance_department_id: None,
                            step: &step,
                            step_id: "approval-open:decide:0001-0",
                            step_ordinal: 0,
                            step_pool_present: false,
                            record_version: 1,
                            now: 200,
                            authority_snapshot_guard: None,
                            has_next: true,
                            next_recipients: &["bob".to_string()],
                        };
                        let guards =
                            stage_decision_guards(c, &port, &decision_port, &facts).await?;
                        execute_approval_open_statements(c, &guards).await?;
                        let notifications = plan_decision_notifications(
                            &facts,
                            &["decision-notice-1".into(), "decision-notice-2".into()],
                        )?;
                        execute_approval_open_statements(c, &notifications).await?;
                        let labels: Vec<String> = sqlx::query_scalar(
                            "SELECT step FROM command_assertions WHERE command_id='decision:0001' ORDER BY step",
                        )
                        .fetch_all(&mut *c)
                        .await?;
                        Ok(labels)
                    })
                })
                .await
        }
        let labels = run_decision_guards(&pool, id.clone(), 1, step0.clone()).await.unwrap();
        assert_eq!(
            labels,
            ["active-decision-role", "approval-version", "decision-staff"]
        );
        let notices: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT user_id,message,record_version FROM staff_notifications \
             WHERE id IN ('decision-notice-1','decision-notice-2') ORDER BY id",
        )
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(notices.len(), 2);
        assert_eq!(notices[0].0, "requester");
        assert_eq!(notices[0].1, "Step approved; awaiting the next decision");
        assert_eq!(notices[0].2, 2);
        assert_eq!(notices[1].0, "bob");
        assert_eq!(notices[1].1, "Approval needs your decision");

        // Stale instance version: approval-version guard denies in-unit.
        let denied = run_decision_guards(&pool, id.clone(), 99, step0)
            .await
            .expect_err("stale version must deny in-unit");
        match denied {
            PgTransactionError::Persistence(error) => {
                assert_eq!(error.sql_state(), Some("23514"), "{error:?}");
            }
            other => panic!("expected persistence denial, got {other:?}"),
        }
    })
    .await;
}

const OVERRIDE_EVIDENCE: &str = "{\"override\":true,\"outcome\":\"approve\",\"originalApproverUserId\":\"alice\",\"actualApproverUserId\":\"carol\",\"activeAuthority\":{\"role\":\"admin\",\"assignmentId\":\"assignment\"}}";

async fn decide_override(
    pool: &DatabasePool,
    user: &str,
    key: &str,
    record: &str,
    note: &str,
    version: i64,
    can_override: bool,
) -> Result<StaffDecision, Error> {
    let user = user.to_owned();
    let key = key.to_owned();
    let record = record.to_owned();
    let note = note.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |c| {
            let user = user.clone();
            let key = key.clone();
            let record = record.clone();
            let note = note.clone();
            Box::pin(async move {
                Ok(prepare_owner_decision_override(
                    c,
                    PrepareOwnerDecision {
                        company_id: "company",
                        user_id: &user,
                        role: "admin",
                        key: &key,
                        record_id: &record,
                        approve: true,
                        note: &note,
                        expected_version: version,
                        now: 200,
                        kind: "expense",
                    },
                    DecisionOverride {
                        can_override,
                        evidence_json: OVERRIDE_EVIDENCE,
                    },
                )
                .await?)
            })
        })
        .await
}

#[tokio::test]
async fn override_decision_records_actor_swap_and_replays() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let id = open(
            &pool,
            "expense-override",
            request(
                "open:override:0001",
                "request",
                "expense",
                vec![step("alice", &[]), step("bob", &[])],
            ),
        )
        .await
        .unwrap();

        // Eligibility gate: can_override=false refuses like TS view.
        let denied = decide_override(
            &pool,
            "carol",
            "decision:override:0001",
            "expense-override",
            "Manager reviewed this fully",
            1,
            false,
        )
        .await
        .expect_err("ineligible override must refuse");
        assert_eq!(business(denied).code, "CURRENT_APPROVER_REQUIRED");
        assert_eq!(instance(&pool, &id).await, ("pending".into(), 0, 1));

        // Short override reason refuses before writes.
        let short = decide_override(
            &pool,
            "carol",
            "decision:override:0002",
            "expense-override",
            "no",
            1,
            true,
        )
        .await
        .expect_err("short override reason must refuse");
        assert_eq!(business(short).code, "REASON_REQUIRED");
        assert_eq!(instance(&pool, &id).await, ("pending".into(), 0, 1));

        // Happy override by a non-pool actor: step advances, decision
        // row records override + previous approver + evidence.
        let decision = decide_override(
            &pool,
            "carol",
            "decision:override:0003",
            "expense-override",
            "Manager reviewed this fully",
            1,
            true,
        )
        .await
        .unwrap();
        assert!(!decision.final_decision);
        assert_eq!(instance(&pool, &id).await, ("pending".into(), 1, 2));
        let row: (String, String, String, String) = sqlx::query_as(
            "SELECT action,previous_approver_user_id,approver_user_id,authority_json \
             FROM approval_decisions WHERE command_id='decision:override:0003'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(row.0, "override");
        assert_eq!(row.1, "alice");
        assert_eq!(row.2, "carol");
        assert_eq!(row.3, OVERRIDE_EVIDENCE);
        let step0: (String, String) = sqlx::query_as(
            "SELECT state,approver_user_id FROM approval_steps WHERE instance_id=$1 AND ordinal=0",
        )
        .bind(&id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(step0, ("approved".into(), "carol".into()));

        // Replay with the same key returns the stored outcome.
        let replay = decide_override(
            &pool,
            "carol",
            "decision:override:0003",
            "expense-override",
            "Manager reviewed this fully",
            1,
            true,
        )
        .await
        .unwrap();
        assert!(!replay.final_decision);
        let decisions: i64 =
            sqlx::query_scalar("SELECT count(*) FROM approval_decisions WHERE instance_id=$1")
                .bind(&id)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(decisions, 1);
    })
    .await;
}

#[tokio::test]
async fn override_staged_guard_denies_requester_actor() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let id = open(
            &pool,
            "expense-override-guard",
            request(
                "open:override-guard:0001",
                "request",
                "expense",
                vec![step("alice", &[])],
            ),
        )
        .await
        .unwrap();
        // The requester standing in as override actor fails the
        // workflow-local override-independent guard (guard36) at
        // staged execution — before any decide write.
        let steps = vec![step("alice", &[])];
        let id_for_guard = id.clone();
        let denied = PgUnitOfWork::new(pool.clone())
            .run(TransactionOptions::default(), move |c| {
                let steps = steps.clone();
                let instance_id = id_for_guard.clone();
                Box::pin(async move {
                    let port = StubGuardPort;
                    let decision_port = StubDecisionPort;
                    let facts = ApprovalDecisionGuardFacts {
                        key: "decision:override-guard:0001",
                        company_id: "company",
                        kind: "expense",
                        record_id: "expense-override-guard",
                        actor_user_id: "requester",
                        actor_assignment_id: "assignment",
                        actor_role: "admin",
                        approve: true,
                        is_override: true,
                        instance_id: &instance_id,
                        instance_version: 1,
                        instance_requester_user_id: "requester",
                        instance_assignee_user_id: None,
                        instance_branch_id: None,
                        instance_department_id: None,
                        step: &steps[0],
                        step_id: "approval-open:override-guard:0001-0",
                        step_ordinal: 0,
                        step_pool_present: false,
                        record_version: 1,
                        now: 200,
                        authority_snapshot_guard: None,
                        has_next: false,
                        next_recipients: &[],
                    };
                    let guards = stage_decision_guards(c, &port, &decision_port, &facts).await?;
                    execute_approval_open_statements(c, &guards).await?;
                    Ok(())
                })
            })
            .await
            .expect_err("requester override must deny at guard36");
        match denied {
            PgTransactionError::Persistence(error) => {
                assert_eq!(error.sql_state(), Some("23514"), "{error:?}");
            }
            other => panic!("expected persistence denial, got {other:?}"),
        }
        assert_eq!(instance(&pool, &id).await, ("pending".into(), 0, 1));
    })
    .await;
}

const PLAIN_EVIDENCE: &str = "{\"activeAuthority\":{\"role\":\"admin\",\"assignmentId\":\"assignment\",\"companyId\":\"company\"}}";
const POOL_EVIDENCE: &str = "{\"actorId\":\"bob\",\"stage\":\"department_approval\",\"eligiblePersonIds\":[\"alice\",\"bob\"]}";

async fn decide_with_evidence(
    pool: &DatabasePool,
    user: &str,
    key: &str,
    record: &str,
    version: i64,
    evidence: &str,
) -> Result<StaffDecision, Error> {
    let user = user.to_owned();
    let key = key.to_owned();
    let record = record.to_owned();
    let evidence = evidence.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |c| {
            let user = user.clone();
            let key = key.clone();
            let record = record.clone();
            let evidence = evidence.clone();
            Box::pin(async move {
                Ok(prepare_owner_decision_with_evidence(
                    c,
                    PrepareOwnerDecision {
                        company_id: "company",
                        user_id: &user,
                        role: "admin",
                        key: &key,
                        record_id: &record,
                        approve: true,
                        note: "",
                        expected_version: version,
                        now: 200,
                        kind: "expense",
                    },
                    &evidence,
                )
                .await?)
            })
        })
        .await
}

#[tokio::test]
async fn plain_decision_evidence_recorded_verbatim_and_replays() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        // Plain (non-pool) decision records caller evidence verbatim.
        let id = open(
            &pool,
            "expense-evidenced",
            request(
                "open:evidenced:0001",
                "request",
                "expense",
                vec![step("alice", &[])],
            ),
        )
        .await
        .unwrap();
        let decision = decide_with_evidence(
            &pool,
            "alice",
            "decision:evidenced:0001",
            "expense-evidenced",
            1,
            PLAIN_EVIDENCE,
        )
        .await
        .unwrap();
        assert!(decision.final_decision);
        let row: (String, Option<String>, Option<String>) = sqlx::query_as(
            "SELECT action,previous_approver_user_id,authority_json \
             FROM approval_decisions WHERE command_id='decision:evidenced:0001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(row.0, "approve");
        assert_eq!(row.1, None);
        assert_eq!(row.2.as_deref(), Some(PLAIN_EVIDENCE));
        assert_eq!(instance(&pool, &id).await.0, "approved");

        // Replay recognizes the plain action and writes nothing new.
        let replay = decide_with_evidence(
            &pool,
            "alice",
            "decision:evidenced:0001",
            "expense-evidenced",
            1,
            PLAIN_EVIDENCE,
        )
        .await
        .unwrap();
        assert!(replay.final_decision);
        let decisions: i64 =
            sqlx::query_scalar("SELECT count(*) FROM approval_decisions WHERE instance_id=$1")
                .bind(&id)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(decisions, 1);

        // Legacy plain entry point keeps NULL evidence (unchanged).
        let legacy_id = open(
            &pool,
            "expense-legacy",
            request(
                "open:legacy:0001",
                "request",
                "expense",
                vec![step("alice", &[])],
            ),
        )
        .await
        .unwrap();
        decide(
            &pool,
            DecideCallArgs {
                user: "alice",
                action: "approve",
                note: "",
                version: 1,
                key: "decision:legacy:0001",
                record: "expense-legacy",
                kind: "expense",
            },
        )
        .await
        .unwrap();
        let authority: Option<String> = sqlx::query_scalar(
            "SELECT authority_json FROM approval_decisions WHERE instance_id=$1",
        )
        .bind(&legacy_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(authority, None);

        // Expense pool decision: non-approver pool member records
        // the caller-built pool evidence verbatim.
        let pool_id = open(
            &pool,
            "expense-pooled",
            request(
                "open:pooled:0001",
                "request",
                "expense",
                vec![step("alice", &["alice", "bob"])],
            ),
        )
        .await
        .unwrap();
        let pooled = decide_with_evidence(
            &pool,
            "bob",
            "decision:pooled:0001",
            "expense-pooled",
            1,
            POOL_EVIDENCE,
        )
        .await
        .unwrap();
        assert!(pooled.final_decision);
        let authority: Option<String> = sqlx::query_scalar(
            "SELECT authority_json FROM approval_decisions WHERE instance_id=$1",
        )
        .bind(&pool_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(authority.as_deref(), Some(POOL_EVIDENCE));
    })
    .await;
}

async fn run_decision_executor(
    pool: &DatabasePool,
    instance_id: String,
    instance_version: i64,
    decide: bool,
) -> Result<StaffDecision, Error> {
    let step = step("alice", &[]);
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |c| {
            let step = step.clone();
            let instance_id = instance_id.clone();
            Box::pin(async move {
                let port = StubGuardPort;
                let decision_port = StubDecisionPort;
                let facts = ApprovalDecisionGuardFacts {
                    key: "decision:executor:0001",
                    company_id: "company",
                    kind: "expense",
                    record_id: "expense-executor",
                    actor_user_id: "alice",
                    actor_assignment_id: "assignment",
                    actor_role: "admin",
                    approve: true,
                    is_override: false,
                    instance_id: &instance_id,
                    instance_version,
                    instance_requester_user_id: "requester",
                    instance_assignee_user_id: None,
                    instance_branch_id: None,
                    instance_department_id: None,
                    step: &step,
                    step_id: "approval-open:executor:0001-0",
                    step_ordinal: 0,
                    step_pool_present: false,
                    record_version: 1,
                    now: 200,
                    authority_snapshot_guard: None,
                    has_next: false,
                    next_recipients: &[],
                };
                stage_and_execute_decision_guards(c, &port, &decision_port, &facts)
                    .await
                    .map_err(PgTransactionError::Business)?;
                if decide {
                    Ok(prepare_owner_decision(
                        c,
                        PrepareOwnerDecision {
                            company_id: "company",
                            user_id: "alice",
                            role: "admin",
                            key: "decision:executor:0001",
                            record_id: "expense-executor",
                            approve: true,
                            note: "",
                            expected_version: 1,
                            now: 200,
                            kind: "expense",
                        },
                    )
                    .await?)
                } else {
                    Ok(StaffDecision {
                        phase: "request".into(),
                        final_decision: false,
                    })
                }
            })
        })
        .await
}

#[tokio::test]
async fn staged_guard_executor_maps_stale_version_and_passes_fresh() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let id = open(
            &pool,
            "expense-executor",
            request(
                "open:executor:0001",
                "request",
                "expense",
                vec![step("alice", &[])],
            ),
        )
        .await
        .unwrap();

        // Stale instance version: retained taxonomy surfaces
        // WORK_CONTEXT_CHANGED (not raw persistence 23514).
        let stale = run_decision_executor(&pool, id.clone(), 99, false)
            .await
            .expect_err("stale version must deny");
        let refused = business(stale);
        assert_eq!(refused.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(
            refused.kind,
            erpx_platform_shared_server::public::FailureKind::Conflict
        );
        assert_eq!(
            refused.message,
            "Your access changed. Reload and review before retrying."
        );
        assert_eq!(instance(&pool, &id).await, ("pending".into(), 0, 1));

        // Fresh version passes through the same executor to writes.
        let fresh = run_decision_executor(&pool, id.clone(), 1, true)
            .await
            .unwrap();
        assert!(fresh.final_decision);
        assert_eq!(instance(&pool, &id).await, ("approved".into(), 0, 2));
    })
    .await;
}

#[tokio::test]
async fn decision_notification_executor_lands_exact_rows_refuses_misalignment_and_noops_empty() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        async fn notify(
            pool: &DatabasePool,
            step: StaffApprovalStep,
            record: String,
            approve: bool,
            has_next: bool,
            next: Vec<String>,
            ids: Vec<String>,
        ) -> Result<usize, Error> {
            PgUnitOfWork::new(pool.clone())
                .run(TransactionOptions::default(), move |c| {
                    let step = step.clone();
                    let record = record.clone();
                    let next = next.clone();
                    let ids = ids.clone();
                    Box::pin(async move {
                        let facts = ApprovalDecisionGuardFacts {
                            key: "decision:notify",
                            company_id: "company",
                            kind: "expense",
                            record_id: &record,
                            actor_user_id: "alice",
                            actor_assignment_id: "assignment",
                            actor_role: "admin",
                            approve,
                            is_override: false,
                            instance_id: "inst-notify",
                            instance_version: 1,
                            instance_requester_user_id: "requester",
                            instance_assignee_user_id: None,
                            instance_branch_id: None,
                            instance_department_id: None,
                            step: &step,
                            step_id: "inst-notify-0",
                            step_ordinal: 0,
                            step_pool_present: false,
                            record_version: 5,
                            now: 200,
                            authority_snapshot_guard: None,
                            has_next,
                            next_recipients: &next,
                        };
                        Ok(plan_and_execute_decision_notifications(c, &facts, &ids)
                            .await?
                            .len())
                    })
                })
                .await
        }
        let step0 = step("alice", &[]);

        // Advancing approval: requester outcome first, then both
        // precomputed next recipients, exact landed rows.
        let planned = notify(
            &pool,
            step0.clone(),
            "expense-dn-adv".into(),
            true,
            true,
            vec!["bob".into(), "carol".into()],
            vec!["dn-adv-1".into(), "dn-adv-2".into(), "dn-adv-3".into()],
        )
        .await
        .unwrap();
        assert_eq!(planned, 3);
        type PlannedRow = (String, String, String, String, String, i64, String, i64);
        let rows: Vec<PlannedRow> = sqlx::query_as(
            "SELECT id,company_id,user_id,record_type,record_id,record_version,message,created_at \
                 FROM staff_notifications WHERE id LIKE 'dn-adv-%' ORDER BY id",
        )
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            rows,
            [
                (
                    "dn-adv-1".into(),
                    "company".into(),
                    "requester".into(),
                    "expense".into(),
                    "expense-dn-adv".into(),
                    6,
                    "Step approved; awaiting the next decision".into(),
                    200,
                ),
                (
                    "dn-adv-2".into(),
                    "company".into(),
                    "bob".into(),
                    "expense".into(),
                    "expense-dn-adv".into(),
                    6,
                    "Approval needs your decision".into(),
                    200,
                ),
                (
                    "dn-adv-3".into(),
                    "company".into(),
                    "carol".into(),
                    "expense".into(),
                    "expense-dn-adv".into(),
                    6,
                    "Approval needs your decision".into(),
                    200,
                ),
            ]
        );

        // Reject (next present but ignored) and final approval land
        // the requester row only.
        notify(
            &pool,
            step0.clone(),
            "expense-dn-rej".into(),
            false,
            true,
            vec!["bob".into()],
            vec!["dn-rej-1".into()],
        )
        .await
        .unwrap();
        notify(
            &pool,
            step0.clone(),
            "expense-dn-fin".into(),
            true,
            false,
            vec!["bob".into()],
            vec!["dn-fin-1".into()],
        )
        .await
        .unwrap();
        let singles: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT id,user_id,message FROM staff_notifications \
             WHERE id IN ('dn-rej-1','dn-fin-1') ORDER BY id",
        )
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            singles,
            [
                (
                    "dn-fin-1".into(),
                    "requester".into(),
                    "Approval complete".into(),
                ),
                (
                    "dn-rej-1".into(),
                    "requester".into(),
                    "Rejected: correction required".into(),
                ),
            ]
        );

        // Misaligned ids refuse before any row lands.
        let refused = notify(
            &pool,
            step0.clone(),
            "expense-dn-bad".into(),
            true,
            true,
            vec!["bob".into(), "carol".into()],
            vec!["dn-bad-1".into(), "dn-bad-2".into()],
        )
        .await
        .expect_err("misaligned notification ids must refuse");
        assert_eq!(
            business(refused).code,
            "APPROVAL_DECISION_GUARD_INPUT_INVALID"
        );
        let bad_rows: i64 =
            sqlx::query_scalar("SELECT count(*) FROM staff_notifications WHERE id LIKE 'dn-bad-%'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(bad_rows, 0);

        // Executing no planned statements is a no-op.
        PgUnitOfWork::new(pool.clone())
            .run(TransactionOptions::default(), move |c| {
                Box::pin(async move {
                    execute_decision_notifications(c, &[]).await?;
                    Ok(())
                })
            })
            .await
            .unwrap();
        let total: i64 =
            sqlx::query_scalar("SELECT count(*) FROM staff_notifications WHERE id LIKE 'dn-%'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(total, 5);
    })
    .await;
}

#[tokio::test]
async fn current_approval_reads_latest_instance_and_expense_batch_views_dedupe_and_cap() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let id = open(
            &pool,
            "expense-current",
            request(
                "open:current:0001",
                "request",
                "expense",
                vec![step("alice", &[])],
            ),
        )
        .await
        .unwrap();

        // Retained currentApproval: full latest instance, scoped by
        // company + kind; other kinds/companies read None.
        let current = PgUnitOfWork::new(pool.clone())
            .run(TransactionOptions::default(), move |c| {
                Box::pin(async move {
                    Ok(current_approval(c, "company", "expense", "expense-current").await?)
                })
            })
            .await
            .unwrap()
            .expect("committed instance must read back");
        assert_eq!(current.id, id);
        assert_eq!(current.company_id, "company");
        assert_eq!(current.record_type, "expense");
        assert_eq!(current.record_id, "expense-current");
        assert_eq!(current.phase, "request");
        assert_eq!(current.cycle, 1);
        assert_eq!(current.requester_user_id, "requester");
        assert_eq!(current.state, "pending");
        assert_eq!(current.current_step, 0);
        assert_eq!(current.version, 1);
        assert_eq!(current.created_at, 100);

        let missing = PgUnitOfWork::new(pool.clone())
            .run(TransactionOptions::default(), move |c| {
                Box::pin(async move {
                    Ok((
                        current_approval(c, "company", "leave", "expense-current").await?,
                        current_approval(c, "other-company", "expense", "expense-current").await?,
                    ))
                })
            })
            .await
            .unwrap();
        assert_eq!(missing, (None, None));

        // Expense batch: dedupe in first-seen order, missing reads
        // not_required, over 250 distinct ids refuses before reads.
        let views = PgUnitOfWork::new(pool.clone())
            .run(TransactionOptions::default(), move |c| {
                Box::pin(async move {
                    let ids = vec![
                        "expense-current".to_string(),
                        "expense-missing".to_string(),
                        "expense-current".to_string(),
                    ];
                    Ok(expense_approval_batch_views(
                        c,
                        ExpenseApprovalBatchViews {
                            company_id: "company",
                            user_id: "alice",
                            role: "admin",
                            record_ids: &ids,
                        },
                    )
                    .await?)
                })
            })
            .await
            .unwrap();
        assert_eq!(views.len(), 2);
        assert_eq!(views[0].0, "expense-current");
        assert_eq!(views[0].1.state, "pending");
        assert!(views[0].1.can_decide);
        assert_eq!(views[1].0, "expense-missing");
        assert_eq!(views[1].1.state, "not_required");

        let too_many: Vec<String> = (0..251).map(|n| format!("expense-{n}")).collect();
        let refused = PgUnitOfWork::new(pool.clone())
            .run(TransactionOptions::default(), move |c| {
                let too_many = too_many.clone();
                Box::pin(async move {
                    Ok(expense_approval_batch_views(
                        c,
                        ExpenseApprovalBatchViews {
                            company_id: "company",
                            user_id: "alice",
                            role: "admin",
                            record_ids: &too_many,
                        },
                    )
                    .await?)
                })
            })
            .await
            .expect_err("over-cap batch must refuse");
        assert_eq!(business(refused).code, "EXPENSE_BATCH_TOO_LARGE");
    })
    .await;
}

#[tokio::test]
async fn malformed_persisted_snapshot_fails_closed_before_any_decision_statement() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let id = open(
            &pool,
            "expense-snapshot",
            request(
                "open:snapshot:0001",
                "request",
                "expense",
                vec![step("alice", &[])],
            ),
        )
        .await
        .unwrap();
        sqlx::query(
            "UPDATE approval_steps SET route_snapshot_json='[1,2]' \
             WHERE instance_id=$1 AND ordinal=0",
        )
        .bind(&id)
        .execute(pool.raw())
        .await
        .unwrap();
        let persisted: Option<String> = sqlx::query_scalar(
            "SELECT route_snapshot_json FROM approval_steps \
             WHERE instance_id=$1 AND ordinal=0",
        )
        .bind(&id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(persisted.as_deref(), Some("[1,2]"));

        async fn attempt(
            pool: &DatabasePool,
            instance_id: String,
            snapshot: Option<String>,
        ) -> Result<StaffDecision, Error> {
            PgUnitOfWork::new(pool.clone())
                .run(TransactionOptions::default(), move |c| {
                    let instance_id = instance_id.clone();
                    let snapshot = snapshot.clone();
                    Box::pin(async move {
                        let step = step_with_snapshot("alice", &[], snapshot.as_deref());
                        let port = StubGuardPort;
                        let decision_port = StubDecisionPort;
                        let facts = ApprovalDecisionGuardFacts {
                            key: "decision:snapshot:0001",
                            company_id: "company",
                            kind: "expense",
                            record_id: "expense-snapshot",
                            actor_user_id: "alice",
                            actor_assignment_id: "assignment",
                            actor_role: "admin",
                            approve: true,
                            is_override: false,
                            instance_id: &instance_id,
                            instance_version: 1,
                            instance_requester_user_id: "requester",
                            instance_assignee_user_id: None,
                            instance_branch_id: None,
                            instance_department_id: None,
                            step: &step,
                            step_id: "approval-open:snapshot:0001-0",
                            step_ordinal: 0,
                            step_pool_present: false,
                            record_version: 1,
                            now: 200,
                            authority_snapshot_guard: None,
                            has_next: false,
                            next_recipients: &[],
                        };
                        stage_and_execute_decision_guards(c, &port, &decision_port, &facts)
                            .await
                            .map_err(PgTransactionError::Business)?;
                        Ok(prepare_owner_decision(
                            c,
                            PrepareOwnerDecision {
                                company_id: "company",
                                user_id: "alice",
                                role: "admin",
                                key: "decision:snapshot:0001",
                                record_id: "expense-snapshot",
                                approve: true,
                                note: "",
                                expected_version: 1,
                                now: 200,
                                kind: "expense",
                            },
                        )
                        .await?)
                    })
                })
                .await
        }

        let refused = attempt(&pool, id.clone(), persisted)
            .await
            .expect_err("malformed persisted snapshot must fail closed");
        let refused = business(refused);
        assert_eq!(refused.code, "APPROVAL_DECISION_GUARD_INPUT_INVALID");
        assert_eq!(refused.message, "The approval step snapshot is malformed.");
        assert_eq!(instance(&pool, &id).await, ("pending".into(), 0, 1));
        let decisions: i64 =
            sqlx::query_scalar("SELECT count(*) FROM approval_decisions WHERE instance_id=$1")
                .bind(&id)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(decisions, 0);
        let assertions: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_assertions WHERE command_id='decision:snapshot:0001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(assertions, 0);

        sqlx::query(
            "UPDATE approval_steps SET route_snapshot_json=NULL \
             WHERE instance_id=$1 AND ordinal=0",
        )
        .bind(&id)
        .execute(pool.raw())
        .await
        .unwrap();
        let decided = attempt(&pool, id.clone(), None).await.unwrap();
        assert!(decided.final_decision);
        assert_eq!(instance(&pool, &id).await, ("approved".into(), 0, 2));
        let decisions: i64 =
            sqlx::query_scalar("SELECT count(*) FROM approval_decisions WHERE instance_id=$1")
                .bind(&id)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(decisions, 1);
    })
    .await;
}

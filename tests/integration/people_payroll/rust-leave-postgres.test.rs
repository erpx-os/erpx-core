//! Native leave requests on migrated PostgreSQL.
//!
//! Proves serializable owner SQL, command receipts/audit/outbox, request
//! version CAS, Company isolation, cancellation review, balance ledger effects
//! and the idempotent accrual drain. Workflow/Files/Operations ports are
//! deliberately owner-local fakes; their real composition is mounted by the
//! lead, and the fail-closed defaults are exercised separately.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_people_payroll_server::public::leave::{
    CreateLeave, DecideCancellation, DecideLeave, LeaveApprovalInstance, LeaveApprovalPort,
    LeaveApprovalView, LeaveCommandFuture, LeaveDecisionFact, LeaveEvidenceBindRequest,
    LeaveEvidenceManifest, LeaveEvidencePort, LeaveEvidenceRequirement, LeaveRequestRow,
    LeaveRoute, LeaveRoutePort, LeaveStaffFacts, LeaveStaffPort, NoLeaveApprovalPort,
    PgLeaveCommand, SaveLeave, TransitionLeave, create_leave, decide_leave,
    decide_leave_cancellation, run_leave_accruals, save_or_submit_leave, transition_leave,
};
use erpx_people_payroll_server::public::workforce::WorkforceCommandActor;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, CompanyId, HoldingId, TimestampMillis,
};
use serde_json::{Value, json};
use sqlx::PgConnection;

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

fn actor() -> WorkforceCommandActor {
    WorkforceCommandActor {
        user_id: "owner".into(),
        holding_id: HoldingId::new("holding").unwrap(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: None,
        department_id: None,
        assignment_id: "assignment".into(),
        role: "employee".into(),
        permissions: vec!["leave.self".into(), "leave.evidence.read".into()],
        work_context: "a".repeat(64),
        expires_at: NOW.get() + 100_000,
        beta: true,
    }
}

fn key(value: &str) -> CommandKey {
    CommandKey::new(value).unwrap()
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        other => panic!("expected an owner business failure, got {other:?}"),
    }
}

async fn setup(pool: &DatabasePool) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
}

async fn seed_worker(pool: &DatabasePool, company: &str, person: &str, engagement: &str) {
    sqlx::query(
        "INSERT INTO hr_people(id,company_id,legal_name,country_code,created_by,created_at,updated_at) \
         VALUES($1,$2,'Somchai Jaidee','TH','seed',0,0) ON CONFLICT DO NOTHING",
    )
    .bind(person)
    .bind(company)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,\
         employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) \
         VALUES($1,$2,$3,'branch','department','employee','salaried','active','2026-01-01',\
         'Engineer','THB','seed',0,0) ON CONFLICT DO NOTHING",
    )
    .bind(engagement)
    .bind(person)
    .bind(company)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_leave_type(pool: &DatabasePool, company: &str) {
    sqlx::query(
        "INSERT INTO leave_types(id,company_id,code,name,description,tracked,effective_from,\
         created_by,created_at,updated_at) VALUES('type',$1,'annual','Annual','',true,\
         '2026-01-01','seed',0,0) ON CONFLICT DO NOTHING",
    )
    .bind(company)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO leave_policy_versions(id,company_id,policy_key,version,name,status,\
         effective_from,timezone,workweek_json,allow_negative,created_by,created_at) \
         VALUES('policy',$1,'standard',1,'Standard','active','2026-01-01','UTC',\
         '[1,2,3,4,5]'::jsonb,false,'seed',0) ON CONFLICT DO NOTHING",
    )
    .bind(company)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO leave_policy_rules(policy_version_id,leave_type_id,grant_kind,grant_units,\
         accrual_units,accrual_period,evidence_min_units,evidence_purpose,evidence_min_count,\
         employee_eligible) VALUES('policy','type','accrual',0,1.5,'monthly',2,\
         'medical_certificate',1,true) ON CONFLICT DO NOTHING",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_grant(pool: &DatabasePool, units: f64) {
    sqlx::query(
        "INSERT INTO leave_balance_entries(id,company_id,engagement_id,leave_type_id,\
         kind,units,effective_date,entitlement_year,command_key,note,created_by,created_at) \
         VALUES('seed-grant-2026','company','engagement','type','grant',$1,'2026-01-01',2026,\
         'seed-grant-2026','Seed grant','seed',0) ON CONFLICT DO NOTHING",
    )
    .bind(units)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_assignment(pool: &DatabasePool) {
    sqlx::query(
        "INSERT INTO leave_policy_assignments(id,company_id,engagement_id,policy_version_id,\
         effective_from,created_by,created_at) \
         VALUES('assignment-seed','company','engagement','policy','2026-01-01','seed',0) \
         ON CONFLICT DO NOTHING",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn staff() -> LeaveStaffFacts {
    LeaveStaffFacts {
        person_id: "person".into(),
        engagement_id: "engagement".into(),
        engagement_version: 1,
        branch_id: Some("branch".into()),
        department_id: Some("department".into()),
        legal_name: "Somchai Jaidee".into(),
        worker_type: "employee".into(),
        start_date: "2026-01-01".into(),
        end_date: None,
    }
}

struct FakeStaff(LeaveStaffFacts);

impl LeaveStaffPort for FakeStaff {
    fn active_staff<'a>(
        &'a mut self,
        _: Option<&'a mut PgConnection>,
        _: &'a str,
        _: &'a str,
    ) -> LeaveCommandFuture<'a, Option<LeaveStaffFacts>, BusinessError> {
        Box::pin(async move { Ok(Some(self.0.clone())) })
    }
}

struct FakeRoute;

impl LeaveRoutePort for FakeRoute {
    fn route<'a>(
        &'a mut self,
        _: Option<&'a mut PgConnection>,
        _: &'a str,
        _: &'a str,
        _: TimestampMillis,
    ) -> LeaveCommandFuture<'a, LeaveRoute, BusinessError> {
        Box::pin(async { Ok(LeaveRoute::default()) })
    }
}

struct FakeApproval {
    final_decision: bool,
    opens: usize,
}

impl FakeApproval {
    fn final_decision() -> Self {
        Self {
            final_decision: true,
            opens: 0,
        }
    }
}

impl LeaveApprovalPort for FakeApproval {
    fn open<'a>(
        &'a mut self,
        _: Option<&'a mut PgConnection>,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: &'a LeaveRoute,
        _: i64,
        _: &'a WorkforceCommandActor,
        _: TimestampMillis,
    ) -> LeaveCommandFuture<'a, LeaveApprovalInstance, BusinessError> {
        Box::pin(async move {
            self.opens += 1;
            Ok(LeaveApprovalInstance {
                instance_id: "approval".into(),
            })
        })
    }
    fn prepare_decision<'a>(
        &'a mut self,
        _: Option<&'a mut PgConnection>,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: bool,
        _: &'a str,
        _: i64,
        _: bool,
        _: &'a WorkforceCommandActor,
        _: TimestampMillis,
    ) -> LeaveCommandFuture<'a, LeaveDecisionFact, BusinessError> {
        Box::pin(async move {
            Ok(LeaveDecisionFact {
                instance_id: "approval".into(),
                final_decision: self.final_decision,
            })
        })
    }
    fn apply_decision<'a>(
        &'a mut self,
        _: Option<&'a mut PgConnection>,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: bool,
        _: &'a str,
        _: i64,
        _: bool,
        _: &'a WorkforceCommandActor,
        _: TimestampMillis,
    ) -> LeaveCommandFuture<'a, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
    fn close<'a>(
        &'a mut self,
        _: Option<&'a mut PgConnection>,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: i64,
        _: &'a WorkforceCommandActor,
        _: TimestampMillis,
    ) -> LeaveCommandFuture<'a, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
    fn view<'a>(
        &'a mut self,
        _: Option<&'a mut PgConnection>,
        _: &'a str,
        _: &'a str,
        _: &'a WorkforceCommandActor,
    ) -> LeaveCommandFuture<'a, Option<LeaveApprovalView>, BusinessError> {
        Box::pin(async {
            Ok(Some(LeaveApprovalView {
                can_view: true,
                can_decide: true,
                can_override: false,
                blocked_reason: None,
            }))
        })
    }
    fn recorded_decision<'a>(
        &'a mut self,
        _: Option<&'a mut PgConnection>,
        _: &'a str,
        _: &'a str,
        _: &'a str,
    ) -> LeaveCommandFuture<'a, bool, BusinessError> {
        Box::pin(async { Ok(false) })
    }
}

struct FakeEvidence {
    available: i64,
}

impl LeaveEvidencePort for FakeEvidence {
    fn manifest<'a>(
        &'a mut self,
        _: Option<&'a mut PgConnection>,
        _: &'a str,
        _: &'a str,
    ) -> LeaveCommandFuture<'a, LeaveEvidenceManifest, BusinessError> {
        Box::pin(async { Ok(LeaveEvidenceManifest::default()) })
    }
    fn available<'a>(
        &'a mut self,
        _: Option<&'a mut PgConnection>,
        _: &'a str,
        _: &'a str,
    ) -> LeaveCommandFuture<'a, LeaveEvidenceRequirement, BusinessError> {
        Box::pin(async move {
            Ok(LeaveEvidenceRequirement {
                count: self.available,
                set_ids: Vec::new(),
            })
        })
    }
    fn bind<'a>(
        &'a mut self,
        _: Option<&'a mut PgConnection>,
        _: &'a LeaveEvidenceBindRequest<'a>,
    ) -> LeaveCommandFuture<'a, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

fn create_body() -> Value {
    json!({
        "startDate": "2026-03-02",
        "days": 3,
        "handoverNote": "Handover"
    })
}

fn typed_create_body() -> Value {
    json!({
        "startDate": "2026-03-02",
        "days": 3,
        "handoverNote": "Handover",
        "leaveTypeId": "type",
        "policyVersionId": "policy",
        "evidencePolicy": {
            "required": true,
            "minimumUnits": 2.0,
            "purposeKey": "medical_certificate",
            "minimumCount": 1,
            "dueStage": "before_final_approval",
            "graceDays": 0,
            "privacy": "requester_approvers_hr",
            "note": "Attach a certificate"
        }
    })
}

fn submit_body() -> Value {
    json!({
        "startDate": "2026-03-02",
        "days": 3,
        "handoverNote": "Handover",
        "expectedVersion": 1,
        "saveOnly": false,
        "leaveTypeId": "type",
        "policyVersionId": "policy",
        "evidencePolicy": {
            "required": true,
            "minimumUnits": 2.0,
            "purposeKey": "medical_certificate",
            "minimumCount": 1,
            "dueStage": "before_final_approval",
            "graceDays": 0,
            "privacy": "requester_approvers_hr",
            "note": "Attach a certificate"
        }
    })
}

async fn count(pool: &DatabasePool, table: &str) -> i64 {
    sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

#[tokio::test]
async fn create_is_atomic_idempotent_and_company_scoped() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        seed_worker(&pool, "company", "person", "engagement").await;
        let uow = PgUnitOfWork::new(pool.clone());
        let created = uow
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                Box::pin(async move {
                    let actor = actor();
                    let mut command = PgLeaveCommand::new(connection, &actor);
                    create_leave(CreateLeave {
                        actor: &actor,
                        raw: &create_body(),
                        key: &key("leave-create-1"),
                        repository: &mut command,
                        staff: &mut FakeStaff(staff()),
                        route: &mut FakeRoute,
                        approval: &mut FakeApproval::final_decision(),
                        evidence: &mut FakeEvidence { available: 0 },
                        reservation_accounts: &[],
                        now: NOW,
                    })
                    .await
                })
            })
            .await
            .unwrap();
        assert_eq!(created.id, "leave-leave-create-1");
        assert_eq!(created.state, "draft");
        assert_eq!(count(&pool, "leave_requests").await, 1);
        assert_eq!(count(&pool, "employees").await, 1);
        for table in ["command_receipts", "audit_events", "outbox_events"] {
            assert_eq!(count(&pool, table).await, 1, "{table}");
        }
        let replay = uow
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                Box::pin(async move {
                    let actor = actor();
                    let mut command = PgLeaveCommand::new(connection, &actor);
                    create_leave(CreateLeave {
                        actor: &actor,
                        raw: &create_body(),
                        key: &key("leave-create-1"),
                        repository: &mut command,
                        staff: &mut FakeStaff(staff()),
                        route: &mut FakeRoute,
                        approval: &mut FakeApproval::final_decision(),
                        evidence: &mut FakeEvidence { available: 0 },
                        reservation_accounts: &[],
                        now: NOW,
                    })
                    .await
                })
            })
            .await
            .unwrap();
        assert_eq!(replay.id, created.id);
        assert_eq!(count(&pool, "leave_requests").await, 1);
        let conflict = uow
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                Box::pin(async move {
                    let actor = actor();
                    let mut command = PgLeaveCommand::new(connection, &actor);
                    create_leave(CreateLeave {
                        actor: &actor,
                        raw: &json!({"startDate":"2026-04-01","days":1,"handoverNote":"Other"}),
                        key: &key("leave-create-1"),
                        repository: &mut command,
                        staff: &mut FakeStaff(staff()),
                        route: &mut FakeRoute,
                        approval: &mut FakeApproval::final_decision(),
                        evidence: &mut FakeEvidence { available: 0 },
                        reservation_accounts: &[],
                        now: NOW,
                    })
                    .await
                })
            })
            .await
            .unwrap_err();
        assert_eq!(business(conflict).code, "IDEMPOTENCY_CONFLICT");
        let mut foreign = actor();
        foreign.company_id = CompanyId::new("foreign").unwrap();
        let foreign_actor = foreign.clone();
        let tenant_error = uow
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let foreign = foreign_actor.clone();
                Box::pin(async move {
                    let mut command = PgLeaveCommand::new(connection, &foreign);
                    create_leave(CreateLeave {
                        actor: &foreign,
                        raw: &create_body(),
                        key: &key("leave-create-1"),
                        repository: &mut command,
                        staff: &mut FakeStaff(staff()),
                        route: &mut FakeRoute,
                        approval: &mut FakeApproval::final_decision(),
                        evidence: &mut FakeEvidence { available: 0 },
                        reservation_accounts: &[],
                        now: NOW,
                    })
                    .await
                })
            })
            .await
            .unwrap_err();
        assert_eq!(business(tenant_error).code, "IDEMPOTENCY_CONFLICT");
        let mut other = actor();
        other.user_id = "other-user".into();
        let other_actor = other.clone();
        let user_error = uow
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let other = other_actor.clone();
                Box::pin(async move {
                    let mut command = PgLeaveCommand::new(connection, &other);
                    create_leave(CreateLeave {
                        actor: &other,
                        raw: &create_body(),
                        key: &key("leave-create-1"),
                        repository: &mut command,
                        staff: &mut FakeStaff(staff()),
                        route: &mut FakeRoute,
                        approval: &mut FakeApproval::final_decision(),
                        evidence: &mut FakeEvidence { available: 0 },
                        reservation_accounts: &[],
                        now: NOW,
                    })
                    .await
                })
            })
            .await
            .unwrap_err();
        assert_eq!(business(user_error).code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(count(&pool, "leave_requests").await, 1);
        assert_eq!(count(&pool, "employees").await, 1);
        for table in ["command_receipts", "audit_events", "outbox_events"] {
            assert_eq!(count(&pool, table).await, 1, "{table}");
        }
        let retry = uow
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                Box::pin(async move {
                    let actor = actor();
                    let mut command = PgLeaveCommand::new(connection, &actor);
                    create_leave(CreateLeave {
                        actor: &actor,
                        raw: &create_body(),
                        key: &key("leave-create-1"),
                        repository: &mut command,
                        staff: &mut FakeStaff(staff()),
                        route: &mut FakeRoute,
                        approval: &mut FakeApproval::final_decision(),
                        evidence: &mut FakeEvidence { available: 0 },
                        reservation_accounts: &[],
                        now: NOW,
                    })
                    .await
                })
            })
            .await
            .unwrap();
        assert_eq!(retry.id, created.id);
        assert_eq!(count(&pool, "leave_requests").await, 1);
    })
    .await;
}

#[tokio::test]
async fn submit_and_final_approval_commit_balances_and_versions() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        seed_worker(&pool, "company", "person", "engagement").await;
        seed_leave_type(&pool, "company").await;
        seed_grant(&pool, 20.0).await;
        seed_assignment(&pool).await;
        let uow = PgUnitOfWork::new(pool.clone());
        uow.run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
            Box::pin(async move {
                let actor = actor();
                let mut command = PgLeaveCommand::new(connection, &actor);
                create_leave(CreateLeave {
                    actor: &actor,
                    raw: &typed_create_body(),
                    key: &key("typed-create-1"),
                    repository: &mut command,
                    staff: &mut FakeStaff(staff()),
                    route: &mut FakeRoute,
                    approval: &mut FakeApproval::final_decision(),
                    evidence: &mut FakeEvidence { available: 0 },
                    reservation_accounts: &[],
                    now: NOW,
                })
                .await
            })
        })
        .await
        .unwrap();
        let submitted = uow
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                Box::pin(async move {
                    let actor = actor();
                    let mut command = PgLeaveCommand::new(connection, &actor);
                    save_or_submit_leave(SaveLeave {
                        actor: &actor,
                        id: "leave-typed-create-1",
                        raw: &submit_body(),
                        key: &key("typed-submit-1"),
                        repository: &mut command,
                        staff: &mut FakeStaff(staff()),
                        route: &mut FakeRoute,
                        approval: &mut FakeApproval::final_decision(),
                        evidence: &mut FakeEvidence { available: 0 },
                        reservation_accounts: &[],
                        now: NOW,
                    })
                    .await
                })
            })
            .await
            .unwrap();
        assert_eq!(submitted.state, "pending_approval");
        assert_eq!(submitted.version, 2);
        let approved = uow
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                Box::pin(async move {
                    let actor = actor();
                    let mut command = PgLeaveCommand::new(connection, &actor);
                    decide_leave(DecideLeave {
                        actor: &actor,
                        id: "leave-typed-create-1",
                        raw: &json!({"expectedVersion": 2, "note": "Reviewed"}),
                        key: &key("typed-approve-1"),
                        approve: true,
                        repository: &mut command,
                        approval: &mut FakeApproval::final_decision(),
                        evidence: &mut FakeEvidence { available: 1 },
                        now: NOW,
                    })
                    .await
                })
            })
            .await
            .unwrap();
        assert_eq!(approved.state, "approved");
        assert_eq!(approved.version, 3);
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM leave_balance_entries WHERE request_id='leave-typed-create-1' \
                 AND kind IN ('usage','reservation_release')"
            )
            .fetch_one(pool.raw())
            .await
            .unwrap(),
            2
        );
        assert_eq!(
            sqlx::query_scalar::<_, String>(
                "SELECT state FROM leave_requests WHERE id='leave-typed-create-1'"
            )
            .fetch_one(pool.raw())
            .await
            .unwrap(),
            "approved"
        );
    })
    .await;
}

#[tokio::test]
async fn submit_blocks_insufficient_balance_until_policy_allows_negative() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        seed_worker(&pool, "company", "person", "engagement").await;
        seed_leave_type(&pool, "company").await;
        seed_grant(&pool, 2.0).await;
        seed_assignment(&pool).await;
        let uow = PgUnitOfWork::new(pool.clone());
        uow.run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
            Box::pin(async move {
                let actor = actor();
                let mut command = PgLeaveCommand::new(connection, &actor);
                create_leave(CreateLeave {
                    actor: &actor,
                    raw: &typed_create_body(),
                    key: &key("balance-create-1"),
                    repository: &mut command,
                    staff: &mut FakeStaff(staff()),
                    route: &mut FakeRoute,
                    approval: &mut FakeApproval::final_decision(),
                    evidence: &mut FakeEvidence { available: 0 },
                    reservation_accounts: &[],
                    now: NOW,
                })
                .await
            })
        })
        .await
        .unwrap();
        let blocked = uow
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                Box::pin(async move {
                    let actor = actor();
                    let mut command = PgLeaveCommand::new(connection, &actor);
                    save_or_submit_leave(SaveLeave {
                        actor: &actor,
                        id: "leave-balance-create-1",
                        raw: &submit_body(),
                        key: &key("balance-submit-1"),
                        repository: &mut command,
                        staff: &mut FakeStaff(staff()),
                        route: &mut FakeRoute,
                        approval: &mut FakeApproval::final_decision(),
                        evidence: &mut FakeEvidence { available: 0 },
                        reservation_accounts: &[],
                        now: NOW,
                    })
                    .await
                })
            })
            .await
            .unwrap_err();
        assert_eq!(business(blocked).code, "LEAVE_BLOCKED");
        assert_eq!(
            sqlx::query_scalar::<_, String>(
                "SELECT state FROM leave_requests WHERE id='leave-balance-create-1'"
            )
            .fetch_one(pool.raw())
            .await
            .unwrap(),
            "draft"
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM leave_balance_entries WHERE request_id='leave-balance-create-1'"
            )
            .fetch_one(pool.raw())
            .await
            .unwrap(),
            0
        );
        sqlx::query(
            "UPDATE leave_policy_versions SET allow_negative=true \
             WHERE id='policy' AND company_id='company'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let submitted = uow
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                Box::pin(async move {
                    let actor = actor();
                    let mut command = PgLeaveCommand::new(connection, &actor);
                    save_or_submit_leave(SaveLeave {
                        actor: &actor,
                        id: "leave-balance-create-1",
                        raw: &submit_body(),
                        key: &key("balance-submit-2"),
                        repository: &mut command,
                        staff: &mut FakeStaff(staff()),
                        route: &mut FakeRoute,
                        approval: &mut FakeApproval::final_decision(),
                        evidence: &mut FakeEvidence { available: 0 },
                        reservation_accounts: &[],
                        now: NOW,
                    })
                    .await
                })
            })
            .await
            .unwrap();
        assert_eq!(submitted.state, "pending_approval");
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM leave_balance_entries \
                 WHERE request_id='leave-balance-create-1' AND kind='reservation'"
            )
            .fetch_one(pool.raw())
            .await
            .unwrap(),
            1
        );
    })
    .await;
}

fn race_create_body(days: u32, start: &str) -> Value {
    json!({
        "startDate": start,
        "days": days,
        "handoverNote": "Handover",
        "leaveTypeId": "type",
        "policyVersionId": "policy",
        "evidencePolicy": {
            "required": true,
            "minimumUnits": 2.0,
            "purposeKey": "medical_certificate",
            "minimumCount": 1,
            "dueStage": "before_final_approval",
            "graceDays": 0,
            "privacy": "requester_approvers_hr",
            "note": "Attach a certificate"
        }
    })
}

fn race_submit_body(days: u32, start: &str) -> Value {
    json!({
        "startDate": start,
        "days": days,
        "handoverNote": "Handover",
        "expectedVersion": 1,
        "saveOnly": false,
        "leaveTypeId": "type",
        "policyVersionId": "policy",
        "evidencePolicy": {
            "required": true,
            "minimumUnits": 2.0,
            "purposeKey": "medical_certificate",
            "minimumCount": 1,
            "dueStage": "before_final_approval",
            "graceDays": 0,
            "privacy": "requester_approvers_hr",
            "note": "Attach a certificate"
        }
    })
}

async fn race_create_draft(
    pool: &DatabasePool,
    command_key: &str,
    days: u32,
    start: &str,
) -> String {
    let body = race_create_body(days, start);
    let command_key = command_key.to_owned();
    let created = PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let body = body.clone();
            let command_key = command_key.clone();
            Box::pin(async move {
                let actor = actor();
                let mut command = PgLeaveCommand::new(connection, &actor);
                create_leave(CreateLeave {
                    actor: &actor,
                    raw: &body,
                    key: &key(&command_key),
                    repository: &mut command,
                    staff: &mut FakeStaff(staff()),
                    route: &mut FakeRoute,
                    approval: &mut FakeApproval::final_decision(),
                    evidence: &mut FakeEvidence { available: 0 },
                    reservation_accounts: &[],
                    now: NOW,
                })
                .await
            })
        })
        .await
        .unwrap();
    created.id
}

async fn submit_race_pair(
    pool: &DatabasePool,
    id_a: &str,
    key_a: &str,
    body_a: Value,
    id_b: &str,
    key_b: &str,
    body_b: Value,
) -> (Result<String, String>, Result<String, String>) {
    async fn submit_once(
        pool: DatabasePool,
        id: String,
        command_key: String,
        body: Value,
    ) -> Result<String, String> {
        let result = PgUnitOfWork::new(pool)
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let id = id.clone();
                let command_key = command_key.clone();
                let body = body.clone();
                Box::pin(async move {
                    let actor = actor();
                    let mut command = PgLeaveCommand::new(connection, &actor);
                    save_or_submit_leave(SaveLeave {
                        actor: &actor,
                        id: &id,
                        raw: &body,
                        key: &key(&command_key),
                        repository: &mut command,
                        staff: &mut FakeStaff(staff()),
                        route: &mut FakeRoute,
                        approval: &mut FakeApproval::final_decision(),
                        evidence: &mut FakeEvidence { available: 0 },
                        reservation_accounts: &[],
                        now: NOW,
                    })
                    .await
                })
            })
            .await;
        match result {
            Ok(written) => Ok(written.state),
            Err(PgTransactionError::Business(error)) => Err(error.code.to_owned()),
            Err(PgTransactionError::Persistence(error)) => Err(error.code.to_owned()),
        }
    }
    tokio::join!(
        submit_once(pool.clone(), id_a.to_owned(), key_a.to_owned(), body_a),
        submit_once(pool.clone(), id_b.to_owned(), key_b.to_owned(), body_b),
    )
}

async fn race_reservations(pool: &DatabasePool, request_id: &str) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM leave_balance_entries WHERE request_id=$1 AND kind='reservation'",
    )
    .bind(request_id)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn race_available(pool: &DatabasePool) -> f64 {
    sqlx::query_scalar::<_, f64>(
        "SELECT coalesce(sum(units),0)::float8 FROM leave_balance_entries \
         WHERE company_id='company' AND engagement_id='engagement' \
         AND leave_type_id='type' AND entitlement_year=2026",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn race_state_version(pool: &DatabasePool, request_id: &str) -> (String, i64) {
    use sqlx::Row as _;
    let row = sqlx::query("SELECT state,version FROM leave_requests WHERE id=$1")
        .bind(request_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
    (
        row.try_get("state").unwrap(),
        row.try_get("version").unwrap(),
    )
}

#[tokio::test]
async fn concurrent_submits_reserve_once_and_never_overdraw() {
    fixture::with_database(4, |pool| async move {
        setup(&pool).await;
        seed_worker(&pool, "company", "person", "engagement").await;
        seed_leave_type(&pool, "company").await;
        seed_grant(&pool, 12.0).await;
        seed_assignment(&pool).await;
        let draft_a = race_create_draft(&pool, "race-a-create", 3, "2026-03-02").await;
        let (a_first, a_second) = submit_race_pair(
            &pool,
            &draft_a,
            "race-a-submit-1",
            race_submit_body(3, "2026-03-02"),
            &draft_a,
            "race-a-submit-2",
            race_submit_body(3, "2026-03-02"),
        )
        .await;
        assert_eq!(
            usize::from(a_first.is_ok()) + usize::from(a_second.is_ok()),
            1
        );
        assert_eq!(race_reservations(&pool, &draft_a).await, 1);
        assert_eq!(
            race_state_version(&pool, &draft_a).await,
            ("pending_approval".to_owned(), 2)
        );
        assert_eq!(race_available(&pool).await, 9.0);
        let draft_b1 = race_create_draft(&pool, "race-b-create-1", 6, "2026-04-06").await;
        let draft_b2 = race_create_draft(&pool, "race-b-create-2", 6, "2026-05-04").await;
        let (b_first, b_second) = submit_race_pair(
            &pool,
            &draft_b1,
            "race-b-submit-1",
            race_submit_body(6, "2026-04-06"),
            &draft_b2,
            "race-b-submit-2",
            race_submit_body(6, "2026-05-04"),
        )
        .await;
        assert_eq!(
            usize::from(b_first.is_ok()) + usize::from(b_second.is_ok()),
            1
        );
        let (winner, loser, loser_days, loser_start, blocked) = if b_first.is_ok() {
            (&draft_b1, &draft_b2, 6, "2026-05-04", &b_second)
        } else {
            (&draft_b2, &draft_b1, 6, "2026-04-06", &b_first)
        };
        assert_eq!(blocked, &Err("LEAVE_BLOCKED".to_owned()));
        assert_eq!(race_reservations(&pool, winner).await, 1);
        assert_eq!(race_reservations(&pool, loser).await, 0);
        assert_eq!(
            race_state_version(&pool, winner).await,
            ("pending_approval".to_owned(), 2)
        );
        assert_eq!(
            race_state_version(&pool, loser).await,
            ("draft".to_owned(), 1)
        );
        assert_eq!(race_available(&pool).await, 3.0);
        sqlx::query(
            "UPDATE leave_policy_versions SET allow_negative=true \
             WHERE id='policy' AND company_id='company'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let loser_id = loser.clone();
        let loser_owned = loser_id.clone();
        let loser_body = race_submit_body(loser_days, loser_start);
        let allowed = PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let loser_id = loser_owned.clone();
                let loser_body = loser_body.clone();
                Box::pin(async move {
                    let actor = actor();
                    let mut command = PgLeaveCommand::new(connection, &actor);
                    save_or_submit_leave(SaveLeave {
                        actor: &actor,
                        id: &loser_id,
                        raw: &loser_body,
                        key: &key("race-b-submit-allowed"),
                        repository: &mut command,
                        staff: &mut FakeStaff(staff()),
                        route: &mut FakeRoute,
                        approval: &mut FakeApproval::final_decision(),
                        evidence: &mut FakeEvidence { available: 0 },
                        reservation_accounts: &[],
                        now: NOW,
                    })
                    .await
                })
            })
            .await
            .unwrap();
        assert_eq!(allowed.state, "pending_approval");
        assert_eq!(race_reservations(&pool, &loser_id).await, 1);
        assert_eq!(race_available(&pool).await, -3.0);
    })
    .await;
}

#[tokio::test]
async fn approved_cancellation_review_and_reversal_commit_together() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        seed_worker(&pool, "company", "person", "engagement").await;
        seed_leave_type(&pool, "company").await;
        seed_grant(&pool, 20.0).await;
        seed_assignment(&pool).await;
        let uow = PgUnitOfWork::new(pool.clone());
        uow.run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
            Box::pin(async move {
                let actor = actor();
                let mut command = PgLeaveCommand::new(connection, &actor);
                create_leave(CreateLeave {
                    actor: &actor,
                    raw: &typed_create_body(),
                    key: &key("cancel-create-1"),
                    repository: &mut command,
                    staff: &mut FakeStaff(staff()),
                    route: &mut FakeRoute,
                    approval: &mut FakeApproval::final_decision(),
                    evidence: &mut FakeEvidence { available: 0 },
                    reservation_accounts: &[],
                    now: NOW,
                })
                .await
            })
        })
        .await
        .unwrap();
        uow.run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
            Box::pin(async move {
                let actor = actor();
                let mut command = PgLeaveCommand::new(connection, &actor);
                save_or_submit_leave(SaveLeave {
                    actor: &actor,
                    id: "leave-cancel-create-1",
                    raw: &submit_body(),
                    key: &key("cancel-submit-1"),
                    repository: &mut command,
                    staff: &mut FakeStaff(staff()),
                    route: &mut FakeRoute,
                    approval: &mut FakeApproval::final_decision(),
                    evidence: &mut FakeEvidence { available: 0 },
                    reservation_accounts: &[],
                    now: NOW,
                })
                .await
            })
        })
        .await
        .unwrap();
        uow.run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
            Box::pin(async move {
                let actor = actor();
                let mut command = PgLeaveCommand::new(connection, &actor);
                decide_leave(DecideLeave {
                    actor: &actor,
                    id: "leave-cancel-create-1",
                    raw: &json!({"expectedVersion": 2, "note": "Approved"}),
                    key: &key("cancel-approve-1"),
                    approve: true,
                    repository: &mut command,
                    approval: &mut FakeApproval::final_decision(),
                    evidence: &mut FakeEvidence { available: 1 },
                    now: NOW,
                })
                .await
            })
        })
        .await
        .unwrap();
        let requested = uow
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                Box::pin(async move {
                    let actor = actor();
                    let mut command = PgLeaveCommand::new(connection, &actor);
                    transition_leave(TransitionLeave {
                        actor: &actor,
                        id: "leave-cancel-create-1",
                        raw: &json!({"action":"cancel","expectedVersion":3,"note":"Plans changed"}),
                        key: &key("cancel-request-1"),
                        repository: &mut command,
                        route: &mut FakeRoute,
                        approval: &mut FakeApproval::final_decision(),
                        evidence: &mut FakeEvidence { available: 0 },
                        now: NOW,
                    })
                    .await
                })
            })
            .await
            .unwrap();
        assert_eq!(requested.state, "approved");
        assert_eq!(requested.cancellation_state.as_deref(), Some("pending_review"));
        assert_eq!(
            sqlx::query_scalar::<_, String>(
                "SELECT state FROM leave_cancellation_reviews WHERE request_id='leave-cancel-create-1'"
            )
            .fetch_one(pool.raw())
            .await
            .unwrap(),
            "pending_approval"
        );
        let decided = uow
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                Box::pin(async move {
                    let actor = actor();
                    let mut command = PgLeaveCommand::new(connection, &actor);
                    decide_leave_cancellation(DecideCancellation {
                        actor: &actor,
                        id: "leave-cancel-create-1",
                        raw: &json!({"expectedVersion":4,"note":"Approved cancellation"}),
                        key: &key("cancel-decide-1"),
                        approve: true,
                        repository: &mut command,
                        approval: &mut FakeApproval::final_decision(),
                        now: NOW,
                    })
                    .await
                })
            })
            .await
            .unwrap();
        assert_eq!(decided.state, "cancelled");
        assert_eq!(decided.cancellation_state.as_deref(), Some("approved"));
        assert_eq!(
            sqlx::query_scalar::<_, String>(
                "SELECT state FROM leave_cancellation_reviews WHERE request_id='leave-cancel-create-1'"
            )
            .fetch_one(pool.raw())
            .await
            .unwrap(),
            "approved"
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM leave_balance_entries WHERE request_id='leave-cancel-create-1' \
                 AND kind='usage_reversal'"
            )
            .fetch_one(pool.raw())
            .await
            .unwrap(),
            1
        );
    })
    .await;
}

#[tokio::test]
async fn foreign_company_cannot_submit_another_requests_leave() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        seed_worker(&pool, "company", "person", "engagement").await;
        let uow = PgUnitOfWork::new(pool.clone());
        uow.run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
            Box::pin(async move {
                let actor = actor();
                let mut command = PgLeaveCommand::new(connection, &actor);
                create_leave(CreateLeave {
                    actor: &actor,
                    raw: &create_body(),
                    key: &key("isolation-create-1"),
                    repository: &mut command,
                    staff: &mut FakeStaff(staff()),
                    route: &mut FakeRoute,
                    approval: &mut FakeApproval::final_decision(),
                    evidence: &mut FakeEvidence { available: 0 },
                    reservation_accounts: &[],
                    now: NOW,
                })
                .await
            })
        })
        .await
        .unwrap();
        let mut foreign = actor();
        foreign.company_id = CompanyId::new("foreign").unwrap();
        let foreign_actor = foreign.clone();
        let error = uow
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let foreign = foreign_actor.clone();
                Box::pin(async move {
                    let mut command = PgLeaveCommand::new(connection, &foreign);
                    save_or_submit_leave(SaveLeave {
                        actor: &foreign,
                        id: "leave-isolation-create-1",
                        raw: &json!({
                            "startDate":"2026-03-02",
                            "days":3,
                            "handoverNote":"Handover",
                            "expectedVersion":1,
                            "saveOnly":false
                        }),
                        key: &key("isolation-submit-1"),
                        repository: &mut command,
                        staff: &mut FakeStaff(staff()),
                        route: &mut FakeRoute,
                        approval: &mut FakeApproval::final_decision(),
                        evidence: &mut FakeEvidence { available: 0 },
                        reservation_accounts: &[],
                        now: NOW,
                    })
                    .await
                })
            })
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "LEAVE_NOT_FOUND");
    })
    .await;
}

#[tokio::test]
async fn default_approval_port_fails_closed_before_owner_rows_change() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        seed_worker(&pool, "company", "person", "engagement").await;
        let uow = PgUnitOfWork::new(pool.clone());
        uow.run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
            Box::pin(async move {
                let actor = actor();
                let mut command = PgLeaveCommand::new(connection, &actor);
                create_leave(CreateLeave {
                    actor: &actor,
                    raw: &create_body(),
                    key: &key("closed-create-1"),
                    repository: &mut command,
                    staff: &mut FakeStaff(staff()),
                    route: &mut FakeRoute,
                    approval: &mut NoLeaveApprovalPort,
                    evidence: &mut FakeEvidence { available: 0 },
                    reservation_accounts: &[],
                    now: NOW,
                })
                .await
            })
        })
        .await
        .unwrap();
        let error = uow
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                Box::pin(async move {
                    let actor = actor();
                    let mut command = PgLeaveCommand::new(connection, &actor);
                    save_or_submit_leave(SaveLeave {
                        actor: &actor,
                        id: "leave-closed-create-1",
                        raw: &json!({
                            "startDate":"2026-03-02",
                            "days":3,
                            "handoverNote":"Handover",
                            "expectedVersion":1,
                            "saveOnly":false
                        }),
                        key: &key("closed-submit-1"),
                        repository: &mut command,
                        staff: &mut FakeStaff(staff()),
                        route: &mut FakeRoute,
                        approval: &mut NoLeaveApprovalPort,
                        evidence: &mut FakeEvidence { available: 0 },
                        reservation_accounts: &[],
                        now: NOW,
                    })
                    .await
                })
            })
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "LEAVE_APPROVAL_PORT_UNAVAILABLE");
        assert_eq!(
            sqlx::query_scalar::<_, String>(
                "SELECT state FROM leave_requests WHERE id='leave-closed-create-1'"
            )
            .fetch_one(pool.raw())
            .await
            .unwrap(),
            "draft"
        );
    })
    .await;
}

#[tokio::test]
async fn accrual_drain_is_idempotent_per_plan_period() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        seed_worker(&pool, "company", "person", "engagement").await;
        seed_leave_type(&pool, "company").await;
        sqlx::query(
            "INSERT INTO leave_policy_assignments(id,company_id,engagement_id,policy_version_id,\
             effective_from,created_by,created_at) \
             VALUES('assignment','company','engagement','policy','2026-01-01','seed',0)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let uow = PgUnitOfWork::new(pool.clone());
        let first = uow
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                Box::pin(async move {
                    let mut command = PgLeaveCommand::new(connection, &actor());
                    run_leave_accruals("2026-03-15", Some("company"), &mut command, NOW).await
                })
            })
            .await
            .unwrap();
        assert_eq!(first, 3);
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM leave_balance_entries WHERE kind='accrual' \
                 AND company_id='company' AND leave_type_id='type'"
            )
            .fetch_one(pool.raw())
            .await
            .unwrap(),
            3
        );
        let second = uow
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                Box::pin(async move {
                    let mut command = PgLeaveCommand::new(connection, &actor());
                    run_leave_accruals("2026-03-15", Some("company"), &mut command, NOW).await
                })
            })
            .await
            .unwrap();
        assert_eq!(second, 0);
        assert_eq!(count(&pool, "leave_balance_entries").await, 3);
    })
    .await;
}

#[tokio::test]
async fn read_row_returns_none_for_another_company() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        seed_worker(&pool, "company", "person", "engagement").await;
        let uow = PgUnitOfWork::new(pool.clone());
        uow.run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
            Box::pin(async move {
                let actor = actor();
                let mut command = PgLeaveCommand::new(connection, &actor);
                create_leave(CreateLeave {
                    actor: &actor,
                    raw: &create_body(),
                    key: &key("read-create-1"),
                    repository: &mut command,
                    staff: &mut FakeStaff(staff()),
                    route: &mut FakeRoute,
                    approval: &mut FakeApproval::final_decision(),
                    evidence: &mut FakeEvidence { available: 0 },
                    reservation_accounts: &[],
                    now: NOW,
                })
                .await
            })
        })
        .await
        .unwrap();
        let row: Option<LeaveRequestRow> = uow
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                Box::pin(async move {
                    let mut reader =
                        erpx_people_payroll_server::public::leave::PgLeaveReader::new(connection);
                    Ok(reader
                        .leave_row(
                            &CompanyId::new("foreign").unwrap(),
                            "leave-read-create-1",
                            "owner",
                            true,
                            None,
                            None,
                        )
                        .await?)
                })
            })
            .await
            .unwrap();
        assert!(row.is_none());
    })
    .await;
}

use erpx_people_payroll_server::public::leave_attachment_read::{
    LeaveAttachmentAccessFacts, LeaveAttachmentOperation, authorize_leave_attachment_access_pg,
    require_leave_attachment_access_current_pg,
};
use erpx_platform_shared_server::public::FailureKind as AttachmentFailureKind;

fn attachment_actor(user: &str, permissions: &[&str]) -> WorkforceCommandActor {
    WorkforceCommandActor {
        user_id: user.into(),
        permissions: permissions.iter().map(|value| value.to_string()).collect(),
        ..actor()
    }
}

async fn authorize_attachment(
    pool: &DatabasePool,
    who: WorkforceCommandActor,
    request_id: &str,
    purpose: &str,
    operation: LeaveAttachmentOperation,
) -> Result<LeaveAttachmentAccessFacts, BusinessError> {
    let uow = PgUnitOfWork::new(pool.clone());
    let request_id = request_id.to_owned();
    let purpose = purpose.to_owned();
    uow.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
        let who = who.clone();
        let request_id = request_id.clone();
        let purpose = purpose.clone();
        Box::pin(async move {
            let facts = authorize_leave_attachment_access_pg(
                connection,
                &who,
                &request_id,
                &purpose,
                operation,
                NOW,
            )
            .await
            .map_err(business)?;
            require_leave_attachment_access_current_pg(
                connection, &who, &facts, &purpose, operation, NOW,
            )
            .await
            .map_err(business)?;
            Ok(facts)
        })
    })
    .await
    .map_err(business)
}

async fn seed_leave_attachment_target(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
         ('company','company','main-company','Company','company',NULL),\
         ('branch','branch','main','Main branch','company','branch');\
         INSERT INTO employees(id,company_id,branch_id,display_name,created_at) VALUES \
         ('emp-1','company','branch','Employee One',1);\
         INSERT INTO leave_requests(id,number,employee_id,company_id,branch_id,department_id,start_date,days,state,version,created_by,created_at,updated_at) VALUES \
         ('leave-1','LR-1','emp-1','company','branch','department','2026-03-02',3,'pending_approval',2,'owner',1,1);\
         INSERT INTO approval_instances(id,company_id,branch_id,department_id,record_type,record_id,phase,cycle,requester_user_id,assignee_user_id,state,current_step,blocked_reason,version,created_at,updated_at) VALUES \
         ('inst-1','company','branch','department','leave','leave-1','request',1,'owner',NULL,'pending',0,NULL,1,0,0);\
         INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state) VALUES \
         ('step-1','inst-1',0,'approver-user','named','pending');\
         INSERT INTO approval_decisions(id,instance_id,step_id,action,actor_user_id,reason,reviewed_version,command_id,created_at) VALUES \
         ('dec-1','inst-1',NULL,'approve','decider-user','Reviewed',1,'cmd-1',0);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn leave_attachment_facade_decides_on_caller_connection() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        seed_leave_attachment_target(&pool).await;
        let owner = attachment_actor("owner", &["leave.self"]);
        let approver = attachment_actor("approver-user", &["leave.self"]);
        let stranger = attachment_actor("stranger", &["leave.self"]);
        let hr = attachment_actor("hr-user", &["leave.evidence.read"]);
        let decider = attachment_actor("decider-user", &["leave.self"]);

        // Owner reads and writes both purposes; cannot bind.
        for purpose in ["medical_certificate", "leave_supporting_photo"] {
            let facts = authorize_attachment(
                &pool,
                owner.clone(),
                "leave-1",
                purpose,
                LeaveAttachmentOperation::Read,
            )
            .await
            .unwrap();
            assert_eq!(facts.id, "leave-1", "{purpose}");
            assert_eq!(facts.company_id, "company");
            assert_eq!(facts.branch_id.as_deref(), Some("branch"));
            assert_eq!(facts.department_id.as_deref(), Some("department"));
            assert_eq!(facts.state, "pending_approval");
            assert_eq!(facts.version, 2);
            assert_eq!(facts.created_by, "owner");
            assert!(facts.requester && facts.editable, "{purpose}");
        }
        assert!(
            authorize_attachment(
                &pool,
                owner.clone(),
                "leave-1",
                "medical_certificate",
                LeaveAttachmentOperation::Write,
            )
            .await
            .is_ok()
        );
        let error = authorize_attachment(
            &pool,
            owner.clone(),
            "leave-1",
            "medical_certificate",
            LeaveAttachmentOperation::Bind,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "CURRENT_APPROVER_REQUIRED");

        // Current approver (named pending step) reads and binds; cannot write.
        let facts = authorize_attachment(
            &pool,
            approver.clone(),
            "leave-1",
            "medical_certificate",
            LeaveAttachmentOperation::Read,
        )
        .await
        .unwrap();
        assert!(facts.current_approver && !facts.requester && !facts.editable);
        assert!(
            authorize_attachment(
                &pool,
                approver.clone(),
                "leave-1",
                "leave_supporting_photo",
                LeaveAttachmentOperation::Bind,
            )
            .await
            .is_ok()
        );
        let error = authorize_attachment(
            &pool,
            approver.clone(),
            "leave-1",
            "medical_certificate",
            LeaveAttachmentOperation::Write,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "LEAVE_EVIDENCE_REQUESTER_REQUIRED");

        // Stranger is forbidden; HR and recorded decider read only.
        for operation in [
            LeaveAttachmentOperation::Read,
            LeaveAttachmentOperation::Bind,
        ] {
            let error = authorize_attachment(
                &pool,
                stranger.clone(),
                "leave-1",
                "medical_certificate",
                operation,
            )
            .await
            .unwrap_err();
            assert_eq!(error.code, "LEAVE_EVIDENCE_FORBIDDEN", "{operation:?}");
        }
        let facts = authorize_attachment(
            &pool,
            hr.clone(),
            "leave-1",
            "medical_certificate",
            LeaveAttachmentOperation::Read,
        )
        .await
        .unwrap();
        assert!(facts.evidence_reader);
        let facts = authorize_attachment(
            &pool,
            decider.clone(),
            "leave-1",
            "medical_certificate",
            LeaveAttachmentOperation::Read,
        )
        .await
        .unwrap();
        assert!(facts.recorded_decision);
        let error = authorize_attachment(
            &pool,
            decider.clone(),
            "leave-1",
            "medical_certificate",
            LeaveAttachmentOperation::Bind,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "CURRENT_APPROVER_REQUIRED");

        // Missing request, foreign company and bad purpose.
        let error = authorize_attachment(
            &pool,
            owner.clone(),
            "leave-missing",
            "medical_certificate",
            LeaveAttachmentOperation::Read,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "LEAVE_NOT_FOUND");
        assert_eq!(error.kind, AttachmentFailureKind::NotFound);
        let mut foreign = owner.clone();
        foreign.company_id = CompanyId::new("foreign").unwrap();
        let error = authorize_attachment(
            &pool,
            foreign,
            "leave-1",
            "medical_certificate",
            LeaveAttachmentOperation::Read,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "LEAVE_NOT_FOUND");
        let error = authorize_attachment(
            &pool,
            owner.clone(),
            "leave-1",
            "receipt",
            LeaveAttachmentOperation::Read,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "LEAVE_EVIDENCE_PURPOSE");
        assert_eq!(error.kind, AttachmentFailureKind::InvalidInput);
        // Purpose is validated before the target-row read.
        let error = authorize_attachment(
            &pool,
            owner.clone(),
            "leave-missing",
            "receipt",
            LeaveAttachmentOperation::Read,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "LEAVE_EVIDENCE_PURPOSE");
    })
    .await;
}

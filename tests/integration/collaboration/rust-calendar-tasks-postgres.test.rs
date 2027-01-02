//! Postgres boundary gates for the native calendar write paths
//! (N214 section 5-7): people-preparation boundary (G1-G12),
//! manual boundary (M1-M6) and mode semantics (X1-X3), driven
//! through `CalendarBackend::write` on leased databases.
//! G13/G14 (real finance checkers) are composition-level gates and
//! intentionally absent here (collaboration cannot import
//! platform/composition). G9 mutates `privileged` via a row trigger
//! instead of a ports wrapper, because the domain clearance types
//! are not publicly reachable from this crate. X4 (env path) is
//! skipped: in-process env mutation is unsafe under parallel tests.
//! Inspection-only pins with no PG hook: finalize second compare
//! message, source-404 second message, boundary-id derivation,
//! guard-write read equivalence, finance flush equivalence.
#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_collaboration_server::public::calendar_http::{
    CalendarActor, CalendarActorPort, CalendarBackend, CalendarHttpBackend, CalendarHttpFuture,
    CalendarHttpReadReply, CalendarHttpReadRequest, CalendarQueryInput, CalendarReadKind,
    CalendarTaskPortFuture, CalendarTaskPorts, ClearanceInvoiceAccess, ClearanceJournalAccess,
    ClearancePayrollAccess, CollaborationTaskPorts,
};
use erpx_collaboration_server::public::calendar_post_http::{
    CalendarPostBackend, CalendarPostReply, CalendarPostRequest, parse_calendar_command,
};
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, FailureKind, HoldingId, TimestampMillis,
};
use serde_json::{Value, json};
use sqlx::Row;
use std::sync::{Arc, Mutex};

const NOW: i64 = 3_000_000_000_000;
const FAR: i64 = 4_102_444_800_000;

struct FixedClock(i64);

impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(self.0)
    }
}

struct FixedActors {
    actor: CalendarActor,
}

impl CalendarActorPort for FixedActors {
    fn work_actor<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _host: &'a str,
        _holding_slug: &'a str,
    ) -> CalendarHttpFuture<'a, CalendarActor> {
        let actor = self.actor.clone();
        Box::pin(async move { Ok(actor) })
    }

    fn holding_company_id<'a>(
        &'a self,
        _holding_slug: &'a str,
    ) -> CalendarHttpFuture<'a, Option<String>> {
        Box::pin(async move { Ok(Some("co-1".to_owned())) })
    }
}

fn actor(user_id: &str, assignment_id: &str, permissions: &[&str]) -> CalendarActor {
    CalendarActor {
        company_id: "co-1".to_owned(),
        user_id: user_id.to_owned(),
        branch_id: None,
        department_id: None,
        assignment_id: Some(assignment_id.to_owned()),
        role: Some("hr_admin".to_owned()),
        assignment_scope: Some("holding".to_owned()),
        permissions: permissions
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        expires_at: Some(FAR),
        ..Default::default()
    }
}

fn owner() -> CalendarActor {
    actor(
        "owner-1",
        "asg-actor",
        &[
            "people.manage",
            "organization.manage",
            "calendar.announcements.publish",
            "calendar.appointments.manage",
        ],
    )
}

fn assignee() -> CalendarActor {
    actor("assignee-1", "asg-assignee", &["people.manage"])
}

fn default_ports() -> Arc<dyn CalendarTaskPorts> {
    Arc::new(CollaborationTaskPorts::default())
}

type CallLog = Arc<Mutex<Vec<(String, String, i64)>>>;

fn new_log() -> CallLog {
    Arc::new(Mutex::new(Vec::new()))
}

struct RecordingPayroll {
    log: CallLog,
    fail: bool,
}

impl ClearancePayrollAccess for RecordingPayroll {
    fn require_payroll_run_access<'a>(
        &'a self,
        _connection: &'a mut sqlx::PgConnection,
        actor: &'a CalendarActor,
        run_id: &'a str,
        now: i64,
    ) -> CalendarTaskPortFuture<'a, ()> {
        self.log
            .lock()
            .unwrap()
            .push((actor.user_id.clone(), run_id.to_owned(), now));
        let fail = self.fail;
        Box::pin(async move {
            if fail {
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "CALENDAR_COMMAND_UNAVAILABLE",
                    "stub payroll denial",
                ))
            } else {
                Ok(())
            }
        })
    }
}

struct RecordingJournal {
    log: CallLog,
}

impl ClearanceJournalAccess for RecordingJournal {
    fn require_journal_access<'a>(
        &'a self,
        _connection: &'a mut sqlx::PgConnection,
        actor: &'a CalendarActor,
        journal_id: &'a str,
        now: i64,
    ) -> CalendarTaskPortFuture<'a, ()> {
        self.log
            .lock()
            .unwrap()
            .push((actor.user_id.clone(), journal_id.to_owned(), now));
        Box::pin(async move { Ok(()) })
    }
}

struct RecordingInvoice {
    log: CallLog,
}

impl ClearanceInvoiceAccess for RecordingInvoice {
    fn require_invoice_access<'a>(
        &'a self,
        _connection: &'a mut sqlx::PgConnection,
        actor: &'a CalendarActor,
        invoice_id: &'a str,
        now: i64,
    ) -> CalendarTaskPortFuture<'a, ()> {
        self.log
            .lock()
            .unwrap()
            .push((actor.user_id.clone(), invoice_id.to_owned(), now));
        Box::pin(async move { Ok(()) })
    }
}

fn stub_ports(
    payroll: CallLog,
    payroll_fail: bool,
    journal: CallLog,
    invoice: CallLog,
) -> Arc<dyn CalendarTaskPorts> {
    Arc::new(
        CollaborationTaskPorts::default()
            .with_clearance_payroll_access(Arc::new(RecordingPayroll {
                log: payroll,
                fail: payroll_fail,
            }))
            .with_clearance_journal_access(Arc::new(RecordingJournal { log: journal }))
            .with_clearance_invoice_access(Arc::new(RecordingInvoice { log: invoice })),
    )
}

fn grant_image(package_id: &str, state: &str, version: i64) -> Value {
    json!({
        "companyId": "co-1", "packageId": package_id, "packageVersion": 1,
        "state": state, "startsAt": 0, "endsAt": Value::Null, "version": version,
        "reason": "test", "evidence": "test",
    })
}

async fn insert_grant(pool: &DatabasePool, package_id: &str, state: &str) {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = sqlx::Connection::begin(&mut *connection).await.unwrap();
    sqlx::query(
        "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) \
         VALUES('co-1',$1,1,$2,0,NULL,1,'test','test',1000)",
    )
    .bind(package_id)
    .bind(state)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) \
         VALUES($1,'co-1',$2,'test','hash',NULL,$3::jsonb,1000)",
    )
    .bind(format!("evt-{package_id}-{state}-v1"))
    .bind(package_id)
    .bind(grant_image(package_id, state, 1).to_string())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn flip_grant_inactive(pool: &DatabasePool, package_id: &str) {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = sqlx::Connection::begin(&mut *connection).await.unwrap();
    sqlx::query(
        "UPDATE company_package_grants SET state='inactive',version=2,updated_at=2000 WHERE company_id='co-1' AND package_id=$1",
    )
    .bind(package_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) \
         VALUES($1,'co-1',$2,'test','hash',$3::jsonb,$4::jsonb,2000)",
    )
    .bind(format!("evt-{package_id}-v2"))
    .bind(package_id)
    .bind(grant_image(package_id, "active", 1).to_string())
    .bind(grant_image(package_id, "inactive", 2).to_string())
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO company_package_history_rights(company_id,package_id,package_version,source_event_id,source_image,source_grant_version,retained_at) \
         VALUES('co-1',$1,1,$2,'after',1,0) ON CONFLICT DO NOTHING",
    )
    .bind(package_id)
    .bind(format!("evt-{package_id}-active-v1"))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn flip_grant_draining(pool: &DatabasePool, package_id: &str) {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = sqlx::Connection::begin(&mut *connection).await.unwrap();
    sqlx::query(
        "UPDATE company_package_grants SET state='draining',version=2,updated_at=2000 WHERE company_id='co-1' AND package_id=$1",
    )
    .bind(package_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) \
         VALUES($1,'co-1',$2,'test','hash',$3::jsonb,$4::jsonb,2000)",
    )
    .bind(format!("evt-{package_id}-draining-v2"))
    .bind(package_id)
    .bind(grant_image(package_id, "active", 1).to_string())
    .bind(grant_image(package_id, "draining", 2).to_string())
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO company_package_history_rights(company_id,package_id,package_version,source_event_id,source_image,source_grant_version,retained_at) \
         VALUES('co-1',$1,1,$2,'after',1,0) ON CONFLICT DO NOTHING",
    )
    .bind(package_id)
    .bind(format!("evt-{package_id}-active-v1"))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn exec(pool: &DatabasePool, sql: &str) {
    sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
        .execute(pool.raw())
        .await
        .unwrap();
}

async fn seed(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    insert_grant(pool, "people", "active").await;
    insert_grant(pool, "work", "active").await;
    exec(pool, "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES('co-1','company','co-1','Co',NULL,'co-1',NULL,'active',1)").await;
    exec(pool, "INSERT INTO staff_levels(id,company_id,code,name,rank,active,version,created_at,updated_at) VALUES('lvl-1','co-1','l1','Level 1',1,1,1,1000,1000)").await;
    exec(pool, "INSERT INTO organization_positions(id,company_id,branch_id,department_id,title,level_id,reports_to_position_id,is_ceo,active,version,created_by,created_at,updated_at) VALUES('pos-1','co-1',NULL,NULL,'Analyst','lvl-1',NULL,0,1,1,'sys',1000,1000)").await;
    exec(pool, "INSERT INTO hr_people(id,user_id,company_id,legal_name,preferred_name,email,phone,country_code,status,version,created_by,created_at,updated_at) VALUES('person-actor','owner-1','co-1','Ada Actor',NULL,NULL,NULL,'TH','active',1,'sys',1000,1000),('person-assignee','assignee-1','co-1','Bo Assignee',NULL,NULL,NULL,'TH','active',1,'sys',1000,1000)").await;
    exec(pool, "INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,job_title,currency,version,created_by,created_at,updated_at) VALUES('eng-actor','person-actor','co-1',NULL,NULL,'employee','salaried','active','2020-01-01',NULL,NULL,'Actor','THB',1,'sys',1000,1000),('eng-assignee','person-assignee','co-1',NULL,NULL,'employee','salaried','active','2020-01-01',NULL,NULL,'Assignee','THB',1,'sys',1000,1000)").await;
    exec(pool, "INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id) VALUES('asg-actor','owner-1','hr_admin','[]','co-1',NULL,0,4102444800000,NULL,1,'holding',NULL),('asg-assignee','assignee-1','hr_admin','[]','co-1',NULL,0,4102444800000,NULL,1,'holding',NULL),('asg-stranger','stranger-1','hr_admin','[]','co-1',NULL,0,4102444800000,NULL,1,'holding',NULL)").await;
    exec(pool, "INSERT INTO people_lifecycle_cases(id,company_id,person_id,engagement_id,kind,status,version,effective_at,package_id,package_revision,attempts,next_attempt_at,last_error,definition,review_snapshot,authorizing_assignment_id,created_by,updated_at) VALUES('case-1','co-1','person-assignee','eng-assignee','offboarding','waiting_it',1,1000,NULL,NULL,0,0,NULL,'{}'::jsonb,'{}'::jsonb,NULL,'sys',1000)").await;
    exec(pool, "INSERT INTO people_preparation_tasks(id,company_id,position_id,case_id,kind,title,status,assignee_id,version,updated_at,due_date,responsibility,privileged,clearance_type) VALUES('task-1','co-1','pos-1','case-1','clearance','Review access','pending','assignee-1',3,1000,NULL,'',false,'hr'),('task-2','co-1','pos-1',NULL,'standard','Standard prep','pending','assignee-1',1,1000,NULL,'',false,NULL),('task-foreign','co-2',NULL,NULL,'standard','Foreign prep','pending','assignee-1',1,1000,NULL,'',false,NULL)").await;
    exec(pool, "INSERT INTO finance_expenses(id,company_id,employee_id,expense_date,merchant,currency,amount_minor,status,created_by,created_at,updated_at,claimant_user_id) VALUES('exp-1','co-1',NULL,'2023-01-01','Shop','THB',1000,'draft','owner-1',1000,1000,'someone')").await;
    exec(pool, "INSERT INTO calendar_announcements(id,company_id,branch_id,department_id,title,content,start_date,end_date,status,version,created_by,created_at,updated_at) VALUES('ann-1','co-1',NULL,NULL,'Old','Body','2026-01-01','2026-01-02','draft',1,'owner-1',1000,1000)").await;
    exec(pool, "INSERT INTO calendar_appointments(id,company_id,branch_id,department_id,organizer_person_id,title,description,starts_at,ends_at,timezone,location,meeting_url,private,status,version,created_by,created_at,updated_at) VALUES('appt-1','co-1',NULL,NULL,'person-actor','Planning','',1700003600000,1700007200000,'Asia/Bangkok','', '',true,'scheduled',7,'owner-1',1000,1000)").await;
    exec(pool, "INSERT INTO calendar_attendees(company_id,appointment_id,user_id,person_id,attendance,response) VALUES('co-1','appt-1','owner-1','person-actor','organizer','pending'),('co-1','appt-1','assignee-1','person-assignee','required','pending')").await;
    exec(pool, "INSERT INTO calendar_appointment_participants(company_id,appointment_id,person_id) VALUES('co-1','appt-1','person-actor'),('co-1','appt-1','person-assignee')").await;
}

#[allow(clippy::too_many_arguments)]
async fn write(
    pool: &DatabasePool,
    actor: CalendarActor,
    mode: Option<PackageEnforcementMode>,
    holding: bool,
    ports: Option<Arc<dyn CalendarTaskPorts>>,
    kind_json: Value,
    key: &str,
) -> Result<CalendarPostReply, BusinessError> {
    let mut backend = CalendarBackend::new(
        pool.clone(),
        Arc::new(FixedActors { actor }),
        Arc::new(FixedClock(NOW)),
    );
    if holding {
        backend = backend.with_purchase_holding(HoldingId::new("holding-1").unwrap());
    }
    if let Some(mode) = mode {
        backend = backend.with_enforcement_mode(mode);
    }
    if let Some(ports) = ports {
        backend = backend.with_task_ports(ports);
    }
    let headers = HeaderMap::new();
    let kind = parse_calendar_command(&kind_json).unwrap();
    backend
        .write(CalendarPostRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers: &headers,
            key: key.to_owned(),
            kind,
        })
        .await
}

fn plan_json(id: &str, version: i64, assignee: &str) -> Value {
    json!({"action": "task.plan", "id": id, "expectedVersion": version, "dueDate": "2026-02-01", "assigneeId": assignee, "responsibility": "Close access"})
}

fn complete_json(id: &str, version: i64, references: Value) -> Value {
    json!({"action": "task.complete", "id": id, "expectedVersion": version, "status": "completed", "reason": "Done", "references": references})
}

async fn scalar(pool: &DatabasePool, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn task_state(
    pool: &DatabasePool,
    id: &str,
) -> (
    String,
    i64,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<i64>,
    bool,
) {
    let row = sqlx::query(
        "SELECT status,version,due_date,assignee_id,completed_by,completed_at,privileged FROM people_preparation_tasks t WHERE t.id=$1",
    )
    .bind(id)
    .fetch_one(pool.raw())
    .await
    .unwrap();
    (
        row.try_get("status").unwrap(),
        i64::from(row.try_get::<i32, _>("version").unwrap()),
        row.try_get("due_date").unwrap(),
        row.try_get("assignee_id").unwrap(),
        row.try_get("completed_by").unwrap(),
        row.try_get("completed_at").unwrap(),
        row.try_get("privileged").unwrap(),
    )
}

async fn assert_no_change(
    pool: &DatabasePool,
    key: &str,
    boundary_id: &str,
    before: &(String, i64),
) {
    let after = task_state(pool, "task-1").await;
    assert_eq!((after.0, after.1), before.clone());
    assert_eq!(
        scalar(
            pool,
            &format!("SELECT count(*) FROM command_receipts WHERE command_id='{key}'")
        )
        .await,
        0
    );
    assert_eq!(
        scalar(
            pool,
            &format!("SELECT count(*) FROM command_assertions WHERE command_id='{boundary_id}'")
        )
        .await,
        0
    );
}

#[tokio::test]
async fn g1_plan_happy_lifecycle_and_replay() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        let receipt = write(&pool, owner(), Some(PackageEnforcementMode::Enforced), true, Some(default_ports()), plan_json("task-1", 3, "assignee-1"), "key-g1-0001").await.unwrap();
        assert_eq!(receipt.id, "task-1");
        assert_eq!(receipt.version, 4);
        let state = task_state(&pool, "task-1").await;
        assert_eq!(state.0, "pending");
        assert_eq!(state.1, 4);
        assert_eq!(state.2.as_deref(), Some("2026-02-01"));
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='key-g1-0001'").await, 1);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_assertions WHERE command_id='people-preparation-purchase:key-g1-0001'").await, 0);
        let replay = write(&pool, owner(), Some(PackageEnforcementMode::Enforced), true, Some(default_ports()), plan_json("task-1", 3, "assignee-1"), "key-g1-0001").await.unwrap();
        assert_eq!(replay.version, 4);
        assert_eq!(task_state(&pool, "task-1").await.1, 4);
    })
    .await;
}

#[tokio::test]
async fn g1b_unbound_ports_fail_closed_inside_dispatch() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        let error = write(
            &pool,
            owner(),
            Some(PackageEnforcementMode::Enforced),
            true,
            None,
            plan_json("task-1", 3, "assignee-1"),
            "key-g1b-001",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "CALENDAR_COMMAND_UNAVAILABLE");
        assert_no_change(
            &pool,
            "key-g1b-001",
            "people-preparation-purchase:key-g1b-001",
            &("pending".to_owned(), 3),
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn g1c_attachment_unbound_fails_closed() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        let kind = json!({"action": "task.complete", "id": "task-1", "expectedVersion": 3, "status": "completed", "reason": "Done", "references": [], "attachmentSetIds": ["set-1"]});
        let error = write(&pool, assignee(), Some(PackageEnforcementMode::Enforced), true, Some(default_ports()), kind, "key-g1c-001").await.unwrap_err();
        assert_eq!(error.code, "CALENDAR_COMMAND_UNAVAILABLE");
        assert_no_change(&pool, "key-g1c-001", "people-preparation-purchase:key-g1c-001", &("pending".to_owned(), 3)).await;
    })
    .await;
}

#[tokio::test]
async fn g2_complete_happy_lifecycle() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        let receipt = write(&pool, assignee(), Some(PackageEnforcementMode::Enforced), true, Some(default_ports()), complete_json("task-1", 3, json!([])), "key-g2-0001").await.unwrap();
        assert_eq!(receipt.version, 4);
        let state = task_state(&pool, "task-1").await;
        assert_eq!(state.0, "completed");
        assert_eq!(state.4.as_deref(), Some("assignee-1"));
        assert_eq!(state.5, Some(NOW));
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='key-g2-0001'").await, 1);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_assertions WHERE command_id='people-preparation-purchase:key-g2-0001'").await, 0);
    })
    .await;
}

#[tokio::test]
async fn g3_capability_absent_and_inactive() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        exec(
            &pool,
            "DELETE FROM company_package_grants WHERE company_id='co-1' AND package_id='people'",
        )
        .await;
        let error = write(
            &pool,
            owner(),
            Some(PackageEnforcementMode::Enforced),
            true,
            Some(default_ports()),
            plan_json("task-1", 3, "assignee-1"),
            "key-g3-0001",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PACKAGE_REQUIRED");
        assert_eq!(
            error.message,
            "This package does not permit the requested work."
        );
        assert_no_change(
            &pool,
            "key-g3-0001",
            "people-preparation-purchase:key-g3-0001",
            &("pending".to_owned(), 3),
        )
        .await;
        insert_grant(&pool, "people", "inactive").await;
        let error = write(
            &pool,
            owner(),
            Some(PackageEnforcementMode::Enforced),
            true,
            Some(default_ports()),
            plan_json("task-1", 3, "assignee-1"),
            "key-g3-0002",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PACKAGE_INACTIVE");
        assert_no_change(
            &pool,
            "key-g3-0002",
            "people-preparation-purchase:key-g3-0002",
            &("pending".to_owned(), 3),
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn g4_foundation_identity_path() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        exec(&pool, "DELETE FROM company_package_grants WHERE company_id='co-1' AND package_id='people'").await;
        let org_actor = actor("owner-1", "asg-actor", &["organization.manage", "people.manage"]);
        let kind = json!({"action": "task.plan", "id": "task-2", "expectedVersion": 1, "dueDate": "2026-02-01", "assigneeId": "assignee-1", "responsibility": "R"});
        let receipt = write(&pool, org_actor, Some(PackageEnforcementMode::Enforced), true, Some(default_ports()), kind, "key-g4-0001").await.unwrap();
        assert_eq!(receipt.version, 2);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='key-g4-0001'").await, 1);
    })
    .await;
}

#[tokio::test]
async fn g5_replay_uses_history_purpose() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        let first = write(
            &pool,
            owner(),
            Some(PackageEnforcementMode::Enforced),
            true,
            Some(default_ports()),
            plan_json("task-1", 3, "assignee-1"),
            "key-g5-0001",
        )
        .await
        .unwrap();
        assert_eq!(first.version, 4);
        flip_grant_inactive(&pool, "people").await;
        let replay = write(
            &pool,
            owner(),
            Some(PackageEnforcementMode::Enforced),
            true,
            Some(default_ports()),
            plan_json("task-1", 3, "assignee-1"),
            "key-g5-0001",
        )
        .await
        .unwrap();
        assert_eq!(replay.version, 4);
        assert_eq!(task_state(&pool, "task-1").await.1, 4);
    })
    .await;
}

#[tokio::test]
async fn g5b_inactive_without_receipt_is_settle_existing_denial() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        flip_grant_inactive(&pool, "people").await;
        let error = write(
            &pool,
            owner(),
            Some(PackageEnforcementMode::Enforced),
            true,
            Some(default_ports()),
            plan_json("task-1", 3, "assignee-1"),
            "key-g5b-001",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PACKAGE_INACTIVE");
        assert_no_change(
            &pool,
            "key-g5b-001",
            "people-preparation-purchase:key-g5b-001",
            &("pending".to_owned(), 3),
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn g6_stale_assignment_is_people_access_changed() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        exec(
            &pool,
            "UPDATE assignments SET revoked_at=1500 WHERE id='asg-actor'",
        )
        .await;
        let error = write(
            &pool,
            owner(),
            Some(PackageEnforcementMode::Enforced),
            true,
            Some(default_ports()),
            plan_json("task-1", 3, "assignee-1"),
            "key-g6-0001",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PEOPLE_ACCESS_CHANGED");
        assert_eq!(
            error.message,
            "Choose a current authorized People work role."
        );
        assert_no_change(
            &pool,
            "key-g6-0001",
            "people-preparation-purchase:key-g6-0001",
            &("pending".to_owned(), 3),
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn g7_snapshot_miss_is_people_access_changed() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        let snapshot_miss = actor("owner-1", "asg-actor", &["calendar.announcements.publish"]);
        let error = write(
            &pool,
            snapshot_miss,
            Some(PackageEnforcementMode::Enforced),
            true,
            Some(default_ports()),
            plan_json("task-1", 3, "assignee-1"),
            "key-g7-0001",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PEOPLE_ACCESS_CHANGED");
        assert_no_change(
            &pool,
            "key-g7-0001",
            "people-preparation-purchase:key-g7-0001",
            &("pending".to_owned(), 3),
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn g8_foreign_task_is_not_found() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        let error = write(
            &pool,
            owner(),
            Some(PackageEnforcementMode::Enforced),
            true,
            Some(default_ports()),
            plan_json("task-foreign", 1, "assignee-1"),
            "key-g8-0001",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PEOPLE_SOURCE_NOT_FOUND");
        assert_eq!(
            error.message,
            "The original preparation task was not found in this Company."
        );
        assert_eq!(task_state(&pool, "task-foreign").await.1, 1);
        assert_no_change(
            &pool,
            "key-g8-0001",
            "people-preparation-purchase:key-g8-0001",
            &("pending".to_owned(), 3),
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn g9_mid_dispatch_mutation_is_people_source_changed() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        exec(&pool, "CREATE FUNCTION g9_mutate() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE people_preparation_tasks SET privileged=true WHERE id=NEW.id; RETURN NEW; END $$").await;
        exec(&pool, "CREATE TRIGGER g9_mutate_trg AFTER UPDATE OF due_date ON people_preparation_tasks FOR EACH ROW EXECUTE FUNCTION g9_mutate()").await;
        let error = write(&pool, owner(), Some(PackageEnforcementMode::Enforced), true, Some(default_ports()), plan_json("task-1", 3, "assignee-1"), "key-g9-0001").await.unwrap_err();
        assert_eq!(error.code, "PEOPLE_SOURCE_CHANGED");
        assert_eq!(error.message, "The People source or Company changed.");
        let state = task_state(&pool, "task-1").await;
        assert_eq!((state.0, state.1, state.6), ("pending".to_owned(), 3, false));
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='key-g9-0001'").await, 0);
    })
    .await;
}

#[tokio::test]
async fn g10_clearance_ghost_assignee_is_rejected_inside_boundary() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        let error = write(
            &pool,
            owner(),
            Some(PackageEnforcementMode::Enforced),
            true,
            Some(default_ports()),
            plan_json("task-1", 3, "ghost"),
            "key-g10-001",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "CLEARANCE_ASSIGNEE");
        assert_no_change(
            &pool,
            "key-g10-001",
            "people-preparation-purchase:key-g10-001",
            &("pending".to_owned(), 3),
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn g11_clearance_complete_with_expense_ref() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        let payroll = new_log();
        let journal = new_log();
        let invoice = new_log();
        let ports = stub_ports(payroll.clone(), false, journal.clone(), invoice.clone());
        let kind = complete_json("task-1", 3, json!([{"kind": "expense", "id": "exp-1"}]));
        let receipt = write(
            &pool,
            assignee(),
            Some(PackageEnforcementMode::Enforced),
            true,
            Some(ports),
            kind,
            "key-g11-001",
        )
        .await
        .unwrap();
        assert_eq!(receipt.version, 4);
        assert_eq!(task_state(&pool, "task-1").await.0, "completed");
        assert!(payroll.lock().unwrap().is_empty());
        assert!(journal.lock().unwrap().is_empty());
        assert!(invoice.lock().unwrap().is_empty());
    })
    .await;
}

#[tokio::test]
async fn g12_clearance_payroll_ref_dispatch_ok() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        let payroll = new_log();
        let ports = stub_ports(payroll.clone(), false, new_log(), new_log());
        let kind = complete_json("task-1", 3, json!([{"kind": "payroll", "id": "run-1"}]));
        let receipt = write(
            &pool,
            assignee(),
            Some(PackageEnforcementMode::Enforced),
            true,
            Some(ports),
            kind,
            "key-g12-001",
        )
        .await
        .unwrap();
        assert_eq!(receipt.version, 4);
        let calls = payroll.lock().unwrap().clone();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "assignee-1");
        assert_eq!(calls[0].1, "run-1");
        assert!(calls[0].2 > 0);
    })
    .await;
}

#[tokio::test]
async fn g12b_clearance_payroll_stub_denial_propagates() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        let payroll = new_log();
        let ports = stub_ports(payroll.clone(), true, new_log(), new_log());
        let kind = complete_json("task-1", 3, json!([{"kind": "payroll", "id": "run-1"}]));
        let error = write(
            &pool,
            assignee(),
            Some(PackageEnforcementMode::Enforced),
            true,
            Some(ports),
            kind,
            "key-g12b-01",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "CALENDAR_COMMAND_UNAVAILABLE");
        assert_eq!(payroll.lock().unwrap().len(), 1);
        assert_no_change(
            &pool,
            "key-g12b-01",
            "people-preparation-purchase:key-g12b-01",
            &("pending".to_owned(), 3),
        )
        .await;
    })
    .await;
}

#[tokio::test]
async fn m1_announcement_save_happy() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        let kind = json!({"action": "announcement.save", "audienceId": "co-1", "title": "Holiday", "content": "Closed", "startDate": "2026-12-24", "endDate": "2026-12-26"});
        let receipt = write(&pool, owner(), Some(PackageEnforcementMode::Enforced), true, Some(default_ports()), kind, "key-m1-0001").await.unwrap();
        assert_eq!(receipt.id, "calendar-key-m1-0001");
        assert_eq!(receipt.version, 1);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM calendar_announcements WHERE id='calendar-key-m1-0001'").await, 1);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='key-m1-0001'").await, 1);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_assertions WHERE command_id='calendar-purchase:key-m1-0001'").await, 0);
    })
    .await;
}

#[tokio::test]
async fn m2_announcement_without_work_grant() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        exec(&pool, "DELETE FROM company_package_grants WHERE company_id='co-1' AND package_id='work'").await;
        let kind = json!({"action": "announcement.save", "audienceId": "co-1", "title": "Holiday", "content": "Closed", "startDate": "2026-12-24", "endDate": "2026-12-26"});
        let error = write(&pool, owner(), Some(PackageEnforcementMode::Enforced), true, Some(default_ports()), kind, "key-m2-0001").await.unwrap_err();
        assert_eq!(error.code, "PACKAGE_REQUIRED");
        assert_eq!(scalar(&pool, "SELECT count(*) FROM calendar_announcements WHERE id='calendar-key-m2-0001'").await, 0);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='key-m2-0001'").await, 0);
    })
    .await;
}

#[tokio::test]
async fn m3_announcement_status_settle() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        let kind = json!({"action": "announcement.status", "id": "ann-1", "expectedVersion": 1, "status": "published"});
        let receipt = write(&pool, owner(), Some(PackageEnforcementMode::Enforced), true, Some(default_ports()), kind, "key-m3-0001").await.unwrap();
        assert_eq!(receipt.version, 2);
        assert_eq!(receipt.status, "published");
        let row = sqlx::query("SELECT status,version FROM calendar_announcements WHERE id='ann-1'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(row.try_get::<String, _>("status").unwrap(), "published");
        assert_eq!(row.try_get::<i32, _>("version").unwrap(), 2);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM calendar_history WHERE record_id='ann-1'").await, 1);
    })
    .await;
}

#[tokio::test]
async fn m4_appointment_lifecycle_cancel_happy() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        let kind = json!({"action": "appointment.status", "id": "appt-1", "expectedVersion": 7, "status": "cancelled"});
        let receipt = write(&pool, owner(), Some(PackageEnforcementMode::Enforced), true, Some(default_ports()), kind, "key-m4-0001").await.unwrap();
        assert_eq!(receipt.id, "appt-1");
        assert_eq!(receipt.version, 8);
        assert_eq!(receipt.status, "cancelled");
        let row = sqlx::query("SELECT status,version FROM calendar_appointments WHERE id='appt-1'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(row.try_get::<String, _>("status").unwrap(), "cancelled");
        assert_eq!(row.try_get::<i32, _>("version").unwrap(), 8);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_assertions WHERE command_id='calendar-purchase:key-m4-0001'").await, 0);
    })
    .await;
}

#[tokio::test]
async fn m5_invited_authority_denial() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        let stranger = actor("stranger-1", "asg-stranger", &["people.manage"]);
        let kind = json!({"action": "appointment.respond", "id": "appt-1", "response": "accepted"});
        let error = write(
            &pool,
            stranger,
            Some(PackageEnforcementMode::Enforced),
            true,
            Some(default_ports()),
            kind,
            "key-m5-0001",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "INVITATION_UNAVAILABLE");
        let row = sqlx::query("SELECT status,version FROM calendar_appointments WHERE id='appt-1'")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(row.try_get::<String, _>("status").unwrap(), "scheduled");
        assert_eq!(row.try_get::<i32, _>("version").unwrap(), 7);
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM command_receipts WHERE command_id='key-m5-0001'"
            )
            .await,
            0
        );
    })
    .await;
}

#[tokio::test]
async fn m6_stale_scope_is_authority_changed() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        exec(&pool, "UPDATE assignments SET revoked_at=1500 WHERE id='asg-actor'").await;
        let kind = json!({"action": "appointment.status", "id": "appt-1", "expectedVersion": 7, "status": "cancelled"});
        let error = write(&pool, owner(), Some(PackageEnforcementMode::Enforced), true, Some(default_ports()), kind, "key-m6-0001").await.unwrap_err();
        assert_eq!(error.code, "CALENDAR_AUTHORITY_CHANGED");
        let row = sqlx::query("SELECT status,version FROM calendar_appointments WHERE id='appt-1'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(row.try_get::<String, _>("status").unwrap(), "scheduled");
        assert_eq!(row.try_get::<i32, _>("version").unwrap(), 7);
    })
    .await;
}

#[tokio::test]
async fn x1_disabled_plain_without_grants() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        exec(
            &pool,
            "DELETE FROM company_package_grants WHERE company_id='co-1'",
        )
        .await;
        let receipt = write(
            &pool,
            owner(),
            Some(PackageEnforcementMode::Disabled),
            false,
            Some(default_ports()),
            plan_json("task-1", 3, "assignee-1"),
            "key-x1-0001",
        )
        .await
        .unwrap();
        assert_eq!(receipt.version, 4);
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM command_assertions WHERE command_id LIKE '%key-x1-0001'"
            )
            .await,
            0
        );
    })
    .await;
}

#[tokio::test]
async fn x2_shadow_pass_through_without_grants() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        exec(&pool, "DELETE FROM company_package_grants WHERE company_id='co-1'").await;
        let receipt = write(&pool, owner(), Some(PackageEnforcementMode::Shadow), true, Some(default_ports()), plan_json("task-1", 3, "assignee-1"), "key-x2-0001").await.unwrap();
        assert_eq!(receipt.version, 4);
        assert_eq!(task_state(&pool, "task-1").await.1, 4);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_assertions WHERE command_id='people-preparation-purchase:key-x2-0001'").await, 0);
    })
    .await;
}

#[tokio::test]
async fn x3_task_reschedule_plain_without_holding() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        exec(&pool, "DELETE FROM company_package_grants WHERE company_id='co-1'").await;
        let kind = json!({"action": "task.reschedule", "id": "task-1", "expectedVersion": 3, "dueDate": "2026-03-01"});
        let receipt = write(&pool, owner(), Some(PackageEnforcementMode::Enforced), false, Some(default_ports()), kind, "key-x3-0001").await.unwrap();
        assert_eq!(receipt.version, 4);
        let state = task_state(&pool, "task-1").await;
        assert_eq!(state.1, 4);
        assert_eq!(state.2.as_deref(), Some("2026-03-01"));
    })
    .await;
}

async fn seed_transit_layer(pool: &DatabasePool) {
    exec(pool, "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES('br-1','branch','br-1','Warehouse 1','co-1','co-1',NULL,'active',1),('br-2','branch','br-2','Warehouse 2','co-1','co-1',NULL,'active',1)").await;
    exec(pool, "INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES('ch-1','co-1','Chart','THB','owner-1',0,0)").await;
    exec(pool, "INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,created_at,updated_at) VALUES('acc-1','ch-1','co-1','100','Cash','asset',0,0)").await;
    exec(pool, "INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES('wh-1','co-1','br-1','W1','Warehouse','active',1),('wh-2','co-1','br-2','W2','Remote','active',1)").await;
    exec(pool, "INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) VALUES('co-1','ch-1','THB','acc-1','acc-1','acc-1','acc-1','acc-1','acc-1','acc-1','acc-1','acc-1')").await;
    exec(pool, "INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version) VALUES('prod-1','co-1','SKU-1','Widget','each',100,0,'active',1)").await;
    exec(pool, "INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,total_value_minor,created_by,prepared_by,created_at,updated_at,delivery_mode) VALUES('tfr-1','co-1','wh-1','wh-2','br-1','br-2',1,1,'T-1','2026-09-02','Restock',0,'owner-1','owner-1',1,1,'transit')").await;
    exec(pool, "INSERT INTO inventory_transit(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,transfer_id,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,created_at,updated_at) VALUES('tr-g15b','co-1','wh-1','wh-2','br-1','br-2','tfr-1','2026-09-04','THB','ch-1','acc-1','owner-1','owner-1',1,1)").await;
    exec(pool, "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) SELECT v.company_id,v.role_id,r.published_revision+1,v.permissions_json||'[\"inventory.read\"]'::jsonb,v.grantable_json,v.scopes_json,'fixture',0 FROM iam_role_revisions v JOIN iam_roles r ON r.company_id=v.company_id AND r.id=v.role_id AND r.published_revision=v.revision WHERE r.company_id='*' AND r.id='hr_admin'").await;
    exec(pool, "UPDATE iam_roles SET published_revision=(SELECT MAX(revision) FROM iam_role_revisions WHERE company_id='*' AND role_id='hr_admin') WHERE company_id='*' AND id='hr_admin'").await;
}

async fn calendar_transit_items(pool: &DatabasePool) -> Vec<Value> {
    let transit_actor = actor("owner-1", "asg-actor", &["inventory.read", "people.manage"]);
    let backend = CalendarBackend::new(
        pool.clone(),
        Arc::new(FixedActors {
            actor: transit_actor,
        }),
        Arc::new(FixedClock(NOW)),
    )
    .with_purchase_holding(HoldingId::new("holding-1").unwrap())
    .with_enforcement_mode(PackageEnforcementMode::Enforced);
    let headers = HeaderMap::new();
    let reply = backend
        .read(CalendarHttpReadRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers: &headers,
            kind: CalendarReadKind::Data(Box::new(CalendarQueryInput {
                date: Some("2026-09-04".to_owned()),
                view: "day".to_owned(),
                hierarchy: String::new(),
                mode: Some("team".to_owned()),
                preset: None,
                person: None,
                node: None,
                search: String::new(),
                layers: vec!["stock_transit".to_owned()],
                timezone: "Asia/Bangkok".to_owned(),
                cursor: 0,
                limit: 50,
            })),
        })
        .await
        .unwrap();
    let CalendarHttpReadReply::Data(value) = reply else {
        panic!("expected a calendar data reply");
    };
    value["items"].as_array().cloned().unwrap_or_default()
}

#[tokio::test]
async fn g15b_calendar_transit_layer_grant_matrix() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        seed_transit_layer(&pool).await;
        assert!(calendar_transit_items(&pool).await.is_empty());
        insert_grant(&pool, "supply", "active").await;
        flip_grant_draining(&pool, "supply").await;
        let items = calendar_transit_items(&pool).await;
        assert!(
            items
                .iter()
                .any(|item| item["sourceId"] == json!("tr-g15b")
                    && item["source"] == json!("stock_transit"))
        );
    })
    .await;
}

//! Native PMS day-close commands over real migrated PostgreSQL. These are
//! owner command receipts, not browser acceptance or HTTP evidence.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey};
use erpx_pms_server::public::night_audit::{
    MAX_NIGHT_JOBS, MAX_STAYS, PgPmsNightAuditRepository, PmsBoardFuture, PmsNightAuditActor,
    PmsNightAuditCommand, PmsNightAuditGuardPort, PmsNightAuditJob, PmsNightAuditOperation,
    PmsNightAuditRepository,
    PmsNightAuditResult, PmsNightAuditSettlement, PmsNightControlScope, PmsNightDayControlFacts,
    PmsNightSetupFacts, PmsNightSetupScope, lock_night_audit_sources,
    mark_night_audit_job_blocked_for_company, night_audit_request_hash, pms_night_audit,
    pms_night_audit_step, read_night_audit_jobs, read_night_audit_jobs_for_company,
    run_night_audit_job,
};
use erpx_pms_server::public::room_board::PmsBoardActor;
use serde_json::{Value, json};
use sqlx::Row;

async fn migrate(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let migrations = load_migrations(&root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
}

async fn serializable(pool: &DatabasePool) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx
}

fn config() -> String {
    let mut accounts = serde_json::Map::new();
    for kind in [
        "cash",
        "bank",
        "edc",
        "receivable",
        "advance",
        "deposit",
        "revenue",
        "service",
        "tax",
        "prepaidTax",
        "inventory",
        "consumption",
        "commission",
        "cashDifference",
    ] {
        accounts.insert(kind.to_owned(), json!(format!("account-{kind}")));
    }
    json!({
        "country": "TH",
        "currency": "THB",
        "minorUnit": 2,
        "timezone": "Asia/Bangkok",
        "checkIn": "14:00",
        "checkOut": "12:00",
        "cancellationPolicy": "",
        "chartId": "chart",
        "accounts": accounts,
        "taxBps": 700,
        "serviceBps": 1000,
        "taxInclusive": false,
        "advanceTax": true,
        "preparedBy": "maker",
        "approvedBy": "reviewer",
        "revision": 1
    })
    .to_string()
}

async fn property(pool: &DatabasePool, id: &str, company: &str, branch: &str, state: &str) {
    sqlx::query(
        "INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES($1,$2,$3,$4,'2026-11-04',$5,$6,1,'maker',1)",
    )
    .bind(id)
    .bind(company)
    .bind(branch)
    .bind(format!("Hotel {id}"))
    .bind(state)
    .bind(config())
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn record(
    pool: &DatabasePool,
    property_id: &str,
    id: &str,
    kind: &str,
    data: serde_json::Value,
) {
    sqlx::query(
        "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES($1,$2,$3,$4,1,1)",
    )
    .bind(id)
    .bind(property_id)
    .bind(kind)
    .bind(data.to_string())
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_ready(pool: &DatabasePool, property_id: &str) {
    record(
        pool,
        property_id,
        &format!("{property_id}-type-1"),
        "room_type",
        json!({"name":"Deluxe","capacity":2,"amenities":""}),
    )
    .await;
    record(
        pool,
        property_id,
        &format!("{property_id}-room-a"),
        "room",
        json!({
            "number": "101", "typeId": format!("{property_id}-type-1"), "building": "Main",
            "floor": "1", "active": true, "cleanliness": "clean", "cleaningCycle": 0,
            "dnd": false
        }),
    )
    .await;
    record(
        pool,
        property_id,
        &format!("{property_id}-rate-1"),
        "rate",
        json!({
            "name": "Flexible", "typeId": format!("{property_id}-type-1"),
            "from": "2026-01-01", "to": "2027-12-31", "price": 100, "extraAdult": 0,
            "includedGuests": 2, "minNights": 1, "maxNights": 30, "stopSell": false,
            "closedArrival": false, "closedDeparture": false, "market": "public",
            "partyId": "", "active": true
        }),
    )
    .await;
}

async fn seed(pool: &DatabasePool) {
    migrate(pool).await;
    property(pool, "property-1", "company", "north", "open").await;
    property(
        pool,
        "property-closing",
        "company",
        "closingplace",
        "closing",
    )
    .await;
    property(pool, "property-foreign", "other", "north", "open").await;
    property(pool, "property-setup", "company", "setup", "setup").await;
    seed_ready(pool, "property-1").await;
    seed_ready(pool, "property-closing").await;
    seed_ready(pool, "property-setup").await;
}

async fn seed_job(
    pool: &DatabasePool,
    id: &str,
    property_id: &str,
    company: &str,
    business_date: &str,
    updated_at: i64,
) {
    record(
        pool,
        property_id,
        id,
        "night",
        json!({
            "date": business_date, "state": "pending", "initiatedBy": "night-auditor",
            "message": ""
        }),
    )
    .await;
    sqlx::query(
        "INSERT INTO pms_jobs(id,property_id,business_date,state,actor_json,updated_at) \
         VALUES($1,$2,$3,'pending',$4,$5)",
    )
    .bind(id)
    .bind(property_id)
    .bind(business_date)
    .bind(json!({"companyId": company, "userId": "night-auditor"}).to_string())
    .bind(updated_at)
    .execute(pool.raw())
    .await
    .unwrap();
}

fn actor_with(company: &str, branch: &str, permissions: &[&str]) -> PmsNightAuditActor {
    PmsNightAuditActor {
        board: PmsBoardActor {
            user_id: "night-auditor".into(),
            company_id: company.into(),
            branch_id: Some(branch.into()),
            department_id: None,
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            modules: vec!["pms".into()],
            expires_at: 9_007_199_254_740_991,
        },
        assignment_id: "assignment-1".into(),
        role: "pms_night_auditor".into(),
        revision: 1,
        assignment_version: 1,
    }
}

fn actor() -> PmsNightAuditActor {
    actor_with(
        "company",
        "north",
        &["pms.read", "pms.audit", "pms.reports"],
    )
}

/// A company-wide Night Auditor. The retained scope allows a selected Company
/// without a branch area, which is how one auditor covers several hotels.
fn company_actor() -> PmsNightAuditActor {
    let mut actor = actor();
    actor.board.branch_id = None;
    actor
}

struct Guard {
    controls: PmsNightDayControlFacts,
    setup: PmsNightSetupFacts,
}

impl Guard {
    fn clear() -> Self {
        Self {
            controls: PmsNightDayControlFacts::default(),
            setup: PmsNightSetupFacts::default(),
        }
    }
}

impl PmsNightAuditGuardPort for Guard {
    type Error = BusinessError;
    fn day_controls<'a>(
        &'a mut self,
        _scope: &'a PmsNightControlScope,
        _now: i64,
    ) -> PmsBoardFuture<'a, PmsNightDayControlFacts, Self::Error> {
        let controls = self.controls;
        Box::pin(async move { Ok(controls) })
    }
    fn setup<'a>(
        &'a mut self,
        _scope: &'a PmsNightSetupScope,
        _now: i64,
    ) -> PmsBoardFuture<'a, PmsNightSetupFacts, Self::Error> {
        let setup = self.setup.clone();
        Box::pin(async move { Ok(setup) })
    }
}

fn start(property_id: &str, expected: i64) -> PmsNightAuditCommand {
    PmsNightAuditCommand {
        operation: PmsNightAuditOperation::Start,
        property_id: property_id.into(),
        expected_version: Some(expected),
        night_id: None,
        worker: false,
    }
}

fn resume(property_id: &str, night_id: &str, expected: i64) -> PmsNightAuditCommand {
    PmsNightAuditCommand {
        operation: PmsNightAuditOperation::Resume,
        property_id: property_id.into(),
        expected_version: Some(expected),
        night_id: Some(night_id.into()),
        worker: false,
    }
}

fn step(property_id: &str, night_id: &str) -> PmsNightAuditCommand {
    PmsNightAuditCommand {
        operation: PmsNightAuditOperation::Step,
        property_id: property_id.into(),
        expected_version: None,
        night_id: Some(night_id.into()),
        worker: true,
    }
}

async fn execute(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    key: &CommandKey,
    command: &PmsNightAuditCommand,
    now: i64,
    guard: &mut Guard,
) -> Result<PmsNightAuditResult, PgTransactionError<BusinessError>> {
    let actor = actor();
    let mut repository = PgPmsNightAuditRepository::new(&mut **tx);
    pms_night_audit(&actor, key, command, &mut repository, guard, now).await
}

async fn execute_company(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    key: &CommandKey,
    command: &PmsNightAuditCommand,
    now: i64,
    guard: &mut Guard,
) -> Result<PmsNightAuditResult, PgTransactionError<BusinessError>> {
    execute_as(tx, &company_actor(), key, command, now, guard).await
}

async fn execute_as(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    actor: &PmsNightAuditActor,
    key: &CommandKey,
    command: &PmsNightAuditCommand,
    now: i64,
    guard: &mut Guard,
) -> Result<PmsNightAuditResult, PgTransactionError<BusinessError>> {
    let mut repository = PgPmsNightAuditRepository::new(&mut **tx);
    pms_night_audit(actor, key, command, &mut repository, guard, now).await
}

async fn execute_step(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    actor: &PmsNightAuditActor,
    key: &CommandKey,
    command: &PmsNightAuditCommand,
    now: i64,
) -> Result<PmsNightAuditResult, PgTransactionError<BusinessError>> {
    let mut repository = PgPmsNightAuditRepository::new(&mut **tx);
    pms_night_audit_step(actor, key, command, &mut repository, now).await
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(error) => panic!("unexpected persistence error: {error}"),
    }
}

fn persistence(error: PgTransactionError<BusinessError>) -> String {
    match error {
        PgTransactionError::Persistence(error) => error.code.to_owned(),
        PgTransactionError::Business(error) => panic!("unexpected business error: {error:?}"),
    }
}

async fn json_value(tx: &mut sqlx::Transaction<'static, sqlx::Postgres>, id: &str) -> Value {
    let raw: String = sqlx::query_scalar("SELECT data_json FROM pms_records WHERE id=$1")
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .unwrap();
    serde_json::from_str(&raw).unwrap()
}

async fn property_row(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    id: &str,
) -> (String, String, i64) {
    let row = sqlx::query("SELECT state,business_date,version FROM pms_properties WHERE id=$1")
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .unwrap();
    (
        row.get("state"),
        row.get("business_date"),
        row.get("version"),
    )
}

async fn job_row(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    id: &str,
) -> Option<(String, String, String)> {
    let row =
        sqlx::query("SELECT state,business_date,actor_json,error_code FROM pms_jobs WHERE id=$1")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .unwrap()?;
    Some((
        row.get("state"),
        row.get("business_date"),
        row.get::<Option<String>, _>("error_code")
            .unwrap_or_default(),
    ))
}

async fn count(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    sql: &'static str,
    id: &str,
) -> i64 {
    sqlx::query_scalar(sql)
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .unwrap()
}

#[tokio::test]
async fn start_persists_the_night_closing_property_and_job_then_replays() {
    fixture::with_database(4, |holding| async move {
        seed(&holding).await;
        let key = CommandKey::new("night-start-0001").unwrap();
        let command = start("property-1", 1);
        let mut guard = Guard::clear();
        let mut tx = serializable(&holding).await;
        lock_night_audit_sources(&mut tx).await.unwrap();
        let result = execute(&mut tx, &key, &command, 5_000, &mut guard)
            .await
            .unwrap();
        assert_eq!(result.property_id, "property-1");
        assert_eq!(result.version, 2);
        assert!(result.id.starts_with("pms-night-"));
        let night = json_value(&mut tx, &result.id).await;
        assert_eq!(night["date"], "2026-11-04");
        assert_eq!(night["state"], "pending");
        assert_eq!(night["initiatedBy"], "night-auditor");
        assert_eq!(night["message"], "");
        assert_eq!(
            property_row(&mut tx, "property-1").await,
            ("closing".to_owned(), "2026-11-04".to_owned(), 2)
        );
        let (state, business_date, error) = job_row(&mut tx, &result.id).await.unwrap();
        assert_eq!(state, "pending");
        assert_eq!(business_date, "2026-11-04");
        assert_eq!(error, "");
        let actor_json: String = sqlx::query_scalar("SELECT actor_json FROM pms_jobs WHERE id=$1")
            .bind(&result.id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        let authority: Value = serde_json::from_str(&actor_json).unwrap();
        assert_eq!(authority["userId"], "night-auditor");
        assert_eq!(authority["companyId"], "company");
        assert_eq!(authority["assignmentId"], "assignment-1");

        let receipt = sqlx::query(
            "SELECT operation,actor_id,request_hash,record_id \
             FROM command_receipts WHERE command_id=$1",
        )
        .bind(key.as_str())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(receipt.get::<String, _>("operation"), "pms.night.start");
        assert_eq!(receipt.get::<String, _>("actor_id"), "night-auditor");
        assert_eq!(receipt.get::<String, _>("record_id"), "property-1");
        assert_eq!(
            receipt.get::<String, _>("request_hash"),
            night_audit_request_hash(&actor(), &command).unwrap()
        );

        let audit = sqlx::query(
            "SELECT action,record_type,record_id,record_version \
             FROM audit_events WHERE command_id=$1",
        )
        .bind(key.as_str())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(audit.get::<String, _>("action"), "pms.night.start");
        assert_eq!(audit.get::<String, _>("record_type"), "night");
        assert_eq!(audit.get::<String, _>("record_id"), result.id);
        assert_eq!(audit.get::<i64, _>("record_version"), 2);

        let outbox = sqlx::query(
            "SELECT event_type,aggregate_type,aggregate_id,aggregate_version,payload_json \
             FROM outbox_events WHERE command_id=$1",
        )
        .bind(key.as_str())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(outbox.get::<String, _>("event_type"), "pms.night.start");
        assert_eq!(outbox.get::<String, _>("aggregate_type"), "night");
        assert_eq!(outbox.get::<String, _>("aggregate_id"), result.id);
        assert_eq!(outbox.get::<i64, _>("aggregate_version"), 2);
        let payload: Value =
            serde_json::from_str(&outbox.get::<String, _>("payload_json")).unwrap();
        assert_eq!(payload["businessDate"], "2026-11-04");
        assert_eq!(payload["state"], "pending");
        tx.commit().await.unwrap();

        let mut replay_tx = serializable(&holding).await;
        lock_night_audit_sources(&mut replay_tx).await.unwrap();
        let replayed = execute(&mut replay_tx, &key, &command, 9_000, &mut guard)
            .await
            .unwrap();
        assert_eq!(replayed, result);
        for sql in [
            "SELECT count(*) FROM command_receipts WHERE command_id=$1",
            "SELECT count(*) FROM audit_events WHERE command_id=$1",
            "SELECT count(*) FROM outbox_events WHERE command_id=$1",
        ] {
            assert_eq!(count(&mut replay_tx, sql, key.as_str()).await, 1, "{sql}");
        }
        let conflicting = start("property-1", 2);
        assert_eq!(
            business(
                execute(&mut replay_tx, &key, &conflicting, 9_001, &mut guard)
                    .await
                    .unwrap_err()
            )
            .code,
            "IDEMPOTENCY_CONFLICT"
        );
        let other_operation = resume("property-1", &result.id, 2);
        assert_eq!(
            business(
                execute(&mut replay_tx, &key, &other_operation, 9_002, &mut guard)
                    .await
                    .unwrap_err()
            )
            .code,
            "IDEMPOTENCY_CONFLICT"
        );
        replay_tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn start_reports_guards_and_writes_nothing_when_blocked() {
    fixture::with_database(4, |holding| async move {
        seed(&holding).await;
        let mut tx = serializable(&holding).await;
        lock_night_audit_sources(&mut tx).await.unwrap();

        let mut blocked = Guard::clear();
        blocked.controls = PmsNightDayControlFacts {
            open_shifts: 2,
            ..PmsNightDayControlFacts::default()
        };
        assert_eq!(
            business(
                execute(
                    &mut tx,
                    &CommandKey::new("night-start-controls").unwrap(),
                    &start("property-1", 1),
                    5_000,
                    &mut blocked
                )
                .await
                .unwrap_err()
            )
            .code,
            "PMS_DAY_RECONCILIATION_BLOCKED"
        );

        let mut setup = Guard::clear();
        setup.setup = PmsNightSetupFacts {
            chart_valid: false,
            ..PmsNightSetupFacts::default()
        };
        assert_eq!(
            business(
                execute(
                    &mut tx,
                    &CommandKey::new("night-start-setup").unwrap(),
                    &start("property-1", 1),
                    5_000,
                    &mut setup
                )
                .await
                .unwrap_err()
            )
            .code,
            "PMS_CHART_INVALID"
        );

        // A setup-state hotel never starts a day close.
        assert_eq!(
            business(
                execute_company(
                    &mut tx,
                    &CommandKey::new("night-start-setup-state").unwrap(),
                    &start("property-setup", 1),
                    5_000,
                    &mut Guard::clear()
                )
                .await
                .unwrap_err()
            )
            .code,
            "PMS_SETUP_REQUIRED"
        );

        // A hotel that is already closing cannot start a second close.
        assert_eq!(
            business(
                execute_company(
                    &mut tx,
                    &CommandKey::new("night-start-closing").unwrap(),
                    &start("property-closing", 1),
                    5_000,
                    &mut Guard::clear()
                )
                .await
                .unwrap_err()
            )
            .code,
            "PMS_DAY_CLOSING"
        );

        // A stale property version is a conflict, never a second write.
        assert_eq!(
            business(
                execute(
                    &mut tx,
                    &CommandKey::new("night-start-stale").unwrap(),
                    &start("property-1", 7),
                    5_000,
                    &mut Guard::clear()
                )
                .await
                .unwrap_err()
            )
            .code,
            "PMS_VERSION_CONFLICT"
        );

        // A foreign company cannot read the hotel at all.
        assert_eq!(
            business(
                execute_as(
                    &mut tx,
                    &actor_with("other", "north", &["pms.read", "pms.audit"]),
                    &CommandKey::new("night-start-foreign").unwrap(),
                    &start("property-1", 1),
                    5_000,
                    &mut Guard::clear()
                )
                .await
                .unwrap_err()
            )
            .code,
            "PMS_NOT_FOUND"
        );

        // Missing audit permission follows the retained permission gate.
        assert_eq!(
            business(
                execute_as(
                    &mut tx,
                    &actor_with("company", "north", &["pms.read"]),
                    &CommandKey::new("night-start-permission").unwrap(),
                    &start("property-1", 1),
                    5_000,
                    &mut Guard::clear()
                )
                .await
                .unwrap_err()
            )
            .code,
            "PERMISSION_REQUIRED"
        );

        // The user entry point refuses the worker-only step.
        assert_eq!(
            business(
                execute(
                    &mut tx,
                    &CommandKey::new("night-step-user").unwrap(),
                    &PmsNightAuditCommand {
                        worker: false,
                        expected_version: Some(1),
                        ..step("property-1", "night-missing")
                    },
                    5_000,
                    &mut Guard::clear()
                )
                .await
                .unwrap_err()
            )
            .code,
            "PMS_WORKER_ONLY"
        );

        // Every refused command rolled back: no record, job, receipt or audit.
        let records: i64 =
            sqlx::query_scalar("SELECT count(*) FROM pms_records WHERE kind='night'")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(records, 0);
        let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM pms_jobs")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(jobs, 0);
        let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM command_receipts")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(receipts, 0);
        assert_eq!(
            property_row(&mut tx, "property-1").await,
            ("open".to_owned(), "2026-11-04".to_owned(), 1)
        );
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn resume_requeues_a_blocked_job_and_refuses_a_closed_day() {
    fixture::with_database(4, |holding| async move {
        seed(&holding).await;
        record(
            &holding,
            "property-closing",
            "night-blocked",
            "night",
            json!({
                "date": "2026-11-04", "state": "blocked", "initiatedBy": "night-auditor",
                "message": "PMS_JOB_FAILED"
            }),
        )
        .await;
        sqlx::query(
            "INSERT INTO pms_jobs(id,property_id,business_date,state,actor_json,error_code,updated_at) \
             VALUES('night-blocked','property-closing','2026-11-04','blocked','{}','PMS_JOB_FAILED',1)",
        )
        .execute(holding.raw())
        .await
        .unwrap();

        let key = CommandKey::new("night-resume-0001").unwrap();
        let command = resume("property-closing", "night-blocked", 1);
        let mut tx = serializable(&holding).await;
        lock_night_audit_sources(&mut tx).await.unwrap();
        let result = execute_company(&mut tx, &key, &command, 5_000, &mut Guard::clear())
            .await
            .unwrap();
        assert_eq!(result.id, "night-blocked");
        assert_eq!(result.version, 2);
        let night = json_value(&mut tx, "night-blocked").await;
        assert_eq!(night["state"], "pending");
        assert_eq!(night["message"], "");
        assert_eq!(night["initiatedBy"], "night-auditor");
        assert_eq!(
            property_row(&mut tx, "property-closing").await,
            ("closing".to_owned(), "2026-11-04".to_owned(), 2)
        );
        let (state, _, error) = job_row(&mut tx, "night-blocked").await.unwrap();
        assert_eq!(state, "pending");
        assert_eq!(error, "");
        let audit: String = sqlx::query_scalar(
            "SELECT action FROM audit_events WHERE command_id=$1",
        )
        .bind(key.as_str())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(audit, "pms.night.resume");

        // A completed job cannot be resumed.
        assert_eq!(
            business(
                execute_company(
                    &mut tx,
                    &CommandKey::new("night-resume-closed").unwrap(),
                    &resume("property-closing", "night-closed", 2),
                    5_000,
                    &mut Guard::clear()
                )
                .await
                .unwrap_err()
            )
            .code,
            "PMS_RECORD_NOT_FOUND"
        );
        tx.rollback().await.unwrap();

        record(
            &holding,
            "property-closing",
            "night-closed",
            "night",
            json!({
                "date": "2026-11-04", "state": "completed", "initiatedBy": "night-auditor",
                "message": "", "completedAt": 1
            }),
        )
        .await;
        let mut closed_tx = serializable(&holding).await;
        lock_night_audit_sources(&mut closed_tx).await.unwrap();
        assert_eq!(
            business(
                execute_company(
                    &mut closed_tx,
                    &CommandKey::new("night-resume-completed").unwrap(),
                    &resume("property-closing", "night-closed", 1),
                    5_000,
                    &mut Guard::clear()
                )
                .await
                .unwrap_err()
            )
            .code,
            "PMS_NIGHT_CLOSED"
        );
        closed_tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn step_fails_closed_without_the_posting_port_and_blocks_the_job() {
    fixture::with_database(4, |holding| async move {
        seed(&holding).await;
        record(
            &holding,
            "property-closing",
            "night-pending",
            "night",
            json!({
                "date": "2026-11-04", "state": "pending", "initiatedBy": "night-auditor",
                "message": ""
            }),
        )
        .await;
        record(
            &holding,
            "property-closing",
            "stay-inhouse",
            "stay",
            json!({
                "reservationId": "reservation-1", "guestId": "guest-1",
                "typeId": "property-closing-type-1", "rateId": "property-closing-rate-1",
                "roomId": "property-closing-room-a", "arrival": "2026-11-03",
                "departure": "2026-11-06", "adults": 2, "state": "in_house",
                "guestAccountId": "account-1", "prices": [], "segments": []
            }),
        )
        .await;
        sqlx::query(
            "INSERT INTO pms_jobs(id,property_id,business_date,state,actor_json,updated_at) \
             VALUES('night-pending','property-closing','2026-11-04','pending',$1,1)",
        )
        .bind(json!({"companyId": "company", "userId": "night-auditor"}).to_string())
        .execute(holding.raw())
        .await
        .unwrap();

        let mut tx = serializable(&holding).await;
        lock_night_audit_sources(&mut tx).await.unwrap();
        let error = execute_step(
            &mut tx,
            &company_actor(),
            &CommandKey::new("night-step-unposted").unwrap(),
            &step("property-closing", "night-pending"),
            5_000,
        )
        .await
        .unwrap_err();
        assert_eq!(business(error).code, "PMS_NIGHT_POSTING_PORT_REQUIRED");
        assert_eq!(
            property_row(&mut tx, "property-closing").await,
            ("closing".to_owned(), "2026-11-04".to_owned(), 1)
        );
        tx.rollback().await.unwrap();

        // The durable worker records the failure exactly like the retained
        // `drainPms`: the job and its night record are marked blocked.
        let unit = PgUnitOfWork::new(holding.clone());
        let mut read = holding.raw().acquire().await.unwrap();
        let jobs = read_night_audit_jobs(&mut read, Some("property-closing"), None)
            .await
            .unwrap();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].id, "night-pending");
        drop(read);
        let settlement = run_night_audit_job(
            &unit,
            &jobs[0],
            &company_actor(),
            &CommandKey::new("night-step-worker-0001").unwrap(),
            5_000,
        )
        .await
        .unwrap();
        match settlement {
            PmsNightAuditSettlement::Blocked { code } => {
                assert_eq!(code, "PMS_NIGHT_POSTING_PORT_REQUIRED");
            }
            other => panic!("unexpected settlement: {other:?}"),
        }
        let mut tx = serializable(&holding).await;
        let (state, _, error) = job_row(&mut tx, "night-pending").await.unwrap();
        assert_eq!(state, "blocked");
        assert_eq!(error, "PMS_NIGHT_POSTING_PORT_REQUIRED");
        let night = json_value(&mut tx, "night-pending").await;
        assert_eq!(night["state"], "blocked");
        assert_eq!(night["message"], "PMS_NIGHT_POSTING_PORT_REQUIRED");
        assert_eq!(
            property_row(&mut tx, "property-closing").await,
            ("closing".to_owned(), "2026-11-04".to_owned(), 1)
        );

        // The blocked job is no longer selected, and a resume clears it.
        let mut read = holding.raw().acquire().await.unwrap();
        let jobs = read_night_audit_jobs(&mut read, Some("property-closing"), None)
            .await
            .unwrap();
        assert!(jobs.is_empty());
        drop(read);
        tx.rollback().await.unwrap();

        let mut resume_tx = serializable(&holding).await;
        lock_night_audit_sources(&mut resume_tx).await.unwrap();
        execute_company(
            &mut resume_tx,
            &CommandKey::new("night-resume-after-block").unwrap(),
            &resume("property-closing", "night-pending", 1),
            6_000,
            &mut Guard::clear(),
        )
        .await
        .unwrap();
        let (state, _, error) = job_row(&mut resume_tx, "night-pending").await.unwrap();
        assert_eq!(state, "pending");
        assert_eq!(error, "");
        resume_tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn step_completes_the_day_and_advances_the_business_date() {
    fixture::with_database(4, |holding| async move {
        seed(&holding).await;
        record(
            &holding,
            "property-closing",
            "night-pending",
            "night",
            json!({
                "date": "2026-11-04", "state": "pending", "initiatedBy": "night-auditor",
                "message": ""
            }),
        )
        .await;
        record(
            &holding,
            "property-closing",
            "stay-inhouse",
            "stay",
            json!({
                "reservationId": "reservation-1", "guestId": "guest-1",
                "typeId": "property-closing-type-1", "rateId": "property-closing-rate-1",
                "roomId": "property-closing-room-a", "arrival": "2026-11-03",
                "departure": "2026-11-06", "adults": 2, "state": "in_house",
                "guestAccountId": "account-1", "prices": [], "segments": []
            }),
        )
        .await;
        record(
            &holding,
            "property-closing",
            "entry-night",
            "entry",
            json!({
                "guestAccountId": "account-1", "stayId": "stay-inhouse",
                "date": "2026-11-04", "kind": "charge", "description": "Room charge",
                "net": 100, "service": 0, "tax": 0, "total": 100, "method": "",
                "reference": "", "sourceKey": "night:stay-inhouse:2026-11-04",
                "originalId": "", "shiftId": "", "actorId": "night-auditor", "at": 1
            }),
        )
        .await;
        record(
            &holding,
            "property-closing",
            "block-group-due",
            "block",
            json!({
                "name": "Allotment", "typeId": "property-closing-type-1", "roomId": "",
                "from": "2026-11-20", "to": "2026-11-22", "quantity": 1,
                "releaseDate": "2026-11-05", "state": "active", "kind": "group",
                "pickedStayIds": []
            }),
        )
        .await;
        sqlx::query(
            "INSERT INTO pms_jobs(id,property_id,business_date,state,actor_json,updated_at) \
             VALUES('night-pending','property-closing','2026-11-04','pending',$1,1)",
        )
        .bind(json!({"companyId": "company", "userId": "night-auditor"}).to_string())
        .execute(holding.raw())
        .await
        .unwrap();

        let key = CommandKey::new("night-step-0001").unwrap();
        let command = step("property-closing", "night-pending");
        let mut tx = serializable(&holding).await;
        lock_night_audit_sources(&mut tx).await.unwrap();
        let result = execute_step(&mut tx, &company_actor(), &key, &command, 5_000)
            .await
            .unwrap();
        assert_eq!(result.id, "night-pending");
        assert_eq!(result.version, 2);
        let night = json_value(&mut tx, "night-pending").await;
        assert_eq!(night["state"], "completed");
        assert_eq!(night["completedAt"], 5_000);
        assert_eq!(night["roomMetrics"]["capacity"], 1);
        assert_eq!(night["roomMetrics"]["sold"], 1);
        assert_eq!(
            property_row(&mut tx, "property-closing").await,
            ("open".to_owned(), "2026-11-05".to_owned(), 2)
        );
        let (state, _, _) = job_row(&mut tx, "night-pending").await.unwrap();
        assert_eq!(state, "completed");
        let tasks: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pms_records WHERE kind='task' AND property_id='property-closing'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(tasks, 1);
        let task = sqlx::query(
            "SELECT id,data_json FROM pms_records WHERE kind='task' AND property_id='property-closing'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let task_data: Value = serde_json::from_str(&task.get::<String, _>("data_json")).unwrap();
        assert_eq!(task_data["type"], "stayover");
        assert_eq!(task_data["date"], "2026-11-05");
        assert_eq!(task_data["stayId"], "stay-inhouse");
        assert_eq!(task_data["roomId"], "property-closing-room-a");
        let block = json_value(&mut tx, "block-group-due").await;
        assert_eq!(block["state"], "released");
        let audit: String =
            sqlx::query_scalar("SELECT action FROM audit_events WHERE command_id=$1")
                .bind(key.as_str())
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(audit, "pms.night.step");
        let outbox: String = sqlx::query_scalar(
            "SELECT payload_json FROM outbox_events WHERE command_id=$1",
        )
        .bind(key.as_str())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let payload: Value = serde_json::from_str(&outbox).unwrap();
        assert_eq!(payload["businessDate"], "2026-11-05");
        assert_eq!(payload["state"], "completed");
        assert_eq!(payload["roomMetrics"]["capacity"], 1);
        tx.commit().await.unwrap();

        let mut replay_tx = serializable(&holding).await;
        lock_night_audit_sources(&mut replay_tx).await.unwrap();
        let replayed = execute_step(&mut replay_tx, &company_actor(), &key, &command, 9_000)
            .await
            .unwrap();
        assert_eq!(replayed, result);
        let nights: i64 = sqlx::query_scalar("SELECT count(*) FROM pms_records WHERE kind='night'")
            .fetch_one(&mut *replay_tx)
            .await
            .unwrap();
        assert_eq!(nights, 1);
        replay_tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn step_is_worker_only_and_scoped() {
    fixture::with_database(4, |holding| async move {
        seed(&holding).await;
        record(
            &holding,
            "property-closing",
            "night-pending",
            "night",
            json!({
                "date": "2026-11-04", "state": "pending", "initiatedBy": "night-auditor",
                "message": ""
            }),
        )
        .await;
        let mut tx = serializable(&holding).await;
        lock_night_audit_sources(&mut tx).await.unwrap();

        // The step entry point accepts only the retained worker command.
        assert_eq!(
            business(
                execute_step(
                    &mut tx,
                    &actor(),
                    &CommandKey::new("night-step-user-entry").unwrap(),
                    &PmsNightAuditCommand {
                        worker: false,
                        ..step("property-closing", "night-pending")
                    },
                    5_000
                )
                .await
                .unwrap_err()
            )
            .code,
            "PMS_NIGHT_AUDIT_REQUEST_INVALID"
        );

        // A worker without the audit permission is refused.
        assert_eq!(
            business(
                execute_step(
                    &mut tx,
                    &actor_with("company", "closingplace", &["pms.read"]),
                    &CommandKey::new("night-step-permission").unwrap(),
                    &step("property-closing", "night-pending"),
                    5_000
                )
                .await
                .unwrap_err()
            )
            .code,
            "PERMISSION_REQUIRED"
        );

        // The worker is scoped to its Company and hotel.
        assert_eq!(
            business(
                execute_step(
                    &mut tx,
                    &actor_with("other", "north", &["pms.read", "pms.audit"]),
                    &CommandKey::new("night-step-foreign").unwrap(),
                    &step("property-closing", "night-pending"),
                    5_000
                )
                .await
                .unwrap_err()
            )
            .code,
            "PMS_NOT_FOUND"
        );

        // A branch-scoped worker cannot close another branch's hotel.
        assert_eq!(
            business(
                execute_step(
                    &mut tx,
                    &actor_with("company", "north", &["pms.read", "pms.audit"]),
                    &CommandKey::new("night-step-branch").unwrap(),
                    &step("property-closing", "night-pending"),
                    5_000
                )
                .await
                .unwrap_err()
            )
            .code,
            "PMS_NOT_FOUND"
        );

        // A missing night record fails closed before any write.
        assert_eq!(
            business(
                execute_step(
                    &mut tx,
                    &actor_with("company", "closingplace", &["pms.read", "pms.audit"]),
                    &CommandKey::new("night-step-missing").unwrap(),
                    &step("property-closing", "night-missing"),
                    5_000
                )
                .await
                .unwrap_err()
            )
            .code,
            "PMS_RECORD_NOT_FOUND"
        );
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn bounded_reads_reject_more_stays_than_the_command_can_hold() {
    fixture::with_database(4, |holding| async move {
        seed(&holding).await;
        property(&holding, "property-wide", "company", "wide", "open").await;
        seed_ready(&holding, "property-wide").await;
        sqlx::query(
            "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) \
             SELECT 'wide-stay-'||n,'property-wide','stay',jsonb_build_object( \
               'reservationId','r-'||n,'guestId','g-'||n,'typeId','property-wide-type-1', \
               'rateId','property-wide-rate-1','roomId','','arrival','2026-11-04', \
               'departure','2026-11-06','adults',1,'state','reserved', \
               'guestAccountId','a-'||n,'prices','[]'::jsonb,'segments','[]'::jsonb)::text,1,1 \
             FROM generate_series(1,$1::int) AS n",
        )
        .bind(MAX_STAYS as i32 + 1)
        .execute(holding.raw())
        .await
        .unwrap();
        let mut tx = serializable(&holding).await;
        lock_night_audit_sources(&mut tx).await.unwrap();
        assert_eq!(
            business(
                execute_company(
                    &mut tx,
                    &CommandKey::new("night-start-wide").unwrap(),
                    &start("property-wide", 1),
                    5_000,
                    &mut Guard::clear()
                )
                .await
                .unwrap_err()
            )
            .code,
            "PMS_NIGHT_AUDIT_READ_LIMIT"
        );
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn non_serializable_units_and_unlocked_replays_fail_closed() {
    fixture::with_database(4, |holding| async move {
        seed(&holding).await;
        // A plain read transaction is not the reviewed serializable unit.
        let mut tx = holding.raw().begin().await.unwrap();
        let mut repository = PgPmsNightAuditRepository::new(&mut tx);
        let error = repository
            .replay(
                &CommandKey::new("night-start-readonly").unwrap(),
                "hash",
                &start("property-1", 1),
            )
            .await
            .unwrap_err();
        assert_eq!(persistence(error), "PMS_NIGHT_AUDIT_SERIALIZABLE_REQUIRED");
        tx.rollback().await.unwrap();

        // An autocommit connection cannot own the PMS write unit.
        let mut connection = holding.raw().acquire().await.unwrap();
        assert_eq!(
            persistence(lock_night_audit_sources(&mut connection).await.unwrap_err()),
            "PMS_NIGHT_AUDIT_TRANSACTION_REQUIRED"
        );
        drop(connection);

        let _ = TransactionOptions::default();
    })
    .await;
}

#[tokio::test]
async fn read_night_audit_jobs_for_company_scopes_before_limit() {
    fixture::with_database(4, |holding| async move {
        seed(&holding).await;
        for n in 1..=MAX_NIGHT_JOBS {
            let date = format!("2026-11-0{n}");
            seed_job(
                &holding,
                &format!("foreign-night-{n}"),
                "property-foreign",
                "other",
                &date,
                n,
            )
            .await;
        }
        for n in 1..=MAX_NIGHT_JOBS + 1 {
            let date = format!("2026-11-0{n}");
            seed_job(
                &holding,
                &format!("own-night-{n}"),
                "property-1",
                "company",
                &date,
                MAX_NIGHT_JOBS + n,
            )
            .await;
        }
        let mut read = holding.raw().acquire().await.unwrap();
        let own = read_night_audit_jobs_for_company(&mut read, "company", None, None)
            .await
            .unwrap();
        assert_eq!(
            own.iter().map(|job| job.id.clone()).collect::<Vec<_>>(),
            (1..=MAX_NIGHT_JOBS)
                .map(|n| format!("own-night-{n}"))
                .collect::<Vec<_>>()
        );
        assert!(own.iter().all(|job| job.property_id == "property-1"));
        let foreign = read_night_audit_jobs_for_company(&mut read, "other", None, None)
            .await
            .unwrap();
        assert_eq!(foreign.len(), MAX_NIGHT_JOBS as usize);
        assert!(foreign
            .iter()
            .all(|job| job.property_id == "property-foreign"));
        assert!(
            read_night_audit_jobs_for_company(
                &mut read,
                "company",
                Some("property-foreign"),
                None,
            )
            .await
            .unwrap()
            .is_empty()
        );
        assert!(
            read_night_audit_jobs_for_company(
                &mut read,
                "company",
                None,
                Some("foreign-night-1"),
            )
            .await
            .unwrap()
            .is_empty()
        );
        let own_job = read_night_audit_jobs_for_company(
            &mut read,
            "company",
            Some("property-1"),
            Some("own-night-1"),
        )
        .await
        .unwrap();
        assert_eq!(own_job.len(), 1);
        assert_eq!(own_job[0].id, "own-night-1");
        assert_eq!(own_job[0].property_id, "property-1");
    })
    .await;
}

#[tokio::test]
async fn mark_night_audit_job_blocked_for_company_rejects_foreign_tenant() {
    fixture::with_database(4, |holding| async move {
        seed(&holding).await;
        seed_job(&holding, "night-own", "property-1", "company", "2026-11-04", 1).await;
        seed_job(&holding, "night-foreign", "property-foreign", "other", "2026-11-04", 2)
            .await;
        let mut connection = holding.raw().acquire().await.unwrap();
        assert!(
            !mark_night_audit_job_blocked_for_company(
                &mut connection,
                "other",
                "night-own",
                "PMS_FOREIGN_BLOCK",
                7_000,
            )
            .await
            .unwrap()
        );
        assert!(
            !mark_night_audit_job_blocked_for_company(
                &mut connection,
                "company",
                "night-foreign",
                "PMS_FOREIGN_BLOCK",
                7_000,
            )
            .await
            .unwrap()
        );
        assert!(
            !mark_night_audit_job_blocked_for_company(
                &mut connection,
                "company",
                "night-missing",
                "PMS_FOREIGN_BLOCK",
                7_000,
            )
            .await
            .unwrap()
        );
        drop(connection);
        let mut tx = serializable(&holding).await;
        for id in ["night-own", "night-foreign"] {
            let (state, _, error) = job_row(&mut tx, id).await.unwrap();
            assert_eq!(state, "pending", "{id}");
            assert_eq!(error, "", "{id}");
            let night = json_value(&mut tx, id).await;
            assert_eq!(night["state"], "pending", "{id}");
            assert_eq!(night["message"], "", "{id}");
            let version: i64 = sqlx::query_scalar("SELECT version FROM pms_records WHERE id=$1")
                .bind(id)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            assert_eq!(version, 1, "{id}");
        }
        tx.rollback().await.unwrap();
        let mut connection = holding.raw().acquire().await.unwrap();
        assert!(
            mark_night_audit_job_blocked_for_company(
                &mut connection,
                "company",
                "night-own",
                "PMS_NIGHT_POSTING_PORT_REQUIRED",
                7_001,
            )
            .await
            .unwrap()
        );
        drop(connection);
        let mut tx = serializable(&holding).await;
        let (state, _, error) = job_row(&mut tx, "night-own").await.unwrap();
        assert_eq!(state, "blocked");
        assert_eq!(error, "PMS_NIGHT_POSTING_PORT_REQUIRED");
        let night = json_value(&mut tx, "night-own").await;
        assert_eq!(night["state"], "blocked");
        assert_eq!(night["message"], "PMS_NIGHT_POSTING_PORT_REQUIRED");
        let version: i64 = sqlx::query_scalar("SELECT version FROM pms_records WHERE id=$1")
            .bind("night-own")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(version, 2);
        let (state, _, error) = job_row(&mut tx, "night-foreign").await.unwrap();
        assert_eq!(state, "pending");
        assert_eq!(error, "");
        tx.rollback().await.unwrap();
    })
    .await;
}

async fn priced_stay(
    pool: &DatabasePool,
    property_id: &str,
    stay_id: &str,
    account_id: &str,
) {
    record(
        pool,
        property_id,
        stay_id,
        "stay",
        json!({
            "reservationId": "reservation-1", "guestId": "guest-1",
            "typeId": format!("{property_id}-type-1"), "rateId": format!("{property_id}-rate-1"),
            "roomId": format!("{property_id}-room-a"), "arrival": "2026-11-03",
            "departure": "2026-11-06", "adults": 2, "state": "in_house",
            "guestAccountId": account_id,
            "prices": [{"date": "2026-11-04", "net": 200, "service": 20, "tax": 14, "total": 234}],
            "segments": []
        }),
    )
    .await;
}

async fn catchup_stay(
    pool: &DatabasePool,
    property_id: &str,
    stay_id: &str,
    account_id: &str,
) {
    record(
        pool,
        property_id,
        stay_id,
        "stay",
        json!({
            "reservationId": "reservation-1", "guestId": "guest-1",
            "typeId": format!("{property_id}-type-1"), "rateId": format!("{property_id}-rate-1"),
            "roomId": format!("{property_id}-room-a"), "arrival": "2026-11-02",
            "departure": "2026-11-06", "adults": 2, "state": "in_house",
            "guestAccountId": account_id,
            "prices": [
                {"date": "2026-11-02", "net": 100, "service": 10, "tax": 7, "total": 117},
                {"date": "2026-11-03", "net": 150, "service": 15, "tax": 11, "total": 176},
                {"date": "2026-11-04", "net": 200, "service": 20, "tax": 14, "total": 234},
                {"date": "2026-11-05", "net": 300, "service": 30, "tax": 21, "total": 351}
            ],
            "segments": []
        }),
    )
    .await;
}

async fn guest_account(
    pool: &DatabasePool,
    property_id: &str,
    account_id: &str,
    due: i64,
    advance: i64,
) {
    record(
        pool,
        property_id,
        account_id,
        "guest_account",
        json!({
            "name": "Guest One", "guestId": "guest-1", "reservationId": "reservation-1",
            "state": "open", "due": due, "advance": advance, "deposit": 0
        }),
    )
    .await;
}

async fn pending_job(
    pool: &DatabasePool,
    property_id: &str,
    night_id: &str,
) -> PmsNightAuditJob {
    let mut read = pool.raw().acquire().await.unwrap();
    let jobs = read_night_audit_jobs(&mut read, Some(property_id), Some(night_id))
        .await
        .unwrap();
    drop(read);
    assert_eq!(jobs.len(), 1);
    jobs[0].clone()
}

async fn account_row(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    id: &str,
) -> (Value, i64, i64) {
    let data = json_value(tx, id).await;
    let row = sqlx::query("SELECT version,updated_at FROM pms_records WHERE id=$1")
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .unwrap();
    (data, row.get("version"), row.get("updated_at"))
}

async fn source_rows(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    property_id: &str,
    source_key: &str,
) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM pms_records WHERE property_id=$1 AND kind='entry' \
         AND data_json::jsonb->>'sourceKey'=$2",
    )
    .bind(property_id)
    .bind(source_key)
    .fetch_one(&mut **tx)
    .await
    .unwrap()
}

async fn source_links(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    property_id: &str,
    source_key: &str,
) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM pms_sources WHERE property_id=$1 AND source_key=$2",
    )
    .bind(property_id)
    .bind(source_key)
    .fetch_one(&mut **tx)
    .await
    .unwrap()
}

#[tokio::test]
async fn night_job_posts_priced_stay_once_with_correct_guest_balance() {
    fixture::with_database(4, |holding| async move {
        seed(&holding).await;
        seed_job(
            &holding,
            "night-priced",
            "property-closing",
            "company",
            "2026-11-04",
            1,
        )
        .await;
        priced_stay(
            &holding,
            "property-closing",
            "stay-priced",
            "account-priced",
        )
        .await;
        guest_account(&holding, "property-closing", "account-priced", 50, 0).await;
        let job = pending_job(&holding, "property-closing", "night-priced").await;
        let unit = PgUnitOfWork::new(holding.clone());
        let key = CommandKey::new("night-job-priced-001").unwrap();
        let settlement = run_night_audit_job(&unit, &job, &company_actor(), &key, 5_000)
            .await
            .unwrap();
        let result = match settlement {
            PmsNightAuditSettlement::Completed(result) => result,
            other => panic!("unexpected settlement: {other:?}"),
        };
        assert_eq!(result.id, "night-priced");
        assert_eq!(result.property_id, "property-closing");
        assert_eq!(result.version, 2);

        let mut tx = serializable(&holding).await;
        let entry = sqlx::query(
            "SELECT id,version,data_json FROM pms_records \
             WHERE property_id='property-closing' AND kind='entry' \
             AND data_json::jsonb->>'sourceKey'='night:stay-priced:2026-11-04'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let entry_id: String = entry.get("id");
        assert!(entry_id.starts_with("pms-entry-"));
        assert_eq!(entry.get::<i64, _>("version"), 1);
        let data: Value = serde_json::from_str(&entry.get::<String, _>("data_json")).unwrap();
        assert_eq!(data["guestAccountId"], "account-priced");
        assert_eq!(data["stayId"], "stay-priced");
        assert_eq!(data["date"], "2026-11-04");
        assert_eq!(data["kind"], "charge");
        assert_eq!(data["description"], "Room charge 2026-11-04");
        assert_eq!(data["net"], 200);
        assert_eq!(data["service"], 20);
        assert_eq!(data["tax"], 14);
        assert_eq!(data["total"], 234);
        assert_eq!(data["method"], "");
        assert_eq!(data["reference"], "");
        assert_eq!(data["sourceKey"], "night:stay-priced:2026-11-04");
        assert_eq!(data["originalId"], "");
        assert_eq!(data["shiftId"], "");
        assert_eq!(data["actorId"], "night-auditor");
        assert_eq!(data["at"], 5_000);
        assert_eq!(
            source_rows(&mut tx, "property-closing", "night:stay-priced:2026-11-04").await,
            1
        );
        assert_eq!(
            source_links(&mut tx, "property-closing", "night:stay-priced:2026-11-04").await,
            1
        );
        let linked: String = sqlx::query_scalar(
            "SELECT record_id FROM pms_sources \
             WHERE property_id='property-closing' AND source_key='night:stay-priced:2026-11-04'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(linked, entry_id);
        let (account, version, updated_at) = account_row(&mut tx, "account-priced").await;
        assert_eq!(account["due"], 284);
        assert_eq!(account["advance"], 0);
        assert_eq!(account["state"], "open");
        assert_eq!(version, 2);
        assert_eq!(updated_at, 5_000);
        let night = json_value(&mut tx, "night-priced").await;
        assert_eq!(night["state"], "completed");
        assert_eq!(night["completedAt"], 5_000);
        assert_eq!(night["roomMetrics"]["capacity"], 1);
        assert_eq!(night["roomMetrics"]["sold"], 1);
        assert_eq!(
            property_row(&mut tx, "property-closing").await,
            ("open".to_owned(), "2026-11-05".to_owned(), 2)
        );
        let (state, _, _) = job_row(&mut tx, "night-priced").await.unwrap();
        assert_eq!(state, "completed");
        for sql in [
            "SELECT count(*) FROM command_receipts WHERE command_id=$1",
            "SELECT count(*) FROM audit_events WHERE command_id=$1",
            "SELECT count(*) FROM outbox_events WHERE command_id=$1",
        ] {
            assert_eq!(count(&mut tx, sql, key.as_str()).await, 1, "{sql}");
        }
        tx.rollback().await.unwrap();

        let replay = run_night_audit_job(&unit, &job, &company_actor(), &key, 9_000)
            .await
            .unwrap();
        match replay {
            PmsNightAuditSettlement::Completed(replayed) => assert_eq!(replayed, result),
            other => panic!("unexpected settlement: {other:?}"),
        }
        let mut tx = serializable(&holding).await;
        assert_eq!(
            source_rows(&mut tx, "property-closing", "night:stay-priced:2026-11-04").await,
            1
        );
        assert_eq!(
            source_links(&mut tx, "property-closing", "night:stay-priced:2026-11-04").await,
            1
        );
        let (account, version, updated_at) = account_row(&mut tx, "account-priced").await;
        assert_eq!(account["due"], 284);
        assert_eq!(version, 2);
        assert_eq!(updated_at, 5_000);
        for sql in [
            "SELECT count(*) FROM command_receipts WHERE command_id=$1",
            "SELECT count(*) FROM audit_events WHERE command_id=$1",
            "SELECT count(*) FROM outbox_events WHERE command_id=$1",
        ] {
            assert_eq!(count(&mut tx, sql, key.as_str()).await, 1, "{sql}");
        }
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn night_job_does_not_repost_a_duplicate_source_key() {
    fixture::with_database(4, |holding| async move {
        seed(&holding).await;
        seed_job(
            &holding,
            "night-dup",
            "property-closing",
            "company",
            "2026-11-04",
            1,
        )
        .await;
        priced_stay(&holding, "property-closing", "stay-priced", "account-priced").await;
        guest_account(&holding, "property-closing", "account-priced", 50, 0).await;
        record(
            &holding,
            "property-closing",
            "entry-preposted",
            "entry",
            json!({
                "guestAccountId": "account-priced", "stayId": "stay-priced",
                "date": "2026-11-04", "kind": "charge",
                "description": "Room charge 2026-11-04", "net": 200, "service": 20,
                "tax": 14, "total": 234, "method": "", "reference": "",
                "sourceKey": "night:stay-priced:2026-11-04", "originalId": "",
                "shiftId": "", "actorId": "night-auditor", "at": 1
            }),
        )
        .await;
        sqlx::query(
            "INSERT INTO pms_sources(property_id,source_key,record_id) \
             VALUES('property-closing','night:stay-priced:2026-11-04','entry-preposted')",
        )
        .execute(holding.raw())
        .await
        .unwrap();
        let job = pending_job(&holding, "property-closing", "night-dup").await;
        let unit = PgUnitOfWork::new(holding.clone());
        let settlement = run_night_audit_job(
            &unit,
            &job,
            &company_actor(),
            &CommandKey::new("night-job-dup-001").unwrap(),
            5_000,
        )
        .await
        .unwrap();
        match settlement {
            PmsNightAuditSettlement::Completed(result) => {
                assert_eq!(result.id, "night-dup");
                assert_eq!(result.version, 2);
            }
            other => panic!("unexpected settlement: {other:?}"),
        }
        let mut tx = serializable(&holding).await;
        assert_eq!(
            source_rows(&mut tx, "property-closing", "night:stay-priced:2026-11-04").await,
            1
        );
        assert_eq!(
            source_links(&mut tx, "property-closing", "night:stay-priced:2026-11-04").await,
            1
        );
        let retained: String = sqlx::query_scalar(
            "SELECT id FROM pms_records WHERE property_id='property-closing' AND kind='entry' \
             AND data_json::jsonb->>'sourceKey'='night:stay-priced:2026-11-04'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(retained, "entry-preposted");
        let (account, version, updated_at) = account_row(&mut tx, "account-priced").await;
        assert_eq!(account["due"], 50);
        assert_eq!(account["advance"], 0);
        assert_eq!(version, 1);
        assert_eq!(updated_at, 1);
        let night = json_value(&mut tx, "night-dup").await;
        assert_eq!(night["state"], "completed");
        assert_eq!(
            property_row(&mut tx, "property-closing").await,
            ("open".to_owned(), "2026-11-05".to_owned(), 2)
        );
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn night_job_catchup_posts_missed_night_on_business_date_without_reposting_older() {
    fixture::with_database(4, |holding| async move {
        seed(&holding).await;
        seed_job(
            &holding,
            "night-catchup",
            "property-closing",
            "company",
            "2026-11-04",
            1,
        )
        .await;
        catchup_stay(
            &holding,
            "property-closing",
            "stay-catchup",
            "account-catchup",
        )
        .await;
        guest_account(&holding, "property-closing", "account-catchup", 50, 0).await;
        record(
            &holding,
            "property-closing",
            "entry-catchup-old",
            "entry",
            json!({
                "guestAccountId": "account-catchup", "stayId": "stay-catchup",
                "date": "2026-11-04", "kind": "charge",
                "description": "Room charge 2026-11-02", "net": 100, "service": 10,
                "tax": 7, "total": 117, "method": "", "reference": "",
                "sourceKey": "night:stay-catchup:2026-11-02", "originalId": "",
                "shiftId": "", "actorId": "night-auditor", "at": 1
            }),
        )
        .await;
        sqlx::query(
            "INSERT INTO pms_sources(property_id,source_key,record_id) \
             VALUES('property-closing','night:stay-catchup:2026-11-02','entry-catchup-old')",
        )
        .execute(holding.raw())
        .await
        .unwrap();
        let job = pending_job(&holding, "property-closing", "night-catchup").await;
        let unit = PgUnitOfWork::new(holding.clone());
        let key = CommandKey::new("night-job-catchup-001").unwrap();
        let settlement = run_night_audit_job(&unit, &job, &company_actor(), &key, 5_000)
            .await
            .unwrap();
        let result = match settlement {
            PmsNightAuditSettlement::Completed(result) => result,
            other => panic!("unexpected settlement: {other:?}"),
        };
        assert_eq!(result.id, "night-catchup");
        assert_eq!(result.property_id, "property-closing");
        assert_eq!(result.version, 2);

        let mut tx = serializable(&holding).await;
        let entry = sqlx::query(
            "SELECT id,version,data_json FROM pms_records \
             WHERE property_id='property-closing' AND kind='entry' \
             AND data_json::jsonb->>'sourceKey'='night:stay-catchup:2026-11-03'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let entry_id: String = entry.get("id");
        assert!(entry_id.starts_with("pms-entry-"));
        assert_eq!(entry.get::<i64, _>("version"), 1);
        let data: Value = serde_json::from_str(&entry.get::<String, _>("data_json")).unwrap();
        assert_eq!(data["guestAccountId"], "account-catchup");
        assert_eq!(data["stayId"], "stay-catchup");
        assert_eq!(data["date"], "2026-11-04");
        assert_eq!(data["kind"], "charge");
        assert_eq!(data["description"], "Room charge 2026-11-03");
        assert_eq!(data["net"], 150);
        assert_eq!(data["service"], 15);
        assert_eq!(data["tax"], 11);
        assert_eq!(data["total"], 176);
        assert_eq!(data["method"], "");
        assert_eq!(data["reference"], "");
        assert_eq!(data["sourceKey"], "night:stay-catchup:2026-11-03");
        assert_eq!(data["originalId"], "");
        assert_eq!(data["shiftId"], "");
        assert_eq!(data["actorId"], "night-auditor");
        assert_eq!(data["at"], 5_000);
        assert_eq!(
            source_rows(&mut tx, "property-closing", "night:stay-catchup:2026-11-03").await,
            1
        );
        assert_eq!(
            source_links(&mut tx, "property-closing", "night:stay-catchup:2026-11-03").await,
            1
        );
        let linked: String = sqlx::query_scalar(
            "SELECT record_id FROM pms_sources \
             WHERE property_id='property-closing' AND source_key='night:stay-catchup:2026-11-03'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(linked, entry_id);
        let today_raw: String = sqlx::query_scalar(
            "SELECT data_json FROM pms_records \
             WHERE property_id='property-closing' AND kind='entry' \
             AND data_json::jsonb->>'sourceKey'='night:stay-catchup:2026-11-04'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let today: Value = serde_json::from_str(&today_raw).unwrap();
        assert_eq!(today["date"], "2026-11-04");
        assert_eq!(today["description"], "Room charge 2026-11-04");
        assert_eq!(today["sourceKey"], "night:stay-catchup:2026-11-04");
        assert_eq!(today["net"], 200);
        assert_eq!(today["service"], 20);
        assert_eq!(today["tax"], 14);
        assert_eq!(today["total"], 234);
        assert_eq!(
            source_rows(&mut tx, "property-closing", "night:stay-catchup:2026-11-02").await,
            1
        );
        assert_eq!(
            source_links(&mut tx, "property-closing", "night:stay-catchup:2026-11-02").await,
            1
        );
        let retained: String = sqlx::query_scalar(
            "SELECT id FROM pms_records WHERE property_id='property-closing' AND kind='entry' \
             AND data_json::jsonb->>'sourceKey'='night:stay-catchup:2026-11-02'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(retained, "entry-catchup-old");
        assert_eq!(
            source_rows(&mut tx, "property-closing", "night:stay-catchup:2026-11-05").await,
            0
        );
        assert_eq!(
            source_links(&mut tx, "property-closing", "night:stay-catchup:2026-11-05").await,
            0
        );
        assert_eq!(
            count(
                &mut tx,
                "SELECT count(*) FROM pms_records WHERE property_id='property-closing' \
                 AND kind='entry' AND data_json::jsonb->>'stayId'=$1",
                "stay-catchup",
            )
            .await,
            3
        );
        let (account, version, updated_at) = account_row(&mut tx, "account-catchup").await;
        assert_eq!(account["due"], 460);
        assert_eq!(account["advance"], 0);
        assert_eq!(account["state"], "open");
        assert_eq!(version, 2);
        assert_eq!(updated_at, 5_000);
        let night = json_value(&mut tx, "night-catchup").await;
        assert_eq!(night["state"], "completed");
        assert_eq!(night["completedAt"], 5_000);
        assert_eq!(night["roomMetrics"]["capacity"], 1);
        assert_eq!(night["roomMetrics"]["sold"], 1);
        assert_eq!(
            property_row(&mut tx, "property-closing").await,
            ("open".to_owned(), "2026-11-05".to_owned(), 2)
        );
        let (state, _, _) = job_row(&mut tx, "night-catchup").await.unwrap();
        assert_eq!(state, "completed");
        for sql in [
            "SELECT count(*) FROM command_receipts WHERE command_id=$1",
            "SELECT count(*) FROM audit_events WHERE command_id=$1",
            "SELECT count(*) FROM outbox_events WHERE command_id=$1",
        ] {
            assert_eq!(count(&mut tx, sql, key.as_str()).await, 1, "{sql}");
        }
        tx.rollback().await.unwrap();

        let replay = run_night_audit_job(&unit, &job, &company_actor(), &key, 9_000)
            .await
            .unwrap();
        match replay {
            PmsNightAuditSettlement::Completed(replayed) => assert_eq!(replayed, result),
            other => panic!("unexpected settlement: {other:?}"),
        }
        let mut tx = serializable(&holding).await;
        for source_key in [
            "night:stay-catchup:2026-11-02",
            "night:stay-catchup:2026-11-03",
            "night:stay-catchup:2026-11-04",
        ] {
            assert_eq!(
                source_rows(&mut tx, "property-closing", source_key).await,
                1,
                "{source_key}"
            );
            assert_eq!(
                source_links(&mut tx, "property-closing", source_key).await,
                1,
                "{source_key}"
            );
        }
        let (account, version, updated_at) = account_row(&mut tx, "account-catchup").await;
        assert_eq!(account["due"], 460);
        assert_eq!(version, 2);
        assert_eq!(updated_at, 5_000);
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn night_job_failure_is_atomic_and_never_bypasses_chart_or_authority() {
    fixture::with_database(4, |holding| async move {
        seed(&holding).await;
        seed_job(
            &holding,
            "night-atomic",
            "property-closing",
            "company",
            "2026-11-04",
            1,
        )
        .await;
        priced_stay(&holding, "property-closing", "stay-aaa", "account-aaa").await;
        priced_stay(&holding, "property-closing", "stay-bbb", "account-bbb").await;
        guest_account(&holding, "property-closing", "account-aaa", 50, 0).await;
        guest_account(&holding, "property-closing", "account-bbb", 0, 100).await;

        let mut chart: Value = serde_json::from_str(&config()).unwrap();
        chart["approvedBy"] = json!("");
        sqlx::query(
            "INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) \
             VALUES('property-nochart','company','nochart','Hotel property-nochart','2026-11-04','closing',$1,1,'maker',1)",
        )
        .bind(chart.to_string())
        .execute(holding.raw())
        .await
        .unwrap();
        seed_ready(&holding, "property-nochart").await;
        seed_job(
            &holding,
            "night-nochart",
            "property-nochart",
            "company",
            "2026-11-04",
            2,
        )
        .await;
        priced_stay(&holding, "property-nochart", "stay-nochart", "account-nochart").await;
        guest_account(&holding, "property-nochart", "account-nochart", 50, 0).await;

        property(&holding, "property-auth", "company", "authplace", "closing").await;
        seed_ready(&holding, "property-auth").await;
        seed_job(
            &holding,
            "night-auth",
            "property-auth",
            "company",
            "2026-11-04",
            3,
        )
        .await;
        priced_stay(&holding, "property-auth", "stay-auth", "account-auth").await;
        guest_account(&holding, "property-auth", "account-auth", 50, 0).await;

        let unit = PgUnitOfWork::new(holding.clone());
        let atomic = pending_job(&holding, "property-closing", "night-atomic").await;
        let key = CommandKey::new("night-job-atomic-001").unwrap();
        let settlement = run_night_audit_job(&unit, &atomic, &company_actor(), &key, 5_000)
            .await
            .unwrap();
        match settlement {
            PmsNightAuditSettlement::Blocked { code } => {
                assert_eq!(code, "PMS_GUEST_PAYMENT_PORT_REQUIRED");
            }
            other => panic!("unexpected settlement: {other:?}"),
        }

        let nochart = pending_job(&holding, "property-nochart", "night-nochart").await;
        let settlement = run_night_audit_job(
            &unit,
            &nochart,
            &company_actor(),
            &CommandKey::new("night-job-nochart-001").unwrap(),
            5_001,
        )
        .await
        .unwrap();
        match settlement {
            PmsNightAuditSettlement::Blocked { code } => {
                assert_eq!(code, "PMS_SETUP_REQUIRED");
            }
            other => panic!("unexpected settlement: {other:?}"),
        }

        let auth = pending_job(&holding, "property-auth", "night-auth").await;
        for (actor, key) in [
            (
                actor_with("other", "north", &["pms.read", "pms.audit"]),
                CommandKey::new("night-job-foreign-001").unwrap(),
            ),
            (
                actor_with("company", "north", &["pms.read", "pms.audit"]),
                CommandKey::new("night-job-branch-001").unwrap(),
            ),
        ] {
            let settlement = run_night_audit_job(&unit, &auth, &actor, &key, 5_002)
                .await
                .unwrap();
            match settlement {
                PmsNightAuditSettlement::Blocked { code } => {
                    assert_eq!(code, "PMS_NOT_FOUND");
                }
                other => panic!("unexpected settlement: {other:?}"),
            }
        }

        let mut tx = serializable(&holding).await;
        for (property_id, stay_id, account_id, due, advance) in [
            ("property-closing", "stay-aaa", "account-aaa", 50, 0),
            ("property-closing", "stay-bbb", "account-bbb", 0, 100),
            ("property-nochart", "stay-nochart", "account-nochart", 50, 0),
            ("property-auth", "stay-auth", "account-auth", 50, 0),
        ] {
            let source_key = format!("night:{stay_id}:2026-11-04");
            assert_eq!(
                source_rows(&mut tx, property_id, &source_key).await,
                0,
                "{source_key}"
            );
            assert_eq!(
                source_links(&mut tx, property_id, &source_key).await,
                0,
                "{source_key}"
            );
            let (account, version, updated_at) = account_row(&mut tx, account_id).await;
            assert_eq!(account["due"], due, "{account_id}");
            assert_eq!(account["advance"], advance, "{account_id}");
            assert_eq!(version, 1, "{account_id}");
            assert_eq!(updated_at, 1, "{account_id}");
            assert_eq!(
                property_row(&mut tx, property_id).await,
                ("closing".to_owned(), "2026-11-04".to_owned(), 1),
                "{property_id}"
            );
        }
        for sql in [
            "SELECT count(*) FROM command_receipts WHERE command_id=$1",
            "SELECT count(*) FROM audit_events WHERE command_id=$1",
            "SELECT count(*) FROM outbox_events WHERE command_id=$1",
        ] {
            assert_eq!(count(&mut tx, sql, key.as_str()).await, 0, "{sql}");
        }
        let (state, _, error) = job_row(&mut tx, "night-atomic").await.unwrap();
        assert_eq!(state, "blocked");
        assert_eq!(error, "PMS_GUEST_PAYMENT_PORT_REQUIRED");
        let night = json_value(&mut tx, "night-atomic").await;
        assert_eq!(night["state"], "blocked");
        assert_eq!(night["message"], "PMS_GUEST_PAYMENT_PORT_REQUIRED");
        let (state, _, error) = job_row(&mut tx, "night-nochart").await.unwrap();
        assert_eq!(state, "blocked");
        assert_eq!(error, "PMS_SETUP_REQUIRED");
        let night = json_value(&mut tx, "night-nochart").await;
        assert_eq!(night["state"], "blocked");
        assert_eq!(night["message"], "PMS_SETUP_REQUIRED");
        let (state, _, error) = job_row(&mut tx, "night-auth").await.unwrap();
        assert_eq!(state, "pending");
        assert_eq!(error, "");
        let night = json_value(&mut tx, "night-auth").await;
        assert_eq!(night["state"], "pending");
        assert_eq!(night["message"], "");
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn sequential_two_night_close_posts_each_night_once() {
    fixture::with_database(4, |holding| async move {
        seed(&holding).await;
        seed_job(
            &holding,
            "night-seq-1",
            "property-closing",
            "company",
            "2026-11-04",
            1,
        )
        .await;
        record(
            &holding,
            "property-closing",
            "stay-seq",
            "stay",
            json!({
                "reservationId": "reservation-1", "guestId": "guest-1",
                "typeId": "property-closing-type-1", "rateId": "property-closing-rate-1",
                "roomId": "property-closing-room-a", "arrival": "2026-11-04",
                "departure": "2026-11-06", "adults": 2, "state": "in_house",
                "guestAccountId": "account-seq",
                "prices": [
                    {"date": "2026-11-04", "net": 200, "service": 20, "tax": 14, "total": 234},
                    {"date": "2026-11-05", "net": 300, "service": 30, "tax": 21, "total": 351}
                ],
                "segments": []
            }),
        )
        .await;
        guest_account(&holding, "property-closing", "account-seq", 50, 0).await;
        let unit = PgUnitOfWork::new(holding.clone());
        let first_job = pending_job(&holding, "property-closing", "night-seq-1").await;
        let first_key = CommandKey::new("night-seq-job-001").unwrap();
        let first = match run_night_audit_job(
            &unit,
            &first_job,
            &company_actor(),
            &first_key,
            5_000,
        )
        .await
        .unwrap()
        {
            PmsNightAuditSettlement::Completed(result) => result,
            other => panic!("unexpected settlement: {other:?}"),
        };
        assert_eq!(first.id, "night-seq-1");
        assert_eq!(first.property_id, "property-closing");
        assert_eq!(first.version, 2);

        let mut tx = serializable(&holding).await;
        let first_entry = sqlx::query(
            "SELECT id,version,data_json FROM pms_records \
             WHERE property_id='property-closing' AND kind='entry' \
             AND data_json::jsonb->>'sourceKey'='night:stay-seq:2026-11-04'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let first_entry_id: String = first_entry.get("id");
        assert!(first_entry_id.starts_with("pms-entry-"));
        assert_eq!(first_entry.get::<i64, _>("version"), 1);
        let first_data: Value =
            serde_json::from_str(&first_entry.get::<String, _>("data_json")).unwrap();
        assert_eq!(first_data["guestAccountId"], "account-seq");
        assert_eq!(first_data["stayId"], "stay-seq");
        assert_eq!(first_data["date"], "2026-11-04");
        assert_eq!(first_data["kind"], "charge");
        assert_eq!(first_data["description"], "Room charge 2026-11-04");
        assert_eq!(first_data["net"], 200);
        assert_eq!(first_data["service"], 20);
        assert_eq!(first_data["tax"], 14);
        assert_eq!(first_data["total"], 234);
        assert_eq!(first_data["method"], "");
        assert_eq!(first_data["reference"], "");
        assert_eq!(first_data["sourceKey"], "night:stay-seq:2026-11-04");
        assert_eq!(first_data["originalId"], "");
        assert_eq!(first_data["shiftId"], "");
        assert_eq!(first_data["actorId"], "night-auditor");
        assert_eq!(first_data["at"], 5_000);
        assert_eq!(
            source_rows(&mut tx, "property-closing", "night:stay-seq:2026-11-04").await,
            1
        );
        assert_eq!(
            source_links(&mut tx, "property-closing", "night:stay-seq:2026-11-04").await,
            1
        );
        let linked: String = sqlx::query_scalar(
            "SELECT record_id FROM pms_sources \
             WHERE property_id='property-closing' AND source_key='night:stay-seq:2026-11-04'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(linked, first_entry_id);
        assert_eq!(
            source_rows(&mut tx, "property-closing", "night:stay-seq:2026-11-05").await,
            0
        );
        assert_eq!(
            source_links(&mut tx, "property-closing", "night:stay-seq:2026-11-05").await,
            0
        );
        assert_eq!(
            count(
                &mut tx,
                "SELECT count(*) FROM pms_records WHERE property_id='property-closing' \
                 AND kind='entry' AND data_json::jsonb->>'stayId'=$1",
                "stay-seq",
            )
            .await,
            1
        );
        let (account, version, updated_at) = account_row(&mut tx, "account-seq").await;
        assert_eq!(account["due"], 284);
        assert_eq!(account["advance"], 0);
        assert_eq!(account["state"], "open");
        assert_eq!(version, 2);
        assert_eq!(updated_at, 5_000);
        let night = json_value(&mut tx, "night-seq-1").await;
        assert_eq!(night["state"], "completed");
        assert_eq!(night["completedAt"], 5_000);
        assert_eq!(night["roomMetrics"]["capacity"], 1);
        assert_eq!(night["roomMetrics"]["sold"], 1);
        assert_eq!(
            property_row(&mut tx, "property-closing").await,
            ("open".to_owned(), "2026-11-05".to_owned(), 2)
        );
        let (state, _, _) = job_row(&mut tx, "night-seq-1").await.unwrap();
        assert_eq!(state, "completed");
        for sql in [
            "SELECT count(*) FROM command_receipts WHERE command_id=$1",
            "SELECT count(*) FROM audit_events WHERE command_id=$1",
            "SELECT count(*) FROM outbox_events WHERE command_id=$1",
        ] {
            assert_eq!(count(&mut tx, sql, first_key.as_str()).await, 1, "{sql}");
        }
        tx.rollback().await.unwrap();

        let mut tx = serializable(&holding).await;
        lock_night_audit_sources(&mut tx).await.unwrap();
        let started = execute_company(
            &mut tx,
            &CommandKey::new("night-seq-start-002").unwrap(),
            &start("property-closing", 2),
            6_000,
            &mut Guard::clear(),
        )
        .await
        .unwrap();
        assert_eq!(started.property_id, "property-closing");
        assert_eq!(started.version, 3);
        assert!(started.id.starts_with("pms-night-"));
        let night = json_value(&mut tx, &started.id).await;
        assert_eq!(night["date"], "2026-11-05");
        assert_eq!(night["state"], "pending");
        assert_eq!(night["initiatedBy"], "night-auditor");
        assert_eq!(
            property_row(&mut tx, "property-closing").await,
            ("closing".to_owned(), "2026-11-05".to_owned(), 3)
        );
        let (state, business_date, error) = job_row(&mut tx, &started.id).await.unwrap();
        assert_eq!(state, "pending");
        assert_eq!(business_date, "2026-11-05");
        assert_eq!(error, "");
        tx.commit().await.unwrap();

        let second_job = pending_job(&holding, "property-closing", &started.id).await;
        let second_key = CommandKey::new("night-seq-job-002").unwrap();
        let second = match run_night_audit_job(
            &unit,
            &second_job,
            &company_actor(),
            &second_key,
            7_000,
        )
        .await
        .unwrap()
        {
            PmsNightAuditSettlement::Completed(result) => result,
            other => panic!("unexpected settlement: {other:?}"),
        };
        assert_eq!(second.id, started.id);
        assert_eq!(second.property_id, "property-closing");
        assert_eq!(second.version, 4);

        let mut tx = serializable(&holding).await;
        let retained_raw: String = sqlx::query_scalar(
            "SELECT data_json FROM pms_records WHERE id=$1",
        )
        .bind(&first_entry_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let retained: Value = serde_json::from_str(&retained_raw).unwrap();
        assert_eq!(retained["date"], "2026-11-04");
        assert_eq!(retained["description"], "Room charge 2026-11-04");
        assert_eq!(retained["sourceKey"], "night:stay-seq:2026-11-04");
        assert_eq!(retained["net"], 200);
        assert_eq!(retained["service"], 20);
        assert_eq!(retained["tax"], 14);
        assert_eq!(retained["total"], 234);
        assert_eq!(retained["at"], 5_000);
        let retained_version: i64 = sqlx::query_scalar(
            "SELECT version FROM pms_records WHERE id=$1",
        )
        .bind(&first_entry_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(retained_version, 1);
        assert_eq!(
            source_rows(&mut tx, "property-closing", "night:stay-seq:2026-11-04").await,
            1
        );
        assert_eq!(
            source_links(&mut tx, "property-closing", "night:stay-seq:2026-11-04").await,
            1
        );
        let linked: String = sqlx::query_scalar(
            "SELECT record_id FROM pms_sources \
             WHERE property_id='property-closing' AND source_key='night:stay-seq:2026-11-04'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(linked, first_entry_id);
        let second_entry = sqlx::query(
            "SELECT id,version,data_json FROM pms_records \
             WHERE property_id='property-closing' AND kind='entry' \
             AND data_json::jsonb->>'sourceKey'='night:stay-seq:2026-11-05'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let second_entry_id: String = second_entry.get("id");
        assert!(second_entry_id.starts_with("pms-entry-"));
        assert_ne!(second_entry_id, first_entry_id);
        assert_eq!(second_entry.get::<i64, _>("version"), 1);
        let second_data: Value =
            serde_json::from_str(&second_entry.get::<String, _>("data_json")).unwrap();
        assert_eq!(second_data["guestAccountId"], "account-seq");
        assert_eq!(second_data["stayId"], "stay-seq");
        assert_eq!(second_data["date"], "2026-11-05");
        assert_eq!(second_data["kind"], "charge");
        assert_eq!(second_data["description"], "Room charge 2026-11-05");
        assert_eq!(second_data["net"], 300);
        assert_eq!(second_data["service"], 30);
        assert_eq!(second_data["tax"], 21);
        assert_eq!(second_data["total"], 351);
        assert_eq!(second_data["method"], "");
        assert_eq!(second_data["reference"], "");
        assert_eq!(second_data["sourceKey"], "night:stay-seq:2026-11-05");
        assert_eq!(second_data["originalId"], "");
        assert_eq!(second_data["shiftId"], "");
        assert_eq!(second_data["actorId"], "night-auditor");
        assert_eq!(second_data["at"], 7_000);
        assert_eq!(
            source_rows(&mut tx, "property-closing", "night:stay-seq:2026-11-05").await,
            1
        );
        assert_eq!(
            source_links(&mut tx, "property-closing", "night:stay-seq:2026-11-05").await,
            1
        );
        let linked: String = sqlx::query_scalar(
            "SELECT record_id FROM pms_sources \
             WHERE property_id='property-closing' AND source_key='night:stay-seq:2026-11-05'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(linked, second_entry_id);
        assert_eq!(
            count(
                &mut tx,
                "SELECT count(*) FROM pms_records WHERE property_id='property-closing' \
                 AND kind='entry' AND data_json::jsonb->>'stayId'=$1",
                "stay-seq",
            )
            .await,
            2
        );
        let (account, version, updated_at) = account_row(&mut tx, "account-seq").await;
        assert_eq!(account["due"], 635);
        assert_eq!(account["advance"], 0);
        assert_eq!(account["state"], "open");
        assert_eq!(version, 3);
        assert_eq!(updated_at, 7_000);
        let night = json_value(&mut tx, "night-seq-1").await;
        assert_eq!(night["state"], "completed");
        assert_eq!(night["completedAt"], 5_000);
        let night = json_value(&mut tx, &started.id).await;
        assert_eq!(night["date"], "2026-11-05");
        assert_eq!(night["state"], "completed");
        assert_eq!(night["completedAt"], 7_000);
        assert_eq!(night["roomMetrics"]["capacity"], 1);
        assert_eq!(night["roomMetrics"]["sold"], 1);
        let night_version: i64 = sqlx::query_scalar(
            "SELECT version FROM pms_records WHERE id=$1",
        )
        .bind(&started.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(night_version, 2);
        assert_eq!(
            property_row(&mut tx, "property-closing").await,
            ("open".to_owned(), "2026-11-06".to_owned(), 4)
        );
        let (state, _, _) = job_row(&mut tx, "night-seq-1").await.unwrap();
        assert_eq!(state, "completed");
        let (state, business_date, _) = job_row(&mut tx, &started.id).await.unwrap();
        assert_eq!(state, "completed");
        assert_eq!(business_date, "2026-11-05");
        for sql in [
            "SELECT count(*) FROM command_receipts WHERE command_id=$1",
            "SELECT count(*) FROM audit_events WHERE command_id=$1",
            "SELECT count(*) FROM outbox_events WHERE command_id=$1",
        ] {
            assert_eq!(count(&mut tx, sql, first_key.as_str()).await, 1, "{sql}");
            assert_eq!(count(&mut tx, sql, second_key.as_str()).await, 1, "{sql}");
        }
        tx.rollback().await.unwrap();

        let replay = run_night_audit_job(
            &unit,
            &second_job,
            &company_actor(),
            &second_key,
            9_000,
        )
        .await
        .unwrap();
        match replay {
            PmsNightAuditSettlement::Completed(replayed) => assert_eq!(replayed, second),
            other => panic!("unexpected settlement: {other:?}"),
        }
        let mut tx = serializable(&holding).await;
        for source_key in [
            "night:stay-seq:2026-11-04",
            "night:stay-seq:2026-11-05",
        ] {
            assert_eq!(
                source_rows(&mut tx, "property-closing", source_key).await,
                1,
                "{source_key}"
            );
            assert_eq!(
                source_links(&mut tx, "property-closing", source_key).await,
                1,
                "{source_key}"
            );
        }
        let (account, version, updated_at) = account_row(&mut tx, "account-seq").await;
        assert_eq!(account["due"], 635);
        assert_eq!(version, 3);
        assert_eq!(updated_at, 7_000);
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn night_job_retry_after_commit_does_not_close_the_next_business_day() {
    fixture::with_database(4, |holding| async move {
        seed(&holding).await;
        seed_job(
            &holding,
            "night-retry",
            "property-closing",
            "company",
            "2026-11-04",
            1,
        )
        .await;
        priced_stay(&holding, "property-closing", "stay-priced", "account-priced").await;
        guest_account(&holding, "property-closing", "account-priced", 50, 0).await;
        let job = pending_job(&holding, "property-closing", "night-retry").await;
        let unit = PgUnitOfWork::new(holding.clone());
        let key = CommandKey::new("night-job-retry-001").unwrap();
        let settlement = run_night_audit_job(&unit, &job, &company_actor(), &key, 5_000)
            .await
            .unwrap();
        match settlement {
            PmsNightAuditSettlement::Completed(result) => {
                assert_eq!(result.id, "night-retry");
                assert_eq!(result.property_id, "property-closing");
                assert_eq!(result.version, 2);
            }
            other => panic!("unexpected settlement: {other:?}"),
        }

        let retry_key = CommandKey::new("night-job-retry-002").unwrap();
        let retry = run_night_audit_job(&unit, &job, &company_actor(), &retry_key, 9_000)
            .await
            .unwrap();
        match retry {
            PmsNightAuditSettlement::Blocked { code } => {
                assert_eq!(code, "PMS_NIGHT_CLOSED")
            }
            other => panic!("unexpected settlement: {other:?}"),
        }
        let mut tx = serializable(&holding).await;
        assert_eq!(
            property_row(&mut tx, "property-closing").await,
            ("open".to_owned(), "2026-11-05".to_owned(), 2)
        );
        let night = json_value(&mut tx, "night-retry").await;
        assert_eq!(night["state"], "completed");
        assert_eq!(night["completedAt"], 5_000);
        let (state, _, error) = job_row(&mut tx, "night-retry").await.unwrap();
        assert_eq!(state, "completed");
        assert_eq!(error, "");
        assert_eq!(
            source_rows(&mut tx, "property-closing", "night:stay-priced:2026-11-04").await,
            1
        );
        assert_eq!(
            source_links(&mut tx, "property-closing", "night:stay-priced:2026-11-04").await,
            1
        );
        assert_eq!(
            source_rows(&mut tx, "property-closing", "night:stay-priced:2026-11-05").await,
            0
        );
        assert_eq!(
            source_links(&mut tx, "property-closing", "night:stay-priced:2026-11-05").await,
            0
        );
        let (account, version, updated_at) = account_row(&mut tx, "account-priced").await;
        assert_eq!(account["due"], 284);
        assert_eq!(account["advance"], 0);
        assert_eq!(account["state"], "open");
        assert_eq!(version, 2);
        assert_eq!(updated_at, 5_000);
        for sql in [
            "SELECT count(*) FROM command_receipts WHERE command_id=$1",
            "SELECT count(*) FROM audit_events WHERE command_id=$1",
            "SELECT count(*) FROM outbox_events WHERE command_id=$1",
        ] {
            assert_eq!(count(&mut tx, sql, key.as_str()).await, 1, "{sql}");
            assert_eq!(count(&mut tx, sql, retry_key.as_str()).await, 0, "{sql}");
        }
        tx.rollback().await.unwrap();
    })
    .await;
}

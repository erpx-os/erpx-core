//! Pg binding of [`OvertimeCommandPort::create`]: the retained
//! `createOvertime` / `applyCreate` (`application/overtime.ts`) over
//! one owner unit — replay first, preview computation on the shared
//! connection (its blockers do **not** gate the draft insert, exactly
//! as retained), the setup staff re-read, the commit key-shape gate,
//! `SQL_OVERTIME_INSERT`, then the receipt/audit/outbox ledger.
//!
//! Owner-local divergences, documented for the lead: the purchased
//! **command** gate (`withWorkforcePurchasedCommand`) is not bound —
//! the header actor carries no role/branch/department/authority
//! projection to evaluate it with (same class as slice A's unbound
//! purchased-read gate). The replay fingerprint therefore binds the
//! thin actor (`role: ""`, `authority`/`branch`/`department` null),
//! so a receipt written by the retained TS commit will not replay
//! here (and vice versa) until the header actor is extended. The
//! audit/outbox ids follow the landed leave precedent
//! (`people-overtime-audit-{key}` / `people-overtime-outbox-{key}`,
//! record/aggregate type `overtime`), a lead-visible choice with no
//! landed overtime precedent. `command` and `eligibility` stay
//! fail-closed until slices C/D.

use super::application::{OvertimeCommandPort, OvertimeFuture};
use super::domain::{OvertimeActor, invalid, unavailable};
use super::postgres::SQL_OVERTIME_INSERT;
use super::preview::{SQL_ACTIVE_STAFF, now, preview_input, staff_link};
use crate::adapters::overtime_flow_facts::{
    OvertimeFlowFactsActor, OvertimePreviewInput, OvertimePreviewStaffFacts, PgOvertimeFlowFacts,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};

type TxError = PgTransactionError<BusinessError>;

fn biz(error: BusinessError) -> TxError {
    PgTransactionError::Business(error)
}

fn map_err(error: TxError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Retained preview-time failure when the zone does not exist: the
/// conversion plan itself raises a Postgres error for an unknown
/// zone name, so create checks `pg_timezone_names` first (the
/// leave-admin timezone precedent) and fails with the retained
/// `422 OVERTIME_TIME` instead of surfacing the database error.
fn time_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "OVERTIME_TIME",
        "This local time does not exist in the selected timezone.",
    )
}

fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

/// Retained commit key gate (`nativePpCommit`):
/// `/^[a-zA-Z0-9:_.-]{8,180}$/`.
fn valid_commit_key(key: &str) -> bool {
    (8..=180).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
}

fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// The parsed input object in schema order (the order the retained
/// fingerprint and ledger consume, never the raw body key order).
fn parsed_input_json(input: &OvertimePreviewInput) -> String {
    let roster = match &input.roster_shift_id {
        Some(value) => quoted(value),
        None => "null".to_owned(),
    };
    format!(
        "{{\"mode\":{},\"startLocal\":{},\"endLocal\":{},\"timezone\":{},\"breakMinutes\":{},\"reason\":{},\"lateExplanation\":{},\"rosterShiftId\":{}}}",
        quoted(&input.mode),
        quoted(&input.start_local),
        quoted(&input.end_local),
        quoted(&input.timezone),
        input.break_minutes,
        quoted(&input.reason),
        quoted(&input.late_explanation),
        roster,
    )
}

/// Retained workflow fingerprint payload (`commands.ts`): actor,
/// assignment, role, authority, company, branch, department,
/// operation, recordId, input — with the thin header actor's empty
/// role and null authority/branch/department (see module docs).
fn fingerprint_payload(actor: &OvertimeActor, input: &OvertimePreviewInput, id: &str) -> String {
    format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":\"\",\"authority\":null,\"company\":{},\"branch\":null,\"department\":null,\"operation\":\"overtime.create\",\"recordId\":{},\"input\":{}}}",
        quoted(&actor.user_id),
        quoted(&actor.assignment_id),
        quoted(&actor.company_id),
        quoted(id),
        parsed_input_json(input),
    )
}

fn request_hash(actor: &OvertimeActor, input: &OvertimePreviewInput, id: &str) -> String {
    sha256_hex(&fingerprint_payload(actor, input, id))
}

fn flow_actor(actor: &OvertimeActor) -> OvertimeFlowFactsActor {
    OvertimeFlowFactsActor {
        user_id: actor.user_id.clone(),
        company_id: actor.company_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: String::new(),
        branch_id: None,
        department_id: None,
        has_inventory_read: false,
        has_commerce_read: false,
        has_leave_evidence_read: false,
        has_authority_context: false,
        session_id: None,
        authority_revision: None,
        assignment_version: None,
        role_revision: None,
        identity_version: None,
        emergency_until: None,
        hr_appointment_version: None,
    }
}

/// One active-staff read: the preview facts plus the person/scope
/// columns the draft insert binds.
struct CreateStaff {
    preview: OvertimePreviewStaffFacts,
    person_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
}

async fn read_staff(
    connection: &mut PgConnection,
    actor: &OvertimeActor,
    now: TimestampMillis,
) -> Result<CreateStaff, TxError> {
    let rows = sqlx::query(SQL_ACTIVE_STAFF)
        .bind(actor.company_id.as_str())
        .bind(now.get())
        .bind(now.get())
        .bind(actor.user_id.as_str())
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    match rows.as_slice() {
        [] => Err(biz(staff_link(
            "An active employee or contractor engagement and account are required in this company.",
        ))),
        [one] => Ok(CreateStaff {
            person_id: one.try_get("person_id").map_err(|_| biz(unavailable()))?,
            branch_id: one
                .try_get::<Option<String>, _>("branch_id")
                .map_err(|_| biz(unavailable()))?,
            department_id: one
                .try_get::<Option<String>, _>("department_id")
                .map_err(|_| biz(unavailable()))?,
            preview: OvertimePreviewStaffFacts {
                engagement_id: one
                    .try_get("engagement_id")
                    .map_err(|_| biz(unavailable()))?,
                worker_type: one.try_get("worker_type").map_err(|_| biz(unavailable()))?,
                start_date: one.try_get("start_date").map_err(|_| biz(unavailable()))?,
                end_date: one
                    .try_get::<Option<String>, _>("end_date")
                    .map_err(|_| biz(unavailable()))?,
            },
        }),
        _ => Err(biz(staff_link(
            "Multiple active engagements need correction before this action.",
        ))),
    }
}

fn result_json(id: &str) -> String {
    format!(
        "{{\"id\":{},\"version\":1,\"state\":\"draft\"}}",
        quoted(id)
    )
}

async fn insert_ledger(
    connection: &mut PgConnection,
    actor: &OvertimeActor,
    staff: &CreateStaff,
    key: &str,
    id: &str,
    request_hash: &str,
    result: &Value,
    now: TimestampMillis,
) -> Result<(), TxError> {
    let authority = serde_json::json!({
        "role": "",
        "assignmentId": actor.assignment_id,
        "companyId": actor.company_id,
        "branchId": staff.branch_id,
        "departmentId": staff.department_id,
        "userId": actor.user_id,
    });
    let authority_json = authority.to_string();
    let changed = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,\
         result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) \
         ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind("overtime.create")
    .bind(&actor.user_id)
    .bind(request_hash)
    .bind(id)
    .bind(result.to_string())
    .bind(now.get())
    .bind(&authority_json)
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?
    .rows_affected();
    if changed != 1 {
        return Err(biz(conflict()));
    }
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,\
         record_id,record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,$10) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("people-overtime-audit-{key}"))
    .bind(key)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind("overtime.create")
    .bind("overtime")
    .bind(id)
    .bind(1_i64)
    .bind(now.get())
    .bind(&authority_json)
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?;
    let payload = serde_json::json!({
        "authority": authority,
        "id": id,
        "state": "draft",
        "companyId": actor.company_id,
        "version": 1,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,\
         aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("people-overtime-outbox-{key}"))
    .bind(key)
    .bind("overtime.create")
    .bind("overtime")
    .bind(id)
    .bind(1_i64)
    .bind(&payload)
    .bind(now.get())
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?;
    Ok(())
}

/// Owner Pg create port: composition binds it per Holding pool in
/// place of the fail-closed placeholder (lead wiring, f42 piece E).
pub struct PgOvertimeCreate {
    pool: DatabasePool,
}

impl PgOvertimeCreate {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl OvertimeCommandPort for PgOvertimeCreate {
    fn create<'a>(
        &'a self,
        actor: &'a OvertimeActor,
        details: &'a Value,
        key: &'a str,
    ) -> OvertimeFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let actor = actor.clone();
        let details = details.clone();
        let key = key.to_owned();
        Box::pin(async move {
            let input = preview_input(&details)?;
            let now = now()?;
            let id = format!("ot-{key}");
            let hash = request_hash(&actor, &input, &id);
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let key = key.clone();
                let id = id.clone();
                let hash = hash.clone();
                Box::pin(async move {
                    // Replay first (retained `applyCreate` order): a
                    // stored receipt with a matching fingerprint
                    // returns before any staff/preview read.
                    let prior = sqlx::query(
                        "SELECT request_hash,result_json FROM command_receipts WHERE command_id=$1",
                    )
                    .bind(&key)
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if let Some(row) = prior {
                        let stored: String = row
                            .try_get("request_hash")
                            .map_err(|_| biz(unavailable()))?;
                        if stored != hash {
                            return Err(biz(conflict()));
                        }
                        let raw: Option<String> =
                            row.try_get("result_json").map_err(|_| biz(unavailable()))?;
                        let result = raw
                            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                            .ok_or_else(|| biz(unavailable()))?;
                        return Ok(result);
                    }
                    let staff = read_staff(&mut *connection, &actor, now).await?;
                    let zone: Option<i32> =
                        sqlx::query_scalar("SELECT 1 FROM pg_timezone_names WHERE name=$1")
                            .bind(&input.timezone)
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| biz(unavailable()))?;
                    if zone.is_none() {
                        return Err(biz(time_invalid()));
                    }
                    let outcome = PgOvertimeFlowFacts
                        .overtime_preview(
                            &mut *connection,
                            &flow_actor(&actor),
                            &staff.preview,
                            &input,
                            false,
                            None,
                            now,
                        )
                        .await?;
                    // Blockers do not gate create (retained
                    // `applyCreate` never checks them); only thrown
                    // errors above abort. The setup re-read supplies
                    // the insert binds.
                    let staff = read_staff(&mut *connection, &actor, now).await?;
                    // Commit key-shape gate, at the retained commit
                    // position: after preview/setup, before any write.
                    if !valid_commit_key(&key) {
                        return Err(biz(invalid(
                            "COMMAND_KEY_REQUIRED",
                            "Use a valid Idempotency-Key for this action.",
                        )));
                    }
                    sqlx::query(SQL_OVERTIME_INSERT)
                        .bind(&id)
                        .bind(&actor.company_id)
                        .bind(&staff.preview.engagement_id)
                        .bind(&staff.person_id)
                        .bind(&staff.branch_id)
                        .bind(&staff.department_id)
                        .bind(&actor.user_id)
                        .bind(&input.mode)
                        .bind(&input.timezone)
                        .bind(&input.start_local)
                        .bind(&input.end_local)
                        .bind(outcome.starts_at)
                        .bind(outcome.ends_at)
                        .bind(input.break_minutes)
                        .bind(outcome.minutes)
                        .bind(&input.reason)
                        .bind(&input.late_explanation)
                        .bind(&input.roster_shift_id)
                        .bind(now.get())
                        .bind(now.get())
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let result: Value =
                        serde_json::from_str(&result_json(&id)).map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        &staff,
                        &key,
                        &id,
                        &hash,
                        &result,
                        now,
                    )
                    .await?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_err)
        })
    }

    fn command<'a>(
        &'a self,
        _actor: &'a OvertimeActor,
        _id: &'a str,
        _body: &'a Value,
        _key: &'a str,
    ) -> OvertimeFuture<'a, Value> {
        Box::pin(async move { Err(unavailable()) })
    }

    fn eligibility<'a>(
        &'a self,
        _actor: &'a OvertimeActor,
        _body: &'a Value,
        _key: &'a str,
    ) -> OvertimeFuture<'a, Value> {
        Box::pin(async move { Err(unavailable()) })
    }
}

#[cfg(test)]
#[path = "../../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, PoolLimits, connect_pool_lazy, load_migrations,
        migrate_database,
    };
    use serde_json::json;
    use std::str::FromStr;

    fn actor() -> OvertimeActor {
        OvertimeActor {
            company_id: "company".into(),
            user_id: "requester-user".into(),
            assignment_id: "a-req".into(),
            permissions: Vec::new(),
        }
    }

    fn details() -> Value {
        json!({
            "mode": "advance",
            "startLocal": "2999-02-01T09:00",
            "endLocal": "2999-02-01T11:00",
            "timezone": "UTC",
            "breakMinutes": 30,
            "reason": " Release work ",
            "lateExplanation": " ",
            "rosterShiftId": null
        })
    }

    #[test]
    fn create_input_reuses_preview_mapping() {
        let mut body = details();
        body.as_object_mut().unwrap().remove("breakMinutes");
        body.as_object_mut().unwrap().remove("lateExplanation");
        let input = preview_input(&body).unwrap();
        assert_eq!(input.break_minutes, 0);
        assert_eq!(input.late_explanation, "");
        assert_eq!(input.reason, "Release work");
        assert_eq!(input.roster_shift_id, None);
    }

    #[test]
    fn fingerprint_uses_schema_ordered_input() {
        // Raw body key order must not affect the parsed input or hash.
        let shuffled = json!({
            "rosterShiftId": null,
            "reason": " Release work ",
            "timezone": "UTC",
            "endLocal": "2999-02-01T11:00",
            "breakMinutes": 30,
            "mode": "advance",
            "lateExplanation": " ",
            "startLocal": "2999-02-01T09:00"
        });
        let input = preview_input(&shuffled).unwrap();
        assert_eq!(
            parsed_input_json(&input),
            "{\"mode\":\"advance\",\"startLocal\":\"2999-02-01T09:00\",\"endLocal\":\"2999-02-01T11:00\",\"timezone\":\"UTC\",\"breakMinutes\":30,\"reason\":\"Release work\",\"lateExplanation\":\"\",\"rosterShiftId\":null}"
        );
        assert_eq!(format!("ot-{}", "create-key-0001"), "ot-create-key-0001");
        let payload = fingerprint_payload(&actor(), &input, "ot-create-key-0001");
        assert_eq!(
            payload,
            "{\"actor\":\"requester-user\",\"assignment\":\"a-req\",\"role\":\"\",\"authority\":null,\"company\":\"company\",\"branch\":null,\"department\":null,\"operation\":\"overtime.create\",\"recordId\":\"ot-create-key-0001\",\"input\":{\"mode\":\"advance\",\"startLocal\":\"2999-02-01T09:00\",\"endLocal\":\"2999-02-01T11:00\",\"timezone\":\"UTC\",\"breakMinutes\":30,\"reason\":\"Release work\",\"lateExplanation\":\"\",\"rosterShiftId\":null}}"
        );
        assert_eq!(
            request_hash(&actor(), &input, "ot-create-key-0001"),
            sha256_hex(&payload)
        );
    }

    #[test]
    fn commit_key_shape_gate() {
        assert!(valid_commit_key("create-key-0001"));
        assert!(valid_commit_key("Ab3:_.-xyz"));
        assert!(!valid_commit_key("short"));
        assert!(!valid_commit_key("has space in key"));
        assert!(!valid_commit_key("slash/key-0001"));
        assert!(!valid_commit_key(&"a".repeat(181)));
    }

    #[tokio::test]
    async fn command_and_eligibility_stay_fail_closed() {
        let options = sqlx::postgres::PgConnectOptions::from_str(
            "postgres://erpx_test_admin@127.0.0.1:5432/postgres",
        )
        .unwrap();
        let config =
            erpx_platform_runtime_server::public::postgres::DatabaseConfig::from_options(options)
                .unwrap();
        let pool = connect_pool_lazy(&config, PoolLimits::default()).unwrap();
        let port = PgOvertimeCreate::new(pool);
        let who = actor();
        let error = port
            .command(
                &who,
                "ot-1",
                &json!({"action": "submit"}),
                "create-key-0001",
            )
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "PEOPLE_PAYROLL_OVERTIME_COMMAND_UNAVAILABLE");
        let error = port
            .eligibility(&who, &json!({}), "create-key-0001")
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "PEOPLE_PAYROLL_OVERTIME_COMMAND_UNAVAILABLE");
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('branch-1','branch','main','Main branch','company','branch-1'),\
             ('dept-a','department','dept-a','Department A','company','branch-1');\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','plain-role','Plain',true,1,'active'),\
             ('*','hr-role','HR',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','plain-role',1,'[]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0),\
             ('*','hr-role',1,'[\"workflow.hr_admin\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-head','head-user','company','Head User','TH','active',1,'fixture',0,0),\
             ('p-hr','hr-user','company','HR User','TH','active',1,'fixture',0,0),\
             ('p-req','requester-user','company','Requester User','TH','active',1,'fixture',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,level_id,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-head','p-head','company','branch-1','dept-a','employee','salaried','active','2000-01-01','2999-12-31',NULL,NULL,'Staff','THB',1,'fixture',0,0),\
             ('e-hr','p-hr','company','branch-1','dept-a','employee','salaried','active','2000-01-01','2999-12-31','p-head',NULL,'Staff','THB',1,'fixture',0,0),\
             ('e-req','p-req','company','branch-1','dept-a','employee','salaried','active','2000-01-01','2999-12-31','p-head',NULL,'Staff','THB',1,'fixture',0,0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-head','head-user','plain-role','[]','company','branch-1',0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-hr','hr-user','hr-role','[]','company','branch-1',0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-req','requester-user','plain-role','[]','company','branch-1',0,9000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL);\
             INSERT INTO authority_seats(company_id,kind,scope_id,person_id,effective_at) VALUES \
             ('company','head','dept-a','p-head',0),\
             ('company','hr','company','p-hr',0),\
             ('company','ceo','company','p-head',0) ON CONFLICT (company_id,kind,scope_id) DO UPDATE SET person_id=EXCLUDED.person_id,effective_at=EXCLUDED.effective_at;\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES \
             ('company','head-user','local:head-user','p-head','active','local',1),\
             ('company','hr-user','local:hr-user','p-hr','active','local',1),\
             ('company','requester-user','local:requester-user','p-req','active','local',1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    async fn count(pool: &DatabasePool, sql: String) -> i64 {
        // Test-only counts over fixed literal fragments and the
        // closed key/id constants above.
        sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql))
            .fetch_one(pool.raw())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn create_clean_replay_and_blocked_draft() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let port = PgOvertimeCreate::new(pool.clone());
            let who = actor();
            let body = details();
            let key = "create-key-0001";
            let id = "ot-create-key-0001";

            // Happy path: draft row + receipt/audit/outbox ledger.
            let result = port.create(&who, &body, key).await.unwrap();
            assert_eq!(result, json!({"id": id, "version": 1, "state": "draft"}));
            let row = sqlx::query(
                "SELECT company_id,engagement_id,person_id,branch_id,department_id,created_by,mode,timezone,start_local,end_local,starts_at,ends_at,break_minutes,minutes,reason,late_explanation,roster_shift_id,state,version,created_at,updated_at FROM overtime_requests WHERE id=$1",
            )
            .bind(id)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(row.try_get::<String, _>("company_id").unwrap(), "company");
            assert_eq!(row.try_get::<String, _>("engagement_id").unwrap(), "e-req");
            assert_eq!(row.try_get::<String, _>("person_id").unwrap(), "p-req");
            assert_eq!(row.try_get::<String, _>("branch_id").unwrap(), "branch-1");
            assert_eq!(row.try_get::<String, _>("department_id").unwrap(), "dept-a");
            assert_eq!(row.try_get::<String, _>("created_by").unwrap(), "requester-user");
            assert_eq!(row.try_get::<String, _>("mode").unwrap(), "advance");
            assert_eq!(row.try_get::<String, _>("timezone").unwrap(), "UTC");
            assert_eq!(row.try_get::<String, _>("start_local").unwrap(), "2999-02-01T09:00");
            assert_eq!(row.try_get::<String, _>("end_local").unwrap(), "2999-02-01T11:00");
            assert_eq!(row.try_get::<i64, _>("starts_at").unwrap(), 32474854800000);
            assert_eq!(row.try_get::<i64, _>("ends_at").unwrap(), 32474862000000);
            assert_eq!(row.try_get::<i32, _>("break_minutes").unwrap(), 30);
            assert_eq!(row.try_get::<i32, _>("minutes").unwrap(), 90);
            assert_eq!(row.try_get::<String, _>("reason").unwrap(), "Release work");
            assert_eq!(row.try_get::<String, _>("late_explanation").unwrap(), "");
            assert_eq!(row.try_get::<Option<String>, _>("roster_shift_id").unwrap(), None);
            assert_eq!(row.try_get::<String, _>("state").unwrap(), "draft");
            assert_eq!(row.try_get::<i32, _>("version").unwrap(), 1);
            let created_at = row.try_get::<i64, _>("created_at").unwrap();
            assert_eq!(created_at, row.try_get::<i64, _>("updated_at").unwrap());

            let receipt = sqlx::query(
                "SELECT operation,actor_id,record_id,result_json FROM command_receipts WHERE command_id=$1",
            )
            .bind(key)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(receipt.try_get::<String, _>("operation").unwrap(), "overtime.create");
            assert_eq!(receipt.try_get::<String, _>("actor_id").unwrap(), "requester-user");
            assert_eq!(receipt.try_get::<String, _>("record_id").unwrap(), id);
            let stored: Value = serde_json::from_str(&receipt.try_get::<String, _>("result_json").unwrap()).unwrap();
            assert_eq!(stored, result);
            assert_eq!(count(&pool, format!("SELECT count(*) FROM audit_events WHERE command_id='{key}'")).await, 1);
            assert_eq!(count(&pool, format!("SELECT count(*) FROM outbox_events WHERE command_id='{key}'")).await, 1);

            // Replay: same result, no new row/receipt, stamps unchanged.
            let replay = port.create(&who, &body, key).await.unwrap();
            assert_eq!(replay, result);
            assert_eq!(count(&pool, format!("SELECT count(*) FROM overtime_requests WHERE id='{id}'")).await, 1);
            assert_eq!(count(&pool, format!("SELECT count(*) FROM command_receipts WHERE command_id='{key}'")).await, 1);
            let again: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT created_at FROM overtime_requests WHERE id='{id}'")))
                .fetch_one(pool.raw())
                .await
                .unwrap();
            assert_eq!(again, created_at);

            // Same key, different input: retained conflict wording.
            let mut changed = body.clone();
            changed["reason"] = json!("Other work");
            let error = port.create(&who, &changed, key).await.unwrap_err();
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
            assert_eq!(error.message, "This command key belongs to a different request.");
            assert_eq!(count(&pool, format!("SELECT count(*) FROM overtime_requests WHERE id='{id}'")).await, 1);

            // Replay precedes staff reads: with the requester
            // assignment gone, the prior result still returns.
            sqlx::raw_sql("DELETE FROM assignments WHERE id='a-req'")
                .execute(pool.raw())
                .await
                .unwrap();
            let replay = port.create(&who, &body, key).await.unwrap();
            assert_eq!(replay, result);
            sqlx::raw_sql(
                "INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES ('a-req','requester-user','plain-role','[]','company','branch-1',0,9000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL)",
            )
            .execute(pool.raw())
            .await
            .unwrap();

            // Preview blockers do not block the draft insert.
            sqlx::raw_sql(
                "INSERT INTO overtime_eligibility(company_id,engagement_id,eligible,reason,updated_by,updated_at,version) VALUES ('company','e-req',false,'x','system',0,1)",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let blocked_key = "create-key-blocked";
            let blocked = port.create(&who, &body, blocked_key).await.unwrap();
            assert_eq!(blocked, json!({"id": "ot-create-key-blocked", "version": 1, "state": "draft"}));

            // Bad commit key shape fails at the commit gate, no rows.
            let error = port.create(&who, &body, "short").await.unwrap_err();
            assert_eq!(error.code, "COMMAND_KEY_REQUIRED");
            assert_eq!(error.message, "Use a valid Idempotency-Key for this action.");
            assert_eq!(count(&pool, "SELECT count(*) FROM overtime_requests WHERE id='ot-short'".to_owned()).await, 0);

            // Nonexistent timezone rolls back row and receipt.
            let mut bad_time = body.clone();
            bad_time["timezone"] = json!("Nowhere/Nope");
            let time_key = "create-key-badtime";
            let error = port.create(&who, &bad_time, time_key).await.unwrap_err();
            assert_eq!(error.code, "OVERTIME_TIME");
            assert_eq!(count(&pool, format!("SELECT count(*) FROM overtime_requests WHERE id='ot-{time_key}'")).await, 0);
            assert_eq!(count(&pool, format!("SELECT count(*) FROM command_receipts WHERE command_id='{time_key}'")).await, 0);

            // Unknown user hits the active-staff gate.
            let ghost = OvertimeActor {
                user_id: "ghost-user".into(),
                ..actor()
            };
            let error = port.create(&ghost, &body, "create-key-ghost").await.unwrap_err();
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "STAFF_LINK_REQUIRED");
            assert_eq!(
                error.message,
                "An active employee or contractor engagement and account are required in this company."
            );
        })
        .await;
    }
}

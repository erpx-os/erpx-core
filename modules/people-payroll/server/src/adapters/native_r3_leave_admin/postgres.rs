//! sqlx execution of the People-owned leave-administration reads behind
//! `GET .../leave/admin` and the `administerLeave` command behind
//! `POST .../leave/admin`.
//!
//! Each read statement is the retained native read plan
//! `people_payroll_rd_leave_report_10..15` with `?` renumbered to `$1`,
//! wrapped in `to_jsonb(...)`. The retained plans 11/12 spelled their
//! identifiers/literals with stray quotes (`'leave_policy_versions'`,
//! `company_id=?'`), which PostgreSQL rejects; those two are spelled as
//! the intended identifiers here and documented as the only correction.
//!
//! Command statements are the retained `leave_ss_stmt_6..15` contracts
//! and the retained existence/overlap/due/balance read plans renumbered
//! to `$1..$n` (date projections cast `::text` for sqlx decoding).
//! [`PgLeaveAdminCommand`] mirrors retained `applyAdministration` order
//! on one serializable unit: advisory lock, replay, pure date check,
//! timezone existence, duplicate-rule check, per-resource existence and
//! overlap/lock checks, accrual inserts, staged writes, then the
//! receipt/audit/outbox ledger. The retained purchase boundary and
//! sealed current-authority guards need a composition-minted
//! `WorkforceCommandActor` and stay with the lead's wiring (the HTTP
//! `leave.policy.manage` header gate stands in, as on the read side);
//! receipts written by the retained TypeScript commit carry sealed
//! authority facts this header actor cannot reproduce, so a cross-era
//! replay answers `IDEMPOTENCY_CONFLICT` instead of returning a result
//! from facts it cannot verify.

use super::application::{LeaveAdminCommandPort, LeaveAdminFuture, LeaveAdminRead};
use super::domain::{
    AdminInput, LeaveAdminActor, add_days, command_key_required, conflict, date_range_check,
    duplicate_rule_check, forbidden, idempotency_conflict, invalid, iso_from_ms,
    not_found_message, parse_admin_input, unavailable, valid_command_key, valid_id,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::time::{SystemTime, UNIX_EPOCH};

/// Retained `rd_leave_report_10` plan: leave types (binds: company).
pub const SQL_LEAVE_ADMIN_TYPES: &str = "SELECT to_jsonb(t) row_json FROM (SELECT id,name,tracked FROM leave_types WHERE company_id=$1 ORDER BY name) t";
/// Retained `rd_leave_report_11` plan (quote-corrected): policy versions.
pub const SQL_LEAVE_ADMIN_POLICIES: &str = "SELECT to_jsonb(p) row_json FROM (SELECT id,name,version,effective_from,effective_to FROM leave_policy_versions WHERE company_id=$1 ORDER BY name,version DESC) p";
/// Retained `rd_leave_report_12` plan (quote-corrected): holiday calendars.
pub const SQL_LEAVE_ADMIN_CALENDARS: &str = "SELECT to_jsonb(c) row_json FROM (SELECT id,name FROM leave_holiday_calendars WHERE company_id=$1 ORDER BY name) c";
/// Retained `rd_leave_report_13` plan: active engagements (binds: company).
pub const SQL_LEAVE_ADMIN_ENGAGEMENTS: &str = "SELECT to_jsonb(e) row_json FROM (SELECT e.id,p.legal_name name,e.worker_type FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id WHERE e.company_id=$1 AND e.status='active' ORDER BY p.legal_name) e";
/// Retained `rd_leave_report_14` plan: policy assignments (binds: company).
pub const SQL_LEAVE_ADMIN_ASSIGNMENTS: &str = "SELECT to_jsonb(a) row_json FROM (SELECT a.id,p.legal_name name,v.name policy,a.effective_from,a.effective_to,a.version FROM leave_policy_assignments a JOIN hr_engagements e ON e.id=a.engagement_id JOIN hr_people p ON p.id=e.person_id JOIN leave_policy_versions v ON v.id=a.policy_version_id WHERE a.company_id=$1 ORDER BY p.legal_name,a.effective_from DESC) a";
/// Retained `rd_leave_report_15` plan: overtime eligibilities (binds: company).
pub const SQL_LEAVE_ADMIN_ELIGIBILITIES: &str = "SELECT to_jsonb(o) row_json FROM (SELECT o.engagement_id,o.eligible,o.version,e.self_service_top_level top_level FROM overtime_eligibility o JOIN hr_engagements e ON e.id=o.engagement_id AND e.company_id=o.company_id WHERE o.company_id=$1) o";

/// Retained `people_payroll_rd_roster_timezone` plan (binds: timezone).
pub const SQL_LEAVE_ADMIN_TIMEZONE: &str = "SELECT 1 FROM pg_timezone_names WHERE name=$1";
/// Retained `people_payroll_rd_leave_type_id_company_exists` plan.
pub const SQL_LEAVE_ADMIN_TYPE_EXISTS: &str =
    "SELECT 1 FROM leave_types WHERE id=$1 AND company_id=$2";
/// Retained `people_payroll_rd_hr_engagement_id_company_exists` plan.
pub const SQL_LEAVE_ADMIN_ENGAGEMENT_EXISTS: &str =
    "SELECT 1 FROM hr_engagements WHERE id=$1 AND company_id=$2";
/// Retained `people_payroll_rd_leave_calendar_exists` plan.
pub const SQL_LEAVE_ADMIN_CALENDAR_EXISTS: &str =
    "SELECT 1 FROM leave_holiday_calendars WHERE id=$1 AND company_id=$2 AND active=true";
/// Retained `people_payroll_rd_leave_policy_version_row` plan, existence form.
pub const SQL_LEAVE_ADMIN_POLICY_VERSION_EXISTS: &str =
    "SELECT 1 FROM leave_policy_versions WHERE id=$1 AND company_id=$2";
/// Retained `rd_leave_report_8` overlap plan (binds: company, engagement,
/// effectiveTo-or-sentinel, effectiveFrom).
pub const SQL_LEAVE_ADMIN_OVERLAPS: &str = "SELECT a.id,p.policy_key,a.effective_from::text effective_from FROM leave_policy_assignments a JOIN leave_policy_versions p ON p.id=a.policy_version_id WHERE a.company_id=$1 AND a.engagement_id=$2 AND a.effective_from<=$3 AND coalesce(a.effective_to,'9999-12-31')>=$4";
/// Retained `pp_lock_leave_policy_assignment_row` lock read (binds: id, company).
pub const SQL_LEAVE_ADMIN_ASSIGNMENT_ROW: &str =
    "SELECT effective_from::text effective_from,version FROM leave_policy_assignments WHERE id=$1 AND company_id=$2 FOR UPDATE";
/// Retained `rd_leave_report_9` accrual-due plan (binds: $1..$5 effective
/// date, $6/$7 optional Company), date projections cast `::text`.
pub const SQL_LEAVE_ADMIN_ACCRUAL_DUE: &str = "SELECT a.company_id,a.engagement_id,r.leave_type_id,a.id assignment_id,p.id policy_version_id,r.grant_kind,r.grant_units::float8 grant_units,r.accrual_units::float8 accrual_units,r.accrual_period,r.carryover_limit::float8 carryover_limit,greatest(a.effective_from,p.effective_from,e.start_date)::text first_day,least(coalesce(a.effective_to,$1),coalesce(p.effective_to,$2),coalesce(e.end_date,$3),$4)::text last_day FROM leave_policy_assignments a JOIN leave_policy_versions p ON p.id=a.policy_version_id AND p.company_id=a.company_id JOIN leave_policy_rules r ON r.policy_version_id=p.id JOIN hr_engagements e ON e.id=a.engagement_id AND e.company_id=a.company_id JOIN leave_types t ON t.id=r.leave_type_id AND t.company_id=a.company_id WHERE p.status IN ('active','retired') AND t.tracked=true AND a.effective_from<=$5 AND ($6::text IS NULL OR a.company_id=$7) AND (CASE WHEN e.worker_type='contractor' THEN r.contractor_eligible ELSE r.employee_eligible END) ORDER BY first_day,a.id,r.leave_type_id";
/// Retained `people_payroll_rd_leave_balance_effect` available projection
/// (binds: company, engagement, leave type, entitlement year).
pub const SQL_LEAVE_ADMIN_BALANCE_AVAILABLE: &str = "SELECT coalesce(sum(units),0)::float8 FROM leave_balance_entries WHERE company_id=$1 AND engagement_id=$2 AND leave_type_id=$3 AND entitlement_year=$4";
/// Retained `leave_ss_stmt_6`: insert a leave type (binds: id, company, code,
/// name, description, tracked, evidence_after_units, evidence_note,
/// effective_from, created_by, created_at, updated_at).
pub const SQL_LEAVE_ADMIN_INSERT_TYPE: &str = "INSERT INTO leave_types(id,company_id,code,name,description,tracked,evidence_after_units,evidence_note,effective_from,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)";
/// Retained `leave_ss_stmt_7`: insert a holiday calendar.
pub const SQL_LEAVE_ADMIN_INSERT_CALENDAR: &str = "INSERT INTO leave_holiday_calendars(id,company_id,name,timezone,created_by,created_at) VALUES($1,$2,$3,$4,$5,$6)";
/// Retained `leave_ss_stmt_8`: insert a policy version.
pub const SQL_LEAVE_ADMIN_INSERT_POLICY: &str = "INSERT INTO leave_policy_versions(id,company_id,policy_key,version,name,status,effective_from,effective_to,timezone,workweek_json,allow_negative,created_by,created_at) VALUES($1,$2,$3,$4,$5,'active',$6,$7,$8,$9::jsonb,$10,$11,$12)";
/// Retained `leave_ss_stmt_9`: insert one policy rule guarded by its type.
pub const SQL_LEAVE_ADMIN_INSERT_RULE: &str = "INSERT INTO leave_policy_rules(\n      policy_version_id,leave_type_id,grant_kind,grant_units,accrual_units,accrual_period,carryover_limit,employee_eligible,contractor_eligible,\n      evidence_min_units,evidence_purpose,evidence_min_count,evidence_due_stage,evidence_grace_days,evidence_note,evidence_privacy\n    ) SELECT $1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,'requester_approvers_hr' WHERE EXISTS(SELECT 1 FROM leave_types WHERE id=$16 AND company_id=$17)";
/// Retained `leave_ss_stmt_10`: insert a holiday guarded by its calendar.
pub const SQL_LEAVE_ADMIN_INSERT_HOLIDAY: &str = "INSERT INTO leave_holidays(id,calendar_id,holiday_date,name) SELECT $1,$2,$3,$4 WHERE EXISTS(SELECT 1 FROM leave_holiday_calendars WHERE id=$5 AND company_id=$6)";
/// Retained `leave_ss_stmt_11`: end an overlapped assignment.
pub const SQL_LEAVE_ADMIN_END_OVERLAP: &str =
    "UPDATE leave_policy_assignments SET effective_to=$1 WHERE id=$2";
/// Retained `leave_ss_stmt_12`: insert an assignment guarded by its engagement.
pub const SQL_LEAVE_ADMIN_INSERT_ASSIGNMENT: &str = "INSERT INTO leave_policy_assignments(id,company_id,engagement_id,policy_version_id,holiday_calendar_id,effective_from,effective_to,created_by,created_at) SELECT $1,$2,$3,$4,$5,$6,$7,$8,$9 WHERE EXISTS(SELECT 1 FROM hr_engagements WHERE id=$10 AND company_id=$11)";
/// Retained `leave_ss_stmt_13`: end an assignment with a version bump.
pub const SQL_LEAVE_ADMIN_END_ASSIGNMENT: &str =
    "UPDATE leave_policy_assignments SET effective_to=$1,version=version+1 WHERE id=$2 AND company_id=$3";
/// Retained `leave_ss_stmt_14`: insert a balance adjustment.
pub const SQL_LEAVE_ADMIN_INSERT_ADJUSTMENT: &str = "INSERT INTO leave_balance_entries(id,company_id,engagement_id,leave_type_id,kind,units,effective_date,command_key,note,created_by,created_at) VALUES($1,$2,$3,$4,'adjustment',$5,$6,$7,$8,$9,$10) ON CONFLICT(company_id,command_key,kind,leave_type_id) DO NOTHING";
/// Retained `leave_ss_stmt_15`: insert one accrual entry guarded by Company.
pub const SQL_LEAVE_ADMIN_INSERT_ACCRUAL: &str = "INSERT INTO leave_balance_entries(id,company_id,engagement_id,leave_type_id,kind,units,effective_date,command_key,note,created_by,created_at)\n    SELECT $1,$2,$3,$4,$5,$6,$7,$8,$9,'system:leave-accrual',$10 WHERE ($11::text IS NULL OR $2=$11)\n    ON CONFLICT(company_id,command_key,kind,leave_type_id) DO NOTHING";
pub const SQL_LEAVE_ADMIN_RECEIPT_REPLAY: &str = "SELECT request_hash,result_json FROM command_receipts WHERE command_id=$1 AND operation=$2 AND actor_id=$3 AND record_id=$4 AND authority_json::jsonb->>'companyId'=$5 AND authority_json::jsonb->>'assignmentId'=$6 AND authority_json::jsonb->>'userId'=$7";

fn map_err(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

async fn read_json(
    connection: &mut sqlx::PgConnection,
    sql: &'static str,
    company: &str,
) -> Result<Vec<Value>, BusinessError> {
    let rows = sqlx::query(sql)
        .bind(company)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    rows_json(rows)
}

fn rows_json(rows: Vec<sqlx::postgres::PgRow>) -> Result<Vec<Value>, BusinessError> {
    rows.iter()
        .map(|row| {
            row.try_get::<Option<Value>, _>("row_json")
                .map_err(|_| unavailable())
                .map(|value| value.unwrap_or(Value::Null))
        })
        .collect()
}

pub struct PgLeaveAdminRead {
    pool: DatabasePool,
}

impl PgLeaveAdminRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl LeaveAdminRead for PgLeaveAdminRead {
    fn administration<'a>(&'a self, company_id: &'a str) -> LeaveAdminFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let bad = !valid_id(company_id);
        let company = company_id.to_owned();
        Box::pin(async move {
            if bad {
                return Err(invalid(
                    "VALIDATION_FAILED",
                    "Use one bounded Company identity.",
                ));
            }
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                Box::pin(async move {
                    // Sequential reads on one connection keep the retained
                    // six-collection assembly order.
                    let types = read_json(&mut *connection, SQL_LEAVE_ADMIN_TYPES, &company)
                        .await
                        .map_err(PgTransactionError::Business)?;
                    let policies = read_json(&mut *connection, SQL_LEAVE_ADMIN_POLICIES, &company)
                        .await
                        .map_err(PgTransactionError::Business)?;
                    let calendars =
                        read_json(&mut *connection, SQL_LEAVE_ADMIN_CALENDARS, &company)
                            .await
                            .map_err(PgTransactionError::Business)?;
                    let engagements =
                        read_json(&mut *connection, SQL_LEAVE_ADMIN_ENGAGEMENTS, &company)
                            .await
                            .map_err(PgTransactionError::Business)?;
                    let assignments =
                        read_json(&mut *connection, SQL_LEAVE_ADMIN_ASSIGNMENTS, &company)
                            .await
                            .map_err(PgTransactionError::Business)?;
                    let eligibilities =
                        read_json(&mut *connection, SQL_LEAVE_ADMIN_ELIGIBILITIES, &company)
                            .await
                            .map_err(PgTransactionError::Business)?;
                    Ok(json!({
                        "types": types,
                        "policies": policies,
                        "calendars": calendars,
                        "engagements": engagements,
                        "assignments": assignments,
                        "eligibilities": eligibilities,
                    }))
                })
            })
            .await
            .map_err(map_err)
        })
    }
}

type TxError = PgTransactionError<BusinessError>;

fn write_err(error: sqlx::Error) -> TxError {
    if error
        .as_database_error()
        .and_then(|value| value.code())
        .as_deref()
        == Some("23505")
    {
        conflict(
            "CONFLICT",
            "The leave administration record changed, or this value already exists. Refresh and review again.",
        )
        .into()
    } else {
        error.into()
    }
}

async fn exists_one(connection: &mut PgConnection, sql: &'static str, id: &str) -> Result<bool, TxError> {
    let row: Option<i32> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(write_err)?;
    Ok(row.is_some())
}

async fn exists_two(
    connection: &mut PgConnection,
    sql: &'static str,
    id: &str,
    company: &str,
) -> Result<bool, TxError> {
    let row: Option<i32> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(company)
        .fetch_optional(&mut *connection)
        .await
        .map_err(write_err)?;
    Ok(row.is_some())
}

async fn request_hash(connection: &mut PgConnection, identity: &str) -> Result<String, TxError> {
    let hash: String =
        sqlx::query_scalar("SELECT encode(sha256(convert_to($1,'UTF8')),'hex')")
            .bind(identity)
            .fetch_one(&mut *connection)
            .await
            .map_err(write_err)?;
    Ok(hash)
}

struct AccrualDue {
    company_id: String,
    engagement_id: String,
    leave_type_id: String,
    assignment_id: String,
    policy_version_id: String,
    grant_kind: String,
    grant_units: f64,
    accrual_units: f64,
    accrual_period: Option<String>,
    carryover_limit: Option<f64>,
    first_day: String,
    last_day: String,
}

async fn accrual_insert(
    connection: &mut PgConnection,
    due: &AccrualDue,
    kind: &str,
    units: f64,
    date: &str,
    now: i64,
    production: bool,
) -> Result<(), TxError> {
    if units == 0.0 {
        return Ok(());
    }
    let scope = if due.grant_kind == "period" {
        &due.assignment_id
    } else {
        &due.engagement_id
    };
    let suffix = if kind == "grant" || kind == "carryover" {
        &date[..4.min(date.len())]
    } else {
        date
    };
    let command_key = format!("leave:{scope}:{kind}:{suffix}");
    let note = format!("Policy {}: {kind}", due.policy_version_id);
    let guard = if production {
        Some(due.company_id.clone())
    } else {
        None
    };
    sqlx::query(SQL_LEAVE_ADMIN_INSERT_ACCRUAL)
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(&due.company_id)
        .bind(&due.engagement_id)
        .bind(&due.leave_type_id)
        .bind(kind)
        .bind(units)
        .bind(date)
        .bind(&command_key)
        .bind(&note)
        .bind(now)
        .bind(guard)
        .execute(&mut *connection)
        .await
        .map_err(write_err)?;
    Ok(())
}

/// Retained `runLeaveAccruals(today, companyId)`: grant, carryover and
/// accrual entries for every due assignment of this Company, executed
/// before the administration writes exactly as retained (staged writes
/// are not yet visible to the due read).
async fn run_accruals(
    connection: &mut PgConnection,
    company: &str,
    today: &str,
    now: i64,
    production: bool,
) -> Result<(), TxError> {
    let rows = sqlx::query(SQL_LEAVE_ADMIN_ACCRUAL_DUE)
        .bind(today)
        .bind(today)
        .bind(today)
        .bind(today)
        .bind(today)
        .bind(Some(company))
        .bind(Some(company))
        .fetch_all(&mut *connection)
        .await
        .map_err(write_err)?;
    let dues = rows
        .iter()
        .map(|row| {
            Ok::<AccrualDue, TxError>(AccrualDue {
                company_id: row.try_get("company_id").map_err(write_err)?,
                engagement_id: row.try_get("engagement_id").map_err(write_err)?,
                leave_type_id: row.try_get("leave_type_id").map_err(write_err)?,
                assignment_id: row.try_get("assignment_id").map_err(write_err)?,
                policy_version_id: row.try_get("policy_version_id").map_err(write_err)?,
                grant_kind: row.try_get("grant_kind").map_err(write_err)?,
                grant_units: row.try_get("grant_units").map_err(write_err)?,
                accrual_units: row.try_get("accrual_units").map_err(write_err)?,
                accrual_period: row.try_get("accrual_period").map_err(write_err)?,
                carryover_limit: row.try_get("carryover_limit").map_err(write_err)?,
                first_day: row.try_get("first_day").map_err(write_err)?,
                last_day: row.try_get("last_day").map_err(write_err)?,
            })
        })
        .collect::<Result<Vec<_>, TxError>>()?;
    for due in &dues {
        if due.first_day > due.last_day {
            continue;
        }
        if due.grant_kind == "period" {
            accrual_insert(connection, due, "grant", due.grant_units, &due.first_day, now, production).await?;
        }
        let first_year = due.first_day[..4].parse::<i64>().unwrap_or(0);
        let last_year = due.last_day[..4].parse::<i64>().unwrap_or(first_year);
        for year in first_year..=last_year {
            let year_start = format!("{year:04}-01-01");
            let first = if year_start.as_str() > due.first_day.as_str() {
                year_start.clone()
            } else {
                due.first_day.clone()
            };
            if due.grant_kind == "annual" {
                accrual_insert(connection, due, "grant", due.grant_units, &first, now, production).await?;
            }
            if year_start >= due.first_day
                && let Some(limit) = due.carryover_limit
            {
                let previous: f64 = sqlx::query_scalar(SQL_LEAVE_ADMIN_BALANCE_AVAILABLE)
                    .bind(&due.company_id)
                    .bind(&due.engagement_id)
                    .bind(&due.leave_type_id)
                    .bind((year - 1) as i32)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(write_err)?;
                let units = limit.min(previous.max(0.0));
                accrual_insert(connection, due, "carryover", units, &year_start, now, production).await?;
            }
            if due.grant_kind == "accrual" {
                for month in 1..=12_i64 {
                    let date = format!("{year:04}-{month:02}-01");
                    if date < due.first_day || date > due.last_day {
                        continue;
                    }
                    let period = due.accrual_period.as_deref();
                    if period == Some("monthly")
                        || (period == Some("quarterly") && [1, 4, 7, 10].contains(&month))
                        || (period == Some("annual") && month == 1)
                    {
                        accrual_insert(connection, due, "accrual", due.accrual_units, &date, now, production).await?;
                    }
                }
            }
        }
    }
    Ok(())
}

async fn insert_ledger(
    connection: &mut PgConnection,
    key: &str,
    actor: &LeaveAdminActor,
    request_hash: &str,
    result: &Value,
    now: i64,
) -> Result<(), TxError> {
    let authority = json!({
        "assignmentId": actor.assignment_id,
        "companyId": actor.company_id,
        "userId": actor.user_id,
    });
    let authority_json = authority.to_string();
    let result_json = serde_json::to_string(result).map_err(|_| unavailable())?;
    let changed = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,\
         result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) \
         ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind("leave.policy.manage")
    .bind(&actor.user_id)
    .bind(request_hash)
    .bind(&actor.company_id)
    .bind(&result_json)
    .bind(now)
    .bind(&authority_json)
    .execute(&mut *connection)
    .await
    .map_err(write_err)?
    .rows_affected();
    if changed != 1 {
        return Err(idempotency_conflict().into());
    }
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,\
         record_id,record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,$10) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("people-leave-admin-audit-{key}"))
    .bind(key)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind("leave.policy.manage")
    .bind("configuration")
    .bind(&actor.company_id)
    .bind(1_i64)
    .bind(now)
    .bind(&authority_json)
    .execute(&mut *connection)
    .await
    .map_err(write_err)?;
    let payload = json!({
        "authority": authority,
        "id": actor.company_id,
        "result": result,
        "companyId": actor.company_id,
        "version": 1,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,\
         aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("people-leave-admin-outbox-{key}"))
    .bind(key)
    .bind("leave.policy.manage")
    .bind("configuration")
    .bind(&actor.company_id)
    .bind(1_i64)
    .bind(&payload)
    .bind(now)
    .execute(&mut *connection)
    .await
    .map_err(write_err)?;
    Ok(())
}

/// Native `administerLeave` command: one serializable People Payroll
/// unit mirroring retained `applyAdministration` plus its accrual pass
/// and receipt ledger.
pub struct PgLeaveAdminCommand {
    pool: DatabasePool,
}

impl PgLeaveAdminCommand {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl LeaveAdminCommandPort for PgLeaveAdminCommand {
    fn administer<'a>(
        &'a self,
        actor: &'a LeaveAdminActor,
        body: &'a Value,
        key: &'a str,
    ) -> LeaveAdminFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let who = actor.clone();
        let raw = body.clone();
        let command_key = key.to_owned();
        let production = std::env::var("NODE_ENV").ok().as_deref() == Some("production");
        Box::pin(async move {
            if !valid_id(&who.company_id) || !valid_id(&who.user_id) || !valid_id(&who.assignment_id) {
                return Err(invalid("VALIDATION_FAILED", "Missing context header."));
            }
            if !who.has("leave.policy.manage") {
                return Err(forbidden());
            }
            if !valid_command_key(&command_key) {
                return Err(command_key_required());
            }
            let input = parse_admin_input(&raw)?;
            let company = who.company_id.clone();
            let actor_for_tx = who.clone();
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let input = input.clone();
                let company = company.clone();
                let who = actor_for_tx.clone();
                let key = command_key.clone();
                Box::pin(async move {
                    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                        .bind(format!("people-leave-admin-command:{key}"))
                        .execute(&mut *connection)
                        .await
                        .map_err(write_err)?;
                    let now = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|duration| duration.as_millis() as i64)
                        .map_err(|_| TxError::Business(unavailable()))?;
                    let today = iso_from_ms(now);
                    let identity = json!({
                        "actor": who.user_id,
                        "assignment": who.assignment_id,
                        "company": company,
                        "operation": "leave.policy.manage",
                        "recordId": company,
                        "input": input.normalized_json(),
                    })
                    .to_string();
                    let expected_hash = request_hash(&mut *connection, &identity).await?;
                    let prior = sqlx::query(SQL_LEAVE_ADMIN_RECEIPT_REPLAY)
                        .bind(&key)
                        .bind("leave.policy.manage")
                        .bind(&who.user_id)
                        .bind(&company)
                        .bind(&company)
                        .bind(&who.assignment_id)
                        .bind(&who.user_id)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(write_err)?;
                    if let Some(row) = prior {
                        let stored_hash: String = row.try_get("request_hash").map_err(write_err)?;
                        if stored_hash != expected_hash {
                            return Err(idempotency_conflict().into());
                        }
                        let stored: Option<String> =
                            row.try_get("result_json").map_err(write_err)?;
                        let result = stored
                            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                            .filter(|value| value.get("id").and_then(Value::as_str).is_some())
                            .ok_or_else(|| TxError::Business(unavailable()))?;
                        return Ok(result);
                    }
                    let recalled: Option<i32> = sqlx::query_scalar(
                        "SELECT 1 FROM command_receipts WHERE command_id=$1",
                    )
                    .bind(&key)
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(write_err)?;
                    if recalled.is_some() {
                        return Err(idempotency_conflict().into());
                    }
                    date_range_check(&input)?;
                    if let Some(timezone) = input.timezone()
                        && !exists_one(&mut *connection, SQL_LEAVE_ADMIN_TIMEZONE, timezone).await?
                    {
                        return Err(invalid("LEAVE_TIMEZONE", "Choose a valid timezone.").into());
                    }
                    duplicate_rule_check(&input)?;
                    let mut overlaps: Vec<(String, String, String)> = Vec::new();
                    match &input {
                        AdminInput::Policy { rules, .. } => {
                            for rule in rules {
                                if !exists_two(
                                    &mut *connection,
                                    SQL_LEAVE_ADMIN_TYPE_EXISTS,
                                    &rule.leave_type_id,
                                    &company,
                                )
                                .await?
                                {
                                    return Err(not_found_message(
                                        "Leave type not found in this Company.",
                                    )
                                    .into());
                                }
                                if rule.grant_kind == "accrual"
                                    && (rule.accrual_period.is_none() || rule.accrual_units <= 0.0)
                                {
                                    return Err(invalid(
                                        "LEAVE_ACCRUAL",
                                        "Choose a positive accrual amount and period.",
                                    )
                                    .into());
                                }
                            }
                        }
                        AdminInput::Adjustment {
                            engagement_id,
                            leave_type_id,
                            ..
                        } => {
                            let engagement = exists_two(
                                &mut *connection,
                                SQL_LEAVE_ADMIN_ENGAGEMENT_EXISTS,
                                engagement_id,
                                &company,
                            )
                            .await?;
                            let leave_type = if engagement {
                                exists_two(
                                    &mut *connection,
                                    SQL_LEAVE_ADMIN_TYPE_EXISTS,
                                    leave_type_id,
                                    &company,
                                )
                                .await?
                            } else {
                                false
                            };
                            if !engagement || !leave_type {
                                return Err(not_found_message(
                                    "Engagement or leave type not found in this Company.",
                                )
                                .into());
                            }
                        }
                        AdminInput::Holiday { calendar_id, .. } => {
                            if !exists_two(
                                &mut *connection,
                                SQL_LEAVE_ADMIN_CALENDAR_EXISTS,
                                calendar_id,
                                &company,
                            )
                            .await?
                            {
                                return Err(not_found_message(
                                    "Holiday calendar not found in this Company.",
                                )
                                .into());
                            }
                        }
                        AdminInput::Assignment {
                            engagement_id,
                            policy_version_id,
                            calendar_id,
                            effective_from,
                            effective_to,
                        } => {
                            if let Some(calendar_id) = calendar_id
                                && !exists_two(
                                    &mut *connection,
                                    SQL_LEAVE_ADMIN_CALENDAR_EXISTS,
                                    calendar_id,
                                    &company,
                                )
                                .await?
                            {
                                return Err(not_found_message(
                                    "Holiday calendar not found in this Company.",
                                )
                                .into());
                            }
                            if !exists_two(
                                &mut *connection,
                                SQL_LEAVE_ADMIN_ENGAGEMENT_EXISTS,
                                engagement_id,
                                &company,
                            )
                            .await?
                            {
                                return Err(not_found_message(
                                    "Engagement not found in this Company.",
                                )
                                .into());
                            }
                            let rows = sqlx::query(SQL_LEAVE_ADMIN_OVERLAPS)
                                .bind(&company)
                                .bind(engagement_id)
                                .bind(effective_to.as_deref().unwrap_or("9999-12-31"))
                                .bind(effective_from)
                                .fetch_all(&mut *connection)
                                .await
                                .map_err(write_err)?;
                            for row in &rows {
                                overlaps.push((
                                    row.try_get("id").map_err(write_err)?,
                                    row.try_get("policy_key").map_err(write_err)?,
                                    row.try_get("effective_from").map_err(write_err)?,
                                ));
                            }
                            if overlaps
                                .iter()
                                .any(|(_, policy_key, from)| {
                                    policy_key != "legacy-untracked" || from >= effective_from
                                })
                            {
                                return Err(conflict(
                                    "LEAVE_POLICY_OVERLAP",
                                    "End the existing assignment before assigning a new policy.",
                                )
                                .into());
                            }
                            if !exists_two(
                                &mut *connection,
                                SQL_LEAVE_ADMIN_POLICY_VERSION_EXISTS,
                                policy_version_id,
                                &company,
                            )
                            .await?
                            {
                                return Err(not_found_message(
                                    "Policy not found in this Company.",
                                )
                                .into());
                            }
                        }
                        AdminInput::AssignmentEnd {
                            id,
                            expected_version,
                            effective_to,
                        } => {
                            let row = sqlx::query(SQL_LEAVE_ADMIN_ASSIGNMENT_ROW)
                                .bind(id)
                                .bind(&company)
                                .fetch_optional(&mut *connection)
                                .await
                                .map_err(write_err)?;
                            let Some(row) = row else {
                                return Err(not_found_message(
                                    "Policy assignment not found.",
                                )
                                .into());
                            };
                            let effective_from: String =
                                row.try_get("effective_from").map_err(write_err)?;
                            let version = i64::from(
                                row.try_get::<i32, _>("version").map_err(write_err)?,
                            );
                            if version != *expected_version {
                                return Err(conflict(
                                    "STALE_VERSION",
                                    "The assignment changed. Reload before editing.",
                                )
                                .into());
                            }
                            if effective_to < &effective_from {
                                return Err(invalid(
                                    "LEAVE_DATE_RANGE",
                                    "End must not precede the assignment start.",
                                )
                                .into());
                            }
                        }
                        AdminInput::Type { .. } | AdminInput::Calendar { .. } => {}
                    }
                    let id = format!("leave-{}-{}", input.resource(), uuid::Uuid::new_v4());
                    run_accruals(&mut *connection, &company, &today, now, production).await?;
                    match &input {
                        AdminInput::Type {
                            code,
                            name,
                            description,
                            tracked,
                            evidence_after_units,
                            evidence_note,
                        } => {
                            sqlx::query(SQL_LEAVE_ADMIN_INSERT_TYPE)
                                .bind(&id)
                                .bind(&company)
                                .bind(code)
                                .bind(name)
                                .bind(description)
                                .bind(tracked)
                                .bind(evidence_after_units)
                                .bind(evidence_note)
                                .bind(&today)
                                .bind(&who.user_id)
                                .bind(now)
                                .bind(now)
                                .execute(&mut *connection)
                                .await
                                .map_err(write_err)?;
                        }
                        AdminInput::Calendar { name, timezone } => {
                            sqlx::query(SQL_LEAVE_ADMIN_INSERT_CALENDAR)
                                .bind(&id)
                                .bind(&company)
                                .bind(name)
                                .bind(timezone)
                                .bind(&who.user_id)
                                .bind(now)
                                .execute(&mut *connection)
                                .await
                                .map_err(write_err)?;
                        }
                        AdminInput::Policy {
                            policy_key,
                            version,
                            name,
                            effective_from,
                            effective_to,
                            timezone,
                            workweek,
                            allow_negative,
                            rules,
                        } => {
                            let workweek_json = serde_json::to_string(workweek)
                                .map_err(|_| TxError::Business(unavailable()))?;
                            sqlx::query(SQL_LEAVE_ADMIN_INSERT_POLICY)
                                .bind(&id)
                                .bind(&company)
                                .bind(policy_key)
                                .bind(version)
                                .bind(name)
                                .bind(effective_from)
                                .bind(effective_to)
                                .bind(timezone)
                                .bind(&workweek_json)
                                .bind(allow_negative)
                                .bind(&who.user_id)
                                .bind(now)
                                .execute(&mut *connection)
                                .await
                                .map_err(write_err)?;
                            for rule in rules {
                                sqlx::query(SQL_LEAVE_ADMIN_INSERT_RULE)
                                    .bind(&id)
                                    .bind(&rule.leave_type_id)
                                    .bind(&rule.grant_kind)
                                    .bind(rule.grant_units)
                                    .bind(rule.accrual_units)
                                    .bind(&rule.accrual_period)
                                    .bind(rule.carryover_limit)
                                    .bind(rule.employee_eligible)
                                    .bind(rule.contractor_eligible)
                                    .bind(rule.evidence_min_units)
                                    .bind(&rule.evidence_purpose)
                                    .bind(rule.evidence_min_count)
                                    .bind(&rule.evidence_due_stage)
                                    .bind(rule.evidence_grace_days)
                                    .bind(&rule.evidence_note)
                                    .bind(&rule.leave_type_id)
                                    .bind(&company)
                                    .execute(&mut *connection)
                                    .await
                                    .map_err(write_err)?;
                            }
                        }
                        AdminInput::Holiday {
                            calendar_id,
                            date,
                            name,
                        } => {
                            sqlx::query(SQL_LEAVE_ADMIN_INSERT_HOLIDAY)
                                .bind(&id)
                                .bind(calendar_id)
                                .bind(date)
                                .bind(name)
                                .bind(calendar_id)
                                .bind(&company)
                                .execute(&mut *connection)
                                .await
                                .map_err(write_err)?;
                        }
                        AdminInput::Assignment {
                            engagement_id,
                            policy_version_id,
                            calendar_id,
                            effective_from,
                            effective_to,
                        } => {
                            let cascade_to = add_days(effective_from, -1);
                            for (overlap_id, _, _) in &overlaps {
                                sqlx::query(SQL_LEAVE_ADMIN_END_OVERLAP)
                                    .bind(&cascade_to)
                                    .bind(overlap_id)
                                    .execute(&mut *connection)
                                    .await
                                    .map_err(write_err)?;
                            }
                            sqlx::query(SQL_LEAVE_ADMIN_INSERT_ASSIGNMENT)
                                .bind(&id)
                                .bind(&company)
                                .bind(engagement_id)
                                .bind(policy_version_id)
                                .bind(calendar_id)
                                .bind(effective_from)
                                .bind(effective_to)
                                .bind(&who.user_id)
                                .bind(now)
                                .bind(engagement_id)
                                .bind(&company)
                                .execute(&mut *connection)
                                .await
                                .map_err(write_err)?;
                        }
                        AdminInput::AssignmentEnd { id: target, effective_to, .. } => {
                            sqlx::query(SQL_LEAVE_ADMIN_END_ASSIGNMENT)
                                .bind(effective_to)
                                .bind(target)
                                .bind(&company)
                                .execute(&mut *connection)
                                .await
                                .map_err(write_err)?;
                        }
                        AdminInput::Adjustment {
                            engagement_id,
                            leave_type_id,
                            units,
                            effective_date,
                            note,
                        } => {
                            sqlx::query(SQL_LEAVE_ADMIN_INSERT_ADJUSTMENT)
                                .bind(&id)
                                .bind(&company)
                                .bind(engagement_id)
                                .bind(leave_type_id)
                                .bind(units)
                                .bind(effective_date)
                                .bind(&key)
                                .bind(note)
                                .bind(&who.user_id)
                                .bind(now)
                                .execute(&mut *connection)
                                .await
                                .map_err(write_err)?;
                        }
                    }
                    let result = json!({"id": id});
                    insert_ledger(&mut *connection, &key, &who, &expected_hash, &result, now).await?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_err)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_keep_the_retained_scopes() {
        assert!(SQL_LEAVE_ADMIN_TYPES.contains("leave_types"));
        assert!(SQL_LEAVE_ADMIN_POLICIES.contains("leave_policy_versions"));
        assert!(SQL_LEAVE_ADMIN_POLICIES.contains("version,effective_from,effective_to"));
        assert!(SQL_LEAVE_ADMIN_CALENDARS.contains("leave_holiday_calendars"));
        assert!(SQL_LEAVE_ADMIN_ENGAGEMENTS.contains("e.status='active'"));
        assert!(SQL_LEAVE_ADMIN_ASSIGNMENTS.contains("leave_policy_assignments"));
        assert!(SQL_LEAVE_ADMIN_ELIGIBILITIES.contains("overtime_eligibility"));
        for sql in [
            SQL_LEAVE_ADMIN_TYPES,
            SQL_LEAVE_ADMIN_POLICIES,
            SQL_LEAVE_ADMIN_CALENDARS,
            SQL_LEAVE_ADMIN_ENGAGEMENTS,
            SQL_LEAVE_ADMIN_ASSIGNMENTS,
            SQL_LEAVE_ADMIN_ELIGIBILITIES,
        ] {
            assert!(!sql.contains('?'));
            assert!(!sql.contains("'leave_"));
        }
    }

    #[test]
    fn command_statements_keep_the_retained_scopes() {
        assert!(SQL_LEAVE_ADMIN_TIMEZONE.contains("pg_timezone_names"));
        assert!(SQL_LEAVE_ADMIN_TYPE_EXISTS.contains("leave_types"));
        assert!(SQL_LEAVE_ADMIN_ENGAGEMENT_EXISTS.contains("hr_engagements"));
        assert!(SQL_LEAVE_ADMIN_CALENDAR_EXISTS.contains("active=true"));
        assert!(SQL_LEAVE_ADMIN_POLICY_VERSION_EXISTS.contains("leave_policy_versions"));
        assert!(SQL_LEAVE_ADMIN_OVERLAPS.contains("9999-12-31"));
        assert!(SQL_LEAVE_ADMIN_ASSIGNMENT_ROW.contains("FOR UPDATE"));
        assert!(SQL_LEAVE_ADMIN_ACCRUAL_DUE.contains("leave_policy_rules"));
        assert!(SQL_LEAVE_ADMIN_INSERT_TYPE.contains("INSERT INTO leave_types"));
        assert!(SQL_LEAVE_ADMIN_INSERT_POLICY.contains("'active'"));
        assert!(SQL_LEAVE_ADMIN_INSERT_POLICY.contains("$9::jsonb"));
        assert!(SQL_LEAVE_ADMIN_INSERT_RULE.contains("requester_approvers_hr"));
        assert!(SQL_LEAVE_ADMIN_INSERT_HOLIDAY.contains("EXISTS"));
        assert!(SQL_LEAVE_ADMIN_INSERT_ASSIGNMENT.contains("WHERE EXISTS"));
        assert!(SQL_LEAVE_ADMIN_END_ASSIGNMENT.contains("version=version+1"));
        assert!(SQL_LEAVE_ADMIN_INSERT_ADJUSTMENT.contains("'adjustment'"));
        assert!(SQL_LEAVE_ADMIN_INSERT_ACCRUAL.contains("system:leave-accrual"));
        for sql in [
            SQL_LEAVE_ADMIN_OVERLAPS,
            SQL_LEAVE_ADMIN_ASSIGNMENT_ROW,
            SQL_LEAVE_ADMIN_ACCRUAL_DUE,
            SQL_LEAVE_ADMIN_BALANCE_AVAILABLE,
            SQL_LEAVE_ADMIN_INSERT_TYPE,
            SQL_LEAVE_ADMIN_INSERT_CALENDAR,
            SQL_LEAVE_ADMIN_INSERT_POLICY,
            SQL_LEAVE_ADMIN_INSERT_RULE,
            SQL_LEAVE_ADMIN_INSERT_HOLIDAY,
            SQL_LEAVE_ADMIN_END_OVERLAP,
            SQL_LEAVE_ADMIN_INSERT_ASSIGNMENT,
            SQL_LEAVE_ADMIN_END_ASSIGNMENT,
            SQL_LEAVE_ADMIN_INSERT_ADJUSTMENT,
            SQL_LEAVE_ADMIN_INSERT_ACCRUAL,
        ] {
            assert!(!sql.contains('?'), "{sql}");
        }
    }

    #[test]
    fn receipt_replay_is_scoped_to_persisted_actor_company_and_operation() {
        assert!(SQL_LEAVE_ADMIN_RECEIPT_REPLAY.contains("command_receipts"));
        assert!(SQL_LEAVE_ADMIN_RECEIPT_REPLAY.contains("command_id=$1"));
        assert!(SQL_LEAVE_ADMIN_RECEIPT_REPLAY.contains("operation=$2"));
        assert!(SQL_LEAVE_ADMIN_RECEIPT_REPLAY.contains("actor_id=$3"));
        assert!(SQL_LEAVE_ADMIN_RECEIPT_REPLAY.contains("record_id=$4"));
        assert!(SQL_LEAVE_ADMIN_RECEIPT_REPLAY.contains("authority_json::jsonb->>'companyId'=$5"));
        assert!(SQL_LEAVE_ADMIN_RECEIPT_REPLAY.contains("authority_json::jsonb->>'assignmentId'=$6"));
        assert!(SQL_LEAVE_ADMIN_RECEIPT_REPLAY.contains("authority_json::jsonb->>'userId'=$7"));
        assert!(!SQL_LEAVE_ADMIN_RECEIPT_REPLAY.contains('?'));
    }
}

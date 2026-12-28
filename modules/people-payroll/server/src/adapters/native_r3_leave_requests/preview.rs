//! Owner-local `previewLeave` parity (retained TypeScript
//! `application/leave-self-service.ts`): policy/type/holiday/roster/
//! balance/overlap reads are the registered `people_payroll_rd_leave_*`
//! plans with `?` renumbered to `$n`; `calculateLeaveDays` is ported
//! verbatim from the UI lib. Staff facts reuse the owner `staff_people`
//! predicate; the approver route is the full retained
//! `peopleRequestRoute` ([`PgLeaveRoutePort`]: department steps plus
//! the independent-HR tail and its reviewer blocker), the same port
//! the submit path binds. The purchased-read gate wraps the preview
//! exactly as retained `withWorkforcePurchasedRead`
//! (`people.workforce`, `history` purpose, then current People
//! authority; inert at the default `disabled` mode): capability
//! `people.workforce` for the Company, resolved from
//! `ERPX_PEOPLE_PACKAGE_ENFORCEMENT` as composition resolves it for
//! the summary router. The shared gate also backs the backend
//! write/detail purchase checks (see `backend.rs`).

use super::backend::PgLeaveRoutePort;
use crate::adapters::native_r3_leave_summary::{SQL_CURRENT_AUTHORITY, people_access_changed};
use crate::adapters::native_read_sql::{RD_LEAVE_REQUEST_ROW, read_statement};
use crate::adapters::staff_facts::staff_people;
use crate::application::leave::{LeaveRoutePort, LeaveRouteStep};
use crate::domain::leave::{evidence_policy_for, has_permission, valid_date};
use crate::domain::workforce::WorkforceCommandActor;
use erpx_commercial_server::public::capability_decision::PgCapabilityDecisionReader;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, current_package_catalogue,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::BTreeSet;
use std::time::{SystemTime, UNIX_EPOCH};

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_LEAVE_PREVIEW_UNAVAILABLE",
        "The leave preview is unavailable.",
    )
}

fn rule(code: &'static str, message: &'static str, status: FailureKind) -> BusinessError {
    BusinessError::new(status, code, message)
}

fn invalid(message: &'static str) -> BusinessError {
    rule("LEAVE_DATE_RANGE", message, FailureKind::InvalidInput)
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Leave request not found.",
    )
}

fn now_ms() -> Result<i64, BusinessError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .map_err(|_| unavailable())
}

/// Retained `peoplePackageEnforcementMode` resolution
/// (`development-package-enforcement.ts`): an unset value defaults to
/// disabled, an unknown value fails closed with the configuration
/// code, and any non-disabled mode requires the local environment.
/// Environment-free core, kept separate so the table can be pinned
/// without mutating the process environment (the sibling `inbox_*`
/// and calendar pattern, matching composition's `leave_r3`
/// `package_mode` for the summary router).
fn people_mode_for(
    raw_mode: Option<&str>,
    environment: Option<&str>,
) -> Result<PackageEnforcementMode, BusinessError> {
    let mode = match raw_mode.unwrap_or("disabled") {
        "disabled" => PackageEnforcementMode::Disabled,
        "shadow" => PackageEnforcementMode::Shadow,
        "enforced" => PackageEnforcementMode::Enforced,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != PackageEnforcementMode::Disabled && environment != Some("local") {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

pub(crate) fn people_enforcement_mode() -> Result<PackageEnforcementMode, BusinessError> {
    people_mode_for(
        std::env::var("ERPX_PEOPLE_PACKAGE_ENFORCEMENT")
            .ok()
            .as_deref(),
        std::env::var("ERPX_ENVIRONMENT").ok().as_deref(),
    )
}

/// Retained purchase capability + current-authority gate shared by
/// the preview read and the backend write/detail paths: disabled
/// mode opens untouched; otherwise the `people.workforce` capability
/// for `purpose` is required and the selected assignment must still
/// be the actor's current People authority (`PEOPLE_ACCESS_CHANGED`).
/// Capability first, authority second, as retained; shadow mode
/// observes without denying. Persistence failures surface as the
/// caller's `unavailable_error`.
pub(crate) async fn require_purchased_capability(
    connection: &mut PgConnection,
    actor: &WorkforceCommandActor,
    purpose: CapabilityPurpose,
    now: i64,
    unavailable_error: &BusinessError,
) -> Result<(), BusinessError> {
    let mode = people_enforcement_mode()?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(());
    }
    let company =
        CompanyId::new(actor.company_id.as_str()).map_err(|_| unavailable_error.clone())?;
    let catalogue = current_package_catalogue()?;
    let mut decisions = PgCapabilityDecisionReader::new(company, &mut *connection, &catalogue);
    decisions
        .require("people.workforce", purpose, mode, TimestampMillis::new(now))
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => unavailable_error.clone(),
        })?;
    let allowed: bool = sqlx::query_scalar(SQL_CURRENT_AUTHORITY)
        .bind(actor.assignment_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.company_id.as_str())
        .bind(now)
        .bind(actor.branch_id.as_ref().map(|id| id.as_str()))
        .bind(actor.department_id.as_ref().map(|id| id.as_str()))
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable_error.clone())?;
    if !allowed {
        return Err(people_access_changed());
    }
    Ok(())
}

/// Retained `withWorkforcePurchasedRead` for the preview read.
async fn require_purchased_read(
    connection: &mut PgConnection,
    actor: &WorkforceCommandActor,
) -> Result<(), BusinessError> {
    require_purchased_capability(
        connection,
        actor,
        CapabilityPurpose::History,
        now_ms()?,
        &unavailable(),
    )
    .await
}

pub(crate) fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0_usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// `leavePreviewSchema`: strict dates, segments default `full`.
#[derive(Clone, Debug)]
pub struct PreviewInput {
    pub leave_type_id: String,
    pub start_date: String,
    pub end_date: String,
    pub start_segment: String,
    pub end_segment: String,
    pub exclude_id: Option<String>,
}

fn segment(body: &Value, key: &str) -> Result<String, BusinessError> {
    match body.get(key) {
        None | Some(Value::Null) => Ok("full".to_owned()),
        Some(Value::String(value))
            if matches!(value.as_str(), "full" | "first_half" | "second_half") =>
        {
            Ok(value.clone())
        }
        _ => Err(rule(
            "VALIDATION_FAILED",
            "Invalid leave segment.",
            FailureKind::InvalidInput,
        )),
    }
}

pub fn parse_preview_input(body: &Value) -> Result<PreviewInput, BusinessError> {
    let text = |key: &str| -> Result<String, BusinessError> {
        body.get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty() && value.len() <= 180)
            .map(str::to_owned)
            .ok_or_else(|| {
                rule(
                    "VALIDATION_FAILED",
                    "Invalid leave preview.",
                    FailureKind::InvalidInput,
                )
            })
    };
    let date = |key: &str| -> Result<String, BusinessError> {
        let value = text(key)?;
        if !valid_date(&value) {
            return Err(rule(
                "VALIDATION_FAILED",
                "Invalid leave preview date.",
                FailureKind::InvalidInput,
            ));
        }
        Ok(value)
    };
    // TS route: `typeof raw.id === "string" ? (await getLeave(...)).id : null`.
    // `leavePreviewSchema` does not carry `id`; any non-string is absent,
    // and a string (even empty) goes through the getLeave visibility read.
    let exclude_id = match body.get("id") {
        Some(Value::String(id)) => Some(id.clone()),
        _ => None,
    };
    let input = PreviewInput {
        leave_type_id: text("leaveTypeId")?,
        start_date: date("startDate")?,
        end_date: date("endDate")?,
        start_segment: segment(body, "startSegment")?,
        end_segment: segment(body, "endSegment")?,
        exclude_id,
    };
    if input.end_date < input.start_date {
        return Err(invalid("End date must be on or after the start date."));
    }
    if days_between(&input.start_date, &input.end_date) > 365 {
        return Err(invalid(
            "A request can cover at most 366 calendar dates. Split longer periods into separate requests.",
        ));
    }
    Ok(input)
}

/// Days since 1970-01-01 for a valid `YYYY-MM-DD` date (Hinnant's algorithm).
pub fn days_from_civil(date: &str) -> i64 {
    let (year, month, day) = (
        date[0..4].parse::<i64>().unwrap_or(0),
        date[5..7].parse::<i64>().unwrap_or(0),
        date[8..10].parse::<i64>().unwrap_or(0),
    );
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn civil_from_days(days: i64) -> String {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}-{day:02}")
}

pub fn add_days(date: &str, days: i64) -> String {
    civil_from_days(days_from_civil(date) + days)
}

pub fn days_between(start: &str, end: &str) -> i64 {
    days_from_civil(end) - days_from_civil(start)
}

/// ISO weekday Monday=1..Sunday=7 (1970-01-01 was Thursday=4).
pub fn iso_weekday(date: &str) -> i64 {
    (days_from_civil(date) + 3).rem_euclid(7) + 1
}

#[derive(Clone, Debug)]
pub struct CalculationDay {
    pub date: String,
    pub segment: String,
    pub units: f64,
    pub source: &'static str,
}

fn boundary_segment(date: &str, input: &PreviewInput) -> Result<String, BusinessError> {
    if input.start_date == input.end_date {
        if input.start_segment == "full" && input.end_segment == "full" {
            return Ok("full".to_owned());
        }
        if input.start_segment != "full"
            && input.end_segment != "full"
            && input.start_segment != input.end_segment
        {
            return Err(invalid("Invalid single day segments."));
        }
        return Ok(if input.start_segment != "full" {
            input.start_segment.clone()
        } else {
            input.end_segment.clone()
        });
    }
    if date == input.start_date {
        return Ok(input.start_segment.clone());
    }
    if date == input.end_date {
        return Ok(input.end_segment.clone());
    }
    Ok("full".to_owned())
}

/// Verbatim port of the UI `calculateLeaveDays`.
pub fn calculate_leave_days(
    input: &PreviewInput,
    workweek: &[i64],
    holidays: &BTreeSet<String>,
    roster_dates: &BTreeSet<String>,
    roster_published: &BTreeSet<String>,
) -> Result<Vec<CalculationDay>, BusinessError> {
    if input.end_date < input.start_date {
        return Err(invalid("End before start."));
    }
    if days_between(&input.start_date, &input.end_date) > 365 {
        return Err(invalid("Date range too long."));
    }
    let mut days = Vec::new();
    let mut date = input.start_date.clone();
    loop {
        let roster_controls = roster_published.contains(&date);
        let skip = (!roster_controls && holidays.contains(&date))
            || (roster_controls && !roster_dates.contains(&date))
            || (!roster_controls && !workweek.contains(&iso_weekday(&date)));
        if !skip {
            let segment = boundary_segment(&date, input)?;
            days.push(CalculationDay {
                date: date.clone(),
                segment: segment.clone(),
                units: if segment == "full" { 1.0 } else { 0.5 },
                source: if roster_controls {
                    "roster"
                } else {
                    "workweek"
                },
            });
        }
        if date == input.end_date {
            break;
        }
        date = add_days(&date, 1);
    }
    Ok(days)
}

pub fn parse_workweek(value: &Value) -> Vec<i64> {
    let parsed: Option<Vec<i64>> = match value {
        Value::Array(items) => items.iter().map(Value::as_i64).collect(),
        Value::String(text) => serde_json::from_str::<Vec<i64>>(text).ok(),
        _ => None,
    };
    match parsed {
        Some(days) if !days.is_empty() && days.iter().all(|day| (1..=7).contains(day)) => days,
        _ => vec![1, 2, 3, 4, 5],
    }
}

pub const SQL_POLICY_FOR: &str = "SELECT a.id assignment_id,p.id policy_version_id,p.name policy_name,p.version policy_version,p.timezone,p.workweek_json,p.allow_negative,a.holiday_calendar_id FROM leave_policy_assignments a JOIN leave_policy_versions p ON p.id=a.policy_version_id AND p.company_id=a.company_id WHERE a.company_id=$1 AND a.engagement_id=$2 AND p.status='active' AND a.effective_from<=$3 AND (a.effective_to IS NULL OR a.effective_to>=$4) AND p.effective_from<=$5 AND (p.effective_to IS NULL OR p.effective_to>=$6) ORDER BY a.effective_from DESC,p.version DESC";
pub const SQL_PREVIEW_TYPE: &str = "SELECT t.id,t.code,t.name,t.description,t.tracked,t.evidence_after_units,t.evidence_note,r.evidence_min_units,r.evidence_purpose,r.evidence_min_count,r.evidence_due_stage,r.evidence_grace_days,r.evidence_note rule_evidence_note,r.evidence_privacy,r.grant_kind,r.grant_units,r.accrual_units,r.accrual_period,r.carryover_limit,r.employee_eligible,r.contractor_eligible FROM leave_types t JOIN leave_policy_rules r ON r.leave_type_id=t.id AND r.policy_version_id=$1 WHERE t.id=$2 AND t.company_id=$3 AND t.active=true AND t.effective_from<=$4 AND (t.effective_to IS NULL OR t.effective_to>=$5)";
pub const SQL_PREVIEW_HOLIDAYS: &str = "SELECT holiday_date::text holiday_date FROM leave_holidays WHERE calendar_id=$1 AND holiday_date BETWEEN $2 AND $3";
pub const SQL_PREVIEW_PUBLISHED: &str = "SELECT week_start::text week_start FROM people_roster_weeks WHERE company_id=$1 AND state='published' AND department_id IS NOT DISTINCT FROM $2 AND week_start::date<=$3::date AND week_start::date+6>=$4::date";
pub const SQL_PREVIEW_ROSTER_DATES: &str = "SELECT DISTINCT s.local_date::text local_date FROM people_roster_assignments a JOIN people_roster_shifts s ON s.id=a.shift_id JOIN people_roster_weeks w ON w.id=s.week_id WHERE w.company_id=$1 AND w.state='published' AND a.engagement_id=$2 AND a.state='assigned' AND s.state='active' AND s.local_date BETWEEN $3 AND $4";
pub const SQL_PREVIEW_CANDIDATES: &str = "SELECT r.id,r.number,r.state,s.leave_date::text leave_date,s.segment FROM leave_requests r JOIN leave_day_segments s ON s.request_id=r.id WHERE r.company_id=$1 AND r.engagement_id=$2 AND r.id IS DISTINCT FROM $3 AND r.state IN ('pending_approval','approved') AND s.leave_date BETWEEN $4 AND $5";
pub const SQL_PREVIEW_LEGACY: &str = "SELECT r.id,r.number,r.state FROM leave_requests r WHERE r.company_id=$1 AND r.engagement_id=$2 AND r.id IS DISTINCT FROM $3 AND r.state IN ('pending_approval','approved') AND r.start_date<=$4 AND coalesce(r.end_date,r.start_date)>=$5 AND NOT EXISTS(SELECT 1 FROM leave_day_segments s WHERE s.request_id=r.id)";
pub const SQL_PREVIEW_APPROVERS: &str =
    "SELECT user_id,legal_name FROM hr_people WHERE company_id=$1 AND user_id=ANY($2::text[])";
pub const SQL_BALANCE: &str = "SELECT coalesce(sum(units),0)::float8 available,coalesce(-sum(units) FILTER (WHERE kind IN ('reservation','reservation_release')),0)::float8 reserved,coalesce(-sum(units) FILTER (WHERE kind IN ('usage','usage_reversal')),0)::float8 used,coalesce(sum(units) FILTER (WHERE kind='accrual'),0)::float8 accrued FROM leave_balance_entries WHERE company_id=$1 AND engagement_id=$2 AND leave_type_id=$3 AND entitlement_year=$4";

#[derive(Clone, Debug)]
struct PolicyMatch {
    assignment_id: String,
    policy_version_id: String,
    policy_name: String,
    policy_version: i64,
    timezone: String,
    workweek_json: Value,
    allow_negative: bool,
    holiday_calendar_id: Option<String>,
}

#[derive(Clone, Debug, Default)]
struct Balance {
    available: f64,
    reserved: f64,
    used: f64,
    accrued: f64,
}

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get(column).map_err(|_| unavailable())
}

fn opt_text(row: &sqlx::postgres::PgRow, column: &str) -> Result<Option<String>, BusinessError> {
    row.try_get(column).map_err(|_| unavailable())
}

fn num(row: &sqlx::postgres::PgRow, column: &str) -> Result<Value, BusinessError> {
    if let Ok(value) = row.try_get::<Option<f64>, _>(column) {
        return Ok(value.map_or(Value::Null, |v| json!(v)));
    }
    if let Ok(value) = row.try_get::<Option<i64>, _>(column) {
        return Ok(value.map_or(Value::Null, Value::from));
    }
    Err(unavailable())
}

async fn policy_for(
    connection: &mut PgConnection,
    company: &str,
    engagement: &str,
    date: &str,
) -> Result<Vec<PolicyMatch>, BusinessError> {
    let rows = sqlx::query(SQL_POLICY_FOR)
        .bind(company)
        .bind(engagement)
        .bind(date)
        .bind(date)
        .bind(date)
        .bind(date)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let mut matches = Vec::new();
    for row in &rows {
        let workweek_json = row
            .try_get::<Value, _>("workweek_json")
            .unwrap_or_else(|_| {
                row.try_get::<String, _>("workweek_json")
                    .map(Value::String)
                    .unwrap_or(Value::Null)
            });
        matches.push(PolicyMatch {
            assignment_id: text(row, "assignment_id")?,
            policy_version_id: text(row, "policy_version_id")?,
            policy_name: text(row, "policy_name")?,
            policy_version: row
                .try_get::<i32, _>("policy_version")
                .map(i64::from)
                .or_else(|_| row.try_get::<i64, _>("policy_version"))
                .map_err(|_| unavailable())?,
            timezone: text(row, "timezone")?,
            workweek_json,
            allow_negative: row.try_get("allow_negative").map_err(|_| unavailable())?,
            holiday_calendar_id: opt_text(row, "holiday_calendar_id")?,
        });
    }
    Ok(matches)
}

async fn balance(
    connection: &mut PgConnection,
    company: &str,
    engagement: &str,
    leave_type: &str,
    year: i64,
) -> Result<Balance, BusinessError> {
    let row = sqlx::query(SQL_BALANCE)
        .bind(company)
        .bind(engagement)
        .bind(leave_type)
        .bind(year)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(Balance {
        available: row.try_get("available").map_err(|_| unavailable())?,
        reserved: row.try_get("reserved").map_err(|_| unavailable())?,
        used: row.try_get("used").map_err(|_| unavailable())?,
        accrued: row.try_get("accrued").map_err(|_| unavailable())?,
    })
}

/// Retained TS route's `(await getLeave(holdingId, id, actor)).id`:
/// the registered `people_payroll_rd_leave_request_row` visibility
/// read (creator, decider, approver participant, or evidence
/// reader), bound in the retained TS order. Missing or invisible
/// id is the TS 404 `NOT_FOUND` "Leave request not found.".
async fn resolve_exclude_id(
    connection: &mut PgConnection,
    actor: &WorkforceCommandActor,
    exclude_id: &str,
) -> Result<String, BusinessError> {
    let statement = read_statement(RD_LEAVE_REQUEST_ROW).ok_or_else(unavailable)?;
    if statement.bind_count != 9 {
        return Err(unavailable());
    }
    let evidence_reader = has_permission(actor, "leave.evidence.read");
    let user = actor.user_id.as_str();
    let row = sqlx::query(sqlx::AssertSqlSafe(numbered(statement.sql)))
        .bind(exclude_id)
        .bind(actor.company_id.as_str())
        .bind(user)
        .bind(user)
        .bind(user)
        .bind(actor.assignment_id.as_str())
        .bind(user)
        .bind(actor.assignment_id.as_str())
        .bind(evidence_reader)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(not_found)?;
    text(&row, "id")
}

/// Retained `previewLeave` on a caller-owned connection. The
/// purchased-read gate wraps the preview as retained
/// `withWorkforcePurchasedRead` (route parse first, as the TS route
/// parses before calling; the TS `getLeave` exclude read carries the
/// same gate, so no ordering is observable in disabled mode). A string
/// `body.id` is resolved through the TS `getLeave` visibility read
/// (before any staff/policy work, as the TS route evaluates it as
/// the `previewLeave` argument) and threaded as the overlap
/// exclude-id; absent/non-string `id` previews a new request.
pub async fn preview_leave(
    connection: &mut PgConnection,
    actor: &WorkforceCommandActor,
    body: &Value,
) -> Result<Value, BusinessError> {
    let mut input = parse_preview_input(body)?;
    require_purchased_read(connection, actor).await?;
    if let Some(exclude_id) = input.exclude_id.clone() {
        input.exclude_id = Some(resolve_exclude_id(connection, actor, &exclude_id).await?);
    }
    let company = actor.company_id.as_str();
    let people = staff_people(connection, company)
        .await
        .map_err(|_| unavailable())?;
    let staff_rows: Vec<_> = people
        .iter()
        .filter(|p| p.user_id == actor.user_id)
        .collect();
    let staff = match staff_rows.as_slice() {
        [one] => *one,
        rows => {
            return Err(rule(
                "STAFF_LINK_REQUIRED",
                if rows.len() > 1 {
                    "Multiple active engagements need correction before this action."
                } else {
                    "An active employee or contractor engagement and account are required in this company."
                },
                FailureKind::Conflict,
            ));
        }
    };
    let engagement_row = sqlx::query(
        "SELECT start_date::text start_date,end_date::text end_date,worker_type FROM hr_engagements WHERE id=$1 AND company_id=$2",
    )
    .bind(&staff.engagement_id)
    .bind(company)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?
    .ok_or_else(unavailable)?;
    let staff_start: String = text(&engagement_row, "start_date")?;
    let staff_end: Option<String> = opt_text(&engagement_row, "end_date")?;
    let worker_type: String = text(&engagement_row, "worker_type")?;

    let matches = policy_for(connection, company, &staff.engagement_id, &input.start_date).await?;
    if matches.len() > 1 && matches[0].assignment_id != matches[1].assignment_id {
        return Err(rule(
            "LEAVE_POLICY_AMBIGUOUS",
            "HR must resolve overlapping leave policy assignments.",
            FailureKind::Conflict,
        ));
    }
    let Some(policy) = matches.into_iter().next() else {
        return Err(rule(
            "LEAVE_POLICY_REQUIRED",
            "HR setup required: ask HR to assign a leave policy to your active engagement.",
            FailureKind::Conflict,
        ));
    };

    let type_row = sqlx::query(SQL_PREVIEW_TYPE)
        .bind(&policy.policy_version_id)
        .bind(&input.leave_type_id)
        .bind(company)
        .bind(&input.start_date)
        .bind(&input.end_date)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(|| {
            rule(
                "LEAVE_TYPE_UNAVAILABLE",
                "This leave type is not available under the assigned policy for those dates.",
                FailureKind::InvalidInput,
            )
        })?;
    let contractor: bool = type_row
        .try_get("contractor_eligible")
        .map_err(|_| unavailable())?;
    let employee: bool = type_row
        .try_get("employee_eligible")
        .map_err(|_| unavailable())?;
    if !(if worker_type == "contractor" {
        contractor
    } else {
        employee
    }) {
        return Err(rule(
            "LEAVE_INELIGIBLE",
            "This leave type is not available to your engagement. Ask HR to review your policy eligibility.",
            FailureKind::Conflict,
        ));
    }
    if input.start_date < staff_start
        || staff_end
            .as_deref()
            .is_some_and(|end| input.end_date.as_str() > end)
    {
        return Err(rule(
            "LEAVE_ENGAGEMENT_DATES",
            "The dates must fall within your engagement.",
            FailureKind::InvalidInput,
        ));
    }
    let mut date = input.start_date.clone();
    loop {
        let day_matches = policy_for(connection, company, &staff.engagement_id, &date).await?;
        let same = day_matches.first().is_some_and(|m| {
            m.policy_version_id == policy.policy_version_id
                && m.assignment_id == policy.assignment_id
        });
        if !same {
            return Err(rule(
                "LEAVE_POLICY_BOUNDARY",
                "A policy changes during this range. Create a separate request for each policy period so each calculation can be reviewed independently.",
                FailureKind::Conflict,
            ));
        }
        if date == input.end_date {
            break;
        }
        date = add_days(&date, 1);
    }
    let _ = policy.policy_name.clone();
    preview_tail(
        connection,
        PreviewTail {
            actor,
            input: &input,
            policy: &policy,
            type_row: &type_row,
            staff,
        },
    )
    .await
}

struct PreviewTail<'a> {
    actor: &'a WorkforceCommandActor,
    input: &'a PreviewInput,
    policy: &'a PolicyMatch,
    type_row: &'a sqlx::postgres::PgRow,
    staff: &'a crate::adapters::staff_facts::StaffPersonFact,
}

async fn preview_tail(
    connection: &mut PgConnection,
    tail: PreviewTail<'_>,
) -> Result<Value, BusinessError> {
    let PreviewTail {
        actor,
        input,
        policy,
        type_row,
        staff,
    } = tail;
    let company = actor.company_id.as_str();
    let holidays: BTreeSet<String> = match &policy.holiday_calendar_id {
        Some(calendar) => {
            let rows = sqlx::query(SQL_PREVIEW_HOLIDAYS)
                .bind(calendar)
                .bind(&input.start_date)
                .bind(&input.end_date)
                .fetch_all(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            rows.iter()
                .map(|r| text(r, "holiday_date"))
                .collect::<Result<_, _>>()?
        }
        None => BTreeSet::new(),
    };
    let published_rows = sqlx::query(SQL_PREVIEW_PUBLISHED)
        .bind(company)
        .bind(&staff.department_id)
        .bind(&input.end_date)
        .bind(&input.start_date)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let mut roster_published = BTreeSet::new();
    for row in &published_rows {
        let week_start = text(row, "week_start")?;
        let week_start = week_start.get(..10).unwrap_or(&week_start).to_owned();
        for offset in 0..7 {
            roster_published.insert(add_days(&week_start, offset));
        }
    }
    let roster_rows = sqlx::query(SQL_PREVIEW_ROSTER_DATES)
        .bind(company)
        .bind(&staff.engagement_id)
        .bind(&input.start_date)
        .bind(&input.end_date)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let roster_dates: BTreeSet<String> = roster_rows
        .iter()
        .map(|r| text(r, "local_date"))
        .collect::<Result<_, _>>()?;
    let workweek = parse_workweek(&policy.workweek_json);
    let days = calculate_leave_days(
        input,
        &workweek,
        &holidays,
        &roster_dates,
        &roster_published,
    )?;
    let units: f64 = days.iter().map(|d| d.units).sum();
    if units == 0.0 {
        return Err(rule(
            "NO_WORKING_DAYS",
            "The selected range contains no scheduled working days.",
            FailureKind::InvalidInput,
        ));
    }
    let type_id: String = text(type_row, "id")?;
    let tracked: bool = type_row.try_get("tracked").map_err(|_| unavailable())?;
    let current = balance(
        connection,
        company,
        &staff.engagement_id,
        &type_id,
        input.start_date[..4]
            .parse::<i64>()
            .map_err(|_| unavailable())?,
    )
    .await?;
    let legacy_rows = sqlx::query(SQL_PREVIEW_LEGACY)
        .bind(company)
        .bind(&staff.engagement_id)
        .bind(input.exclude_id.as_deref())
        .bind(&input.end_date)
        .bind(&input.start_date)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let candidate_rows = sqlx::query(SQL_PREVIEW_CANDIDATES)
        .bind(company)
        .bind(&staff.engagement_id)
        .bind(input.exclude_id.as_deref())
        .bind(&input.start_date)
        .bind(&input.end_date)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let mut overlaps: Vec<Value> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for row in &legacy_rows {
        let id = text(row, "id")?;
        if seen.insert(id.clone()) {
            overlaps.push(
                json!({"id": id, "number": text(row, "number")?, "state": text(row, "state")?}),
            );
        }
    }
    for row in &candidate_rows {
        let id = text(row, "id")?;
        let leave_date = text(row, "leave_date")?;
        let segment = text(row, "segment")?;
        let hit = days.iter().any(|d| {
            d.date == leave_date
                && (d.segment == "full" || segment == "full" || d.segment == segment)
        });
        if hit && seen.insert(id.clone()) {
            overlaps.push(
                json!({"id": id, "number": text(row, "number")?, "state": text(row, "state")?}),
            );
        }
    }
    let mut years: Vec<i64> = Vec::new();
    for day in &days {
        let year: i64 = day.date[..4].parse().map_err(|_| unavailable())?;
        if !years.contains(&year) {
            years.push(year);
        }
    }
    let mut accounts = Vec::new();
    for year in &years {
        let bal = balance(connection, company, &staff.engagement_id, &type_id, *year).await?;
        let year_units: f64 = days
            .iter()
            .filter(|d| d.date.starts_with(&year.to_string()))
            .map(|d| d.units)
            .sum();
        accounts.push(json!({"year": year, "units": year_units, "available": bal.available, "reserved": bal.reserved, "used": bal.used, "accrued": bal.accrued}));
    }
    // Retained `peopleRequestRoute`: department steps plus the
    // independent-HR tail, through the same owner port the submit
    // path binds ([`PgLeaveRoutePort`]). Its blocked reason (missing
    // department route or no independent HR reviewer) surfaces in
    // `blockers` below with empty steps, exactly as retained.
    let mut route_port = PgLeaveRoutePort;
    let route = route_port
        .route(
            Some(connection),
            company,
            &actor.user_id,
            TimestampMillis::new(now_ms()?),
        )
        .await?;
    let approver_ids: Vec<String> = route.steps.iter().map(|s| s.user_id.clone()).collect();
    let mut approver_names: std::collections::BTreeMap<String, String> =
        std::collections::BTreeMap::new();
    if !approver_ids.is_empty() {
        let literal = format!(
            "{{{}}}",
            approver_ids
                .iter()
                .map(|id| id.replace(['{', '}', ',', '"'], ""))
                .collect::<Vec<_>>()
                .join(",")
        );
        let rows = sqlx::query(SQL_PREVIEW_APPROVERS)
            .bind(company)
            .bind(literal)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        for row in &rows {
            approver_names.insert(text(row, "user_id")?, text(row, "legal_name")?);
        }
    }
    let mut blockers: Vec<String> = Vec::new();
    for item in &overlaps {
        blockers.push(format!(
            "Overlaps {} ({}).",
            item.get("number")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            item.get("state")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .replace('_', " ")
        ));
    }
    if let Some(reason) = &route.blocked_reason {
        blockers.push(reason.clone());
    }
    if tracked && !policy.allow_negative {
        for account in &accounts {
            let available = account
                .get("available")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let requested = account.get("units").and_then(Value::as_f64).unwrap_or(0.0);
            if available < requested {
                blockers.push(format!(
                    "{}: insufficient balance ({} available, {} requested).",
                    account.get("year").and_then(Value::as_i64).unwrap_or(0),
                    available,
                    requested
                ));
            }
        }
    }
    let rule_row = crate::domain::leave::LeaveEvidencePolicyRule {
        evidence_min_units: num(type_row, "evidence_min_units")?.as_f64(),
        evidence_purpose: opt_text(type_row, "evidence_purpose")?,
        evidence_min_count: num(type_row, "evidence_min_count")?.as_i64().unwrap_or(0),
        evidence_due_stage: opt_text(type_row, "evidence_due_stage")?
            .unwrap_or_else(|| "before_final_approval".to_owned()),
        evidence_grace_days: num(type_row, "evidence_grace_days")?.as_i64().unwrap_or(0),
        evidence_note: opt_text(type_row, "rule_evidence_note")?.unwrap_or_default(),
        evidence_privacy: opt_text(type_row, "evidence_privacy")?
            .unwrap_or_else(|| "requester_approvers_hr".to_owned()),
        allow_negative: policy.allow_negative,
        tracked,
    };
    let evidence = evidence_policy_for(units, None, Some(&rule_row));
    let evidence_json = crate::domain::leave::evidence_policy_json(&evidence)?;
    let leave_type = json!({
        "id": type_id,
        "code": text(type_row, "code")?,
        "name": text(type_row, "name")?,
        "description": text(type_row, "description")?,
        "tracked": tracked,
        "evidence_after_units": num(type_row, "evidence_after_units")?,
        "evidence_note": text(type_row, "evidence_note")?,
        "evidence_min_units": num(type_row, "evidence_min_units")?,
        "evidence_purpose": opt_text(type_row, "evidence_purpose")?,
        "evidence_min_count": num(type_row, "evidence_min_count")?,
        "evidence_due_stage": text(type_row, "evidence_due_stage")?,
        "evidence_grace_days": num(type_row, "evidence_grace_days")?,
        "rule_evidence_note": text(type_row, "rule_evidence_note")?,
        "evidence_privacy": text(type_row, "evidence_privacy")?,
        "grant_kind": text(type_row, "grant_kind")?,
        "grant_units": num(type_row, "grant_units")?,
        "accrual_units": num(type_row, "accrual_units")?,
        "accrual_period": opt_text(type_row, "accrual_period")?,
        "carryover_limit": num(type_row, "carryover_limit")?,
        "employee_eligible": employee_of(type_row)?,
        "contractor_eligible": contractor_of(type_row)?,
    });
    let approver_route = approver_route_json(&route.steps, &approver_names);
    let can_submit = blockers.is_empty();
    Ok(json!({
        "accounts": accounts,
        "leaveType": leave_type,
        "policy": {
            "id": policy.policy_version_id,
            "name": policy.policy_name,
            "version": policy.policy_version,
            "timezone": policy.timezone,
            "workweek": workweek,
            "allowNegative": policy.allow_negative,
            "holidayCalendarId": policy.holiday_calendar_id,
        },
        "days": days.iter().map(|d| json!({"date": d.date, "segment": d.segment, "units": d.units, "source": d.source})).collect::<Vec<_>>(),
        "units": units,
        "balanceBefore": current.available,
        "balanceAfter": if tracked { json!(current.available - units) } else { Value::Null },
        "evidence": evidence_json,
        "evidenceRequired": evidence.required,
        "evidenceNote": evidence.note,
        "overlaps": overlaps,
        "approverRoute": approver_route,
        "blockers": blockers,
        "canSubmit": can_submit,
    }))
}

/// Retained `approverRoute` projection: the independent-HR step
/// (`authority == "hr_admin"`) is `HR review`, every department step
/// is `Manager review`; a step user with no person row keeps the
/// retained `Assigned reviewer` fallback name.
fn approver_route_json(
    steps: &[LeaveRouteStep],
    names: &std::collections::BTreeMap<String, String>,
) -> Vec<Value> {
    steps
        .iter()
        .map(|step| {
            json!({
                "stage": if step.authority == "hr_admin" { "HR review" } else { "Manager review" },
                "userId": step.user_id,
                "name": names.get(&step.user_id).cloned().unwrap_or_else(|| "Assigned reviewer".to_owned()),
            })
        })
        .collect()
}

fn employee_of(row: &sqlx::postgres::PgRow) -> Result<bool, BusinessError> {
    row.try_get("employee_eligible").map_err(|_| unavailable())
}

fn contractor_of(row: &sqlx::postgres::PgRow) -> Result<bool, BusinessError> {
    row.try_get("contractor_eligible")
        .map_err(|_| unavailable())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(start: &str, end: &str) -> PreviewInput {
        PreviewInput {
            leave_type_id: "type".into(),
            start_date: start.into(),
            end_date: end.into(),
            start_segment: "full".into(),
            end_segment: "full".into(),
            exclude_id: None,
        }
    }

    fn preview_body(id: Value) -> Value {
        json!({
            "leaveTypeId": "t",
            "startDate": "2026-12-07",
            "endDate": "2026-12-11",
            "id": id,
        })
    }

    #[test]
    fn weekday_and_add_days_match_iso() {
        assert_eq!(iso_weekday("2026-12-07"), 1);
        assert_eq!(iso_weekday("2026-12-13"), 7);
        assert_eq!(add_days("2026-12-31", 1), "2027-01-01");
        assert_eq!(days_between("2026-01-01", "2027-01-01"), 365);
    }

    #[test]
    fn calculation_skips_weekends_and_holidays() {
        let days = calculate_leave_days(
            &input("2026-12-07", "2026-12-11"),
            &[1, 2, 3, 4, 5],
            &BTreeSet::from(["2026-12-09".to_owned()]),
            &BTreeSet::new(),
            &BTreeSet::new(),
        )
        .unwrap();
        assert_eq!(days.len(), 4);
        assert_eq!(days.iter().map(|d| d.units).sum::<f64>(), 4.0);
    }

    #[test]
    fn roster_published_week_controls_the_date() {
        let published = BTreeSet::from(["2026-12-12".to_owned()]);
        let days = calculate_leave_days(
            &input("2026-12-12", "2026-12-13"),
            &[1, 2, 3, 4, 5],
            &BTreeSet::new(),
            &BTreeSet::from(["2026-12-12".to_owned()]),
            &published,
        )
        .unwrap();
        assert_eq!(days.len(), 1);
        assert_eq!(days[0].source, "roster");
    }

    #[test]
    fn preview_input_rejects_inverted_range() {
        let err = parse_preview_input(
            &json!({"leaveTypeId":"t","startDate":"2026-12-10","endDate":"2026-12-09"}),
        )
        .unwrap_err();
        assert_eq!(err.code, "LEAVE_DATE_RANGE");
    }

    #[test]
    fn edit_preview_carries_exclude_id() {
        let parsed = parse_preview_input(&preview_body(json!("leave-1"))).unwrap();
        assert_eq!(parsed.exclude_id.as_deref(), Some("leave-1"));
        assert!(SQL_PREVIEW_CANDIDATES.contains("r.id IS DISTINCT FROM $3"));
        assert!(SQL_PREVIEW_LEGACY.contains("r.id IS DISTINCT FROM $3"));
    }

    #[test]
    fn new_request_preview_has_no_exclude_id() {
        let absent = parse_preview_input(&json!({
            "leaveTypeId": "t",
            "startDate": "2026-12-07",
            "endDate": "2026-12-11",
        }))
        .unwrap();
        assert_eq!(absent.exclude_id, None);
        for id in [Value::Null, json!(123), json!({"x": 1}), json!(["leave-1"])] {
            let parsed = parse_preview_input(&preview_body(id)).unwrap();
            assert_eq!(parsed.exclude_id, None);
        }
    }

    #[test]
    fn unknown_exclude_id_is_ts_not_found() {
        // A string id (even empty) takes the getLeave visibility read;
        // a miss there is the TS 404 below, never a silent no-exclude.
        let parsed = parse_preview_input(&preview_body(json!(""))).unwrap();
        assert_eq!(parsed.exclude_id.as_deref(), Some(""));
        let err = not_found();
        assert_eq!(err.kind, FailureKind::NotFound);
        assert_eq!(err.code, "NOT_FOUND");
        assert_eq!(err.message, "Leave request not found.");
    }

    #[test]
    fn exclude_row_plan_renumbers_to_nine_binds() {
        assert_eq!(numbered("SELECT ?::boolean, ?"), "SELECT $1::boolean, $2");
        let statement = read_statement(RD_LEAVE_REQUEST_ROW).expect("registered row plan");
        assert_eq!(statement.bind_count, 9);
        let sql = numbered(statement.sql);
        assert!(sql.contains("$9::boolean"));
        assert!(!sql.contains('?'));
    }

    #[test]
    fn people_mode_resolution_matches_retained_table() {
        // Unset defaults to disabled in every environment.
        assert_eq!(
            people_mode_for(None, None),
            Ok(PackageEnforcementMode::Disabled)
        );
        assert_eq!(
            people_mode_for(None, Some("local")),
            Ok(PackageEnforcementMode::Disabled)
        );
        assert_eq!(
            people_mode_for(Some("disabled"), Some("production")),
            Ok(PackageEnforcementMode::Disabled)
        );
        // Non-disabled modes require the local environment.
        assert_eq!(
            people_mode_for(Some("shadow"), Some("local")),
            Ok(PackageEnforcementMode::Shadow)
        );
        assert_eq!(
            people_mode_for(Some("enforced"), Some("local")),
            Ok(PackageEnforcementMode::Enforced)
        );
        for environment in [None, Some("production"), Some("staging")] {
            let err = people_mode_for(Some("shadow"), environment).unwrap_err();
            assert_eq!(err.kind, FailureKind::Unavailable);
            assert_eq!(err.code, "PACKAGE_ENFORCEMENT_ENVIRONMENT");
            assert_eq!(
                err.message,
                "Package enforcement is unavailable in this environment."
            );
        }
        // Unknown values fail closed with the configuration code.
        let err = people_mode_for(Some("loud"), Some("local")).unwrap_err();
        assert_eq!(err.kind, FailureKind::Unavailable);
        assert_eq!(err.code, "PACKAGE_ENFORCEMENT_CONFIGURATION");
        assert_eq!(err.message, "Package enforcement is unavailable.");
    }

    fn route_step(user_id: &str, authority: &str) -> LeaveRouteStep {
        LeaveRouteStep {
            user_id: user_id.to_owned(),
            authority: authority.to_owned(),
            candidate_user_ids: vec![user_id.to_owned()],
            required_role: None,
            stage: None,
            snapshot: None,
        }
    }

    #[test]
    fn approver_route_projects_hr_tail_as_hr_review() {
        // Retained `peopleRequestRoute` shape: department step(s)
        // then the independent-HR step (`hr_admin` / `hr_approval`).
        let steps = vec![
            route_step("mgr-1", "department"),
            LeaveRouteStep {
                stage: Some("hr_approval".to_owned()),
                ..route_step("hr-1", "hr_admin")
            },
        ];
        let names =
            std::collections::BTreeMap::from([("mgr-1".to_owned(), "Mali Manager".to_owned())]);
        let route = approver_route_json(&steps, &names);
        assert_eq!(route.len(), 2);
        assert_eq!(route[0]["stage"], "Manager review");
        assert_eq!(route[0]["userId"], "mgr-1");
        assert_eq!(route[0]["name"], "Mali Manager");
        assert_eq!(route[1]["stage"], "HR review");
        assert_eq!(route[1]["userId"], "hr-1");
        assert_eq!(route[1]["name"], "Assigned reviewer");
    }

    #[test]
    fn blocked_route_projects_no_approver_steps() {
        // Retained blocked `peopleRequestRoute` (e.g. no independent
        // HR reviewer) carries empty steps; the blocker sentence
        // surfaces via `route.blocked_reason`, never as a step.
        assert!(approver_route_json(&[], &std::collections::BTreeMap::new()).is_empty());
    }
}

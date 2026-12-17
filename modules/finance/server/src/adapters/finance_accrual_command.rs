//! Native Finance accrual schedule/run commands (create, decide, prepare, post).
//!
//! Owner successors of the retained TS chain
//! `application/accruals.ts` (`createAccruals`) over
//! `adapters/finance-accruals.ts` for
//! `POST .../finance/accrual-schedules`,
//! `POST .../finance/accrual-schedules/{id}/approve|cancel`,
//! `POST .../finance/accrual-schedules/{id}/prepare` and
//! `POST .../finance/accrual-runs/{id}/post`.
//! Reads execute the registered plans `finance_rd_accrual_account_pair`,
//! `finance_rd_accrual_schedule_point`, `finance_rd_accrual_open_periods`,
//! `finance_rd_accrual_existing_run`, `finance_rd_active_account_chart_id`
//! and `finance_rd_accrual_run_row` (`native_finance_read_sql.rs`) verbatim
//! on the caller's serializable unit; writes commit through the admitted
//! `collab_accrual_*` owner-write kinds with the workflow receipt envelope,
//! exactly like the TS `nativeFinanceCommit` transport. The retained guard
//! conditions (schedule version, schedule active, run prepared, period open)
//! are rechecked as the application reads above on the same locked unit
//! (the period-open recheck reads the run's own period row). Composition
//! owns the session, permissions, the purchase decision and the
//! serializable unit (see [`AccrualCommandFacts`]); this module rechecks
//! the decided facts and never mints authority.
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::native_finance_read_sql::{
    FINANCE_RD_ACCRUAL_ACCOUNT_PAIR, RD_ACCRUAL_EXISTING_RUN, RD_ACCRUAL_OPEN_PERIODS,
    RD_ACCRUAL_RUN_ROW, RD_ACCRUAL_SCHEDULE_POINT, RD_ACTIVE_ACCOUNT_CHART_ID, read_statement,
};
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const CREATE_KIND: &str = "collab_accrual_schedule";
const DECIDE_KIND: &str = "collab_accrual_schedule_decision";
const PREPARE_KIND: &str = "collab_accrual_run_prepare";
const POST_KIND: &str = "collab_accrual_run_post";

/// Exact browser request shape of `accrualScheduleSchema`. Unknown keys are
/// ignored (Zod strips them); `frequency` defaults to `monthly`.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AccrualScheduleInput {
    pub description: String,
    pub debit_account_id: String,
    pub credit_account_id: String,
    pub currency: String,
    pub total: String,
    pub start_date: String,
    pub end_date: String,
    pub frequency: String,
}

impl Default for AccrualScheduleInput {
    fn default() -> Self {
        Self {
            description: String::new(),
            debit_account_id: String::new(),
            credit_account_id: String::new(),
            currency: String::new(),
            total: String::new(),
            start_date: String::new(),
            end_date: String::new(),
            frequency: "monthly".to_owned(),
        }
    }
}

/// Exact browser request shape of `accrualScheduleDecisionSchema` /
/// `accrualRunPostSchema` (identical fields).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AccrualDecisionInput {
    pub expected_version: i64,
    pub reason: String,
}

/// Create result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AccrualCreateResult {
    pub id: String,
    pub description: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "periodCount")]
    pub period_count: i64,
    pub total: String,
}

/// Decide result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AccrualDecisionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// Prepare result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AccrualPrepareResult {
    pub id: String,
    #[serde(rename = "scheduleId")]
    pub schedule_id: String,
    #[serde(rename = "journalId")]
    pub journal_id: String,
    #[serde(rename = "periodStart")]
    pub period_start: String,
    #[serde(rename = "periodEnd")]
    pub period_end: String,
    #[serde(rename = "amountMinor")]
    pub amount_minor: i64,
    pub status: String,
    pub version: i64,
}

/// Post result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AccrualPostResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "journalId")]
    pub journal_id: String,
}

/// The decided Finance actor (organization ids only; no session or
/// permission is minted here). `authority` and `iam` mirror the TS
/// WorkContext facts the retained fingerprint binds.
#[derive(Clone, Debug)]
pub struct AccrualCommandActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub authority: Option<Value>,
    pub iam: Option<Value>,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Facts composition already proved: the `finance.write` / `finance.approve`
/// grants and the `finance.accounting` purchase decision for the command
/// purpose (`settle-existing` / `new-work` as the TS arm selects; a stored
/// receipt flips the purpose to `history`, which composition resolves).
/// When package enforcement is disabled the purchase fact is ignored,
/// exactly like the TS boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AccrualCommandFacts {
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// Validated create facts: trimmed description, uppercased currency.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedSchedule {
    pub description: String,
    pub debit_account_id: String,
    pub credit_account_id: String,
    pub currency: String,
    pub total: String,
    pub start_date: String,
    pub end_date: String,
    pub frequency: String,
}

/// Validated decision facts: trimmed reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedAccrualDecision {
    pub expected_version: i64,
    pub reason: String,
}

struct ScheduleRow {
    description: String,
    debit_account_id: String,
    credit_account_id: String,
    currency: String,
    total_minor: i64,
    start_date: String,
    end_date: String,
    next_run_date: String,
    frequency: String,
    status: String,
    version: i64,
    created_by: String,
}

struct RunRow {
    schedule_id: String,
    period_id: String,
    period_start: String,
    period_end: String,
    amount_minor: i64,
    journal_id: String,
    schedule_version: i64,
    prepared_by: String,
    status: String,
    version: i64,
    frequency: String,
    end_date: String,
    schedule_status: String,
    schedule_current_version: i64,
    journal_status: String,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_ACCRUAL_COMMAND_UNAVAILABLE",
        "The accrual command is unavailable.",
    )
    .into()
}

fn invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::invalid(code, message).into()
}

fn not_found(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::NotFound, code, message).into()
}

fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

fn permission_required() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
    .into()
}

fn package_required() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "An accounting product or included foundation is required.",
    )
    .into()
}

fn idempotency_conflict() -> Error {
    conflict(
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FINANCE_OWNER_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("FINANCE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Snapshot lock for the tables the accrual commands read and write.
pub async fn lock_finance_accrual_command_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_accrual_schedules,finance_accrual_schedule_runs,\
         finance_accrual_schedule_events,finance_accounts,finance_periods,\
         finance_journals,finance_journal_lines IN SHARE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
}

fn postgres_sql(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut position = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            position += 1;
            out.push('$');
            out.push_str(&position.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// JS string length (UTF-16 code units), the unit Zod min/max measure.
fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn valid_date(value: &str) -> bool {
    value.chars().count() == 10
        && value.as_bytes().get(4) == Some(&b'-')
        && value.as_bytes().get(7) == Some(&b'-')
        && time::Date::parse(
            value,
            &time::macros::format_description!("[year]-[month]-[day]"),
        )
        .is_ok()
}

fn valid_money(value: &str) -> bool {
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    !whole.is_empty()
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && fraction.is_none_or(|fraction| {
            (1..=2).contains(&fraction.chars().count()) && fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
}

/// `decimalToMinor(value, 2)` for the schema-validated unsigned shape.
/// Returns `None` on overflow past the JS safe-integer bound.
fn decimal_to_minor(value: &str) -> Option<i64> {
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (value, ""),
    };
    let padded = format!("{fraction:0<2}");
    let minor: i128 =
        whole.parse::<i128>().ok()?.checked_mul(100)? + padded.parse::<i128>().ok()?;
    i64::try_from(minor).ok()
}

/// `minorToDecimal(value, 2)`: always exactly two fraction digits.
fn minor_decimal(value: i64) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let absolute = value.unsigned_abs();
    format!("{sign}{}.{:02}", absolute / 100, absolute % 100)
}

fn frequency_months(frequency: &str) -> i64 {
    match frequency {
        "annual" => 12,
        "quarterly" => 3,
        _ => 1,
    }
}

/// Days-from-civil (Howard Hinnant), for JS `setUTCMonth` overflow semantics.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

fn parse_ymd(value: &str) -> (i64, i64, i64) {
    (
        value[0..4].parse().unwrap_or(0),
        value[5..7].parse().unwrap_or(0),
        value[8..10].parse().unwrap_or(0),
    )
}

/// JS `Date.setUTCMonths(+count)`: day overflow rolls into the next month.
fn add_months(value: &str, count: i64) -> String {
    let (year, month, day) = parse_ymd(value);
    let total = (year * 12 + (month - 1)) + count;
    let new_year = total.div_euclid(12);
    let new_month = total.rem_euclid(12) + 1;
    let (y, m, d) = civil_from_days(days_from_civil(new_year, new_month, day));
    format!("{y:04}-{m:02}-{d:02}")
}

/// JS: add months, then `setUTCDate(0)` (last day of the previous month).
fn period_end(start: &str, frequency: &str) -> String {
    let shifted = add_months(start, frequency_months(frequency));
    let (year, month, day) = parse_ymd(&shifted);
    let (y, m, d) = civil_from_days(days_from_civil(year, month, day) - day);
    format!("{y:04}-{m:02}-{d:02}")
}

fn period_count(start: &str, end: &str, frequency: &str) -> Result<i64, Error> {
    let step = frequency_months(frequency);
    let mut count = 0i64;
    let mut cursor = start.to_owned();
    while cursor.as_str() <= end && count < 241 {
        count += 1;
        cursor = add_months(&cursor, step);
    }
    if count == 0 || cursor.as_str() <= end {
        return Err(invalid(
            "ACCRUAL_RANGE_TOO_LONG",
            "Accrual schedules must contain between one and 240 periods.",
        ));
    }
    Ok(count)
}

fn period_index(start: &str, value: &str, frequency: &str) -> i64 {
    let step = frequency_months(frequency);
    let mut index = 0i64;
    let mut cursor = start.to_owned();
    while cursor.as_str() < value && index < 241 {
        cursor = add_months(&cursor, step);
        index += 1;
    }
    index
}

fn allocate(total: i64, count: i64, index: i64) -> i64 {
    let base = total / count;
    let remainder = total % count;
    base + if index < remainder { 1 } else { 0 }
}

fn trimmed(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    (min..=max)
        .contains(&utf16_len(trimmed))
        .then(|| trimmed.to_owned())
}

/// Mirror `accrualScheduleSchema`: trimmed description 3..=240, account ids
/// min 1 (untrimmed), currency exactly 3 then uppercased, total money shape,
/// real calendar dates, frequency enum (default monthly).
pub fn validate_schedule_input(
    input: &AccrualScheduleInput,
) -> Result<PreparedSchedule, BusinessError> {
    let description = trimmed(&input.description, 3, 240);
    let valid = description.is_some()
        && !input.debit_account_id.is_empty()
        && !input.credit_account_id.is_empty()
        && utf16_len(&input.currency) == 3
        && valid_money(&input.total)
        && valid_date(&input.start_date)
        && valid_date(&input.end_date)
        && matches!(input.frequency.as_str(), "monthly" | "quarterly" | "annual");
    if !valid {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the accrual schedule details.",
        ));
    }
    Ok(PreparedSchedule {
        description: description.unwrap(),
        debit_account_id: input.debit_account_id.clone(),
        credit_account_id: input.credit_account_id.clone(),
        currency: input.currency.to_uppercase(),
        total: input.total.clone(),
        start_date: input.start_date.clone(),
        end_date: input.end_date.clone(),
        frequency: input.frequency.clone(),
    })
}

/// Mirror `accrualScheduleDecisionSchema` / `accrualRunPostSchema`.
pub fn validate_decision_input(
    input: &AccrualDecisionInput,
) -> Result<PreparedAccrualDecision, BusinessError> {
    let reason = trimmed(&input.reason, 3, 1000);
    if input.expected_version < 1 || reason.is_none() {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the accrual decision.",
        ));
    }
    Ok(PreparedAccrualDecision {
        expected_version: input.expected_version,
        reason: reason.unwrap(),
    })
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn schedule_input_json(prepared: &PreparedSchedule) -> String {
    format!(
        "{{\"description\":{},\"debitAccountId\":{},\"creditAccountId\":{},\"currency\":{},\"total\":{},\"startDate\":{},\"endDate\":{},\"frequency\":{}}}",
        json_string(&prepared.description),
        json_string(&prepared.debit_account_id),
        json_string(&prepared.credit_account_id),
        json_string(&prepared.currency),
        json_string(&prepared.total),
        json_string(&prepared.start_date),
        json_string(&prepared.end_date),
        json_string(&prepared.frequency),
    )
}

fn decision_input_json(decision: &PreparedAccrualDecision) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{}}}",
        decision.expected_version,
        json_string(&decision.reason),
    )
}

fn sha256_hex(value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn optional_string(value: &Option<String>) -> String {
    value
        .as_deref()
        .map_or_else(|| "null".to_owned(), json_string)
}

/// Retained workflow fingerprint: SHA-256 of the canonical
/// actor/operation/record/input JSON in TS key order. An absent TS
/// authority omits its key; absent branch/department bind as null.
fn fingerprint(
    actor: &AccrualCommandActor,
    operation: &str,
    record_id: &str,
    input_json: &str,
) -> String {
    let authority = actor
        .authority
        .as_ref()
        .map_or_else(String::new, |value| format!(",\"authority\":{value}"));
    sha256_hex(&format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":{}{},\"company\":{},\"branch\":{},\"department\":{},\"operation\":{},\"recordId\":{},\"input\":{}}}",
        json_string(&actor.user_id),
        json_string(&actor.assignment_id),
        json_string(&actor.role),
        authority,
        json_string(&actor.company_id),
        optional_string(&actor.branch_id),
        optional_string(&actor.department_id),
        json_string(operation),
        json_string(record_id),
        input_json,
    ))
}

/// Receipt authority object (TS envelope): role, assignment, iam, the
/// authority facts, then the Company scope (scope keys win collisions).
fn authority_value(actor: &AccrualCommandActor) -> Value {
    let mut authority = serde_json::Map::new();
    authority.insert("role".to_owned(), json!(actor.role));
    authority.insert("assignmentId".to_owned(), json!(actor.assignment_id));
    if let Some(iam) = &actor.iam {
        authority.insert("iam".to_owned(), iam.clone());
    }
    if let Some(Value::Object(fields)) = &actor.authority {
        for (key, value) in fields {
            authority.insert(key.clone(), value.clone());
        }
    }
    authority.insert("companyId".to_owned(), json!(actor.company_id));
    authority.insert(
        "branchId".to_owned(),
        actor.branch_id.clone().map_or(Value::Null, Value::String),
    );
    authority.insert(
        "departmentId".to_owned(),
        actor
            .department_id
            .clone()
            .map_or(Value::Null, Value::String),
    );
    Value::Object(authority)
}

fn actor_coherent(actor: &AccrualCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

fn authorize_purchase(facts: &AccrualCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    Ok(())
}

async fn replay<T>(
    c: &mut PgConnection,
    command: &CommandKey,
    operation: &str,
    request_hash: &str,
) -> Result<Option<T>, Error>
where
    T: serde::de::DeserializeOwned,
{
    let saved = sqlx::query(
        "SELECT operation,request_hash,result_json FROM command_receipts \
         WHERE command_id=$1 FOR UPDATE",
    )
    .bind(command.as_str())
    .fetch_optional(&mut *c)
    .await?;
    let Some(row) = saved else {
        return Ok(None);
    };
    let saved_operation: String = row.try_get("operation")?;
    let saved_hash: String = row.try_get("request_hash")?;
    if saved_operation != operation || saved_hash != request_hash {
        return Err(idempotency_conflict());
    }
    let raw: Option<String> = row.try_get("result_json")?;
    raw.and_then(|value| serde_json::from_str::<T>(&value).ok())
        .map(Some)
        .ok_or_else(unavailable)
}

fn parse_row(value: String) -> Result<Value, Error> {
    serde_json::from_str(&value).map_err(|_| unavailable())
}

/// Execute a registered plan whose binds are all text and return the row
/// objects, exactly like the sibling workspace reads: the plan runs
/// verbatim inside a `to_jsonb(t)` wrapper.
async fn json_rows(c: &mut PgConnection, kind: &str, binds: &[&str]) -> Result<Vec<Value>, Error> {
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = format!(
        "SELECT to_jsonb(t)::text FROM ({}) t",
        postgres_sql(plan.sql)
    );
    let mut statement = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        statement = statement.bind(*bind);
    }
    statement
        .fetch_all(&mut *c)
        .await?
        .into_iter()
        .map(parse_row)
        .collect()
}

async fn json_row(
    c: &mut PgConnection,
    kind: &str,
    binds: &[&str],
) -> Result<Option<Value>, Error> {
    Ok(json_rows(c, kind, binds).await?.into_iter().next())
}

fn text(row: &Value, column: &str) -> Result<String, Error> {
    row.get(column)
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .ok_or_else(unavailable)
}

fn num(row: &Value, column: &str) -> Result<i64, Error> {
    match row.get(column) {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_u64().map(|v| v as i64))
            .ok_or_else(unavailable),
        Some(Value::String(value)) => value.parse().map_err(|_| unavailable()),
        _ => Err(unavailable()),
    }
}

async fn read_schedule(
    c: &mut PgConnection,
    schedule_id: &str,
    company: &str,
) -> Result<Option<ScheduleRow>, Error> {
    let Some(row) = json_row(c, RD_ACCRUAL_SCHEDULE_POINT, &[schedule_id, company]).await? else {
        return Ok(None);
    };
    Ok(Some(ScheduleRow {
        description: text(&row, "description")?,
        debit_account_id: text(&row, "debit_account_id")?,
        credit_account_id: text(&row, "credit_account_id")?,
        currency: text(&row, "currency")?,
        total_minor: num(&row, "total_minor")?,
        start_date: text(&row, "start_date")?,
        end_date: text(&row, "end_date")?,
        next_run_date: text(&row, "next_run_date")?,
        frequency: text(&row, "frequency")?,
        status: text(&row, "status")?,
        version: num(&row, "version")?,
        created_by: text(&row, "created_by")?,
    }))
}

async fn read_run(
    c: &mut PgConnection,
    run_id: &str,
    company: &str,
) -> Result<Option<RunRow>, Error> {
    let Some(row) = json_row(c, RD_ACCRUAL_RUN_ROW, &[run_id, company]).await? else {
        return Ok(None);
    };
    Ok(Some(RunRow {
        schedule_id: text(&row, "schedule_id")?,
        period_id: text(&row, "period_id")?,
        period_start: text(&row, "period_start")?,
        period_end: text(&row, "period_end")?,
        amount_minor: num(&row, "amount_minor")?,
        journal_id: text(&row, "journal_id")?,
        schedule_version: num(&row, "schedule_version")?,
        prepared_by: text(&row, "prepared_by")?,
        status: text(&row, "status")?,
        version: num(&row, "version")?,
        frequency: text(&row, "frequency")?,
        end_date: text(&row, "end_date")?,
        schedule_status: text(&row, "schedule_status")?,
        schedule_current_version: num(&row, "schedule_current_version")?,
        journal_status: text(&row, "journal_status")?,
    }))
}

struct Commit<'a, T> {
    actor: &'a AccrualCommandActor,
    kind: &'a str,
    values: Vec<Value>,
    key: &'a CommandKey,
    now: i64,
    operation: &'a str,
    record_id: &'a str,
    request_hash: &'a str,
    result: &'a T,
}

/// Commit one admitted owner write with its workflow receipt envelope on
/// the caller's unit.
async fn commit<T>(
    c: &mut PgConnection,
    req: Commit<'_, T>,
) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let Commit {
        actor, kind, values, key, now, operation, record_id, request_hash, result,
    } = req;
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let expected = serde_json::to_value(result).map_err(|_| unavailable())?;
    let mut repository = PgFinanceOwnerWriteRepository::new(&mut *c, company);
    {
        let envelope = repository.envelope_mut();
        envelope.operation = Some(operation.to_owned());
        envelope.record_id = Some(record_id.to_owned());
        envelope.request_hash = Some(request_hash.to_owned());
        envelope.result = Some(expected.clone());
        envelope.authority = Some(authority_value(actor));
    }
    let outcome = execute_command(kind, values, key.as_str(), now, &mut repository)
        .await
        .map_err(Error::from)?;
    if outcome.rows == 0 || outcome.result.as_ref() != Some(&expected) {
        return Err(unavailable());
    }
    Ok(result.clone())
}

fn account_invalid(message: &'static str) -> Error {
    invalid("ACCRUAL_ACCOUNT_INVALID", message)
}

/// Create a draft accrual schedule on the caller's serializable unit.
/// Retained order: purchase + write permission, schema validation, replay,
/// date/total/range checks, the active account-pair read, then commit.
pub async fn create_accrual_schedule(
    c: &mut PgConnection,
    actor: &AccrualCommandActor,
    facts: &AccrualCommandFacts,
    command: &CommandKey,
    input: &AccrualScheduleInput,
    now: i64,
) -> Result<AccrualCreateResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_purchase(facts)?;
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    let prepared = validate_schedule_input(input).map_err(Error::from)?;
    let id = format!("accrual-{}", command.as_str());
    let request_hash = fingerprint(
        actor,
        "finance.accrual.create",
        &id,
        &schedule_input_json(&prepared),
    );
    if let Some(previous) =
        replay::<AccrualCreateResult>(c, command, "finance.accrual.create", &request_hash).await?
    {
        return Ok(previous);
    }
    if prepared.end_date < prepared.start_date {
        return Err(invalid(
            "INVALID_ACCRUAL_DATES",
            "Accrual end date must follow the start date.",
        ));
    }
    let total = decimal_to_minor(&prepared.total).ok_or_else(|| {
        invalid(
            "INVALID_ACCRUAL_TOTAL",
            "Accrual total must be greater than zero.",
        )
    })?;
    if total <= 0 {
        return Err(invalid(
            "INVALID_ACCRUAL_TOTAL",
            "Accrual total must be greater than zero.",
        ));
    }
    let count = period_count(
        &prepared.start_date,
        &prepared.end_date,
        &prepared.frequency,
    )?;
    let accounts = json_rows(
        c,
        FINANCE_RD_ACCRUAL_ACCOUNT_PAIR,
        &[
            &prepared.debit_account_id,
            &prepared.credit_account_id,
            &actor.company_id,
        ],
    )
    .await?;
    if accounts.len() != 2
        || accounts.iter().any(|account| {
            text(account, "currency").map_or(true, |currency| currency != prepared.currency)
                || text(account, "base_currency").map_or(true, |base| base != prepared.currency)
        })
    {
        return Err(account_invalid(
            "Choose two active accounts in the chart's functional currency.",
        ));
    }
    if prepared.debit_account_id == prepared.credit_account_id {
        return Err(account_invalid(
            "Debit and credit accounts must be different.",
        ));
    }
    let evidence = format!(
        "{{\"totalMinor\":{},\"periodCount\":{},\"frequency\":{}}}",
        total,
        count,
        json_string(&prepared.frequency)
    );
    let result = AccrualCreateResult {
        id: id.clone(),
        description: prepared.description.clone(),
        status: "draft".to_owned(),
        version: 1,
        period_count: count,
        total: minor_decimal(total),
    };
    commit(
        c,
        Commit {
            actor,
            kind: CREATE_KIND,
            values: vec![
                json!(id),
                json!(actor.company_id),
                json!(prepared.description),
                json!(prepared.debit_account_id),
                json!(prepared.credit_account_id),
                json!(prepared.currency),
                json!(total),
                json!(prepared.start_date),
                json!(prepared.end_date),
                json!(prepared.start_date),
                json!(prepared.frequency),
                json!(actor.user_id),
                json!(now),
                json!(now),
                json!(format!("accrual-event-{}", command.as_str())),
                json!(id),
                json!(actor.company_id),
                json!("created"),
                json!(actor.user_id),
                json!("Schedule prepared for independent approval"),
                json!(evidence),
                json!(now),
            ],
            key: command,
            now,
            operation: "finance.accrual.create",
            record_id: &id,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

pub struct DecideAccrual<'a> {
    pub actor: &'a AccrualCommandActor,
    pub facts: &'a AccrualCommandFacts,
    pub command: &'a CommandKey,
    pub schedule_id: &'a str,
    pub action: &'a str,
    pub input: &'a AccrualDecisionInput,
    pub now: i64,
}

/// Decide a schedule (`approve` / `cancel`) on the caller's unit. Retained
/// order: purchase + permission (approve needs `finance.approve`, cancel
/// `finance.write`), schema validation, replay, Company-scoped row,
/// version, transition + independent-approver checks, then commit.
pub async fn decide_accrual_schedule(
    c: &mut PgConnection,
    req: DecideAccrual<'_>,
) -> Result<AccrualDecisionResult, Error> {
    let DecideAccrual {
        actor, facts, command, schedule_id, action, input, now,
    } = req;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_purchase(facts)?;
    let permitted = match action {
        "approve" => facts.has_approve_permission,
        "cancel" => facts.has_write_permission,
        _ => return Err(invalid("VALIDATION_FAILED", "Review the accrual decision.")),
    };
    if !permitted {
        return Err(permission_required());
    }
    let decision = validate_decision_input(input).map_err(Error::from)?;
    let operation = format!("finance.accrual.{action}");
    let request_hash = fingerprint(
        actor,
        &operation,
        schedule_id,
        &decision_input_json(&decision),
    );
    if let Some(previous) =
        replay::<AccrualDecisionResult>(c, command, &operation, &request_hash).await?
    {
        return Ok(previous);
    }
    let Some(row) = read_schedule(c, schedule_id, &actor.company_id).await? else {
        return Err(not_found(
            "ACCRUAL_NOT_FOUND",
            "Accrual schedule not found.",
        ));
    };
    if row.version != decision.expected_version {
        return Err(conflict(
            "ACCRUAL_CHANGED",
            "The accrual schedule changed. Reload before deciding.",
        ));
    }
    if action == "approve" && (row.status != "draft" || row.created_by == actor.user_id) {
        return Err(if row.created_by == actor.user_id {
            conflict(
                "SELF_REVIEW_FORBIDDEN",
                "A different Finance approver must approve this schedule.",
            )
        } else {
            conflict(
                "INVALID_ACCRUAL_TRANSITION",
                "Only a draft schedule can be approved.",
            )
        });
    }
    if action == "cancel" && !matches!(row.status.as_str(), "draft" | "active") {
        return Err(conflict(
            "INVALID_ACCRUAL_TRANSITION",
            "Only a draft or active schedule can be cancelled.",
        ));
    }
    let status = if action == "approve" {
        "active"
    } else {
        "cancelled"
    };
    let version = decision.expected_version + 1;
    let evidence = format!("{{\"status\":{}}}", json_string(status));
    let result = AccrualDecisionResult {
        id: schedule_id.to_owned(),
        status: status.to_owned(),
        version,
    };
    commit(
        c,
        Commit {
            actor,
            kind: DECIDE_KIND,
            values: vec![
                json!(status),
                json!(status),
                json!(actor.user_id),
                json!(now),
                json!(schedule_id),
                json!(format!("accrual-event-{}", command.as_str())),
                json!(schedule_id),
                json!(actor.company_id),
                json!(if action == "approve" {
                    "approved"
                } else {
                    "cancelled"
                }),
                json!(actor.user_id),
                json!(version),
                json!(decision.reason),
                json!(evidence),
                json!(now),
            ],
            key: command,
            now,
            operation: &operation,
            record_id: schedule_id,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

/// Prepare the next period run (draft journal + run + event) on the
/// caller's unit. Retained order: purchase + write permission, replay
/// over `{scheduleId}`, active schedule, remaining-period and open-period
/// checks, allocation + source hash, existing-run and chart checks, commit.
pub async fn prepare_accrual_run(
    c: &mut PgConnection,
    actor: &AccrualCommandActor,
    facts: &AccrualCommandFacts,
    command: &CommandKey,
    schedule_id: &str,
    now: i64,
) -> Result<AccrualPrepareResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_purchase(facts)?;
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    let run_id = format!("accrual-run-{}", command.as_str());
    let input_json = format!("{{\"scheduleId\":{}}}", json_string(schedule_id));
    let request_hash = fingerprint(actor, "finance.accrual.prepare", &run_id, &input_json);
    if let Some(previous) =
        replay::<AccrualPrepareResult>(c, command, "finance.accrual.prepare", &request_hash).await?
    {
        return Ok(previous);
    }
    let Some(schedule) = read_schedule(c, schedule_id, &actor.company_id).await? else {
        return Err(not_found(
            "ACCRUAL_NOT_FOUND",
            "Accrual schedule not found.",
        ));
    };
    if schedule.status != "active" {
        return Err(conflict(
            "ACCRUAL_NOT_ACTIVE",
            "Only an active accrual schedule can create a period.",
        ));
    }
    let period_start = schedule.next_run_date.clone();
    let computed_end = period_end(&period_start, &schedule.frequency);
    let period_end_value = if computed_end.as_str() > schedule.end_date.as_str() {
        schedule.end_date.clone()
    } else {
        computed_end
    };
    if period_start.as_str() > schedule.end_date.as_str() {
        return Err(conflict(
            "ACCRUAL_COMPLETE",
            "This schedule has no remaining periods.",
        ));
    }
    let period = json_row(
        c,
        RD_ACCRUAL_OPEN_PERIODS,
        &[&actor.company_id, &period_start, &period_end_value],
    )
    .await?;
    let Some(period) = period else {
        return Err(conflict(
            "ACCRUAL_PERIOD_UNAVAILABLE",
            "Open an accounting period covering the accrual period before preparing it.",
        ));
    };
    let period_id = text(&period, "id")?;
    let count = period_count(
        &schedule.start_date,
        &schedule.end_date,
        &schedule.frequency,
    )?;
    let index = period_index(&schedule.start_date, &period_start, &schedule.frequency);
    let clamped = index.clamp(0, (count - 1).max(0));
    let amount = allocate(schedule.total_minor, count, clamped);
    let source_hash = sha256_hex(&format!(
        "{{\"scheduleId\":{},\"periodStart\":{},\"periodEnd\":{},\"amount\":{},\"scheduleVersion\":{}}}",
        json_string(schedule_id),
        json_string(&period_start),
        json_string(&period_end_value),
        amount,
        schedule.version,
    ));
    if json_row(c, RD_ACCRUAL_EXISTING_RUN, &[schedule_id, &period_start])
        .await?
        .is_some()
    {
        return Err(conflict(
            "ACCRUAL_PERIOD_ALREADY_PREPARED",
            "This accrual period already has a prepared run.",
        ));
    }
    let chart = json_row(
        c,
        RD_ACTIVE_ACCOUNT_CHART_ID,
        &[&schedule.debit_account_id, &actor.company_id],
    )
    .await?;
    let Some(chart) = chart else {
        return Err(account_invalid("The schedule account is no longer active."));
    };
    let chart_id = text(&chart, "chart_id")?;
    let journal_id = format!("journal-{run_id}");
    let number = format!("ACR-{}", command.as_str());
    let memo = format!(
        "Accrual \u{00b7} {} \u{00b7} {period_start} to {period_end_value}",
        schedule.description
    );
    let evidence = format!(
        "{{\"periodStart\":{},\"periodEnd\":{},\"amountMinor\":{},\"sourceHash\":{}}}",
        json_string(&period_start),
        json_string(&period_end_value),
        amount,
        json_string(&source_hash),
    );
    let result = AccrualPrepareResult {
        id: run_id.clone(),
        schedule_id: schedule_id.to_owned(),
        journal_id: journal_id.clone(),
        period_start: period_start.clone(),
        period_end: period_end_value.clone(),
        amount_minor: amount,
        status: "prepared".to_owned(),
        version: 1,
    };
    let event_id = format!("accrual-event-{}", command.as_str());
    commit(
        c,
        Commit {
            actor,
            kind: PREPARE_KIND,
            values: vec![
                json!(journal_id),
                json!(actor.company_id),
                json!(chart_id),
                json!(period_id),
                json!(number),
                json!(period_end_value),
                json!(schedule.currency),
                json!(1_000_000),
                json!("accrual_schedule"),
                json!(run_id),
                json!(memo),
                json!(actor.user_id),
                json!(now),
                json!(now),
                json!(format!("{journal_id}-0")),
                json!(journal_id),
                json!(schedule.debit_account_id),
                json!(schedule.description),
                json!(amount),
                json!(0),
                json!(amount),
                json!(0),
                json!("{}"),
                json!(format!("{journal_id}-1")),
                json!(journal_id),
                json!(schedule.credit_account_id),
                json!(schedule.description),
                json!(0),
                json!(amount),
                json!(0),
                json!(amount),
                json!("{}"),
                json!(run_id),
                json!(schedule_id),
                json!(actor.company_id),
                json!(period_start),
                json!(period_end_value),
                json!(amount),
                json!(schedule.currency),
                json!(journal_id),
                json!(schedule.version),
                json!(source_hash),
                json!(actor.user_id),
                json!(now),
                json!(now),
                json!(event_id),
                json!(schedule_id),
                json!(run_id),
                json!(actor.company_id),
                json!("prepared"),
                json!(actor.user_id),
                json!(schedule.version),
                json!(1),
                json!("Prepare period accrual"),
                json!(evidence),
                json!(now),
            ],
            key: command,
            now,
            operation: "finance.accrual.prepare",
            record_id: &run_id,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

/// Post a prepared run on the caller's unit. Retained order: purchase +
/// approve permission, schema validation, replay, run row, prepared +
/// version, independent poster, unchanged source, then commit (the
/// period-open guard is rechecked over the covering open periods).
pub async fn post_accrual_run(
    c: &mut PgConnection,
    actor: &AccrualCommandActor,
    facts: &AccrualCommandFacts,
    command: &CommandKey,
    run_id: &str,
    input: &AccrualDecisionInput,
    now: i64,
) -> Result<AccrualPostResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_purchase(facts)?;
    if !facts.has_approve_permission {
        return Err(permission_required());
    }
    let decision = validate_decision_input(input).map_err(Error::from)?;
    let request_hash = fingerprint(
        actor,
        "finance.accrual.post",
        run_id,
        &decision_input_json(&decision),
    );
    if let Some(previous) =
        replay::<AccrualPostResult>(c, command, "finance.accrual.post", &request_hash).await?
    {
        return Ok(previous);
    }
    let Some(row) = read_run(c, run_id, &actor.company_id).await? else {
        return Err(not_found(
            "ACCRUAL_RUN_NOT_FOUND",
            "Accrual period run not found.",
        ));
    };
    if row.status != "prepared" || row.version != decision.expected_version {
        return Err(conflict(
            "ACCRUAL_RUN_CHANGED",
            "This accrual run changed. Reload before posting.",
        ));
    }
    if row.prepared_by == actor.user_id {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "A different Finance approver must post this accrual.",
        ));
    }
    if row.schedule_status != "active"
        || row.schedule_current_version != row.schedule_version
        || row.journal_status != "draft"
    {
        return Err(conflict(
            "ACCRUAL_SOURCE_CHANGED",
            "The schedule or journal changed. Prepare the period again.",
        ));
    }
    let covering = json_rows(
        c,
        RD_ACCRUAL_OPEN_PERIODS,
        &[&actor.company_id, &row.period_start, &row.period_end],
    )
    .await?;
    if !covering.iter().any(|period| {
        period
            .get("id")
            .and_then(Value::as_str)
            .is_some_and(|id| id == row.period_id)
    }) {
        return Err(conflict(
            "ACCRUAL_SOURCE_CHANGED",
            "The schedule or journal changed. Prepare the period again.",
        ));
    }
    let next = add_months(&row.period_start, frequency_months(&row.frequency));
    let complete = next.as_str() > row.end_date.as_str();
    let version = decision.expected_version + 1;
    let evidence = format!(
        "{{\"journalId\":{},\"periodStart\":{},\"periodEnd\":{},\"amountMinor\":{}}}",
        json_string(&row.journal_id),
        json_string(&row.period_start),
        json_string(&row.period_end),
        row.amount_minor,
    );
    let result = AccrualPostResult {
        id: run_id.to_owned(),
        status: "posted".to_owned(),
        version,
        journal_id: row.journal_id.clone(),
    };
    commit(
        c,
        Commit {
            actor,
            kind: POST_KIND,
            values: vec![
                json!(actor.user_id),
                json!(now),
                json!(now),
                json!(row.journal_id),
                json!(actor.user_id),
                json!(now),
                json!(run_id),
                json!(next),
                json!(complete),
                json!(now),
                json!(row.schedule_id),
                json!(row.schedule_version),
                json!(format!("accrual-event-{}", command.as_str())),
                json!(row.schedule_id),
                json!(run_id),
                json!(actor.company_id),
                json!("posted"),
                json!(actor.user_id),
                json!(row.schedule_version + 1),
                json!(version),
                json!(decision.reason),
                json!(evidence),
                json!(now),
            ],
            key: command,
            now,
            operation: "finance.accrual.post",
            record_id: run_id,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_input() -> AccrualScheduleInput {
        AccrualScheduleInput {
            description: "  Monthly rent accrual  ".to_owned(),
            debit_account_id: "acct-debit".to_owned(),
            credit_account_id: "acct-credit".to_owned(),
            currency: "thb".to_owned(),
            total: "1200.5".to_owned(),
            start_date: "2025-01-01".to_owned(),
            end_date: "2025-12-01".to_owned(),
            frequency: "monthly".to_owned(),
        }
    }

    #[test]
    fn schedule_validation_trims_and_uppercases() {
        let prepared = validate_schedule_input(&valid_input()).unwrap();
        assert_eq!(prepared.description, "Monthly rent accrual");
        assert_eq!(prepared.currency, "THB");
        assert_eq!(
            schedule_input_json(&prepared),
            "{\"description\":\"Monthly rent accrual\",\"debitAccountId\":\"acct-debit\",\
             \"creditAccountId\":\"acct-credit\",\"currency\":\"THB\",\"total\":\"1200.5\",\
             \"startDate\":\"2025-01-01\",\"endDate\":\"2025-12-01\",\"frequency\":\"monthly\"}"
                .replace(" ", "")
        );
    }

    #[test]
    fn schedule_validation_rejects_bad_shapes() {
        let mut bad = valid_input();
        bad.frequency = "weekly".to_owned();
        assert!(validate_schedule_input(&bad).is_err());
        let mut bad = valid_input();
        bad.total = "1.234".to_owned();
        assert!(validate_schedule_input(&bad).is_err());
        let mut bad = valid_input();
        bad.start_date = "2025-02-30".to_owned();
        assert!(validate_schedule_input(&bad).is_err());
        let mut bad = valid_input();
        bad.currency = "TH".to_owned();
        assert!(validate_schedule_input(&bad).is_err());
    }

    #[test]
    fn decision_validation_trims_reason() {
        let prepared = validate_decision_input(&AccrualDecisionInput {
            expected_version: 2,
            reason: "  looks right  ".to_owned(),
        })
        .unwrap();
        assert_eq!(prepared.reason, "looks right");
        assert_eq!(
            decision_input_json(&prepared),
            "{\"expectedVersion\":2,\"reason\":\"looks right\"}"
        );
        assert!(
            validate_decision_input(&AccrualDecisionInput {
                expected_version: 0,
                reason: "looks right".to_owned(),
            })
            .is_err()
        );
    }

    #[test]
    fn money_helpers_match_platform_contracts() {
        assert_eq!(decimal_to_minor("12.3"), Some(1230));
        assert_eq!(decimal_to_minor("12"), Some(1200));
        assert_eq!(decimal_to_minor("0.07"), Some(7));
        assert_eq!(minor_decimal(120050), "1200.50");
        assert_eq!(minor_decimal(5), "0.05");
        assert_eq!(minor_decimal(-105), "-1.05");
        assert_eq!(minor_decimal(0), "0.00");
    }

    #[test]
    fn js_month_overflow_semantics_match() {
        assert_eq!(add_months("2025-01-31", 1), "2025-03-03");
        assert_eq!(add_months("2025-01-15", 1), "2025-02-15");
        assert_eq!(period_end("2025-01-15", "monthly"), "2025-01-31");
        assert_eq!(period_end("2025-01-31", "monthly"), "2025-02-28");
        assert_eq!(period_end("2025-02-01", "quarterly"), "2025-04-30");
        assert_eq!(period_end("2025-01-01", "annual"), "2025-12-31");
    }

    #[test]
    fn period_counts_and_allocation_match() {
        assert_eq!(
            period_count("2025-01-01", "2025-12-01", "monthly").unwrap(),
            12
        );
        assert_eq!(
            period_count("2025-01-01", "2025-12-31", "quarterly").unwrap(),
            4
        );
        assert!(period_count("2025-01-01", "2046-01-01", "monthly").is_err());
        assert_eq!(period_index("2025-01-01", "2025-04-01", "monthly"), 3);
        assert_eq!(allocate(100, 3, 0), 34);
        assert_eq!(allocate(100, 3, 1), 33);
        assert_eq!(allocate(120000, 12, 11), 10000);
    }
}

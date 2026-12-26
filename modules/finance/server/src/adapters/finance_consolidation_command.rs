//! Native Finance group-consolidation commands (run prepare/decide,
//! elimination propose/decide).
//!
//! Owner successors of the retained TS chain
//! `application/finance-consolidation.ts` over
//! `adapters/finance-consolidation.ts` for
//! `POST .../finance/consolidation-runs`,
//! `POST .../finance/consolidation-runs/{id}/review|approve|publish`,
//! `POST .../finance/consolidation-runs/{id}/eliminations` and
//! `POST .../finance/consolidation-eliminations/{id}/approve|post`.
//! Reads execute the registered `finance_rd_consolidation_*` plans
//! (`native_finance_read_sql.rs`) verbatim on the caller's serializable
//! unit, selecting the enforced variant exactly when
//! [`ConsolidationCommandFacts::history_enforced`] holds (the TS
//! `groupHistoryPredicate` mode probe). Writes execute the admitted
//! owner-write step kinds (`elimination_*`, `journal_*`, `run_*`,
//! `consolidation_run_update_*`) verbatim on the unit, then write the
//! single workflow receipt through the ledger-only
//! `finance_command_receipt` kind with the retained envelope — the same
//! shape as the TS `nativeFinanceCommandCommit` transport. Retained guard
//! conditions are rechecked as application reads (version/status) or
//! executed from the registered guard conditions (unique-source,
//! journal-not-reversed, journal-line-unique) on the locked unit.
//! Composition owns the session, permissions, the Holding scope, the
//! `finance.advanced` + group-history purchase decisions and the
//! serializable unit; this module rechecks the decided facts and never
//! mints authority.
use super::finance_owner_write::statement_sql;
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::native_finance_read_sql::{
    FINANCE_GUARD_CONSOLIDATION_ELIMINATION_SOURCE_UNIQUE,
    FINANCE_GUARD_CONSOLIDATION_JOURNAL_LINE_UNIQUE,
    FINANCE_GUARD_CONSOLIDATION_JOURNAL_NOT_REVERSED, FINANCE_RD_CONSOLIDATION_ACCOUNTS_IDS,
    FINANCE_RD_CONSOLIDATION_ACCOUNTS_IDS_ENFORCED, FINANCE_RD_CONSOLIDATION_INTERCOMPANY_LIST,
    FINANCE_RD_CONSOLIDATION_INTERCOMPANY_LIST_ENFORCED, FINANCE_RD_CONSOLIDATION_INTERCOMPANY_ROW,
    FINANCE_RD_CONSOLIDATION_INTERCOMPANY_ROW_ENFORCED, FINANCE_RD_CONSOLIDATION_RUN_BY_ID,
    FINANCE_RD_CONSOLIDATION_RUN_BY_ID_ENFORCED, RD_CONSOLIDATION_ELIMINATION_ROW,
    RD_CONSOLIDATION_ENTITIES, RD_CONSOLIDATION_JOURNAL_LINE_COUNT, RD_CONSOLIDATION_PERIOD,
    RD_CONSOLIDATION_PROPOSED_PENDING, RD_CONSOLIDATION_RUN_DUPLICATE,
    RD_CONSOLIDATION_SNAPSHOT_ACCOUNTS, RD_CONSOLIDATION_UNPOSTED_PENDING, guard_statement,
    read_statement,
};
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Exact browser request shape of `consolidationRunSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConsolidationRunInput {
    pub as_of_date: String,
    pub presentation_currency: String,
    pub translation_rates: Vec<ConsolidationRateInput>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConsolidationRateInput {
    pub currency: String,
    pub rate: String,
}

/// Exact browser request shape of `consolidationEliminationSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConsolidationEliminationInput {
    pub source_transaction_id: String,
    pub debit_account_id: String,
    pub credit_account_id: String,
    pub amount: String,
    pub description: String,
}

/// Exact browser request shape of `consolidationDecisionSchema` /
/// `consolidationEliminationDecisionSchema` (identical fields).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConsolidationDecisionInput {
    pub expected_version: i64,
    pub reason: String,
}

/// Create-elimination result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ConsolidationEliminationResult {
    pub id: String,
    #[serde(rename = "runId")]
    pub run_id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "amountMinor")]
    pub amount_minor: i64,
}

/// Elimination decision result; `journalId` present only on post.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ConsolidationEliminationDecisionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "journalId", skip_serializing_if = "Option::is_none", default)]
    pub journal_id: Option<String>,
}

/// Create-run result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ConsolidationRunResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "sourceHash")]
    pub source_hash: String,
    #[serde(rename = "companyCount")]
    pub company_count: i64,
}

/// Run decision result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ConsolidationRunDecisionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// The decided Finance actor (organization ids only; no session or
/// permission is minted here, and no Company scope is ever taken from
/// the request: consolidation is Holding-scoped).
#[derive(Clone, Debug)]
pub struct ConsolidationCommandActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub authority: Option<Value>,
    pub iam: Option<Value>,
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Facts composition already proved: the grants, the Holding scope, the
/// `finance.advanced` purchase for the actor Company plus the
/// `finance.accounting` history purchases for every active group entity
/// (`registeredGroupPurchases`), whether every active group entity also
/// carries the history purchase the snapshot reads require
/// (`requireGroupCompanyHistory`), and the package-enforcement mode
/// (`history_enforced` selects the enforced plan variants; when package
/// enforcement is disabled the purchase facts are ignored, exactly like
/// the TS boundary).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ConsolidationCommandFacts {
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub holding_scoped: bool,
    pub purchased: bool,
    pub history_purchased: bool,
    pub enforcement_disabled: bool,
    pub history_enforced: bool,
}

/// Validated run facts: trimmed/uppercased currency, parsed rates kept in
/// input order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedConsolidationRun {
    pub as_of_date: String,
    pub presentation_currency: String,
    pub rates: Vec<(String, String)>,
}

/// Validated elimination facts: trimmed ids/description, raw amount.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedElimination {
    pub source_transaction_id: String,
    pub debit_account_id: String,
    pub credit_account_id: String,
    pub amount: String,
    pub description: String,
}

/// Validated decision facts: trimmed reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedConsolidationDecision {
    pub expected_version: i64,
    pub reason: String,
}

struct RunRow {
    presentation_currency: String,
    as_of_date: String,
    status: String,
    source_snapshot_json: String,
    source_hash: String,
    version: i64,
    created_by: String,
    reviewed_by: Option<String>,
    approved_by: Option<String>,
}

struct EliminationRow {
    run_id: String,
    debit_account_id: String,
    credit_account_id: String,
    description: String,
    amount_minor: i64,
    status: String,
    version: i64,
    created_by: String,
    approved_by: Option<String>,
    run_status: String,
    as_of_date: String,
    presentation_currency: String,
    source_hash: String,
    source_snapshot_json: String,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_CONSOLIDATION_COMMAND_UNAVAILABLE",
        "The consolidation command is unavailable.",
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

fn forbidden(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Forbidden, code, message).into()
}

fn permission_required() -> Error {
    forbidden(
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

fn package_required() -> Error {
    forbidden(
        "PACKAGE_REQUIRED",
        "An accounting product or included foundation is required.",
    )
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

/// Snapshot lock for the tables the consolidation commands read and write.
pub async fn lock_finance_consolidation_command_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_consolidation_runs,finance_consolidation_events,\
         finance_consolidation_eliminations,finance_consolidation_elimination_events,\
         finance_consolidation_journals,finance_consolidation_journal_lines,\
         finance_group_entities,finance_periods,finance_journals,finance_journal_lines,\
         finance_accounts,finance_charts,finance_intercompany_transactions IN SHARE MODE",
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

/// `^\d+(\.\d{1,max})?$` on the raw (untrimmed) string.
fn valid_decimal(value: &str, max_fraction: usize) -> bool {
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    !whole.is_empty()
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && fraction.is_none_or(|fraction| {
            (1..=max_fraction).contains(&fraction.chars().count())
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
}

/// `decimalToMinor(value, scale)` with the finance-policy error mapping:
/// shape → `INVALID_MONEY`, nonzero digits past the scale → `MONEY_SCALE`,
/// safe-integer overflow → `MONEY_OVERFLOW` (all 422).
fn decimal_to_minor(value: &str, scale: usize) -> Result<i64, Error> {
    let trimmed = value.trim();
    let (negative, digits) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed),
    };
    let (whole, fraction) = match digits.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (digits, ""),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(invalid("INVALID_MONEY", "Money must be a decimal string."));
    }
    if fraction.chars().count() > scale && fraction[scale..].bytes().any(|byte| byte != b'0') {
        return Err(invalid(
            "MONEY_SCALE",
            if scale == 6 {
                "Money supports at most 6 decimal places."
            } else {
                "Money supports at most 2 decimal places."
            },
        ));
    }
    let mut padded = fraction.to_owned();
    while padded.len() < scale {
        padded.push('0');
    }
    let kept = &padded[..scale.min(padded.len())];
    let whole_value: i128 = whole
        .parse()
        .map_err(|_| invalid("MONEY_OVERFLOW", "Money amount is too large."))?;
    let factor: i128 = 10i128.pow(scale as u32);
    let fraction_value: i128 = if kept.is_empty() {
        0
    } else {
        kept.parse()
            .map_err(|_| invalid("MONEY_OVERFLOW", "Money amount is too large."))?
    };
    let minor = whole_value * factor + fraction_value;
    let signed = if negative { -minor } else { minor };
    i64::try_from(signed).map_err(|_| invalid("MONEY_OVERFLOW", "Money amount is too large."))
}

fn trimmed_currency(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (utf16_len(trimmed) == 3).then(|| trimmed.to_uppercase())
}

fn trimmed_range(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    (min..=max)
        .contains(&utf16_len(trimmed))
        .then(|| trimmed.to_owned())
}

/// Mirror `consolidationRunSchema`.
pub fn validate_run_input(
    input: &ConsolidationRunInput,
) -> Result<PreparedConsolidationRun, BusinessError> {
    let presentation = trimmed_currency(&input.presentation_currency);
    let mut rates = Vec::new();
    let mut valid = presentation.is_some()
        && valid_date(&input.as_of_date)
        && input.translation_rates.len() <= 50;
    if valid {
        for rate in &input.translation_rates {
            match (
                trimmed_currency(&rate.currency),
                valid_decimal(&rate.rate, 6),
            ) {
                (Some(currency), true) => rates.push((currency, rate.rate.clone())),
                _ => {
                    valid = false;
                    break;
                }
            }
        }
    }
    if !valid {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Consolidation run details are invalid.",
        ));
    }
    Ok(PreparedConsolidationRun {
        as_of_date: input.as_of_date.clone(),
        presentation_currency: presentation.unwrap(),
        rates,
    })
}

/// Mirror `consolidationEliminationSchema`.
pub fn validate_elimination_input(
    input: &ConsolidationEliminationInput,
) -> Result<PreparedElimination, BusinessError> {
    let source = trimmed_range(&input.source_transaction_id, 1, 160);
    let debit = trimmed_range(&input.debit_account_id, 1, 160);
    let credit = trimmed_range(&input.credit_account_id, 1, 160);
    let description = trimmed_range(&input.description, 3, 500);
    let valid = source.is_some()
        && debit.is_some()
        && credit.is_some()
        && description.is_some()
        && valid_decimal(&input.amount, 6);
    if !valid {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Consolidation elimination details are invalid.",
        ));
    }
    Ok(PreparedElimination {
        source_transaction_id: source.unwrap(),
        debit_account_id: debit.unwrap(),
        credit_account_id: credit.unwrap(),
        amount: input.amount.clone(),
        description: description.unwrap(),
    })
}

/// Mirror `consolidationDecisionSchema` / `consolidationEliminationDecisionSchema`.
pub fn validate_consolidation_decision(
    input: &ConsolidationDecisionInput,
) -> Result<PreparedConsolidationDecision, BusinessError> {
    let reason = trimmed_range(&input.reason, 3, 2000);
    if input.expected_version < 1 || reason.is_none() {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Consolidation decision evidence is required.",
        ));
    }
    Ok(PreparedConsolidationDecision {
        expected_version: input.expected_version,
        reason: reason.unwrap(),
    })
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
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

fn fingerprint(
    actor: &ConsolidationCommandActor,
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

fn authority_value(actor: &ConsolidationCommandActor) -> Value {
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

fn actor_coherent(actor: &ConsolidationCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.holding_id.is_empty()
        && actor.holding_id.encode_utf16().count() <= 200
}

/// TS `holdingActor` after the purchase boundary: permission first, then
/// the Holding-scope gate.
fn authorize(facts: &ConsolidationCommandFacts, approve: bool) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    if approve {
        if !facts.has_approve_permission {
            return Err(permission_required());
        }
    } else if !facts.has_write_permission {
        return Err(permission_required());
    }
    if !facts.holding_scoped {
        return Err(forbidden(
            "HOLDING_FINANCE_REQUIRED",
            "Group consolidation requires a Holding-scoped Finance assignment.",
        ));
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

fn opt_text(row: &Value, column: &str) -> Option<String> {
    match row.get(column) {
        Some(Value::String(value)) => Some(value.clone()),
        _ => None,
    }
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

fn bind_all<'q>(
    mut query: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    values: &'q [Value],
) -> sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments> {
    query = query.persistent(false);
    for value in values {
        query = match value {
            Value::String(text) => query.bind(text.as_str()),
            Value::Number(number) => query.bind(number.as_i64().unwrap_or(0)),
            Value::Bool(flag) => query.bind(*flag),
            Value::Null => query.bind(Option::<i64>::None),
            _ => query.bind(value.to_string()),
        };
    }
    query
}

/// Execute one admitted owner-write step kind verbatim on the unit (the
/// composition `exec_finance_kind` precedent).
async fn exec_kind(
    connection: &mut PgConnection,
    kind: &str,
    values: Vec<Value>,
) -> Result<u64, Error> {
    let sql = statement_sql(kind, values.len()).ok_or_else(unavailable)?;
    if sql.matches('?').count() != values.len() {
        return Err(unavailable());
    }
    let sql = postgres_sql(&sql);
    let result = bind_all(sqlx::query(sqlx::AssertSqlSafe(sql.as_str())), &values)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(result.rows_affected())
}

async fn exec_step(c: &mut PgConnection, kind: &str, values: Vec<Value>) -> Result<(), Error> {
    if exec_kind(c, kind, values).await? == 0 {
        return Err(unavailable());
    }
    Ok(())
}

fn guard_sql(condition: &str) -> String {
    format!("SELECT ({})", postgres_sql(condition))
}

/// Execute a registered guard condition verbatim: the TS commit batch
/// asserts it via `command_assertions`; a failed race assertion surfaces
/// fail-closed here (unreachable after the application rechecks on the
/// locked unit except for the journal guards).
async fn guard_ok(c: &mut PgConnection, kind: &str, binds: &[Value]) -> Result<bool, Error> {
    let guard = guard_statement(kind).ok_or_else(unavailable)?;
    if guard.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = guard_sql(guard.condition);
    let query = bind_all(sqlx::query(sqlx::AssertSqlSafe(sql.as_str())), binds);
    let row = query.fetch_one(&mut *c).await.map_err(|_| unavailable())?;
    let value: Option<bool> = row.try_get::<bool, usize>(0).ok();
    Ok(value.unwrap_or(false))
}

struct ReceiptCommit<'a, T> {
    actor: &'a ConsolidationCommandActor,
    key: &'a CommandKey,
    now: i64,
    operation: &'a str,
    record_id: &'a str,
    version: i64,
    request_hash: &'a str,
    result: &'a T,
}

fn receipt_values(operation: &str, record_id: &str, version: i64, user_id: &str, now: i64, key: &str) -> Vec<Value> {
    vec![
        json!(operation),
        json!(record_id),
        json!(version.to_string()),
        json!(user_id),
        json!(now.to_string()),
        json!("command"),
        json!("receipt"),
        json!(key),
    ]
}

async fn commit_receipt<T>(c: &mut PgConnection, commit: ReceiptCommit<'_, T>) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let ReceiptCommit {
        actor,
        key,
        now,
        operation,
        record_id,
        version,
        request_hash,
        result,
    } = commit;
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let expected = serde_json::to_value(result).map_err(|_| unavailable())?;
    let mut repository = PgFinanceOwnerWriteRepository::new(&mut *c, company);
    repository
        .set_actor(&actor.user_id, &actor.assignment_id)
        .map_err(Error::from)?;
    {
        let envelope = repository.envelope_mut();
        envelope.operation = Some(operation.to_owned());
        envelope.record_id = Some(record_id.to_owned());
        envelope.request_hash = Some(request_hash.to_owned());
        envelope.result = Some(expected.clone());
        envelope.authority = Some(authority_value(actor));
    }
    let outcome = execute_command(
        "finance_command_receipt",
        receipt_values(operation, record_id, version, &actor.user_id, now, key.as_str()),
        key.as_str(),
        now,
        &mut repository,
    )
    .await
    .map_err(Error::from)?;
    if outcome.result.as_ref() != Some(&expected) {
        return Err(unavailable());
    }
    Ok(result.clone())
}

fn run_plan(history_enforced: bool) -> &'static str {
    if history_enforced {
        FINANCE_RD_CONSOLIDATION_RUN_BY_ID_ENFORCED
    } else {
        FINANCE_RD_CONSOLIDATION_RUN_BY_ID
    }
}

fn intercompany_list_plan(history_enforced: bool) -> &'static str {
    if history_enforced {
        FINANCE_RD_CONSOLIDATION_INTERCOMPANY_LIST_ENFORCED
    } else {
        FINANCE_RD_CONSOLIDATION_INTERCOMPANY_LIST
    }
}

fn intercompany_row_plan(history_enforced: bool) -> &'static str {
    if history_enforced {
        FINANCE_RD_CONSOLIDATION_INTERCOMPANY_ROW_ENFORCED
    } else {
        FINANCE_RD_CONSOLIDATION_INTERCOMPANY_ROW
    }
}

fn accounts_ids_plan(history_enforced: bool) -> &'static str {
    if history_enforced {
        FINANCE_RD_CONSOLIDATION_ACCOUNTS_IDS_ENFORCED
    } else {
        FINANCE_RD_CONSOLIDATION_ACCOUNTS_IDS
    }
}

async fn read_run(
    c: &mut PgConnection,
    facts: &ConsolidationCommandFacts,
    run_id: &str,
    holding_id: &str,
) -> Result<Option<RunRow>, Error> {
    let Some(row) = json_row(c, run_plan(facts.history_enforced), &[run_id, holding_id]).await?
    else {
        return Ok(None);
    };
    Ok(Some(RunRow {
        presentation_currency: text(&row, "presentation_currency")?,
        as_of_date: text(&row, "as_of_date")?,
        status: text(&row, "status")?,
        source_snapshot_json: text(&row, "source_snapshot_json")?,
        source_hash: text(&row, "source_hash")?,
        version: num(&row, "version")?,
        created_by: text(&row, "created_by")?,
        reviewed_by: opt_text(&row, "reviewed_by"),
        approved_by: opt_text(&row, "approved_by"),
    }))
}

async fn read_elimination_row(
    c: &mut PgConnection,
    elimination_id: &str,
    holding_id: &str,
) -> Result<Option<EliminationRow>, Error> {
    let Some(row) = json_row(
        c,
        RD_CONSOLIDATION_ELIMINATION_ROW,
        &[elimination_id, holding_id],
    )
    .await?
    else {
        return Ok(None);
    };
    Ok(Some(EliminationRow {
        run_id: text(&row, "run_id")?,
        debit_account_id: text(&row, "debit_account_id")?,
        credit_account_id: text(&row, "credit_account_id")?,
        description: text(&row, "description")?,
        amount_minor: num(&row, "amount_minor")?,
        status: text(&row, "status")?,
        version: num(&row, "version")?,
        created_by: text(&row, "created_by")?,
        approved_by: opt_text(&row, "approved_by"),
        run_status: text(&row, "run_status")?,
        as_of_date: text(&row, "as_of_date")?,
        presentation_currency: text(&row, "presentation_currency")?,
        source_hash: text(&row, "source_hash")?,
        source_snapshot_json: text(&row, "source_snapshot_json")?,
    }))
}

fn translation_rate(
    currency: &str,
    presentation: &str,
    rates: &[(String, i64)],
) -> Result<i64, Error> {
    if currency == presentation {
        return Ok(1_000_000);
    }
    let Some((_, rate)) = rates.iter().find(|(code, _)| code == currency) else {
        return Err(invalid(
            "CONSOLIDATION_RATE_REQUIRED",
            "Provide a presentation-currency rate before preparing this snapshot.",
        ));
    };
    if *rate <= 0 {
        return Err(invalid(
            "CONSOLIDATION_RATE_INVALID",
            "The presentation-currency rate must be greater than zero.",
        ));
    }
    Ok(*rate)
}

fn translate_minor(amount: i64, rate_micros: i64) -> Result<i64, Error> {
    let product = i128::from(amount) * i128::from(rate_micros);
    let negative = product < 0;
    let absolute = product.abs();
    let converted = (absolute + 500_000) / 1_000_000;
    let signed = if negative { -converted } else { converted };
    if signed.abs() > 9_007_199_254_740_991 {
        return Err(invalid(
            "MONEY_OVERFLOW",
            "The translated consolidation balance exceeds supported precision.",
        ));
    }
    i64::try_from(signed).map_err(|_| {
        invalid(
            "MONEY_OVERFLOW",
            "The translated consolidation balance exceeds supported precision.",
        )
    })
}

fn require_history(facts: &ConsolidationCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.history_purchased {
        return Err(package_required());
    }
    Ok(())
}

fn value_json(row: &Value, column: &str) -> String {
    row.get(column)
        .map_or_else(|| "null".to_owned(), |value| value.to_string())
}

/// Rebuild the retained snapshot source JSON byte-for-byte (TS
/// `JSON.stringify(source)` key order) and its SHA-256.
async fn snapshot(
    c: &mut PgConnection,
    facts: &ConsolidationCommandFacts,
    holding_id: &str,
    as_of_date: &str,
    presentation_currency: &str,
    rates: &[(String, i64)],
) -> Result<(String, String, usize), Error> {
    for (index, (currency, _)) in rates.iter().enumerate() {
        if rates[..index].iter().any(|(seen, _)| seen == currency) {
            return Err(invalid(
                "DUPLICATE_CONSOLIDATION_RATE",
                "Provide one translation rate per currency.",
            ));
        }
    }
    let entities = json_rows(c, RD_CONSOLIDATION_ENTITIES, &[holding_id]).await?;
    if entities.len() < 2 {
        return Err(conflict(
            "CONSOLIDATION_ENTITIES_REQUIRED",
            "Register at least two active Group Finance entities before preparing consolidation.",
        ));
    }
    let mut companies = Vec::new();
    for entity in &entities {
        require_history(facts)?;
        let company_id = text(entity, "company_id")?;
        let Some(period) = json_row(c, RD_CONSOLIDATION_PERIOD, &[&company_id, as_of_date]).await?
        else {
            return Err(conflict(
                "CONSOLIDATION_PERIODS_REQUIRED",
                "The group entity must have a closed accounting period on or before the consolidation date.",
            ));
        };
        let period_id = text(&period, "id")?;
        let rate_micros = translation_rate(
            &text(entity, "functional_currency")?,
            presentation_currency,
            rates,
        )?;
        let account_rows = json_rows(
            c,
            RD_CONSOLIDATION_SNAPSHOT_ACCOUNTS,
            &[&company_id, &period_id],
        )
        .await?;
        let mut accounts = String::from("[");
        for (index, account) in account_rows.iter().enumerate() {
            if index > 0 {
                accounts.push(',');
            }
            let balance = num(account, "balance_minor")?;
            let translated = translate_minor(balance, rate_micros)?;
            accounts.push_str(&format!(
                "{{\"code\":{},\"name\":{},\"category\":{},\"currency\":{},\"balance_minor\":{},\"translatedBalanceMinor\":{}}}",
                value_json(account, "code"),
                value_json(account, "name"),
                value_json(account, "category"),
                value_json(account, "currency"),
                value_json(account, "balance_minor"),
                translated,
            ));
        }
        accounts.push(']');
        companies.push(format!(
            "{{\"companyId\":{},\"reportingName\":{},\"functionalCurrency\":{},\"periodId\":{},\"periodName\":{},\"endDate\":{},\"closeVersion\":{},\"translationRateMicros\":{},\"accounts\":{}}}",
            value_json(entity, "company_id"),
            value_json(entity, "reporting_name"),
            value_json(entity, "functional_currency"),
            value_json(&period, "id"),
            value_json(&period, "name"),
            value_json(&period, "end_date"),
            value_json(&period, "close_version"),
            rate_micros,
            accounts,
        ));
    }
    let intercompany = json_rows(
        c,
        intercompany_list_plan(facts.history_enforced),
        &[holding_id],
    )
    .await?;
    let mut intercompany_json = String::from("[");
    for (index, row) in intercompany.iter().enumerate() {
        if index > 0 {
            intercompany_json.push(',');
        }
        intercompany_json.push_str(&format!(
            "{{\"id\":{},\"source_company_id\":{},\"target_company_id\":{},\"reference\":{},\"currency\":{},\"amount_minor\":{},\"status\":{},\"version\":{}}}",
            value_json(row, "id"),
            value_json(row, "source_company_id"),
            value_json(row, "target_company_id"),
            value_json(row, "reference"),
            value_json(row, "currency"),
            value_json(row, "amount_minor"),
            value_json(row, "status"),
            value_json(row, "version"),
        ));
    }
    intercompany_json.push(']');
    let mut rates_json = String::from("{");
    for (index, (currency, micros)) in rates.iter().enumerate() {
        if index > 0 {
            rates_json.push(',');
        }
        rates_json.push_str(&format!("{}:{}", json_string(currency), micros));
    }
    rates_json.push('}');
    let source = format!(
        "{{\"asOfDate\":{},\"presentationCurrency\":{},\"translationRates\":{},\"companies\":[{}],\"intercompany\":{}}}",
        json_string(as_of_date),
        json_string(presentation_currency),
        rates_json,
        companies.join(","),
        intercompany_json,
    );
    let hash = sha256_hex(&source);
    Ok((source, hash, entities.len()))
}

/// Extract `translationRates` from a retained snapshot in stored order
/// (the TS decision path re-parses `Object.entries` order; a BTreeMap
/// would lose it, so scan the raw JSON).
fn stored_rates(snapshot_json: &str) -> Result<Vec<(String, i64)>, Error> {
    let bytes = snapshot_json.as_bytes();
    let marker = "\"translationRates\"";
    let start = snapshot_json.find(marker).ok_or_else(unavailable)? + marker.len();
    let mut index = start;
    let skip_space = |index: &mut usize| {
        while *index < bytes.len() && bytes[*index].is_ascii_whitespace() {
            *index += 1;
        }
    };
    skip_space(&mut index);
    if bytes.get(index) != Some(&b':') {
        return Err(unavailable());
    }
    index += 1;
    skip_space(&mut index);
    if bytes.get(index) != Some(&b'{') {
        return Err(unavailable());
    }
    index += 1;
    let mut rates = Vec::new();
    loop {
        skip_space(&mut index);
        match bytes.get(index) {
            Some(b'}') => return Ok(rates),
            Some(b'"') => {}
            _ => return Err(unavailable()),
        }
        let key_start = index;
        index += 1;
        while index < bytes.len() && bytes[index] != b'"' {
            if bytes[index] == b'\\' {
                index += 1;
            }
            index += 1;
        }
        if index >= bytes.len() {
            return Err(unavailable());
        }
        let raw_key = &snapshot_json[key_start..=index];
        let currency: String = serde_json::from_str(raw_key).map_err(|_| unavailable())?;
        index += 1;
        skip_space(&mut index);
        if bytes.get(index) != Some(&b':') {
            return Err(unavailable());
        }
        index += 1;
        skip_space(&mut index);
        let value_start = index;
        if bytes.get(index) == Some(&b'-') {
            index += 1;
        }
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        if value_start == index {
            return Err(unavailable());
        }
        let micros: i64 = snapshot_json[value_start..index]
            .parse()
            .map_err(|_| unavailable())?;
        rates.push((currency, micros));
        skip_space(&mut index);
        match bytes.get(index) {
            Some(b',') => index += 1,
            Some(b'}') => return Ok(rates),
            _ => return Err(unavailable()),
        }
    }
}

async fn consolidation_accounts(
    c: &mut PgConnection,
    facts: &ConsolidationCommandFacts,
    holding_id: &str,
    account_ids: &[String],
    currency: &str,
) -> Result<Vec<Value>, Error> {
    let mut unique: Vec<String> = Vec::new();
    for id in account_ids {
        if !unique.contains(id) {
            unique.push(id.clone());
        }
    }
    let joined = unique.join(",");
    let rows = json_rows(
        c,
        accounts_ids_plan(facts.history_enforced),
        &[holding_id, &joined],
    )
    .await?;
    if rows.len() != unique.len() {
        return Err(invalid(
            "CONSOLIDATION_ACCOUNT_INVALID",
            "Choose two active accounts from the Group Finance chart of accounts.",
        ));
    }
    if unique.len() != 2 || unique[0] == unique[1] {
        return Err(invalid(
            "CONSOLIDATION_ACCOUNT_PAIR_REQUIRED",
            "Elimination entries require different debit and credit accounts.",
        ));
    }
    if rows.iter().any(|row| {
        text(row, "currency").map_or(true, |value| value != currency)
            || text(row, "base_currency").map_or(true, |value| value != currency)
    }) {
        return Err(invalid(
            "CONSOLIDATION_ACCOUNT_CURRENCY",
            "Elimination accounts must use the presentation currency.",
        ));
    }
    if rows
        .iter()
        .filter_map(|row| row.get("chart_id").and_then(Value::as_str))
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        != 1
    {
        return Err(invalid(
            "CONSOLIDATION_ACCOUNT_CHART",
            "Elimination accounts must belong to one Group Finance chart.",
        ));
    }
    Ok(rows)
}

fn account_code(rows: &[Value], id: &str) -> Result<String, Error> {
    rows.iter()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
        .map(|row| text(row, "code"))
        .transpose()?
        .ok_or_else(unavailable)
}

fn run_input_json(prepared: &PreparedConsolidationRun) -> String {
    let mut rates = String::from("[");
    for (index, (currency, rate)) in prepared.rates.iter().enumerate() {
        if index > 0 {
            rates.push(',');
        }
        rates.push_str(&format!(
            "{{\"currency\":{},\"rate\":{}}}",
            json_string(currency),
            json_string(rate)
        ));
    }
    rates.push(']');
    format!(
        "{{\"asOfDate\":{},\"presentationCurrency\":{},\"translationRates\":{}}}",
        json_string(&prepared.as_of_date),
        json_string(&prepared.presentation_currency),
        rates,
    )
}

fn decision_input_json(decision: &PreparedConsolidationDecision) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{}}}",
        decision.expected_version,
        json_string(&decision.reason),
    )
}

/// Propose an elimination for a draft run. Retained order: purchase +
/// write permission + Holding scope, schema validation, replay over
/// `{runId, ...input}`, run row + draft gate, settled source row, amount,
/// account pair, then the guarded insert steps + receipt.
pub async fn create_consolidation_elimination(
    c: &mut PgConnection,
    actor: &ConsolidationCommandActor,
    facts: &ConsolidationCommandFacts,
    command: &CommandKey,
    run_id: &str,
    input: &ConsolidationEliminationInput,
    now: i64,
) -> Result<ConsolidationEliminationResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize(facts, false)?;
    let prepared = validate_elimination_input(input).map_err(Error::from)?;
    let id = format!("elimination-{}", command.as_str());
    let input_json = format!(
        "{{\"runId\":{},\"sourceTransactionId\":{},\"debitAccountId\":{},\"creditAccountId\":{},\"amount\":{},\"description\":{}}}",
        json_string(run_id),
        json_string(&prepared.source_transaction_id),
        json_string(&prepared.debit_account_id),
        json_string(&prepared.credit_account_id),
        json_string(&prepared.amount),
        json_string(&prepared.description),
    );
    let request_hash = fingerprint(
        actor,
        "finance.consolidation.elimination.propose",
        &id,
        &input_json,
    );
    if let Some(previous) = replay::<ConsolidationEliminationResult>(
        c,
        command,
        "finance.consolidation.elimination.propose",
        &request_hash,
    )
    .await?
    {
        return Ok(previous);
    }
    let Some(run) = read_run(c, facts, run_id, &actor.holding_id).await? else {
        return Err(not_found(
            "CONSOLIDATION_RUN_NOT_FOUND",
            "Consolidation run not found in this Holding.",
        ));
    };
    if run.status != "draft" {
        return Err(conflict(
            "CONSOLIDATION_ELIMINATION_LOCKED",
            "Add elimination accounts before the consolidation run enters review.",
        ));
    }
    let transaction = json_row(
        c,
        intercompany_row_plan(facts.history_enforced),
        &[&prepared.source_transaction_id, &actor.holding_id],
    )
    .await?;
    let Some(transaction) = transaction else {
        return Err(invalid(
            "CONSOLIDATION_SOURCE_REQUIRED",
            "Choose a settled intercompany transaction as the elimination source.",
        ));
    };
    let amount = decimal_to_minor(&prepared.amount, 2)?;
    if amount <= 0 {
        return Err(invalid(
            "CONSOLIDATION_AMOUNT_INVALID",
            "The elimination amount must be greater than zero.",
        ));
    }
    let accounts = consolidation_accounts(
        c,
        facts,
        &actor.holding_id,
        &[
            prepared.debit_account_id.clone(),
            prepared.credit_account_id.clone(),
        ],
        &run.presentation_currency,
    )
    .await?;
    if !guard_ok(
        c,
        FINANCE_GUARD_CONSOLIDATION_ELIMINATION_SOURCE_UNIQUE,
        &[json!(run_id), json!(prepared.source_transaction_id)],
    )
    .await?
    {
        return Err(unavailable());
    }
    let evidence = format!(
        "{{\"sourceTransactionId\":{},\"sourceStatus\":{},\"sourceAmountMinor\":{},\"debitAccount\":{},\"creditAccount\":{},\"sourceHash\":{}}}",
        value_json(&transaction, "id"),
        value_json(&transaction, "status"),
        value_json(&transaction, "amount_minor"),
        json_string(&account_code(&accounts, &prepared.debit_account_id)?),
        json_string(&account_code(&accounts, &prepared.credit_account_id)?),
        json_string(&run.source_hash),
    );
    let event_evidence = format!(
        "{{\"sourceTransactionId\":{},\"sourceHash\":{}}}",
        json_string(&prepared.source_transaction_id),
        json_string(&run.source_hash),
    );
    exec_step(
        c,
        "elimination_insert",
        vec![
            json!(id),
            json!(run_id),
            json!(prepared.description),
            json!(prepared.debit_account_id),
            json!(prepared.credit_account_id),
            json!(amount),
            json!(prepared.source_transaction_id),
            json!(actor.user_id),
            json!(now),
            json!(now),
            json!(evidence),
        ],
    )
    .await?;
    exec_step(
        c,
        "elimination_event_prepare",
        vec![
            json!(format!("elimination-event-{}", command.as_str())),
            json!(id),
            json!(run_id),
            json!(actor.holding_id),
            json!("proposed"),
            Value::Null,
            json!("proposed"),
            json!(actor.user_id),
            json!(1),
            json!("Elimination account pair prepared from a settled intercompany source."),
            json!(event_evidence),
            json!(now),
        ],
    )
    .await?;
    let result = ConsolidationEliminationResult {
        id: id.clone(),
        run_id: run_id.to_owned(),
        status: "proposed".to_owned(),
        version: 1,
        amount_minor: amount,
    };
    commit_receipt(
        c,
        ReceiptCommit {
            actor,
            key: command,
            now,
            operation: "finance.consolidation.elimination.propose",
            record_id: &id,
            version: 1,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

/// Decide an elimination (`approve` / `post`). Retained order: purchase +
/// approve permission + Holding scope, schema validation, replay, row +
/// version, run-status gate, independent reviewer/poster, fresh snapshot
/// hash, account pair, then the guarded steps + event + receipt.
pub struct ConsolidationEliminationDecisionRequest<'a> {
    pub actor: &'a ConsolidationCommandActor,
    pub facts: &'a ConsolidationCommandFacts,
    pub command: &'a CommandKey,
    pub elimination_id: &'a str,
    pub action: &'a str,
    pub input: &'a ConsolidationDecisionInput,
    pub now: i64,
}

pub async fn decide_consolidation_elimination(
    c: &mut PgConnection,
    req: ConsolidationEliminationDecisionRequest<'_>,
) -> Result<ConsolidationEliminationDecisionResult, Error> {
    let ConsolidationEliminationDecisionRequest {
        actor,
        facts,
        command,
        elimination_id,
        action,
        input,
        now,
    } = req;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let (from, to, operation, event) = match action {
        "approve" => (
            "proposed",
            "approved",
            "finance.consolidation.elimination.approve",
            "approved",
        ),
        "post" => (
            "approved",
            "posted",
            "finance.consolidation.elimination.post",
            "posted",
        ),
        _ => {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Consolidation decision evidence is required.",
            ));
        }
    };
    authorize(facts, true)?;
    let decision = validate_consolidation_decision(input).map_err(Error::from)?;
    let request_hash = fingerprint(
        actor,
        operation,
        elimination_id,
        &decision_input_json(&decision),
    );
    if let Some(previous) =
        replay::<ConsolidationEliminationDecisionResult>(c, command, operation, &request_hash)
            .await?
    {
        return Ok(previous);
    }
    let Some(row) = read_elimination_row(c, elimination_id, &actor.holding_id).await? else {
        return Err(not_found(
            "CONSOLIDATION_ELIMINATION_NOT_FOUND",
            "Consolidation elimination not found in this Holding.",
        ));
    };
    if row.status != from || row.version != decision.expected_version {
        return Err(conflict(
            "CONSOLIDATION_ELIMINATION_CHANGED",
            "The elimination changed; reload before deciding.",
        ));
    }
    if action == "approve" && !matches!(row.run_status.as_str(), "review" | "approved") {
        return Err(conflict(
            "CONSOLIDATION_RUN_NOT_IN_REVIEW",
            "Review the consolidation snapshot before approving its elimination accounts.",
        ));
    }
    if action == "post" && row.run_status != "approved" {
        return Err(conflict(
            "CONSOLIDATION_RUN_NOT_APPROVED",
            "Approve the consolidation snapshot before posting elimination accounts.",
        ));
    }
    if action == "approve" && row.created_by == actor.user_id {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "A different authorized Finance approver must approve the elimination.",
        ));
    }
    if action == "post" && row.approved_by.as_deref() == Some(actor.user_id.as_str()) {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "A different authorized Finance approver must post the approved elimination.",
        ));
    }
    let rates = stored_rates(&row.source_snapshot_json)?;
    let (_, current_hash, _) = snapshot(
        c,
        facts,
        &actor.holding_id,
        &row.as_of_date,
        &row.presentation_currency,
        &rates,
    )
    .await?;
    if current_hash != row.source_hash {
        return Err(conflict(
            "CONSOLIDATION_SNAPSHOT_STALE",
            "Closed periods or intercompany evidence changed. Prepare a fresh consolidation snapshot.",
        ));
    }
    let accounts = consolidation_accounts(
        c,
        facts,
        &actor.holding_id,
        &[row.debit_account_id.clone(), row.credit_account_id.clone()],
        &row.presentation_currency,
    )
    .await?;
    let version = decision.expected_version + 1;
    let mut journal_id: Option<String> = None;
    if action == "approve" {
        exec_step(
            c,
            "elimination_approve",
            vec![
                json!(actor.user_id),
                json!(now),
                json!(now),
                json!(elimination_id),
                json!(decision.expected_version),
            ],
        )
        .await?;
    } else {
        let journal = format!("consolidation-journal-{}", row.run_id);
        let journal_number = format!("CONSOLIDATION-{}", row.run_id);
        if !guard_ok(
            c,
            FINANCE_GUARD_CONSOLIDATION_JOURNAL_NOT_REVERSED,
            &[json!(journal)],
        )
        .await?
        {
            return Err(unavailable());
        }
        if !guard_ok(
            c,
            FINANCE_GUARD_CONSOLIDATION_JOURNAL_LINE_UNIQUE,
            &[json!(format!("{elimination_id}-debit"))],
        )
        .await?
        {
            return Err(unavailable());
        }
        let line_count = json_row(c, RD_CONSOLIDATION_JOURNAL_LINE_COUNT, &[&journal]).await?;
        let ordinal = line_count
            .as_ref()
            .map(|row| num(row, "count"))
            .transpose()?
            .unwrap_or(0);
        exec_kind(
            c,
            "journal_insert",
            vec![
                json!(journal),
                json!(row.run_id),
                json!(actor.holding_id),
                json!(journal_number),
                json!(row.as_of_date),
                json!(row.presentation_currency),
                json!("Controlled Group Finance elimination journal"),
                json!(row.source_hash),
                json!(row.created_by),
                json!(actor.user_id),
                json!(now),
                json!(now),
                json!(now),
            ],
        )
        .await?;
        exec_step(
            c,
            "journal_lines_debit",
            vec![
                json!(format!("{elimination_id}-debit")),
                json!(journal),
                json!(row.debit_account_id),
                json!(row.description),
                json!(row.amount_minor),
                json!(ordinal),
            ],
        )
        .await?;
        exec_step(
            c,
            "journal_lines_credit",
            vec![
                json!(format!("{elimination_id}-credit")),
                json!(journal),
                json!(row.credit_account_id),
                json!(row.description),
                json!(row.amount_minor),
                json!(ordinal + 1),
            ],
        )
        .await?;
        exec_step(
            c,
            "journal_post",
            vec![
                json!(actor.user_id),
                json!(now),
                json!(now),
                json!(journal),
                json!(row.run_id),
            ],
        )
        .await?;
        exec_step(
            c,
            "elimination_post",
            vec![
                json!(journal),
                json!(actor.user_id),
                json!(now),
                json!(now),
                json!(elimination_id),
                json!(decision.expected_version),
            ],
        )
        .await?;
        journal_id = Some(journal);
    }
    let evidence = format!(
        "{{\"sourceHash\":{},\"debitAccount\":{},\"creditAccount\":{},\"amountMinor\":{}}}",
        json_string(&row.source_hash),
        json_string(&account_code(&accounts, &row.debit_account_id)?),
        json_string(&account_code(&accounts, &row.credit_account_id)?),
        row.amount_minor,
    );
    exec_step(
        c,
        "elimination_event_decide",
        vec![
            json!(format!("elimination-event-{}", command.as_str())),
            json!(elimination_id),
            json!(row.run_id),
            json!(actor.holding_id),
            json!(event),
            json!(row.status),
            json!(to),
            json!(actor.user_id),
            json!(version),
            json!(decision.reason),
            json!(evidence),
            json!(now),
        ],
    )
    .await?;
    let result = ConsolidationEliminationDecisionResult {
        id: elimination_id.to_owned(),
        status: to.to_owned(),
        version,
        journal_id,
    };
    commit_receipt(
        c,
        ReceiptCommit {
            actor,
            key: command,
            now,
            operation,
            record_id: elimination_id,
            version,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

/// Prepare a consolidation run snapshot. Retained order: purchase + write
/// permission + Holding scope, schema validation, replay, duplicate read,
/// snapshot build, then the guarded insert steps + receipt.
pub async fn create_consolidation_run(
    c: &mut PgConnection,
    actor: &ConsolidationCommandActor,
    facts: &ConsolidationCommandFacts,
    command: &CommandKey,
    input: &ConsolidationRunInput,
    now: i64,
) -> Result<ConsolidationRunResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize(facts, false)?;
    let prepared = validate_run_input(input).map_err(Error::from)?;
    let id = format!("consolidation-{}", command.as_str());
    let request_hash = fingerprint(
        actor,
        "finance.consolidation.prepare",
        &id,
        &run_input_json(&prepared),
    );
    if let Some(previous) =
        replay::<ConsolidationRunResult>(c, command, "finance.consolidation.prepare", &request_hash)
            .await?
    {
        return Ok(previous);
    }
    if json_row(
        c,
        RD_CONSOLIDATION_RUN_DUPLICATE,
        &[
            &actor.holding_id,
            &prepared.as_of_date,
            &prepared.presentation_currency,
        ],
    )
    .await?
    .is_some()
    {
        return Err(conflict(
            "CONSOLIDATION_RUN_EXISTS",
            "A consolidation run already exists for this date and presentation currency.",
        ));
    }
    let mut rates = Vec::with_capacity(prepared.rates.len());
    for (currency, rate) in &prepared.rates {
        rates.push((currency.clone(), decimal_to_minor(rate, 6)?));
    }
    let (source, source_hash, company_count) = snapshot(
        c,
        facts,
        &actor.holding_id,
        &prepared.as_of_date,
        &prepared.presentation_currency,
        &rates,
    )
    .await?;
    exec_step(
        c,
        "run_insert",
        vec![
            json!(id),
            json!(actor.holding_id),
            json!(prepared.presentation_currency),
            json!(prepared.as_of_date),
            json!(source),
            json!(source_hash),
            json!(actor.user_id),
            json!(now),
            json!(now),
        ],
    )
    .await?;
    let evidence = format!(
        "{{\"sourceHash\":{},\"companyCount\":{}}}",
        json_string(&source_hash),
        company_count,
    );
    exec_step(
        c,
        "run_event_prepare",
        vec![
            json!(format!("consolidation-event-{}", command.as_str())),
            json!(id),
            json!(actor.holding_id),
            json!("prepared"),
            Value::Null,
            json!("draft"),
            json!(actor.user_id),
            json!(1),
            json!("Consolidation snapshot prepared from closed company periods."),
            json!(evidence),
            json!(now),
        ],
    )
    .await?;
    let result = ConsolidationRunResult {
        id: id.clone(),
        status: "draft".to_owned(),
        version: 1,
        source_hash: source_hash.clone(),
        company_count: i64::try_from(company_count).map_err(|_| unavailable())?,
    };
    commit_receipt(
        c,
        ReceiptCommit {
            actor,
            key: command,
            now,
            operation: "finance.consolidation.prepare",
            record_id: &id,
            version: 1,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

/// Decide a run (`review` / `approve` / `publish`). Retained order:
/// purchase + permission (review needs write) + Holding scope, schema
/// validation, replay, row + version, independent handoff, pending
/// elimination gates, fresh snapshot hash, then update + event + receipt.
pub struct ConsolidationRunDecisionRequest<'a> {
    pub actor: &'a ConsolidationCommandActor,
    pub facts: &'a ConsolidationCommandFacts,
    pub command: &'a CommandKey,
    pub run_id: &'a str,
    pub action: &'a str,
    pub input: &'a ConsolidationDecisionInput,
    pub now: i64,
}

pub async fn decide_consolidation_run(
    c: &mut PgConnection,
    req: ConsolidationRunDecisionRequest<'_>,
) -> Result<ConsolidationRunDecisionResult, Error> {
    let ConsolidationRunDecisionRequest {
        actor,
        facts,
        command,
        run_id,
        action,
        input,
        now,
    } = req;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let (from, to, operation, event, approve) = match action {
        "review" => (
            "draft",
            "review",
            "finance.consolidation.review",
            "reviewed",
            false,
        ),
        "approve" => (
            "review",
            "approved",
            "finance.consolidation.approve",
            "approved",
            true,
        ),
        "publish" => (
            "approved",
            "published",
            "finance.consolidation.publish",
            "published",
            true,
        ),
        _ => {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Consolidation decision evidence is required.",
            ));
        }
    };
    authorize(facts, approve)?;
    let decision = validate_consolidation_decision(input).map_err(Error::from)?;
    let request_hash = fingerprint(actor, operation, run_id, &decision_input_json(&decision));
    if let Some(previous) =
        replay::<ConsolidationRunDecisionResult>(c, command, operation, &request_hash).await?
    {
        return Ok(previous);
    }
    let Some(run) = read_run(c, facts, run_id, &actor.holding_id).await? else {
        return Err(not_found(
            "CONSOLIDATION_RUN_NOT_FOUND",
            "Consolidation run not found in this Holding.",
        ));
    };
    if run.status != from || run.version != decision.expected_version {
        return Err(conflict(
            "CONSOLIDATION_CHANGED",
            "The consolidation run changed; reload before deciding.",
        ));
    }
    if run.created_by == actor.user_id
        || (action == "approve" && run.reviewed_by.as_deref() == Some(actor.user_id.as_str()))
        || (action == "publish" && run.approved_by.as_deref() == Some(actor.user_id.as_str()))
    {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "A different authorized Finance colleague must perform this handoff.",
        ));
    }
    if action == "approve"
        && json_row(c, RD_CONSOLIDATION_PROPOSED_PENDING, &[run_id])
            .await?
            .is_some()
    {
        return Err(conflict(
            "CONSOLIDATION_ELIMINATIONS_UNREVIEWED",
            "Approve every proposed elimination account before approving the consolidation run.",
        ));
    }
    if action == "publish"
        && json_row(c, RD_CONSOLIDATION_UNPOSTED_PENDING, &[run_id])
            .await?
            .is_some()
    {
        return Err(conflict(
            "CONSOLIDATION_ELIMINATIONS_UNPOSTED",
            "Post every approved elimination journal before publishing the consolidation run.",
        ));
    }
    let rates = stored_rates(&run.source_snapshot_json)?;
    let (_, current_hash, _) = snapshot(
        c,
        facts,
        &actor.holding_id,
        &run.as_of_date,
        &run.presentation_currency,
        &rates,
    )
    .await?;
    if current_hash != run.source_hash {
        return Err(conflict(
            "CONSOLIDATION_SNAPSHOT_STALE",
            "Closed periods or intercompany evidence changed. Prepare a fresh consolidation snapshot.",
        ));
    }
    let version = decision.expected_version + 1;
    let (update_kind, update_values): (&str, Vec<Value>) = match action {
        "review" => (
            "consolidation_run_update_review",
            vec![
                json!(to),
                json!(actor.user_id),
                json!(now),
                json!(now),
                json!(run_id),
                json!(actor.holding_id),
                json!(from),
                json!(decision.expected_version),
            ],
        ),
        "approve" => (
            "consolidation_run_update_approve",
            vec![
                json!(to),
                json!(actor.user_id),
                json!(now),
                json!(run_id),
                json!(actor.holding_id),
                json!(from),
                json!(decision.expected_version),
            ],
        ),
        _ => (
            "consolidation_run_update_publish",
            vec![
                json!(to),
                json!(actor.user_id),
                json!(now),
                json!(now),
                json!(run_id),
                json!(actor.holding_id),
                json!(from),
                json!(decision.expected_version),
            ],
        ),
    };
    exec_step(c, update_kind, update_values).await?;
    let evidence = format!(
        "{{\"sourceHash\":{},\"previousVersion\":{}}}",
        json_string(&run.source_hash),
        decision.expected_version,
    );
    exec_step(
        c,
        "run_event_decide",
        vec![
            json!(format!("consolidation-event-{}", command.as_str())),
            json!(run_id),
            json!(actor.holding_id),
            json!(event),
            json!(run.status),
            json!(to),
            json!(actor.user_id),
            json!(version),
            json!(decision.reason),
            json!(evidence),
            json!(now),
        ],
    )
    .await?;
    let result = ConsolidationRunDecisionResult {
        id: run_id.to_owned(),
        status: to.to_owned(),
        version,
    };
    commit_receipt(
        c,
        ReceiptCommit {
            actor,
            key: command,
            now,
            operation,
            record_id: run_id,
            version,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_validation_trims_uppercases_and_defaults_rates() {
        let prepared = validate_run_input(&ConsolidationRunInput {
            as_of_date: "2025-12-31".to_owned(),
            presentation_currency: " thb ".to_owned(),
            translation_rates: vec![ConsolidationRateInput {
                currency: "usd".to_owned(),
                rate: "35.5".to_owned(),
            }],
        })
        .unwrap();
        assert_eq!(prepared.presentation_currency, "THB");
        assert_eq!(prepared.rates, vec![("USD".to_owned(), "35.5".to_owned())]);
        assert_eq!(
            run_input_json(&prepared),
            "{\"asOfDate\":\"2025-12-31\",\"presentationCurrency\":\"THB\",\
             \"translationRates\":[{\"currency\":\"USD\",\"rate\":\"35.5\"}]}"
                .replace(" ", "")
        );
    }

    #[test]
    fn elimination_validation_and_amount_scale() {
        let prepared = validate_elimination_input(&ConsolidationEliminationInput {
            source_transaction_id: " tx-1 ".to_owned(),
            debit_account_id: "a1".to_owned(),
            credit_account_id: "a2".to_owned(),
            amount: "10.230".to_owned(),
            description: "  offset pair  ".to_owned(),
        })
        .unwrap();
        assert_eq!(prepared.source_transaction_id, "tx-1");
        assert_eq!(decimal_to_minor(&prepared.amount, 2).unwrap(), 1023);
        let err = decimal_to_minor("10.234", 2).unwrap_err();
        assert!(format!("{err:?}").contains("MONEY_SCALE"), "{err:?}");
    }

    #[test]
    fn translation_and_stored_rates_round_trip_order() {
        assert_eq!(translation_rate("THB", "THB", &[]).unwrap(), 1_000_000);
        assert_eq!(
            translation_rate("USD", "THB", &[("USD".to_owned(), 35_500_000)]).unwrap(),
            35_500_000
        );
        assert!(translation_rate("EUR", "THB", &[]).is_err());
        assert_eq!(translate_minor(100, 1_500_000).unwrap(), 150);
        assert_eq!(translate_minor(-100, 1_500_000).unwrap(), -150);
        assert_eq!(translate_minor(1, 1_500_000).unwrap(), 2);
        let parsed = stored_rates(
            "{\"asOfDate\":\"2025-12-31\",\"translationRates\":{\"USD\":35500000,\"EUR\":38000000},\"companies\":[]}",
        )
        .unwrap();
        assert_eq!(
            parsed,
            vec![
                ("USD".to_owned(), 35_500_000),
                ("EUR".to_owned(), 38_000_000)
            ]
        );
        assert!(stored_rates("{\"companies\":[]}").is_err());
    }

    #[test]
    fn receipt_values_match_admitted_statement_arity() {
        let values = receipt_values(
            "finance.consolidation.run.create",
            "run-1",
            1,
            "fixture-a",
            123,
            "consolidation-key-0001",
        );
        let sql = statement_sql("finance_command_receipt", values.len()).unwrap();
        assert_eq!(sql.matches('?').count(), values.len());
        assert_eq!(values.len(), 8);
    }

    #[test]
    fn guard_sql_wraps_condition_as_select() {
        assert_eq!(
            guard_sql("NOT EXISTS(SELECT 1 FROM finance_consolidation_eliminations WHERE run_id=? AND source_transaction_id=?)"),
            "SELECT (NOT EXISTS(SELECT 1 FROM finance_consolidation_eliminations WHERE run_id=$1 AND source_transaction_id=$2))"
        );
    }

    #[test]
    fn registered_consolidation_guards_wrap_as_select() {
        for kind in [
            FINANCE_GUARD_CONSOLIDATION_ELIMINATION_SOURCE_UNIQUE,
            FINANCE_GUARD_CONSOLIDATION_JOURNAL_NOT_REVERSED,
            FINANCE_GUARD_CONSOLIDATION_JOURNAL_LINE_UNIQUE,
        ] {
            let guard = guard_statement(kind).unwrap();
            let sql = guard_sql(guard.condition);
            assert_eq!(sql, format!("SELECT ({})", postgres_sql(guard.condition)), "{kind}");
            assert!(sql.starts_with("SELECT (") && sql.ends_with(')'), "{kind}: {sql}");
            assert_eq!(sql.matches('$').count(), guard.bind_count, "{kind}: {sql}");
            assert!(!sql.contains('?'), "{kind}: {sql}");
        }
    }
}

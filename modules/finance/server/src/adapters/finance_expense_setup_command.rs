//! Native Finance expense posting prerequisites (setup view,
//! chart/account/period/rate creates, confirmation read).
//!
//! Owner successor of the retained TS chain
//! `adapters/expense-posting-prerequisites.ts` over the original
//! Finance setup creates for
//! `GET .../finance/expense-setup` and
//! `POST .../finance/expense-setup/{charts,accounts,periods,rates,confirmations}`.
//! The creates delegate to the landed `finance_setup` command
//! functions on the caller's serializable unit (the original
//! Finance creates own their rows and receipts); this module
//! owns the prerequisite orchestration the TS wrapper owned:
//! reference-image capture before/after, the context-key digest,
//! fresh-input validation, created-row verification and the
//! receipt-image agreement checks.
//!
//! Cross-owner legs are ports, never silently skipped: the
//! Commerce/People expense economic source
//! ([`ExpenseSourcePort::expense_source`], including its raw
//! image), the queued-command authority stamp
//! ([`ExpenseSourcePort::authority_stamp`]) and the prerequisite
//! source locks ([`ExpenseSourcePort::source_locks`]) are
//! composition ports; purchase verdicts for
//! `people.directory`/`people.expenses` are decided facts.
//! While a port is absent the module fails closed
//! (unavailable) instead of inventing authority or history.
//! Composition owns the session, permissions, purchase
//! decisions and the serializable unit.
use super::company_money_read::company_currency_scale;
use super::finance_owner_write::statement_sql;
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::finance_setup::{
    CreateAccountInput, CreateChartInput, CreatePeriodInput, create_account, create_chart,
    create_period,
};
use super::native_finance_lock_sql::{
    FINANCE_LOCK_CHARTS_SETTINGS_SHARE, FINANCE_LOCK_COMMAND_RECEIPTS_SRE,
    FINANCE_LOCK_WRITER_ACCOUNT_SRE, FINANCE_LOCK_WRITER_CHART_SRE, FINANCE_LOCK_WRITER_PERIOD_SRE,
    FINANCE_LOCK_WRITER_RATE_SRE, lock_statement,
};
use super::native_finance_read_sql::{
    FINANCE_RD_COMMERCE_POSTING_ACCOUNTS, FINANCE_RD_COMMERCE_POSTING_CHARTS,
    RD_COMMAND_RECEIPT_RECORD_IMAGE, RD_FINANCE_RECEIPT_IMAGE, RD_POSTING_PREREQ_FX_RATES,
    RD_POSTING_PREREQ_MONEY_IMAGE, RD_POSTING_PREREQ_PERIODS, RD_POSTING_RECEIPT_IMAGE,
    read_statement,
};
use super::postgres_journal_facts::embedded_currency_rules;
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};
use std::future::Future;
use std::pin::Pin;

type Error = PgTransactionError<BusinessError>;

/// Prerequisite kind (the TS `Kind` union).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExpenseSetupKind {
    Chart,
    Account,
    Period,
    Rate,
}

impl ExpenseSetupKind {
    pub fn operation(self) -> &'static str {
        match self {
            Self::Chart => "finance.chart.create",
            Self::Account => "finance.account.create",
            Self::Period => "finance.period.create",
            Self::Rate => "money.rate.confirm",
        }
    }

    fn writer_lock(self) -> &'static str {
        match self {
            Self::Chart => FINANCE_LOCK_WRITER_CHART_SRE,
            Self::Account => FINANCE_LOCK_WRITER_ACCOUNT_SRE,
            Self::Period => FINANCE_LOCK_WRITER_PERIOD_SRE,
            Self::Rate => FINANCE_LOCK_WRITER_RATE_SRE,
        }
    }

    fn permission(self) -> &'static str {
        if self == Self::Rate {
            "finance.approve"
        } else {
            "finance.write"
        }
    }
}

/// One prerequisite create input (schema-validated shapes).
#[derive(Clone, Debug)]
pub enum ExpenseSetupCreateInput {
    Chart(CreateChartInput),
    Account(CreateAccountInput),
    Period(CreatePeriodInput),
    Rate(ManualRateInput),
}

/// Exact browser request shape of `manualRateSchema`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct ManualRateInput {
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub note: Option<String>,
}

/// The Commerce/People expense economic source image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpenseSourceState {
    pub configured: bool,
    pub mapping_valid: bool,
    pub chart_id: Option<String>,
    pub currency: Option<String>,
    pub defaults_json: String,
    pub history: bool,
    pub defaults_required: bool,
    pub image: String,
}

/// Cross-owner ports composition wires for this family.
pub trait ExpenseSourcePort: Send + Sync {
    fn expense_source<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<ExpenseSourceState, Error>> + Send + 'a>>;
    fn authority_stamp<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a ExpenseSetupActor,
        permission: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<String, Error>> + Send + 'a>>;
    fn source_locks<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), Error>> + Send + 'a>>;
}

/// The decided Finance actor (organization ids only, plus the
/// setup-command session facts the delegated creates require).
#[derive(Clone, Debug)]
pub struct ExpenseSetupActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub session_id: String,
    pub revision: i64,
    pub assignment_version: i64,
    pub authority: Option<Value>,
    pub iam: Option<Value>,
    pub iam_json: String,
    pub company_id: String,
    pub holding_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub scope_kind: String,
    pub scope_node_id: String,
}

/// Facts composition already proved: the Finance grants and
/// the `people.*` purchase verdicts (history and new-work).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExpenseSetupFacts {
    pub has_read_permission: bool,
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub people_directory_history: bool,
    pub people_directory_new_work: bool,
    pub people_expenses_history: bool,
    pub people_expenses_new_work: bool,
    pub enforcement_disabled: bool,
}

/// The setup view (`ExpensePostingPrerequisitesView`).
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ExpenseSetupView {
    #[serde(rename = "companyId")]
    pub company_id: String,
    pub available: bool,
    pub configured: Option<bool>,
    #[serde(rename = "contextKey")]
    pub context_key: Option<String>,
    #[serde(rename = "defaultCurrency")]
    pub default_currency: Option<String>,
    pub currencies: Vec<String>,
    #[serde(rename = "canCreateChart")]
    pub can_create_chart: bool,
    #[serde(rename = "canCreateAccount")]
    pub can_create_account: bool,
    #[serde(rename = "canCreatePeriod")]
    pub can_create_period: bool,
    #[serde(rename = "canConfirmRate")]
    pub can_confirm_rate: bool,
    pub charts: Vec<ExpenseSetupChartChoice>,
    pub accounts: Vec<ExpenseSetupAccountChoice>,
    pub periods: Vec<ExpenseSetupPeriodChoice>,
    pub rates: Vec<ExpenseSetupRateChoice>,
    #[serde(rename = "unavailableReason")]
    pub unavailable_reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ExpenseSetupChartChoice {
    pub id: String,
    pub name: String,
    #[serde(rename = "baseCurrency")]
    pub base_currency: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ExpenseSetupAccountChoice {
    pub id: String,
    #[serde(rename = "chartId")]
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    #[serde(rename = "controlKind")]
    pub control_kind: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ExpenseSetupPeriodChoice {
    pub id: String,
    pub name: String,
    #[serde(rename = "startDate")]
    pub start_date: String,
    #[serde(rename = "endDate")]
    pub end_date: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ExpenseSetupRateChoice {
    pub id: String,
    pub currency: String,
    #[serde(rename = "effectiveDate")]
    pub effective_date: String,
    #[serde(rename = "currencyPerUsd")]
    pub currency_per_usd: String,
    #[serde(rename = "confirmedAt")]
    pub confirmed_at: i64,
}

/// Confirmation result (`ExpensePostingPrerequisiteConfirmationResult`).
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ExpenseSetupConfirmationResult {
    pub kind: String,
    #[serde(rename = "commandId")]
    pub command_id: String,
    #[serde(rename = "companyId")]
    pub company_id: String,
    pub id: String,
    pub status: String,
    pub version: Option<i64>,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_EXPENSE_SETUP_COMMAND_UNAVAILABLE",
        "The expense setup command is unavailable.",
    )
    .into()
}

fn invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::invalid(code, message).into()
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

/// Snapshot lock for the expense setup tables.
pub async fn lock_finance_expense_setup_command_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_charts,finance_accounts,finance_periods,company_money_settings,company_currency_scales,company_fx_rates,command_receipts IN SHARE MODE",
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

/// Execute one admitted owner-write step kind verbatim on the unit.
async fn exec_kind(c: &mut PgConnection, kind: &str, values: Vec<Value>) -> Result<u64, Error> {
    let sql = statement_sql(kind, values.len()).ok_or_else(unavailable)?;
    if sql.matches('?').count() != values.len() {
        return Err(unavailable());
    }
    let sql = postgres_sql(&sql);
    let result = bind_all(sqlx::query(sqlx::AssertSqlSafe(sql.as_str())), &values)
        .execute(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    Ok(result.rows_affected())
}

async fn json_rows(c: &mut PgConnection, kind: &str, binds: &[Value]) -> Result<Vec<Value>, Error> {
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = format!(
        "SELECT to_jsonb(t)::text FROM ({}) t",
        postgres_sql(plan.sql)
    );
    let rows = bind_all(sqlx::query(sqlx::AssertSqlSafe(sql.as_str())), binds)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    rows.into_iter()
        .map(|row| {
            let text: String = row.try_get::<String, usize>(0).map_err(|_| unavailable())?;
            serde_json::from_str(&text).map_err(|_| unavailable())
        })
        .collect()
}

fn opt_text(row: &Value, column: &str) -> Option<String> {
    match row.get(column) {
        Some(Value::String(value)) => Some(value.clone()),
        _ => None,
    }
}

fn text_of(row: &Value, column: &str) -> Result<String, Error> {
    opt_text(row, column).ok_or_else(unavailable)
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

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn optional_string(value: &Option<String>) -> String {
    value
        .as_deref()
        .map_or_else(|| "null".to_owned(), json_string)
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

fn fingerprint(
    actor: &ExpenseSetupActor,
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

fn authority_value(actor: &ExpenseSetupActor) -> Value {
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

fn forbidden(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Forbidden, code, message).into()
}

fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "EXPENSE_POSTING_SOURCE_CHANGED",
        "The original Expense mapping, economic history, approved defaults, Finance reference or money source changed.",
    )
    .into()
}

fn kind_of(input: &ExpenseSetupCreateInput) -> ExpenseSetupKind {
    match input {
        ExpenseSetupCreateInput::Chart(_) => ExpenseSetupKind::Chart,
        ExpenseSetupCreateInput::Account(_) => ExpenseSetupKind::Account,
        ExpenseSetupCreateInput::Period(_) => ExpenseSetupKind::Period,
        ExpenseSetupCreateInput::Rate(_) => ExpenseSetupKind::Rate,
    }
}

fn setup_actor(actor: &ExpenseSetupActor) -> super::sales_invoice_create::SalesInvoiceCommandActor {
    super::sales_invoice_create::SalesInvoiceCommandActor {
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: actor.role.clone(),
        session_id: actor.session_id.clone(),
        revision: actor.revision,
        assignment_version: actor.assignment_version,
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        scope_kind: actor.scope_kind.clone(),
        scope_node_id: actor.scope_node_id.clone(),
        iam_json: actor.iam_json.clone(),
    }
}

fn has_permission(facts: &ExpenseSetupFacts, permission: &str) -> bool {
    match permission {
        "finance.read" => facts.has_read_permission,
        "finance.approve" => facts.has_approve_permission,
        _ => facts.has_write_permission,
    }
}

fn purchase_ok(facts: &ExpenseSetupFacts, names: [&str; 2], history: bool) -> bool {
    names.iter().enumerate().all(|(index, _)| {
        if facts.enforcement_disabled {
            return true;
        }
        if history {
            if index == 0 {
                facts.people_directory_history
            } else {
                facts.people_expenses_history
            }
        } else if index == 0 {
            facts.people_directory_new_work
        } else {
            facts.people_expenses_new_work
        }
    })
}

async fn exec_lock0(c: &mut PgConnection, kind: &str) -> Result<(), Error> {
    let lock = lock_statement(kind).ok_or_else(unavailable)?;
    if lock.bind_count != 0 {
        return Err(unavailable());
    }
    let sql = postgres_sql(lock.sql);
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .execute(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    Ok(())
}

struct ExpenseReferences {
    chart: Vec<Value>,
    account: Vec<Value>,
    period: Vec<Value>,
    rate: Vec<Value>,
    money: Vec<Value>,
    expense: ExpenseSourceState,
}

async fn expense_references(
    c: &mut PgConnection,
    actor: &ExpenseSetupActor,
    port: &dyn ExpenseSourcePort,
) -> Result<ExpenseReferences, Error> {
    let chart = json_rows(
        c,
        FINANCE_RD_COMMERCE_POSTING_CHARTS,
        &[json!(actor.company_id)],
    )
    .await?;
    let account = json_rows(
        c,
        FINANCE_RD_COMMERCE_POSTING_ACCOUNTS,
        &[json!(actor.company_id)],
    )
    .await?;
    let period = json_rows(c, RD_POSTING_PREREQ_PERIODS, &[json!(actor.company_id)]).await?;
    let rate = json_rows(c, RD_POSTING_PREREQ_FX_RATES, &[json!(actor.company_id)]).await?;
    let money = json_rows(
        c,
        RD_POSTING_PREREQ_MONEY_IMAGE,
        &[json!(actor.company_id), json!(actor.company_id)],
    )
    .await?;
    let expense = port.expense_source(c, &actor.company_id).await?;
    Ok(ExpenseReferences {
        chart,
        account,
        period,
        rate,
        money,
        expense,
    })
}

fn rows_json(rows: &[Value]) -> String {
    let items: Vec<String> = rows.iter().map(Value::to_string).collect();
    format!("[{}]", items.join(","))
}

fn expense_source_json(expense: &ExpenseSourceState) -> String {
    format!(
        "{{\"configured\":{},\"mappingValid\":{},\"chartId\":{},\"currency\":{},\"defaults\":{},\"history\":{},\"defaultsRequired\":{},\"image\":{}}}",
        expense.configured,
        expense.mapping_valid,
        expense
            .chart_id
            .as_deref()
            .map_or_else(|| "null".to_owned(), json_string),
        expense
            .currency
            .as_deref()
            .map_or_else(|| "null".to_owned(), json_string),
        expense.defaults_json,
        expense.history,
        expense.defaults_required,
        json_string(&expense.image),
    )
}

fn references_image(rows: &ExpenseReferences) -> String {
    format!(
        "[{},{},{},{},{},{}]",
        rows_json(&rows.chart),
        rows_json(&rows.account),
        rows_json(&rows.period),
        rows_json(&rows.rate),
        rows_json(&rows.money),
        expense_source_json(&rows.expense),
    )
}

fn context_key(actor_stamp: &str, rows: &ExpenseReferences) -> String {
    sha256_hex(&format!(
        "[\"expense-posting-prerequisites\",{},{}]",
        actor_stamp,
        references_image(rows)
    ))
}

fn writable(rows: &ExpenseReferences) -> bool {
    if rows.expense.configured {
        rows.expense.mapping_valid
    } else {
        !rows.expense.history && !rows.expense.defaults_required
    }
}

async fn money_source_scale(
    c: &mut PgConnection,
    actor: &ExpenseSetupActor,
    currency: &str,
) -> Result<(), Error> {
    let configured = company_currency_scale(c, &actor.company_id, currency)
        .await
        .map_err(|_| unavailable())?;
    let rules = embedded_currency_rules().map_err(|_| unavailable())?;
    rules.scale(currency, configured).map_err(|_| {
        invalid(
            "CURRENCY_SCALE_REQUIRED",
            "Configure the currency's minor units.",
        )
    })?;
    Ok(())
}

fn default_currency(rows: &ExpenseReferences) -> String {
    for row in &rows.money {
        if opt_text(row, "kind").as_deref() == Some("settings")
            && let Some(source) = opt_text(row, "source")
                && let Ok(parsed) = serde_json::from_str::<Value>(&source)
                    && let Some(code) = opt_text(&parsed, "default_currency") {
                        return code;
                    }
    }
    "USD".to_owned()
}

async fn view_currencies(
    c: &mut PgConnection,
    actor: &ExpenseSetupActor,
    rows: &ExpenseReferences,
) -> Vec<String> {
    let mut candidates: Vec<String> = vec![default_currency(rows)];
    if let Some(currency) = &rows.expense.currency {
        candidates.push(currency.clone());
    }
    for chart in &rows.chart {
        if opt_text(chart, "status").as_deref() == Some("active")
            && let Some(code) = opt_text(chart, "base_currency") {
                candidates.push(code);
            }
    }
    for account in &rows.account {
        if opt_text(account, "status").as_deref() == Some("active")
            && let Some(code) = opt_text(account, "currency") {
                candidates.push(code);
            }
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut result = Vec::new();
    for code in candidates {
        if !seen.insert(code.clone()) {
            continue;
        }
        let configured = company_currency_scale(c, &actor.company_id, &code)
            .await
            .ok()
            .flatten();
        let scale = embedded_currency_rules()
            .ok()
            .and_then(|rules| rules.scale(&code, configured).ok());
        if scale == Some(2) {
            result.push(code);
        }
    }
    result.sort();
    result
}

fn empty_view(actor: &ExpenseSetupActor, reason: Option<&str>) -> ExpenseSetupView {
    ExpenseSetupView {
        company_id: actor.company_id.clone(),
        available: false,
        configured: None,
        context_key: None,
        default_currency: None,
        currencies: Vec::new(),
        can_create_chart: false,
        can_create_account: false,
        can_create_period: false,
        can_confirm_rate: false,
        charts: Vec::new(),
        accounts: Vec::new(),
        periods: Vec::new(),
        rates: Vec::new(),
        unavailable_reason: reason.map(ToOwned::to_owned),
    }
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

fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

/// Mirror `manualRateSchema` (USD has the fixed rate of 1).
pub fn validate_manual_rate(input: &ManualRateInput) -> Result<ManualRateInput, BusinessError> {
    let currency = input.currency.trim().to_uppercase();
    let note = input.note.clone().unwrap_or_default();
    let note = note.trim();
    let (whole, fraction) = match input.currency_per_usd.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (input.currency_per_usd.as_str(), None),
    };
    let rate_ok = (1..=20).contains(&utf16_len(whole))
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && fraction.is_none_or(|fraction| {
            (1..=18).contains(&fraction.chars().count()) && fraction.bytes().all(|byte| byte.is_ascii_digit())
        });
    if utf16_len(&input.currency) != 3
        || currency == "USD"
        || !valid_date(&input.effective_date)
        || !rate_ok
        || utf16_len(note) > 500
    {
        return Err(validation("Invalid manual rate."));
    }
    Ok(ManualRateInput {
        currency,
        effective_date: input.effective_date.clone(),
        currency_per_usd: input.currency_per_usd.clone(),
        note: Some(note.to_owned()),
    })
}

fn manual_rate_json(input: &ManualRateInput) -> String {
    format!(
        "{{\"currency\":{},\"effectiveDate\":{},\"currencyPerUsd\":{},\"note\":{}}}",
        json_string(&input.currency),
        json_string(&input.effective_date),
        json_string(&input.currency_per_usd),
        json_string(input.note.as_deref().unwrap_or("")),
    )
}

fn create_input_json(input: &ExpenseSetupCreateInput) -> String {
    match input {
        ExpenseSetupCreateInput::Chart(inner) => serde_json::to_string(inner).unwrap_or_default(),
        ExpenseSetupCreateInput::Account(inner) => serde_json::to_string(inner).unwrap_or_default(),
        ExpenseSetupCreateInput::Period(inner) => serde_json::to_string(inner).unwrap_or_default(),
        ExpenseSetupCreateInput::Rate(inner) => manual_rate_json(inner),
    }
}

fn envelope_json(context_key: &str, input: &ExpenseSetupCreateInput) -> String {
    format!(
        "{{\"expectedVersion\":0,\"contextKey\":{},\"input\":{}}}",
        json_string(context_key),
        create_input_json(input),
    )
}

async fn leases(
    c: &mut PgConnection,
    actor: &ExpenseSetupActor,
    port: &dyn ExpenseSourcePort,
    kind: Option<ExpenseSetupKind>,
) -> Result<(), Error> {
    if let Some(kind) = kind {
        exec_lock0(c, FINANCE_LOCK_COMMAND_RECEIPTS_SRE).await?;
        exec_lock0(c, kind.writer_lock()).await?;
    }
    port.source_locks(c, &actor.company_id).await?;
    exec_lock0(c, FINANCE_LOCK_CHARTS_SETTINGS_SHARE).await?;
    Ok(())
}

async fn authority(
    c: &mut PgConnection,
    actor: &ExpenseSetupActor,
    facts: &ExpenseSetupFacts,
    port: &dyn ExpenseSourcePort,
    permission: &str,
) -> Result<String, Error> {
    if actor.branch_id.is_some() || actor.department_id.is_some() || actor.scope_kind != "holding" {
        return Err(forbidden(
            "COMPANY_FINANCE_REQUIRED",
            "Use a current Company Finance assignment for Expense prerequisites.",
        ));
    }
    if !has_permission(facts, permission)
        || (permission == "finance.write" && !facts.has_read_permission)
    {
        return Err(permission_required());
    }
    let stamp = port.authority_stamp(c, actor, permission).await?;
    if !has_permission(facts, "finance.read") {
        return Err(permission_required());
    }
    Ok(stamp)
}

async fn validate_fresh(
    c: &mut PgConnection,
    actor: &ExpenseSetupActor,
    rows: &ExpenseReferences,
    kind: ExpenseSetupKind,
    input: &ExpenseSetupCreateInput,
) -> Result<(), Error> {
    if !writable(rows) {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "EXPENSE_POSTING_HISTORY_REQUIRES_REVIEW",
            "Retain the existing mapping and reconcile its original economic source before creating new prerequisites.",
        )
        .into());
    }
    match (kind, input) {
        (ExpenseSetupKind::Chart, ExpenseSetupCreateInput::Chart(inner)) => {
            if rows.expense.configured || rows.expense.chart_id.is_some() {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "COMMERCE_POSTING_ALREADY_CONFIGURED",
                    "Retain the actual Company or independently approved Sales chart.",
                )
                .into());
            }
            money_source_scale(c, actor, &inner.base_currency).await?;
        }
        (ExpenseSetupKind::Account, ExpenseSetupCreateInput::Account(inner)) => {
            let chart = rows.chart.iter().find(|row| {
                opt_text(row, "id").as_deref() == Some(inner.chart_id.as_str())
                    && opt_text(row, "status").as_deref() == Some("active")
                    && rows
                        .expense
                        .chart_id
                        .as_deref()
                        .is_none_or(|chart_id| chart_id == inner.chart_id)
            });
            let Some(chart) = chart else {
                return Err(invalid(
                    "EXPENSE_POSTING_ACCOUNT_INVALID",
                    "Use the actual Company chart and same-chart parent.",
                ));
            };
            if let Some(parent) = &inner.parent_id {
                let parent_ok = rows.account.iter().any(|row| {
                    opt_text(row, "id").as_deref() == Some(parent.as_str())
                        && opt_text(row, "chart_id").as_deref() == Some(inner.chart_id.as_str())
                });
                if !parent_ok {
                    return Err(invalid(
                        "EXPENSE_POSTING_ACCOUNT_INVALID",
                        "Use the actual Company chart and same-chart parent.",
                    ));
                }
            }
            let currency = inner
                .currency
                .clone()
                .unwrap_or_else(|| opt_text(chart, "base_currency").unwrap_or_default());
            money_source_scale(c, actor, &currency).await?;
            if rows.expense.configured
                && !matches!(
                    currency.as_str(),
                    x if Some(x) == opt_text(chart, "base_currency").as_deref()
                )
                && rows.expense.currency.as_deref() != Some(currency.as_str())
            {
                return Err(invalid(
                    "EXPENSE_POSTING_ACCOUNT_INVALID",
                    "Retain the original mapped document or functional currency.",
                ));
            }
        }
        (ExpenseSetupKind::Rate, ExpenseSetupCreateInput::Rate(inner)) => {
            let currencies = view_currencies(c, actor, rows).await;
            if !currencies.iter().any(|code| code == &inner.currency) {
                return Err(invalid(
                    "EXPENSE_POSTING_CURRENCY_INVALID",
                    "Confirm only a current Company Expense, chart or account currency.",
                ));
            }
        }
        _ => {}
    }
    Ok(())
}

fn decimal_equal(left: &str, right: &str) -> bool {
    let normalize = |value: &str| -> (bool, String, String) {
        let unsigned = value.trim();
        let negative = unsigned.starts_with('-');
        let body = unsigned.trim_start_matches(['-', '+']);
        let (whole, fraction) = match body.split_once('.') {
            Some((whole, fraction)) => (whole, fraction),
            None => (body, ""),
        };
        let whole = whole.trim_start_matches('0');
        let fraction = fraction.trim_end_matches('0');
        (negative, whole.to_owned(), fraction.to_owned())
    };
    normalize(left) == normalize(right)
}

fn rows_of(rows: &ExpenseReferences, kind: ExpenseSetupKind) -> &[Value] {
    match kind {
        ExpenseSetupKind::Chart => &rows.chart,
        ExpenseSetupKind::Account => &rows.account,
        ExpenseSetupKind::Period => &rows.period,
        ExpenseSetupKind::Rate => &rows.rate,
    }
}

fn created_reference_matches(
    rows: &ExpenseReferences,
    kind: ExpenseSetupKind,
    id: &str,
    actor: &ExpenseSetupActor,
    input: &ExpenseSetupCreateInput,
) -> bool {
    let Some(row) = rows_of(rows, kind)
        .iter()
        .find(|item| opt_text(item, "id").as_deref() == Some(id))
    else {
        return false;
    };
    let Some(source_text) = opt_text(row, "source") else {
        return false;
    };
    let Ok(source) = serde_json::from_str::<Value>(&source_text) else {
        return false;
    };
    if opt_text(&source, "company_id").as_deref() != Some(actor.company_id.as_str()) {
        return false;
    }
    match (kind, input) {
        (ExpenseSetupKind::Chart, ExpenseSetupCreateInput::Chart(inner)) => {
            opt_text(&source, "created_by").as_deref() == Some(actor.user_id.as_str())
                && opt_text(&source, "name").as_deref() == Some(inner.name.trim())
                && opt_text(&source, "base_currency").as_deref() == Some(inner.base_currency.trim())
                && opt_text(&source, "accounting_basis").as_deref()
                    == Some(inner.accounting_basis.trim())
                && opt_text(&source, "status").as_deref() == Some("active")
                && num(&source, "version").ok() == Some(1)
        }
        (ExpenseSetupKind::Account, ExpenseSetupCreateInput::Account(inner)) => {
            let chart = rows
                .chart
                .iter()
                .find(|item| opt_text(item, "id").as_deref() == Some(inner.chart_id.as_str()));
            let Some(chart) = chart else {
                return false;
            };
            let currency = inner
                .currency
                .clone()
                .unwrap_or_else(|| opt_text(chart, "base_currency").unwrap_or_default());
            opt_text(&source, "chart_id").as_deref() == Some(inner.chart_id.as_str())
                && opt_text(&source, "code").as_deref() == Some(inner.code.trim())
                && opt_text(&source, "name").as_deref() == Some(inner.name.trim())
                && opt_text(&source, "category").as_deref() == Some(inner.category.as_str())
                && source.get("parent_id").cloned().unwrap_or(Value::Null)
                    == inner.parent_id.clone().map_or(Value::Null, Value::String)
                && opt_text(&source, "currency").as_deref() == Some(currency.as_str())
                && opt_text(&source, "control_kind").as_deref() == Some(inner.control_kind.as_str())
                && num(&source, "is_control").ok()
                    == Some(if inner.is_control || inner.control_kind != "none" {
                        1
                    } else {
                        0
                    })
                && opt_text(&source, "status").as_deref() == Some("active")
                && num(&source, "version").ok() == Some(1)
        }
        (ExpenseSetupKind::Period, ExpenseSetupCreateInput::Period(inner)) => {
            opt_text(&source, "name").as_deref() == Some(inner.name.trim())
                && opt_text(&source, "start_date").as_deref() == Some(inner.start_date.as_str())
                && opt_text(&source, "end_date").as_deref() == Some(inner.end_date.as_str())
                && opt_text(&source, "state").as_deref() == Some("open")
                && num(&source, "close_version").ok() == Some(0)
        }
        (ExpenseSetupKind::Rate, ExpenseSetupCreateInput::Rate(inner)) => {
            opt_text(&source, "confirmed_by").as_deref() == Some(actor.user_id.as_str())
                && opt_text(&source, "currency").as_deref() == Some(inner.currency.as_str())
                && opt_text(&source, "effective_date").as_deref()
                    == Some(inner.effective_date.as_str())
                && opt_text(&source, "note").as_deref() == Some(inner.note.as_deref().unwrap_or(""))
                && rows_of(rows, ExpenseSetupKind::Rate)
                    .iter()
                    .find(|item| opt_text(item, "id").as_deref() == Some(id))
                    .and_then(|item| opt_text(item, "currency_per_usd"))
                    .is_some_and(|rate| decimal_equal(&rate, &inner.currency_per_usd))
        }
        _ => false,
    }
}

fn unchanged_before_creation(
    before: &ExpenseReferences,
    after: &ExpenseReferences,
    kind: ExpenseSetupKind,
    id: &str,
) -> bool {
    for key in [
        ExpenseSetupKind::Chart,
        ExpenseSetupKind::Account,
        ExpenseSetupKind::Period,
        ExpenseSetupKind::Rate,
    ] {
        let filtered: Vec<&Value> = rows_of(after, key)
            .iter()
            .filter(|row| key != kind || opt_text(row, "id").as_deref() != Some(id))
            .collect();
        let filtered_json = format!(
            "[{}]",
            filtered
                .iter()
                .map(|row| row.to_string())
                .collect::<Vec<_>>()
                .join(",")
        );
        if filtered_json != rows_json(rows_of(before, key)) {
            return false;
        }
    }
    rows_json(&before.money) == rows_json(&after.money)
        && expense_source_json(&before.expense) == expense_source_json(&after.expense)
}

fn normalize_result(kind: ExpenseSetupKind, value: &Value, actor: &ExpenseSetupActor) -> Value {
    match kind {
        ExpenseSetupKind::Chart => json!({
            "name": value.get("name").cloned().unwrap_or(Value::Null),
            "baseCurrency": value.get("base_currency").cloned().unwrap_or(Value::Null),
            "accountingBasis": value.get("accounting_basis").cloned().unwrap_or(Value::Null),
            "id": value.get("id").cloned().unwrap_or(Value::Null),
            "companyId": actor.company_id,
            "version": value.get("version").cloned().unwrap_or(Value::Null),
        }),
        ExpenseSetupKind::Account => json!({
            "chartId": value.get("chart_id").cloned().unwrap_or(Value::Null),
            "code": value.get("code").cloned().unwrap_or(Value::Null),
            "name": value.get("name").cloned().unwrap_or(Value::Null),
            "category": value.get("category").cloned().unwrap_or(Value::Null),
            "parentId": value.get("parent_id").cloned().unwrap_or(Value::Null),
            "currency": value.get("currency").cloned().unwrap_or(Value::Null),
            "isControl": value.get("is_control").cloned().unwrap_or(Value::Null),
            "controlKind": value.get("control_kind").cloned().unwrap_or(Value::Null),
            "id": value.get("id").cloned().unwrap_or(Value::Null),
            "companyId": actor.company_id,
            "version": value.get("version").cloned().unwrap_or(Value::Null),
        }),
        ExpenseSetupKind::Period => json!({
            "name": value.get("name").cloned().unwrap_or(Value::Null),
            "startDate": value.get("start_date").cloned().unwrap_or(Value::Null),
            "endDate": value.get("end_date").cloned().unwrap_or(Value::Null),
            "id": value.get("id").cloned().unwrap_or(Value::Null),
            "companyId": actor.company_id,
            "state": "open",
            "version": 0,
        }),
        ExpenseSetupKind::Rate => value.clone(),
    }
}

/// The setup view for `GET .../finance/expense-setup`.
pub async fn expense_setup_view(
    c: &mut PgConnection,
    actor: &ExpenseSetupActor,
    facts: &ExpenseSetupFacts,
    port: &dyn ExpenseSourcePort,
) -> Result<ExpenseSetupView, Error> {
    serializable(c).await?;
    let permission = if facts.has_write_permission {
        "finance.write"
    } else {
        "finance.approve"
    };
    if actor.scope_kind != "holding"
        || actor.branch_id.is_some()
        || actor.department_id.is_some()
        || !facts.has_read_permission
        || !has_permission(facts, permission)
    {
        return Ok(empty_view(actor, Some("authority-required")));
    }
    leases(c, actor, port, None).await?;
    let stamp = authority(c, actor, facts, port, permission).await?;
    let _ = authority(c, actor, facts, port, permission).await?;
    let _ = stamp;
    if !purchase_ok(facts, ["people.directory", "people.expenses"], true) {
        return Ok(empty_view(actor, Some("purchase-required")));
    }
    let rows = expense_references(c, actor, port).await?;
    let can_write = facts.has_write_permission && facts.has_read_permission;
    let active = purchase_ok(facts, ["people.directory", "people.expenses"], false);
    let can_work = active && writable(&rows);
    let source = &rows.expense;
    let choices: Vec<&Value> = rows
        .chart
        .iter()
        .filter(|row| {
            opt_text(row, "status").as_deref() == Some("active")
                && source
                    .chart_id
                    .as_deref()
                    .is_none_or(|chart_id| opt_text(row, "id").as_deref() == Some(chart_id))
        })
        .collect();
    let final_stamp = authority(c, actor, facts, port, permission).await?;
    // The retained view rechecks authority after reading; the
    // two port stamps bound the observation. (The first stamp
    // above is that observation's opening authority.)
    let _ = final_stamp;
    if references_image(&rows) != references_image(&expense_references(c, actor, port).await?) {
        return Err(changed());
    }
    let currencies = view_currencies(c, actor, &rows).await;
    let charts = choices
        .iter()
        .map(|row| ExpenseSetupChartChoice {
            id: opt_text(row, "id").unwrap_or_default(),
            name: opt_text(row, "name").unwrap_or_default(),
            base_currency: opt_text(row, "base_currency").unwrap_or_default(),
        })
        .collect::<Vec<_>>();
    let accounts = rows
        .account
        .iter()
        .filter(|row| {
            opt_text(row, "status").as_deref() == Some("active")
                && opt_text(row, "currency").is_some()
                && choices
                    .iter()
                    .any(|chart| opt_text(chart, "id") == opt_text(row, "chart_id"))
                && ["asset", "liability", "revenue", "expense"]
                    .contains(&opt_text(row, "category").unwrap_or_default().as_str())
        })
        .map(|row| ExpenseSetupAccountChoice {
            id: opt_text(row, "id").unwrap_or_default(),
            chart_id: opt_text(row, "chart_id").unwrap_or_default(),
            code: opt_text(row, "code").unwrap_or_default(),
            name: opt_text(row, "name").unwrap_or_default(),
            category: opt_text(row, "category").unwrap_or_default(),
            currency: opt_text(row, "currency").unwrap_or_default(),
            control_kind: opt_text(row, "control_kind").unwrap_or_default(),
        })
        .collect::<Vec<_>>();
    let periods = rows
        .period
        .iter()
        .filter(|row| opt_text(row, "state").as_deref() == Some("open"))
        .map(|row| ExpenseSetupPeriodChoice {
            id: opt_text(row, "id").unwrap_or_default(),
            name: opt_text(row, "name").unwrap_or_default(),
            start_date: opt_text(row, "start_date")
                .unwrap_or_default()
                .get(..10)
                .unwrap_or("")
                .to_owned(),
            end_date: opt_text(row, "end_date")
                .unwrap_or_default()
                .get(..10)
                .unwrap_or("")
                .to_owned(),
            state: opt_text(row, "state").unwrap_or_default(),
            version: num(row, "version").unwrap_or(0),
        })
        .collect::<Vec<_>>();
    let rates = rows
        .rate
        .iter()
        .filter(|row| {
            currencies
                .iter()
                .any(|code| opt_text(row, "currency").as_deref() == Some(code.as_str()))
        })
        .map(|row| {
            let per_usd = opt_text(row, "currency_per_usd").unwrap_or_default();
            let trimmed = if per_usd.contains('.') {
                per_usd
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_owned()
            } else {
                per_usd
            };
            ExpenseSetupRateChoice {
                id: opt_text(row, "id").unwrap_or_default(),
                currency: opt_text(row, "currency").unwrap_or_default(),
                effective_date: opt_text(row, "effective_date")
                    .unwrap_or_default()
                    .get(..10)
                    .unwrap_or("")
                    .to_owned(),
                currency_per_usd: trimmed,
                confirmed_at: num(row, "confirmed_at").unwrap_or(0),
            }
        })
        .collect::<Vec<_>>();
    Ok(ExpenseSetupView {
        company_id: actor.company_id.clone(),
        available: true,
        configured: Some(source.configured),
        context_key: Some(context_key(&stamp, &rows)),
        default_currency: Some(default_currency(&rows)),
        currencies: currencies.clone(),
        can_create_chart: can_work && can_write && !source.configured && source.chart_id.is_none(),
        can_create_account: can_work && can_write,
        can_create_period: can_work && can_write,
        can_confirm_rate: can_work
            && facts.has_approve_permission
            && currencies.iter().any(|code| code != "USD"),
        charts,
        accounts,
        periods,
        rates,
        unavailable_reason: if source.configured && !source.mapping_valid {
            Some("invalid-existing-mapping".to_owned())
        } else if !source.configured && source.history {
            Some("history-requires-review".to_owned())
        } else if !source.configured && source.defaults_required {
            Some("sales-defaults-required".to_owned())
        } else {
            None
        },
    })
}

async fn run_delegate(
    c: &mut PgConnection,
    actor: &ExpenseSetupActor,
    command: &CommandKey,
    kind: ExpenseSetupKind,
    input: &ExpenseSetupCreateInput,
    now: i64,
) -> Result<Value, Error> {
    let setup = setup_actor(actor);
    match (kind, input) {
        (ExpenseSetupKind::Chart, ExpenseSetupCreateInput::Chart(inner)) => {
            let result = create_chart(c, &setup, command, inner, now).await?;
            Ok(normalize_result(
                kind,
                &serde_json::to_value(&result).map_err(|_| unavailable())?,
                actor,
            ))
        }
        (ExpenseSetupKind::Account, ExpenseSetupCreateInput::Account(inner)) => {
            let result = create_account(c, &setup, command, inner, now).await?;
            let mut value = serde_json::to_value(&result).map_err(|_| unavailable())?;
            // The retained account result omits the currency
            // schema field position differences only in key
            // order; normalize_result rebuilds the TS order.
            value = normalize_result(kind, &value, actor);
            Ok(value)
        }
        (ExpenseSetupKind::Period, ExpenseSetupCreateInput::Period(inner)) => {
            let result = create_period(c, &setup, command, inner, now).await?;
            Ok(normalize_result(
                kind,
                &serde_json::to_value(&result).map_err(|_| unavailable())?,
                actor,
            ))
        }
        (ExpenseSetupKind::Rate, ExpenseSetupCreateInput::Rate(inner)) => {
            let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
                .fetch_one(&mut *c)
                .await
                .map_err(|_| unavailable())?;
            exec_kind(
                c,
                "fx_rate_insert",
                vec![
                    json!(id),
                    json!(actor.company_id),
                    json!(inner.currency),
                    json!(inner.effective_date),
                    json!(inner.currency_per_usd),
                    json!(actor.user_id),
                    json!(now),
                    json!(inner.note.clone().unwrap_or_default()),
                ],
            )
            .await?;
            Ok(json!({
                "id": id,
                "currency": inner.currency,
                "effectiveDate": inner.effective_date,
                "currencyPerUsd": inner.currency_per_usd,
                "confirmedAt": now,
            }))
        }
        _ => Err(unavailable()),
    }
}

pub struct ExpenseCreate<'a> {
    pub command: &'a CommandKey,
    pub context_key_hex: &'a str,
    pub input: &'a ExpenseSetupCreateInput,
    pub now: i64,
}

/// One prerequisite create behind its context-key gate.
pub async fn create_expense_prerequisite(
    c: &mut PgConnection,
    actor: &ExpenseSetupActor,
    facts: &ExpenseSetupFacts,
    arg: ExpenseCreate<'_>,
    port: &dyn ExpenseSourcePort,
) -> Result<Value, Error> {
    let ExpenseCreate {
        command,
        context_key_hex,
        input,
        now,
    } = arg;
    serializable(c).await?;
    if actor.company_id.is_empty() || actor.user_id.is_empty() || actor.assignment_id.is_empty() {
        return Err(unavailable());
    }
    let kind = kind_of(input);
    let operation = kind.operation();
    leases(c, actor, port, Some(kind)).await?;
    let stamp = authority(c, actor, facts, port, kind.permission()).await?;
    let history = false;
    if !purchase_ok(facts, ["people.directory", "people.expenses"], history) {
        return Err(forbidden(
            "PACKAGE_REQUIRED",
            "An accounting product or included foundation is required.",
        ));
    }
    let before = expense_references(c, actor, port).await?;
    let receipt_rows = json_rows(
        c,
        RD_POSTING_RECEIPT_IMAGE,
        &[
            json!(command.as_str()),
            json!(operation),
            json!(actor.user_id),
            json!(actor.company_id),
        ],
    )
    .await?;
    let receipt = receipt_rows.into_iter().next();
    let envelope = envelope_json(context_key_hex, input);
    let mut result: Value;
    if let Some(receipt_row) = &receipt {
        let record_id = text_of(receipt_row, "record_id")?;
        let hash = fingerprint(actor, operation, &record_id, &envelope);
        let Some(replayed) = replay::<Value>(c, command, operation, &hash).await? else {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "IDEMPOTENCY_CONFLICT",
                "The original Expense prerequisite receipt is unavailable.",
            )
            .into());
        };
        let replayed_id = opt_text(&replayed, "id").unwrap_or_default();
        if replayed_id != record_id
            || !rows_of(&before, kind)
                .iter()
                .any(|row| opt_text(row, "id").as_deref() == Some(record_id.as_str()))
        {
            return Err(changed());
        }
        result = normalize_result(kind, &replayed, actor);
    } else {
        if context_key_hex != context_key(&stamp, &before) {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "EXPENSE_POSTING_CONTEXT_CHANGED",
                "Refresh the current Company Expense and Finance prerequisites.",
            )
            .into());
        }
        validate_fresh(c, actor, &before, kind, input).await?;
        result = run_delegate(c, actor, command, kind, input, now).await?;
        // The rate leg writes no receipt itself (its owner
        // receipt is the retained money.rate.confirm commit).
        if kind == ExpenseSetupKind::Rate {
            let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
            let mut repository = PgFinanceOwnerWriteRepository::new(&mut *c, company);
            repository
                .set_actor(&actor.user_id, &actor.assignment_id)
                .map_err(Error::from)?;
            {
                let envelope_row = repository.envelope_mut();
                envelope_row.operation = Some(operation.to_owned());
                envelope_row.record_id = opt_text(&result, "id");
                envelope_row.request_hash = Some(fingerprint(
                    actor,
                    operation,
                    &opt_text(&result, "id").unwrap_or_default(),
                    &envelope,
                ));
                envelope_row.result = Some(result.clone());
                envelope_row.authority = Some(authority_value(actor));
            }
            let outcome = execute_command(
                "finance_command_receipt",
                vec![
                    json!(operation),
                    json!(opt_text(&result, "id").unwrap_or_default()),
                    json!("1"),
                    json!(actor.user_id),
                    json!(now.to_string()),
                    json!("command"),
                    json!("receipt"),
                    json!(command.as_str()),
                ],
                command.as_str(),
                now,
                &mut repository,
            )
            .await
            .map_err(Error::from)?;
            if outcome.result.as_ref() != Some(&result) {
                return Err(unavailable());
            }
        }
    }
    let created_id = opt_text(&result, "id").unwrap_or_default();
    let created = expense_references(c, actor, port).await?;
    let verified = if receipt.is_some() {
        references_image(&created) == references_image(&before)
    } else {
        created_reference_matches(&created, kind, &created_id, actor, input)
            && unchanged_before_creation(&before, &created, kind, &created_id)
    };
    if !verified {
        return Err(changed());
    }
    let expected_rows = json_rows(c, RD_FINANCE_RECEIPT_IMAGE, &[json!(command.as_str())]).await?;
    let expected_image = expected_rows
        .first()
        .map(|row| match row {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        })
        .or_else(|| {
            expected_rows
                .first()
                .and_then(|row| row.get("image").cloned())
                .map(|value| match value {
                    Value::String(text) => text,
                    other => other.to_string(),
                })
        });
    let Some(expected_image) = expected_image.filter(|text| !text.is_empty() && text != "null")
    else {
        return Err(changed());
    };
    if let Some(receipt_row) = &receipt
        && opt_text(receipt_row, "image") != Some(expected_image.clone()) {
            return Err(changed());
        }
    if references_image(&created) != references_image(&expense_references(c, actor, port).await?) {
        return Err(changed());
    }
    let final_stamp = authority(c, actor, facts, port, kind.permission()).await?;
    if final_stamp != stamp {
        return Err(forbidden(
            "QUEUED_AUTHORITY_CHANGED",
            "The original Company Finance authority changed.",
        ));
    }
    result = normalize_result(kind, &result, actor);
    Ok(result)
}

pub struct ExpenseConfirm<'a> {
    pub command: &'a CommandKey,
    pub kind: ExpenseSetupKind,
    pub context_key_hex: &'a str,
    pub input: &'a ExpenseSetupCreateInput,
    pub now: i64,
}

/// Confirmation read for one completed prerequisite command.
pub async fn confirm_expense_prerequisite(
    c: &mut PgConnection,
    actor: &ExpenseSetupActor,
    facts: &ExpenseSetupFacts,
    arg: ExpenseConfirm<'_>,
    port: &dyn ExpenseSourcePort,
) -> Result<ExpenseSetupConfirmationResult, Error> {
    let ExpenseConfirm {
        command,
        kind,
        context_key_hex,
        input,
        now,
    } = arg;
    serializable(c).await?;
    if actor.company_id.is_empty() || actor.user_id.is_empty() || actor.assignment_id.is_empty() {
        return Err(unavailable());
    }
    leases(c, actor, port, None).await?;
    exec_lock0(c, FINANCE_LOCK_COMMAND_RECEIPTS_SRE).await?;
    let stamp = authority(c, actor, facts, port, kind.permission()).await?;
    if !purchase_ok(facts, ["people.directory", "people.expenses"], true) {
        return Err(forbidden(
            "PACKAGE_REQUIRED",
            "An accounting product or included foundation is required.",
        ));
    }
    let before = expense_references(c, actor, port).await?;
    let operation = kind.operation();
    let receipt_rows = json_rows(
        c,
        RD_COMMAND_RECEIPT_RECORD_IMAGE,
        &[
            json!(command.as_str()),
            json!(operation),
            json!(actor.user_id),
            json!(actor.company_id),
        ],
    )
    .await?;
    let Some(receipt_row) = receipt_rows.into_iter().next() else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "EXPENSE_POSTING_CONFIRMATION_NOT_FOUND",
            "The original Expense prerequisite receipt is unavailable.",
        )
        .into());
    };
    let record_id = text_of(&receipt_row, "record_id")?;
    let envelope = envelope_json(context_key_hex, input);
    let hash = fingerprint(actor, operation, &record_id, &envelope);
    let Some(replayed) = replay::<Value>(c, command, operation, &hash).await? else {
        return Err(changed());
    };
    if opt_text(&replayed, "id").as_deref() != Some(record_id.as_str()) {
        return Err(changed());
    }
    let Some(native) = rows_of(&before, kind)
        .iter()
        .find(|row| opt_text(row, "id").as_deref() == Some(record_id.as_str()))
    else {
        return Err(changed());
    };
    let Some(source_text) = opt_text(native, "source") else {
        return Err(changed());
    };
    let source: Value = serde_json::from_str(&source_text).map_err(|_| changed())?;
    let status = match kind {
        ExpenseSetupKind::Rate => "confirmed".to_owned(),
        ExpenseSetupKind::Period => opt_text(&source, "state").unwrap_or_default(),
        _ => opt_text(&source, "status").unwrap_or_default(),
    };
    let allowed: &[&str] = match kind {
        ExpenseSetupKind::Chart => &["draft", "active", "archived"],
        ExpenseSetupKind::Account => &["active", "inactive"],
        ExpenseSetupKind::Period => &["open", "closing", "closed"],
        ExpenseSetupKind::Rate => &["confirmed"],
    };
    if !allowed.contains(&status.as_str()) {
        return Err(changed());
    }
    let version = if kind == ExpenseSetupKind::Rate {
        None
    } else {
        let column = if kind == ExpenseSetupKind::Period {
            "close_version"
        } else {
            "version"
        };
        let value = num(&source, column).map_err(|_| changed())?;
        let minimum = if kind == ExpenseSetupKind::Period {
            0
        } else {
            1
        };
        if value < minimum {
            return Err(changed());
        }
        Some(value)
    };
    if references_image(&before) != references_image(&expense_references(c, actor, port).await?) {
        return Err(changed());
    }
    let expected_rows = json_rows(c, RD_FINANCE_RECEIPT_IMAGE, &[json!(command.as_str())]).await?;
    let expected_image = expected_rows
        .first()
        .map(|row| match row {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        })
        .or_else(|| {
            expected_rows
                .first()
                .and_then(|row| row.get("image").cloned())
                .map(|value| match value {
                    Value::String(text) => text,
                    other => other.to_string(),
                })
        });
    if opt_text(&receipt_row, "image") != expected_image {
        return Err(changed());
    }
    let final_stamp = authority(c, actor, facts, port, kind.permission()).await?;
    if final_stamp != stamp {
        return Err(forbidden(
            "QUEUED_AUTHORITY_CHANGED",
            "The original Company Finance authority changed.",
        ));
    }
    let _ = now;
    Ok(ExpenseSetupConfirmationResult {
        kind: match kind {
            ExpenseSetupKind::Chart => "chart".to_owned(),
            ExpenseSetupKind::Account => "account".to_owned(),
            ExpenseSetupKind::Period => "period".to_owned(),
            ExpenseSetupKind::Rate => "rate".to_owned(),
        },
        command_id: command.as_str().to_owned(),
        company_id: actor.company_id.clone(),
        id: record_id,
        status,
        version,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_manual_rate_schema() {
        let input = ManualRateInput {
            currency: "eur".to_owned(),
            effective_date: "2026-09-01".to_owned(),
            currency_per_usd: "0.92".to_owned(),
            note: None,
        };
        let prepared = validate_manual_rate(&input).unwrap();
        assert_eq!(prepared.currency, "EUR");
        let mut bad = input;
        bad.currency = "USD".to_owned();
        assert!(validate_manual_rate(&bad).is_err());
    }

    #[test]
    fn decimal_equality_normalizes_trailing_zeros() {
        assert!(decimal_equal("0.9200", "0.92"));
        assert!(decimal_equal("1.0", "1"));
        assert!(!decimal_equal("0.92", "0.93"));
    }

    #[test]
    fn empty_view_shape() {
        let actor = ExpenseSetupActor {
            user_id: "u1".into(),
            assignment_id: "a1".into(),
            role: "finance".into(),
            session_id: "s1".into(),
            revision: 1,
            assignment_version: 1,
            authority: None,
            iam: None,
            iam_json: "{}".into(),
            company_id: "company-1".into(),
            holding_id: "holding-1".into(),
            branch_id: None,
            department_id: None,
            scope_kind: "holding".into(),
            scope_node_id: "holding-1".into(),
        };
        let view = empty_view(&actor, Some("authority-required"));
        assert!(!view.available);
        assert_eq!(
            view.unavailable_reason.as_deref(),
            Some("authority-required")
        );
    }
}

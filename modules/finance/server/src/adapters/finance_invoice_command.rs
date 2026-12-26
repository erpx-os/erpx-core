//! Native Finance invoice draft create (and the internal standalone
//! draft-edit leg the AI draft application posts through).
//!
//! Owner successor of the retained TS chain
//! `application/invoices.ts` (`createInvoice`) over
//! `adapters/finance.ts` for `POST .../finance/invoices` (201).
//! Reads execute the registered invoice-account and line-account
//! plans verbatim on the caller's serializable unit; the commit
//! executes the admitted `finance_stmt_16`/`17`/`18` owner-write
//! statements, the collaboration invoice-line-version statement and
//! the money-snapshot insert directly on the unit, then writes one
//! receipt through the ledger-only `finance_command_receipt` plan
//! (the same multi-step shape the landed consolidation/refund
//! commands use). Retained guard conditions are executed from the
//! registered guard conditions on the locked unit.
//!
//! The AI draft-application steps (proposal guards, apply statement
//! and event) are supplied through [`InvoiceAiDraftPort`];
//! composition implements it with the Finance AI command module and
//! fails closed (unavailable) when an `aiProposalId` edit arrives
//! without it. Composition owns the session, the `finance.write`
//! grant, the purchase decision (new-work, or history on a stored
//! receipt) and the serializable unit; this module rechecks the
//! decided facts and never mints authority.
use super::company_money_read::company_currency_scale;
use super::finance_owner_write::statement_sql;
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::money_snapshot::{MoneySnapshotInput, prepare_money_snapshot};
use super::native_finance_read_sql::{
    FINANCE_GUARD_ACTIVE_ACCOUNT_VERSION, FINANCE_GUARD_ACTIVE_PARTY_VERSION,
    FINANCE_GUARD_INVOICE_DRAFT_STANDALONE, FINANCE_GUARD_PARTY_ACTIVE,
    FINANCE_RD_INVOICE_ACCOUNTS_IDS, FINANCE_RD_INVOICE_LINE_PARTY, RD_FIN2_BUSINESS_BILLED,
    RD_FIN2_EDITABLE_INVOICE, RD_INVOICE_LINE_ACCOUNTS, guard_statement, read_statement,
};
use super::postgres_journal_facts::embedded_currency_rules;
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use erpx_collaboration_server::public::notification_statement::{
    NotificationStatementInput, finance_invoice_line_version_statement,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, TimestampMillis,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};
use std::future::Future;
use std::pin::Pin;

type Error = PgTransactionError<BusinessError>;

struct FixedClock(TimestampMillis);

impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        self.0
    }
}

/// One calculated invoice line from `invoiceLineSchema`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct InvoiceLineInput {
    pub description: String,
    pub quantity: String,
    pub unit_price: String,
    pub tax_bps: i64,
    pub account_id: String,
    pub tax_account_id: Option<String>,
}

/// Exact browser request shape of `invoiceSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InvoiceInput {
    pub expected_version: Option<i64>,
    pub ai_proposal_id: Option<String>,
    pub ai_proposal_version: Option<i64>,
    pub ai_reason: Option<String>,
    pub party_id: String,
    pub kind: String,
    pub invoice_number: String,
    pub invoice_date: String,
    pub due_date: String,
    pub currency: String,
    pub subtotal: String,
    pub tax: Option<String>,
    pub tax_code: Option<String>,
    pub tax_account_id: Option<String>,
    pub source_type: Option<String>,
    pub source_id: Option<String>,
    pub debit_account_id: String,
    pub credit_account_id: String,
    pub lines: Option<Vec<InvoiceLineInput>>,
}

/// Draft create/edit result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct InvoiceDraftResult {
    pub id: String,
    pub total: String,
    pub outstanding: String,
    pub status: String,
    pub version: i64,
}

/// The decided Finance actor (organization ids only).
#[derive(Clone, Debug)]
pub struct InvoiceCommandActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub authority: Option<Value>,
    pub iam: Option<Value>,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Facts composition already proved for the operation purpose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InvoiceCommandFacts {
    pub has_write_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// AI draft-application steps port: executes the retained
/// `financeAiDraftApplication` statements for one AI-coded edit.
pub trait InvoiceAiDraftPort: Send + Sync {
    fn apply_steps<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a InvoiceCommandActor,
        prepared: &'a PreparedInvoice,
        invoice_id: &'a str,
        key: &'a CommandKey,
    ) -> Pin<Box<dyn Future<Output = Result<(), Error>> + Send + 'a>>;
}

/// Validated invoice facts (schema output: defaults, uppercase
/// currency, trimmed AI reason).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedInvoice {
    pub expected_version: Option<i64>,
    pub ai_proposal_id: Option<String>,
    pub ai_proposal_version: Option<i64>,
    pub ai_reason: Option<String>,
    pub party_id: String,
    pub kind: String,
    pub invoice_number: String,
    pub invoice_date: String,
    pub due_date: String,
    pub currency: String,
    pub subtotal: String,
    pub tax: String,
    pub tax_code: Option<String>,
    pub tax_account_id: Option<String>,
    pub source_type: Option<String>,
    pub source_id: Option<String>,
    pub debit_account_id: String,
    pub credit_account_id: String,
    pub lines: Option<Vec<InvoiceLineInput>>,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_INVOICE_COMMAND_UNAVAILABLE",
        "The invoice command is unavailable.",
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

/// Snapshot lock for the invoice draft tables.
pub async fn lock_finance_invoice_command_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_invoices,finance_invoice_line_versions,finance_accounts,\
         finance_parties IN SHARE MODE",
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

async fn exec_builder(
    c: &mut PgConnection,
    company: &CompanyId,
    input: NotificationStatementInput,
) -> Result<(), Error> {
    let built = finance_invoice_line_version_statement(c, company, &input)
        .await
        .map_err(|_| unavailable())?;
    if built.sql.matches('?').count() != built.values.len() {
        return Err(unavailable());
    }
    let sql = postgres_sql(&built.sql);
    bind_all(
        sqlx::query(sqlx::AssertSqlSafe(sql.as_str())),
        &built.values,
    )
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    Ok(())
}

fn guard_sql(condition: &str) -> String {
    format!("SELECT ({})", postgres_sql(condition))
}

/// Execute a registered guard condition verbatim on the locked unit.
async fn guard_ok(c: &mut PgConnection, kind: &str, binds: &[Value]) -> Result<bool, Error> {
    let guard = guard_statement(kind).ok_or_else(unavailable)?;
    if guard.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = guard_sql(guard.condition);
    let row = bind_all(sqlx::query(sqlx::AssertSqlSafe(sql.as_str())), binds)
        .fetch_one(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    Ok(row.try_get::<bool, usize>(0).unwrap_or(false))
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

fn value_json(row: &Value, column: &str) -> String {
    row.get(column)
        .map_or_else(|| "null".to_owned(), |value| value.to_string())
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

struct CommitReceiptParams<'a, T> {
    actor: &'a InvoiceCommandActor,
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

/// Write the single workflow receipt for a multi-step commit through
/// the ledger-only `finance_command_receipt` kind.
async fn commit_receipt<T>(
    c: &mut PgConnection,
    params: CommitReceiptParams<'_, T>,
) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let CommitReceiptParams {
        actor,
        key,
        now,
        operation,
        record_id,
        version,
        request_hash,
        result,
    } = params;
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
    actor: &InvoiceCommandActor,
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

fn authority_value(actor: &InvoiceCommandActor) -> Value {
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

fn actor_coherent(actor: &InvoiceCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

fn authorize(facts: &InvoiceCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    Ok(())
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn len_range(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&utf16_len(value))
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

/// Retained `moneySchema` shape: `^-?\d+(\.\d{1,6})?$`.
fn valid_money(value: &str) -> bool {
    let unsigned = value.strip_prefix('-').unwrap_or(value);
    let (whole, fraction) = match unsigned.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (unsigned, None),
    };
    !whole.is_empty()
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && fraction.is_none_or(|fraction| {
            (1..=6).contains(&fraction.chars().count()) && fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn valid_quantity(value: &str, decimals: usize) -> bool {
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    !whole.is_empty()
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && fraction.is_none_or(|fraction| {
            (1..=decimals).contains(&fraction.chars().count())
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
}

/// Finance-policy `decimalToMinor(value, scale)` error mapping.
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
            } else if scale == 3 {
                "Money supports at most 3 decimal places."
            } else {
                "Money supports at most 2 decimal places."
            },
        ));
    }
    let mut padded = fraction.to_owned();
    while padded.len() < scale {
        padded.push('0');
    }
    let whole_value: i128 = whole
        .parse()
        .map_err(|_| invalid("MONEY_OVERFLOW", "Money amount is too large."))?;
    let factor: i128 = 10i128.pow(scale as u32);
    let fraction_value: i128 = if scale == 0 || padded[..scale.min(padded.len())].is_empty() {
        0
    } else {
        padded[..scale]
            .parse()
            .map_err(|_| invalid("MONEY_OVERFLOW", "Money amount is too large."))?
    };
    let minor = whole_value * factor + fraction_value;
    let signed = if negative { -minor } else { minor };
    i64::try_from(signed).map_err(|_| invalid("MONEY_OVERFLOW", "Money amount is too large."))
}

/// Retained `minorToDecimal(minor)` at the two-decimal ledger scale.
fn minor_to_decimal(minor: i64) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

/// Retained `requireFinanceMoneyScale` (configuration-command copy).
async fn require_money_scale(
    c: &mut PgConnection,
    company_id: &str,
    currency: &str,
) -> Result<(), Error> {
    let configured = company_currency_scale(c, company_id, currency)
        .await
        .map_err(|_| unavailable())?;
    let rules = embedded_currency_rules().map_err(|_| unavailable())?;
    let scale = rules.scale(currency, configured).map_err(|error| {
        let message = error.0;
        invalid(
            "CURRENCY_SCALE_REQUIRED",
            if message.contains("Unknown ISO 4217") {
                "Unknown ISO 4217 currency."
            } else {
                "Configure the currency's minor units."
            },
        )
    })?;
    if scale != 2 {
        return Err(invalid(
            "FINANCE_CURRENCY_SCALE_UNSUPPORTED",
            "This Finance ledger currently accepts currencies with two minor-unit decimals. Historical amounts retain their recorded scale; use a supported currency for a new document.",
        ));
    }
    Ok(())
}

fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

/// Mirror `invoiceSchema` + `invoiceLineSchema` (currency uppercased,
/// tax default `0`, AI reason trimmed).
pub fn validate_invoice_input(input: &InvoiceInput) -> Result<PreparedInvoice, BusinessError> {
    let currency = (utf16_len(&input.currency) == 3).then(|| input.currency.to_uppercase());
    let tax = input.tax.clone().unwrap_or_else(|| "0".to_owned());
    let ai_reason: Option<Option<String>> = match &input.ai_reason {
        Some(value) => {
            let trimmed = value.trim();
            (10..=2000)
                .contains(&utf16_len(trimmed))
                .then(|| Some(trimmed.to_owned()))
        }
        None => Some(None),
    };
    let lines_ok = input.lines.as_ref().is_none_or(|lines| {
        (1..=100).contains(&lines.len())
            && lines.iter().all(|line| {
                let description = line.description.trim();
                (1..=500).contains(&utf16_len(description))
                    && valid_quantity(&line.quantity, 3)
                    && valid_quantity(&line.unit_price, 2)
                    && (0..=10000).contains(&line.tax_bps)
                    && len_range(&line.account_id, 1, 128)
                    && line
                        .tax_account_id
                        .as_ref()
                        .is_none_or(|value| len_range(value, 1, 128))
            })
    });
    let valid = len_range(&input.party_id, 1, usize::MAX)
        && matches!(input.kind.as_str(), "payable" | "receivable")
        && len_range(&input.invoice_number, 1, 100)
        && valid_date(&input.invoice_date)
        && valid_date(&input.due_date)
        && currency.is_some()
        && valid_money(&input.subtotal)
        && valid_money(&tax)
        && input
            .tax_code
            .as_ref()
            .is_none_or(|value| utf16_len(value) <= 64)
        && input
            .tax_account_id
            .as_ref()
            .is_none_or(|value| !value.is_empty())
        && input
            .source_type
            .as_ref()
            .is_none_or(|value| utf16_len(value) <= 64)
        && input
            .source_id
            .as_ref()
            .is_none_or(|value| utf16_len(value) <= 128)
        && !input.debit_account_id.is_empty()
        && !input.credit_account_id.is_empty()
        && input.expected_version.is_none_or(|version| version >= 1)
        && input
            .ai_proposal_id
            .as_ref()
            .is_none_or(|value| utf16_len(value) <= 128)
        && input.ai_proposal_version.is_none_or(|version| version >= 1)
        && ai_reason.is_some()
        && lines_ok;
    if !valid {
        return Err(validation("Invalid invoice."));
    }
    Ok(PreparedInvoice {
        expected_version: input.expected_version,
        ai_proposal_id: input.ai_proposal_id.clone(),
        ai_proposal_version: input.ai_proposal_version,
        ai_reason: ai_reason.flatten(),
        party_id: input.party_id.clone(),
        kind: input.kind.clone(),
        invoice_number: input.invoice_number.clone(),
        invoice_date: input.invoice_date.clone(),
        due_date: input.due_date.clone(),
        currency: currency.unwrap(),
        subtotal: input.subtotal.clone(),
        tax,
        tax_code: input.tax_code.clone(),
        tax_account_id: input.tax_account_id.clone(),
        source_type: input.source_type.clone(),
        source_id: input.source_id.clone(),
        debit_account_id: input.debit_account_id.clone(),
        credit_account_id: input.credit_account_id.clone(),
        lines: input.lines.clone(),
    })
}

fn line_input_json(line: &InvoiceLineInput) -> String {
    let mut out = format!(
        "{{\"description\":{},\"quantity\":{},\"unitPrice\":{},\"taxBps\":{},\"accountId\":{}",
        json_string(line.description.trim()),
        json_string(&line.quantity),
        json_string(&line.unit_price),
        line.tax_bps,
        json_string(&line.account_id),
    );
    if let Some(tax_account) = &line.tax_account_id {
        out.push_str(&format!(",\"taxAccountId\":{}", json_string(tax_account)));
    }
    out.push('}');
    out
}

fn invoice_input_json(prepared: &PreparedInvoice) -> String {
    let mut out = String::from("{");
    let mut first = true;
    let mut field = |out: &mut String, name: &str, value: String| {
        if !first {
            out.push(',');
        }
        first = false;
        out.push_str(&format!("\"{name}\":{value}"));
    };
    if let Some(version) = prepared.expected_version {
        field(&mut out, "expectedVersion", version.to_string());
    }
    if let Some(value) = &prepared.ai_proposal_id {
        field(&mut out, "aiProposalId", json_string(value));
    }
    if let Some(version) = prepared.ai_proposal_version {
        field(&mut out, "aiProposalVersion", version.to_string());
    }
    if let Some(value) = &prepared.ai_reason {
        field(&mut out, "aiReason", json_string(value));
    }
    field(&mut out, "partyId", json_string(&prepared.party_id));
    field(&mut out, "kind", json_string(&prepared.kind));
    field(
        &mut out,
        "invoiceNumber",
        json_string(&prepared.invoice_number),
    );
    field(&mut out, "invoiceDate", json_string(&prepared.invoice_date));
    field(&mut out, "dueDate", json_string(&prepared.due_date));
    field(&mut out, "currency", json_string(&prepared.currency));
    field(&mut out, "subtotal", json_string(&prepared.subtotal));
    field(&mut out, "tax", json_string(&prepared.tax));
    if let Some(value) = &prepared.tax_code {
        field(&mut out, "taxCode", json_string(value));
    }
    if let Some(value) = &prepared.tax_account_id {
        field(&mut out, "taxAccountId", json_string(value));
    }
    if let Some(value) = &prepared.source_type {
        field(&mut out, "sourceType", json_string(value));
    }
    if let Some(value) = &prepared.source_id {
        field(&mut out, "sourceId", json_string(value));
    }
    field(
        &mut out,
        "debitAccountId",
        json_string(&prepared.debit_account_id),
    );
    field(
        &mut out,
        "creditAccountId",
        json_string(&prepared.credit_account_id),
    );
    if let Some(lines) = &prepared.lines {
        let items: Vec<String> = lines.iter().map(line_input_json).collect();
        field(&mut out, "lines", format!("[{}]", items.join(",")));
    }
    out.push('}');
    out
}

struct PlannedLine {
    description: String,
    quantity_millis: Option<i64>,
    unit_price_minor: Option<i64>,
    tax_bps: Option<i64>,
    subtotal_minor: i64,
    tax_minor: i64,
    total_minor: i64,
    account_id: String,
    tax_account_id: Option<String>,
}

const MAX_SAFE: i128 = 9_007_199_254_740_991;

/// Mirror `calculateInvoiceLines`: integer multiplication, one
/// half-up rounding per line.
fn calculate_line(line: &InvoiceLineInput) -> Result<PlannedLine, Error> {
    let quantity_millis = decimal_to_minor(&line.quantity, 3)
        .map_err(|_| invalid("INVALID_INVOICE_LINE", "Invalid invoice line quantity."))?;
    let unit_price_minor = decimal_to_minor(&line.unit_price, 2)
        .map_err(|_| invalid("INVALID_INVOICE_LINE", "Invalid invoice line unit price."))?;
    if quantity_millis <= 0 || unit_price_minor <= 0 {
        return Err(invalid(
            "INVALID_INVOICE_LINE",
            "Invoice quantities and prices must be positive.",
        ));
    }
    let subtotal = (i128::from(quantity_millis) * i128::from(unit_price_minor) + 500) / 1000;
    let tax = (subtotal * i128::from(line.tax_bps) + 5000) / 10000;
    if subtotal <= 0 || subtotal + tax > MAX_SAFE {
        return Err(invalid(
            "INVALID_INVOICE_LINE",
            "Invoice line amount exceeds supported precision.",
        ));
    }
    Ok(PlannedLine {
        description: line.description.trim().to_owned(),
        quantity_millis: Some(quantity_millis),
        unit_price_minor: Some(unit_price_minor),
        tax_bps: Some(line.tax_bps),
        subtotal_minor: subtotal as i64,
        tax_minor: tax as i64,
        total_minor: (subtotal + tax) as i64,
        account_id: line.account_id.clone(),
        tax_account_id: line.tax_account_id.clone(),
    })
}

fn account_row_json(row: &Value) -> String {
    format!(
        "{{\"id\":{},\"chart_id\":{},\"code\":{},\"name\":{},\"category\":{},\"currency\":{},\"version\":{},\"status\":{}}}",
        value_json(row, "id"),
        value_json(row, "chart_id"),
        value_json(row, "code"),
        value_json(row, "name"),
        value_json(row, "category"),
        value_json(row, "currency"),
        value_json(row, "version"),
        value_json(row, "status"),
    )
}

fn party_row_json(row: &Value) -> String {
    format!(
        "{{\"id\":{},\"code\":{},\"name\":{},\"kind\":{},\"currency\":{},\"tax_registration\":{},\"version\":{},\"status\":{}}}",
        value_json(row, "id"),
        value_json(row, "code"),
        value_json(row, "name"),
        value_json(row, "kind"),
        value_json(row, "currency"),
        value_json(row, "tax_registration"),
        value_json(row, "version"),
        value_json(row, "status"),
    )
}

pub struct CreateInvoiceDraftParams<'a> {
    pub actor: &'a InvoiceCommandActor,
    pub facts: &'a InvoiceCommandFacts,
    pub command: &'a CommandKey,
    pub existing_id: Option<&'a str>,
    pub input: &'a InvoiceInput,
    pub now: i64,
    pub ai_port: Option<&'a dyn InvoiceAiDraftPort>,
}

/// Create a standalone draft invoice, or edit one when
/// `existing_id` is set (the AI draft-application leg). Retained
/// order: authority, schema, replay, money scale, amounts, account
/// set, AI/business/editable proofs, line revision, guards, commit.
pub async fn create_invoice_draft(
    c: &mut PgConnection,
    params: CreateInvoiceDraftParams<'_>,
) -> Result<InvoiceDraftResult, Error> {
    let CreateInvoiceDraftParams {
        actor,
        facts,
        command,
        existing_id,
        input,
        now,
        ai_port,
    } = params;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize(facts)?;
    let prepared = validate_invoice_input(input).map_err(Error::from)?;
    let invoice_id = existing_id
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("invoice-{}", command.as_str()));
    let operation = if existing_id.is_some() {
        "finance.invoice.update"
    } else {
        "finance.invoice.create"
    };
    let expected_version = prepared.expected_version.unwrap_or(0);
    let revision = if existing_id.is_some() {
        expected_version + 1
    } else {
        1
    };
    let request_hash = fingerprint(
        actor,
        operation,
        &invoice_id,
        &invoice_input_json(&prepared),
    );
    if let Some(previous) =
        replay::<InvoiceDraftResult>(c, command, operation, &request_hash).await?
    {
        return Ok(previous);
    }
    require_money_scale(c, &actor.company_id, &prepared.currency).await?;
    let subtotal = decimal_to_minor(&prepared.subtotal, 2)?;
    let tax = decimal_to_minor(&prepared.tax, 2)?;
    let total = subtotal
        .checked_add(tax)
        .ok_or_else(|| invalid("INVALID_INVOICE_AMOUNT", "Money amount is too large."))?;
    if subtotal <= 0 || tax < 0 {
        return Err(invalid(
            "INVALID_INVOICE_AMOUNT",
            "Provide a positive subtotal and nonnegative tax within supported precision.",
        ));
    }
    if prepared.due_date < prepared.invoice_date {
        return Err(invalid(
            "INVALID_DUE_DATE",
            "Due date cannot precede the invoice date.",
        ));
    }
    if tax != 0 && prepared.tax_account_id.is_none() {
        return Err(invalid(
            "TAX_ACCOUNT_REQUIRED",
            "Map a separate input or output tax account before recording tax.",
        ));
    }
    let mut account_ids: Vec<String> = vec![
        prepared.debit_account_id.clone(),
        prepared.credit_account_id.clone(),
    ];
    if tax != 0 {
        account_ids.push(prepared.tax_account_id.clone().unwrap_or_default());
    }
    let mut distinct = account_ids.clone();
    distinct.sort();
    distinct.dedup();
    if distinct.len() != account_ids.len() {
        return Err(invalid(
            "ACCOUNT_INVALID",
            "Use distinct principal and tax posting accounts.",
        ));
    }
    let accounts = json_rows(
        c,
        FINANCE_RD_INVOICE_ACCOUNTS_IDS,
        &[
            json!(actor.company_id),
            json!(prepared.currency),
            json!(account_ids.join(",")),
        ],
    )
    .await?;
    let chart_ok = accounts.len() == account_ids.len()
        && accounts
            .iter()
            .filter_map(|row| opt_text(row, "chart_id"))
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            == 1;
    if !chart_ok {
        return Err(invalid(
            "ACCOUNT_INVALID",
            "Invoice accounts must use one active chart and currency.",
        ));
    }
    if prepared.ai_proposal_id.is_some() && existing_id.is_none() {
        return Err(invalid(
            "AI_DRAFT_REQUIRED",
            "AI coding applies only to an existing standalone draft.",
        ));
    }
    if prepared.ai_proposal_id.is_some() && ai_port.is_none() {
        return Err(unavailable());
    }
    if let Some(existing) = existing_id {
        let billed = json_rows(
            c,
            RD_FIN2_BUSINESS_BILLED,
            &[json!(existing), json!(actor.company_id)],
        )
        .await?;
        if !billed.is_empty() {
            return Err(conflict(
                "BUSINESS_BILLING_OWNER_REQUIRED",
                "Retain the billed contract evidence. Correct this document through its billing workflow.",
            ));
        }
        let editable = json_rows(
            c,
            RD_FIN2_EDITABLE_INVOICE,
            &[
                json!(existing),
                json!(actor.company_id),
                json!(expected_version),
            ],
        )
        .await?;
        let Some(editable_row) = editable.into_iter().next() else {
            return Err(conflict(
                "VERSION_CONFLICT",
                "Refresh the standalone draft before editing it.",
            ));
        };
        if text_of(&editable_row, "line_mode")? == "native_lines" && prepared.lines.is_none() {
            return Err(invalid(
                "INVOICE_LINES_REQUIRED",
                "Send the complete line revision when editing a multi-line invoice.",
            ));
        }
    }
    // Line revision plan (retained order): calculate, totals,
    // accounts, distinct roles, party.
    let calculated: Option<Vec<PlannedLine>> = match &prepared.lines {
        Some(lines) => Some(
            lines
                .iter()
                .map(calculate_line)
                .collect::<Result<Vec<_>, _>>()?,
        ),
        None => None,
    };
    if let Some(rows) = &calculated {
        let calc_subtotal: i128 = rows.iter().map(|row| i128::from(row.subtotal_minor)).sum();
        let calc_tax: i128 = rows.iter().map(|row| i128::from(row.tax_minor)).sum();
        if calc_subtotal != i128::from(subtotal) || calc_tax != i128::from(tax) {
            return Err(invalid(
                "INVOICE_LINE_TOTAL_MISMATCH",
                "The header subtotal and tax must equal the sum of the calculated lines.",
            ));
        }
    }
    let payable = prepared.kind == "payable";
    let net_account = if payable {
        prepared.debit_account_id.clone()
    } else {
        prepared.credit_account_id.clone()
    };
    let control_account = if payable {
        prepared.credit_account_id.clone()
    } else {
        prepared.debit_account_id.clone()
    };
    let rows: Vec<PlannedLine> = calculated.unwrap_or_else(|| {
        vec![PlannedLine {
            description: format!("Whole document {}", prepared.invoice_number),
            quantity_millis: None,
            unit_price_minor: None,
            tax_bps: None,
            subtotal_minor: subtotal,
            tax_minor: tax,
            total_minor: total,
            account_id: net_account.clone(),
            tax_account_id: prepared.tax_account_id.clone(),
        }]
    });
    let mode = if prepared.lines.is_some() {
        "native_lines"
    } else {
        "whole_document"
    };
    let mut line_account_ids: Vec<String> = vec![
        prepared.debit_account_id.clone(),
        prepared.credit_account_id.clone(),
    ];
    for row in &rows {
        if !line_account_ids.contains(&row.account_id) {
            line_account_ids.push(row.account_id.clone());
        }
        if row.tax_minor != 0
            && let Some(tax_account) = &row.tax_account_id
                && !line_account_ids.contains(tax_account) {
                    line_account_ids.push(tax_account.clone());
                }
    }
    let line_accounts = json_rows(
        c,
        RD_INVOICE_LINE_ACCOUNTS,
        &[json!(actor.company_id), json!(line_account_ids.join(","))],
    )
    .await?;
    let line_charts: std::collections::BTreeSet<String> = line_accounts
        .iter()
        .filter_map(|row| opt_text(row, "chart_id"))
        .collect();
    if line_accounts.len() != line_account_ids.len()
        || line_accounts.iter().any(|row| {
            opt_text(row, "status").as_deref() != Some("active")
                || opt_text(row, "currency").as_deref() != Some(prepared.currency.as_str())
        })
        || line_charts.len() != 1
    {
        return Err(invalid(
            "ACCOUNT_INVALID",
            "Every invoice line must use the same active Company chart and currency.",
        ));
    }
    for row in &rows {
        let tax_bad = row.tax_minor != 0
            && (row.tax_account_id.is_none()
                || row.tax_account_id.as_deref() == Some(row.account_id.as_str())
                || row.tax_account_id.as_deref() == Some(control_account.as_str()));
        if row.account_id == control_account || tax_bad {
            return Err(invalid(
                "ACCOUNT_INVALID",
                "Invoice net, control and tax accounts must be distinct.",
            ));
        }
    }
    let party_rows = json_rows(
        c,
        FINANCE_RD_INVOICE_LINE_PARTY,
        &[json!(prepared.party_id), json!(actor.company_id)],
    )
    .await?;
    let Some(party) = party_rows.into_iter().next() else {
        return Err(invalid(
            "PARTY_INVALID",
            "The invoice party is unavailable.",
        ));
    };
    // Retained guards, rechecked verbatim on the locked unit.
    for account in &line_accounts {
        let account_id = text_of(account, "id")?;
        let version = account.get("version").cloned().unwrap_or(Value::Null);
        if !guard_ok(
            c,
            FINANCE_GUARD_ACTIVE_ACCOUNT_VERSION,
            &[json!(account_id), json!(actor.company_id), version],
        )
        .await?
        {
            return Err(unavailable());
        }
    }
    if !guard_ok(
        c,
        FINANCE_GUARD_ACTIVE_PARTY_VERSION,
        &[
            json!(prepared.party_id),
            json!(actor.company_id),
            party.get("version").cloned().unwrap_or(Value::Null),
        ],
    )
    .await?
    {
        return Err(unavailable());
    }
    if let Some(existing) = existing_id
        && !guard_ok(
            c,
            FINANCE_GUARD_INVOICE_DRAFT_STANDALONE,
            &[
                json!(existing),
                json!(actor.company_id),
                json!(expected_version),
            ],
        )
        .await?
        {
            return Err(unavailable());
        }
    if !guard_ok(
        c,
        FINANCE_GUARD_PARTY_ACTIVE,
        &[
            json!(prepared.party_id),
            json!(actor.company_id),
            json!(if payable { "supplier" } else { "customer" }),
            json!(prepared.currency),
        ],
    )
    .await?
    {
        return Err(unavailable());
    }
    if prepared.ai_proposal_id.is_some() {
        ai_port
            .ok_or_else(unavailable)?
            .apply_steps(c, actor, &prepared, &invoice_id, command)
            .await?;
    }
    if let Some(existing) = existing_id {
        exec_kind(
            c,
            "finance_stmt_16",
            vec![
                json!(prepared.party_id),
                json!(prepared.kind),
                json!(prepared.invoice_number),
                json!(prepared.invoice_date),
                json!(prepared.due_date),
                json!(prepared.currency),
                json!(subtotal),
                json!(tax),
                json!(total),
                json!(total),
                json!(prepared.tax_code),
                json!(prepared.debit_account_id),
                json!(prepared.credit_account_id),
                json!(prepared.tax_account_id),
                json!(actor.user_id),
                json!(now),
                json!(existing),
            ],
        )
        .await?;
    } else {
        exec_kind(
            c,
            "finance_stmt_17",
            vec![
                json!(invoice_id),
                json!(actor.company_id),
                json!(prepared.party_id),
                json!(prepared.kind),
                json!(prepared.invoice_number),
                json!(prepared.invoice_date),
                json!(prepared.due_date),
                json!(prepared.currency),
                json!(subtotal),
                json!(tax),
                json!(total),
                json!(total),
                json!(prepared.tax_code),
                json!(prepared.debit_account_id),
                json!(prepared.credit_account_id),
                json!(prepared.tax_account_id),
                json!("standalone"),
                Value::Null,
                json!(actor.user_id),
                json!(now),
                json!(now),
            ],
        )
        .await?;
    }
    exec_kind(
        c,
        "finance_stmt_18",
        vec![
            json!(mode),
            json!(revision),
            json!(invoice_id),
            json!(actor.company_id),
        ],
    )
    .await?;
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let party_json = party_row_json(&party);
    for (ordinal, row) in rows.iter().enumerate() {
        let account_json = line_accounts
            .iter()
            .find(|account| opt_text(account, "id").as_deref() == Some(row.account_id.as_str()))
            .map(account_row_json);
        let tax_account_json = row.tax_account_id.as_ref().and_then(|tax_id| {
            line_accounts
                .iter()
                .find(|account| opt_text(account, "id").as_deref() == Some(tax_id.as_str()))
                .map(account_row_json)
        });
        let control_json = line_accounts
            .iter()
            .find(|account| opt_text(account, "id").as_deref() == Some(control_account.as_str()))
            .map(account_row_json);
        let snapshot = format!(
            "{{\"schema\":\"finance.invoice.line.v1\",\"companyId\":{},\"invoiceDate\":{},\"invoiceNumber\":{},\"kind\":{},\"taxCode\":{},\"party\":{},\"netAccount\":{},\"taxAccount\":{},\"controlAccount\":{}}}",
            json_string(&actor.company_id),
            json_string(&prepared.invoice_date),
            json_string(&prepared.invoice_number),
            json_string(&prepared.kind),
            prepared
                .tax_code
                .as_deref()
                .map_or_else(|| "null".to_owned(), json_string),
            party_json,
            account_json.unwrap_or_else(|| "null".to_owned()),
            tax_account_json.unwrap_or_else(|| "null".to_owned()),
            control_json.unwrap_or_else(|| "null".to_owned()),
        );
        let values = vec![
            json!(format!("{invoice_id}:v{revision}:{ordinal}")),
            json!(actor.company_id),
            json!(invoice_id),
            json!(revision),
            json!(ordinal as i64),
            json!(row.description),
            json!(row.quantity_millis),
            json!(row.unit_price_minor),
            json!(row.tax_bps),
            json!(row.subtotal_minor),
            json!(row.tax_minor),
            json!(row.total_minor),
            json!(prepared.currency),
            json!(row.account_id),
            json!(row.tax_account_id),
            json!(snapshot),
            json!(if mode == "native_lines" {
                "native_line"
            } else {
                "whole_document"
            }),
            json!(actor.user_id),
            json!(now),
        ];
        exec_builder(
            c,
            &company,
            NotificationStatementInput {
                values_json: Some(serde_json::to_string(&values).map_err(|_| unavailable())?),
                ..Default::default()
            },
        )
        .await?;
    }
    let clock = FixedClock(TimestampMillis::new(now));
    let prepared_money = prepare_money_snapshot(
        c,
        &company,
        MoneySnapshotInput {
            source_type: "finance_invoice".to_owned(),
            source_id: invoice_id.clone(),
            amount_kind: format!("draft:v{revision}"),
            transaction_date: prepared.invoice_date.clone(),
            currency: prepared.currency.clone(),
            currency_scale: Some(2),
            amount_units: total,
        },
        &clock,
    )
    .await
    .map_err(|_| unavailable())?;
    prepared_money.persist(c).await.map_err(|_| unavailable())?;
    let result = InvoiceDraftResult {
        id: invoice_id.clone(),
        total: minor_to_decimal(total),
        outstanding: minor_to_decimal(total),
        status: "draft".to_owned(),
        version: revision,
    };
    commit_receipt(
        c,
        CommitReceiptParams {
            actor,
            key: command,
            now,
            operation,
            record_id: &invoice_id,
            version: revision,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

/// Create-only entry for `POST .../finance/invoices`.
pub async fn create_invoice(
    c: &mut PgConnection,
    actor: &InvoiceCommandActor,
    facts: &InvoiceCommandFacts,
    command: &CommandKey,
    input: &InvoiceInput,
    now: i64,
) -> Result<InvoiceDraftResult, Error> {
    create_invoice_draft(
        c,
        CreateInvoiceDraftParams {
            actor,
            facts,
            command,
            existing_id: None,
            input,
            now,
            ai_port: None,
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_input() -> InvoiceInput {
        InvoiceInput {
            party_id: "party-1".to_owned(),
            kind: "receivable".to_owned(),
            invoice_number: "INV-1".to_owned(),
            invoice_date: "2026-01-15".to_owned(),
            due_date: "2026-02-15".to_owned(),
            currency: "thb".to_owned(),
            subtotal: "100.00".to_owned(),
            tax: None,
            debit_account_id: "acct-debit".to_owned(),
            credit_account_id: "acct-credit".to_owned(),
            ..Default::default()
        }
    }

    #[test]
    fn validates_invoice_schema_defaults() {
        let prepared = validate_invoice_input(&valid_input()).unwrap();
        assert_eq!(prepared.currency, "THB");
        assert_eq!(prepared.tax, "0");
    }

    #[test]
    fn rejects_bad_invoice_schema() {
        let mut input = valid_input();
        input.kind = "other".to_owned();
        assert!(validate_invoice_input(&input).is_err());
        let mut input = valid_input();
        input.due_date = "2026-13-40".to_owned();
        assert!(validate_invoice_input(&input).is_err());
        let mut input = valid_input();
        input.lines = Some(vec![InvoiceLineInput {
            description: "Service".to_owned(),
            quantity: "1.0001".to_owned(),
            unit_price: "10.00".to_owned(),
            tax_bps: 700,
            account_id: "acct-net".to_owned(),
            tax_account_id: None,
        }]);
        assert!(validate_invoice_input(&input).is_err());
    }

    #[test]
    fn calculates_lines_half_up() {
        let line = InvoiceLineInput {
            description: "Service".to_owned(),
            quantity: "2.5".to_owned(),
            unit_price: "10.01".to_owned(),
            tax_bps: 700,
            account_id: "acct-net".to_owned(),
            tax_account_id: Some("acct-tax".to_owned()),
        };
        let row = calculate_line(&line).unwrap();
        // 2500 * 1001 = 2_502_500 -> (2502500+500)/1000 = 2503
        assert_eq!(row.subtotal_minor, 2503);
        // tax = (2503*700+5000)/10000 = 175
        assert_eq!(row.tax_minor, 175);
        assert_eq!(row.total_minor, 2678);
    }

    #[test]
    fn formats_minor_decimals() {
        assert_eq!(minor_to_decimal(12345), "123.45");
        assert_eq!(minor_to_decimal(5), "0.05");
        assert_eq!(minor_to_decimal(-250), "-2.50");
    }

    #[test]
    fn receipt_values_match_admitted_statement_arity() {
        let values = receipt_values(
            "finance.invoice.create",
            "invoice-1",
            1,
            "fixture-a",
            123,
            "invoice-key-0001",
        );
        let sql = crate::adapters::finance_owner_write::statement_sql(
            "finance_command_receipt",
            values.len(),
        )
        .unwrap();
        assert_eq!(sql.matches('?').count(), values.len());
        assert_eq!(values.len(), 8);
    }

    #[test]
    fn guard_sql_wraps_condition_as_select() {
        assert_eq!(
            guard_sql("EXISTS(SELECT 1 FROM finance_parties WHERE id=? AND company_id=?)"),
            "SELECT (EXISTS(SELECT 1 FROM finance_parties WHERE id=$1 AND company_id=$2))"
        );
    }
}

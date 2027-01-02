//! Native Finance payment draft create.
//!
//! Owner successor of the retained TS chain
//! `application/payments.ts` (`createPayment`) over
//! `adapters/finance.ts` for `POST .../finance/payments` (201).
//! Reads execute the registered settlement-invoice plan verbatim
//! on the caller's serializable unit; the commit executes the
//! retained guards, the requested money snapshot and the admitted
//! `finance_stmt_21` owner-write statement directly on the unit,
//! then writes one receipt through the ledger-only
//! `finance_command_receipt` plan (the same multi-step shape the
//! landed consolidation/refund commands use).
//!
//! The supplier-correction purchase boundary and the legacy
//! service-payment purchase boundary are composition facts: the
//! commit itself is identical on every wrapper path, so this
//! module rechecks only the decided write/purchase facts and the
//! Company scope the application layer enforces. The replay
//! record id is the command key (the R2 configuration-create
//! precedent): the TS `prior` receipt records the random payment
//! id, so a TS-written receipt replayed here fails closed with
//! an idempotency conflict instead of returning a stale result.
//! Composition owns the session, the `finance.write` grant, the
//! purchase decisions and the serializable unit; this module
//! never mints authority.
use super::company_money_read::company_currency_scale;
use super::finance_owner_write::statement_sql;
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::money_snapshot::{MoneySnapshotInput, prepare_money_snapshot};
use super::native_finance_read_sql::{
    FINANCE_GUARD_BANK_ACCOUNT_CURRENCY, FINANCE_GUARD_INVOICE_SETTLEMENT_SOURCE,
    FINANCE_GUARD_PARTY_ACTIVE, RD_SETTLEMENT_INVOICE_SHARE, guard_statement, read_statement,
};
use super::postgres_journal_facts::embedded_currency_rules;
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, TimestampMillis,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

struct FixedClock(TimestampMillis);

impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        self.0
    }
}

/// Exact browser request shape of the route's inline payment
/// schema.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PaymentInput {
    pub party_id: Option<String>,
    pub kind: String,
    pub payment_number: String,
    pub payment_date: String,
    pub currency: String,
    pub amount: String,
    pub bank_account: Option<String>,
    pub settlement_invoice_id: Option<String>,
    pub correction_payment_id: Option<String>,
}

/// Payment create result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PaymentCreateResult {
    pub id: String,
    pub amount: String,
    pub outstanding: String,
    pub status: String,
    pub version: i64,
    #[serde(
        rename = "settlementInvoiceId",
        skip_serializing_if = "Option::is_none",
        default
    )]
    pub settlement_invoice_id: Option<String>,
    #[serde(
        rename = "correctionPaymentId",
        skip_serializing_if = "Option::is_none",
        default
    )]
    pub correction_payment_id: Option<String>,
}

/// The decided Finance actor (organization ids only).
#[derive(Clone, Debug)]
pub struct PaymentCommandActor {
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
pub struct PaymentCommandFacts {
    pub has_write_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// Validated payment facts (schema output: uppercased currency).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedPayment {
    pub party_id: Option<String>,
    pub kind: String,
    pub payment_number: String,
    pub payment_date: String,
    pub currency: String,
    pub amount: String,
    pub bank_account: Option<String>,
    pub settlement_invoice_id: Option<String>,
    pub correction_payment_id: Option<String>,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_PAYMENT_COMMAND_UNAVAILABLE",
        "The payment command is unavailable.",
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

/// Snapshot lock for the payment tables.
pub async fn lock_finance_payment_command_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query("LOCK TABLE finance_payments,finance_parties,finance_accounts IN SHARE MODE")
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

struct ReceiptCommit<'a, T> {
    actor: &'a PaymentCommandActor,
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

async fn commit_receipt<T>(c: &mut PgConnection, p: &ReceiptCommit<'_, T>) -> Result<T, Error>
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
    } = *p;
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
    actor: &PaymentCommandActor,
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

fn authority_value(actor: &PaymentCommandActor) -> Value {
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

fn actor_coherent(actor: &PaymentCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

fn authorize(facts: &PaymentCommandFacts) -> Result<(), Error> {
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

/// Mirror the route's inline payment schema (currency uppercased
/// by the application layer, not the route schema).
pub fn validate_payment_input(input: &PaymentInput) -> Result<PreparedPayment, BusinessError> {
    let bounded = |value: &Option<String>| {
        value
            .as_ref()
            .is_none_or(|text| (1..=128).contains(&utf16_len(text)))
    };
    let currency_ok = utf16_len(&input.currency) == 3;
    let valid = matches!(input.kind.as_str(), "payment" | "receipt" | "refund")
        && valid_date(&input.payment_date)
        && currency_ok
        && valid_money(&input.amount)
        && input
            .party_id
            .as_ref()
            .is_none_or(|value| !value.is_empty())
        && input
            .bank_account
            .as_ref()
            .is_none_or(|value| !value.is_empty())
        && bounded(&input.settlement_invoice_id)
        && bounded(&input.correction_payment_id);
    if !valid {
        return Err(validation("Invalid payment."));
    }
    Ok(PreparedPayment {
        party_id: input.party_id.clone(),
        kind: input.kind.clone(),
        payment_number: input.payment_number.clone(),
        payment_date: input.payment_date.clone(),
        currency: input.currency.to_uppercase(),
        amount: input.amount.clone(),
        bank_account: input.bank_account.clone(),
        settlement_invoice_id: input.settlement_invoice_id.clone(),
        correction_payment_id: input.correction_payment_id.clone(),
    })
}

fn payment_input_json(prepared: &PreparedPayment) -> String {
    let mut out = String::from("{");
    let mut first = true;
    let mut field = |out: &mut String, name: &str, value: String| {
        if !first {
            out.push(',');
        }
        first = false;
        out.push_str(&format!("\"{name}\":{value}"));
    };
    if let Some(value) = &prepared.party_id {
        field(&mut out, "partyId", json_string(value));
    }
    field(&mut out, "kind", json_string(&prepared.kind));
    field(
        &mut out,
        "paymentNumber",
        json_string(&prepared.payment_number),
    );
    field(&mut out, "paymentDate", json_string(&prepared.payment_date));
    field(&mut out, "currency", json_string(&prepared.currency));
    field(&mut out, "amount", json_string(&prepared.amount));
    if let Some(value) = &prepared.bank_account {
        field(&mut out, "bankAccount", json_string(value));
    }
    if let Some(value) = &prepared.settlement_invoice_id {
        field(&mut out, "settlementInvoiceId", json_string(value));
    }
    if let Some(value) = &prepared.correction_payment_id {
        field(&mut out, "correctionPaymentId", json_string(value));
    }
    out.push('}');
    out
}

async fn new_uuid(c: &mut PgConnection) -> Result<String, Error> {
    sqlx::query_scalar::<_, String>("SELECT gen_random_uuid()::text")
        .fetch_one(&mut *c)
        .await
        .map_err(|_| unavailable())
}

/// Create a controlled payment draft. Retained order: Company
/// scope, refund/setup refusals, schema and replay, amount,
/// money scale, settlement source, requested money snapshot,
/// guards, commit.
pub async fn create_payment(
    c: &mut PgConnection,
    actor: &PaymentCommandActor,
    facts: &PaymentCommandFacts,
    command: &CommandKey,
    input: &PaymentInput,
    now: i64,
) -> Result<PaymentCreateResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize(facts)?;
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "COMPANY_FINANCE_REQUIRED",
            "Use a Company finance assignment to prepare a controlled payment.",
        )
        .into());
    }
    if input.kind == "refund" {
        return Err(invalid(
            "REFUND_OWNER_WORKFLOW_REQUIRED",
            "Prepare refunds from the approved customer return or refund obligation.",
        ));
    }
    if input.party_id.is_none() || input.bank_account.is_none() {
        return Err(invalid(
            "PAYMENT_SETUP_REQUIRED",
            "Select the customer or supplier and bank ledger account.",
        ));
    }
    let prepared = validate_payment_input(input).map_err(Error::from)?;
    let operation = "finance.payment.create";
    let request_hash = fingerprint(
        actor,
        operation,
        command.as_str(),
        &payment_input_json(&prepared),
    );
    if let Some(previous) =
        replay::<PaymentCreateResult>(c, command, operation, &request_hash).await?
    {
        return Ok(previous);
    }
    let amount = decimal_to_minor(&prepared.amount, 2)?;
    if amount <= 0 {
        return Err(invalid(
            "INVALID_PAYMENT_AMOUNT",
            "Payment amount must be greater than zero.",
        ));
    }
    require_money_scale(c, &actor.company_id, &prepared.currency).await?;
    let party_id = prepared.party_id.clone().unwrap_or_default();
    let bank_account = prepared.bank_account.clone().unwrap_or_default();
    if let Some(settlement_id) = &prepared.settlement_invoice_id {
        let rows = json_rows(
            c,
            RD_SETTLEMENT_INVOICE_SHARE,
            &[json!(settlement_id), json!(actor.company_id)],
        )
        .await?;
        let valid = rows.into_iter().next().is_some_and(|invoice| {
            opt_text(&invoice, "party_id").as_deref() == Some(party_id.as_str())
                && opt_text(&invoice, "currency").as_deref() == Some(prepared.currency.as_str())
                && opt_text(&invoice, "kind").as_deref()
                    == Some(if prepared.kind == "receipt" {
                        "receivable"
                    } else {
                        "payable"
                    })
                && matches!(
                    opt_text(&invoice, "status").as_deref(),
                    Some("posted" | "partially_paid")
                )
                && opt_text(&invoice, "source_type").as_deref() != Some("expense_claim")
                && num(&invoice, "outstanding_minor").is_ok_and(|outstanding| outstanding >= amount)
        });
        if !valid {
            return Err(invalid(
                "PAYMENT_SETTLEMENT_SOURCE_INVALID",
                "Choose an open invoice for the same party, currency and payment amount.",
            ));
        }
        if !guard_ok(
            c,
            FINANCE_GUARD_INVOICE_SETTLEMENT_SOURCE,
            &[
                json!(settlement_id),
                json!(actor.company_id),
                json!(party_id),
                json!(prepared.currency),
                json!(if prepared.kind == "receipt" {
                    "receivable"
                } else {
                    "payable"
                }),
                json!(amount),
            ],
        )
        .await?
        {
            return Err(unavailable());
        }
    }
    let payment_id = format!("pay-{}", new_uuid(c).await?);
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let clock = FixedClock(TimestampMillis::new(now));
    let prepared_money = prepare_money_snapshot(
        c,
        &company,
        MoneySnapshotInput {
            source_type: "finance_payment".to_owned(),
            source_id: payment_id.clone(),
            amount_kind: "requested".to_owned(),
            transaction_date: prepared.payment_date.clone(),
            currency: prepared.currency.clone(),
            currency_scale: Some(2),
            amount_units: amount,
        },
        &clock,
    )
    .await
    .map_err(|_| unavailable())?;
    prepared_money.persist(c).await.map_err(|_| unavailable())?;
    if !guard_ok(
        c,
        FINANCE_GUARD_PARTY_ACTIVE,
        &[
            json!(party_id),
            json!(actor.company_id),
            json!(if prepared.kind == "payment" {
                "supplier"
            } else {
                "customer"
            }),
            json!(prepared.currency),
        ],
    )
    .await?
    {
        return Err(unavailable());
    }
    if !guard_ok(
        c,
        FINANCE_GUARD_BANK_ACCOUNT_CURRENCY,
        &[
            json!(bank_account),
            json!(actor.company_id),
            json!(prepared.currency),
        ],
    )
    .await?
    {
        return Err(unavailable());
    }
    exec_kind(
        c,
        "finance_stmt_21",
        vec![
            json!(payment_id),
            json!(actor.company_id),
            json!(party_id),
            json!(prepared.kind),
            json!(prepared.payment_number),
            json!(prepared.payment_date),
            json!(prepared.currency),
            json!(amount),
            json!(amount),
            json!(bank_account),
            json!(actor.user_id),
            json!(now),
            json!(now),
        ],
    )
    .await?;
    let result = PaymentCreateResult {
        id: payment_id,
        amount: minor_to_decimal(amount),
        outstanding: minor_to_decimal(amount),
        status: "draft".to_owned(),
        version: 1,
        settlement_invoice_id: prepared.settlement_invoice_id.clone(),
        correction_payment_id: prepared.correction_payment_id.clone(),
    };
    commit_receipt(
        c,
        &ReceiptCommit {
            actor,
            key: command,
            now,
            operation,
            record_id: command.as_str(),
            version: 1,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_input() -> PaymentInput {
        PaymentInput {
            party_id: Some("party-1".to_owned()),
            kind: "payment".to_owned(),
            payment_number: "PAY-1".to_owned(),
            payment_date: "2026-01-15".to_owned(),
            currency: "thb".to_owned(),
            amount: "25.50".to_owned(),
            bank_account: Some("bank-1".to_owned()),
            ..Default::default()
        }
    }

    #[test]
    fn validates_payment_schema_and_uppercases_currency() {
        let prepared = validate_payment_input(&valid_input()).unwrap();
        assert_eq!(prepared.currency, "THB");
        assert_eq!(prepared.kind, "payment");
    }

    #[test]
    fn rejects_bad_payment_schema() {
        let mut input = valid_input();
        input.kind = "transfer".to_owned();
        assert!(validate_payment_input(&input).is_err());
        let mut input = valid_input();
        input.currency = "TH".to_owned();
        assert!(validate_payment_input(&input).is_err());
        let mut input = valid_input();
        input.settlement_invoice_id = Some("x".repeat(129));
        assert!(validate_payment_input(&input).is_err());
    }

    #[test]
    fn formats_minor_decimals() {
        assert_eq!(minor_to_decimal(2550), "25.50");
        assert_eq!(minor_to_decimal(5), "0.05");
    }

    #[test]
    fn receipt_values_match_admitted_statement_arity() {
        let values = receipt_values(
            "finance.payment.create",
            "payment-1",
            1,
            "fixture-a",
            123,
            "payment-key-0001",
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

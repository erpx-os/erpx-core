//! Native Finance configuration creates (party, tax code, budget,
//! lease, loan, revenue contract, revenue obligation).
//!
//! Owner successors of the retained TS chain
//! `application/configuration.ts` over the `finance.ts` adapter for
//! `POST .../finance/parties|tax-codes|budgets|leases|loans|revenue-contracts|revenue-obligations`
//! (all 201). Entity ids are random UUIDs exactly like the TS
//! `ports.id()`; the command record id is the Idempotency-Key.
//! Writes execute the admitted `finance_stmt_5`..`finance_stmt_11`
//! owner-write statements with the workflow receipt envelope; reads
//! execute the registered customer/contract plans verbatim.
//! Composition owns the session, the `finance.write` grant, the
//! purchase decision (configuration capability for party/tax-code,
//! `finance.accounting` for budget/revenue, `finance.advanced` for
//! lease/loan) and the serializable unit; this module rechecks the
//! decided facts and never mints authority.
use super::company_money_read::company_currency_scale;
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::native_finance_read_sql::{
    RD_FIN4_CUSTOMER_PARTY, RD_FIN4_REVENUE_CONTRACT_ROW, read_statement,
};
use super::postgres_journal_facts::embedded_currency_rules;
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PartyInput {
    pub kind: String,
    pub code: String,
    pub name: String,
    pub currency: String,
    pub tax_registration: Option<String>,
    pub payment_terms_days: Option<i64>,
    pub credit_limit: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TaxCodeInput {
    pub code: String,
    pub name: String,
    pub rate: String,
    pub recoverable: Option<String>,
    pub effective_from: String,
    pub effective_to: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BudgetInput {
    pub name: String,
    pub fiscal_year: i64,
    pub currency: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LeaseInput {
    pub lease_number: String,
    pub counterparty: String,
    pub currency: String,
    pub commencement_date: String,
    pub end_date: String,
    pub payment: String,
    pub discount_rate: Option<String>,
    pub payment_frequency: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LoanInput {
    pub loan_number: String,
    pub lender: String,
    pub currency: String,
    pub principal: String,
    pub annual_rate: Option<String>,
    pub commencement_date: String,
    pub maturity_date: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RevenueContractInput {
    pub customer_id: String,
    pub contract_number: String,
    pub currency: String,
    pub transaction_price: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RevenueObligationInput {
    pub contract_id: String,
    pub description: String,
    pub allocated: String,
    pub recognition_method: String,
    pub start_date: String,
    pub end_date: Option<String>,
    pub revenue_account_id: String,
    pub deferred_account_id: String,
}

/// Party create result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PartyResult {
    pub id: String,
    pub kind: String,
    pub code: String,
    pub name: String,
    pub currency: String,
    #[serde(
        rename = "taxRegistration",
        skip_serializing_if = "Option::is_none",
        default
    )]
    pub tax_registration: Option<String>,
    #[serde(rename = "paymentTermsDays")]
    pub payment_terms_days: i64,
    #[serde(rename = "creditLimit")]
    pub credit_limit: String,
    #[serde(rename = "creditLimitMinor")]
    pub credit_limit_minor: i64,
}

/// Tax-code create result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct TaxCodeResult {
    pub id: String,
    pub code: String,
    pub name: String,
    pub rate: String,
    pub recoverable: String,
    #[serde(rename = "effectiveFrom")]
    pub effective_from: String,
    #[serde(
        rename = "effectiveTo",
        skip_serializing_if = "Option::is_none",
        default
    )]
    pub effective_to: Option<String>,
    #[serde(rename = "rateMicros")]
    pub rate_micros: i64,
    #[serde(rename = "recoverableMicros")]
    pub recoverable_micros: i64,
}

/// Budget create result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct BudgetResult {
    pub id: String,
    pub name: String,
    pub fiscal_year: i64,
    pub currency: String,
    pub status: String,
}

/// Lease create result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct LeaseResult {
    pub id: String,
    pub status: String,
    pub payment: String,
}

/// Loan create result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct LoanResult {
    pub id: String,
    pub status: String,
    pub principal: String,
}

/// Revenue-contract create result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct RevenueContractResult {
    pub id: String,
    pub status: String,
    #[serde(rename = "transactionPrice")]
    pub transaction_price: String,
}

/// Revenue-obligation create result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct RevenueObligationResult {
    pub id: String,
    pub status: String,
    pub allocated: String,
}

/// The decided Finance actor (organization ids only).
#[derive(Clone, Debug)]
pub struct ConfigurationCommandActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub authority: Option<Value>,
    pub iam: Option<Value>,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Facts composition already proved for the operation's capability.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ConfigurationCommandFacts {
    pub has_write_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_CONFIGURATION_COMMAND_UNAVAILABLE",
        "The configuration command is unavailable.",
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

/// Snapshot lock for the configuration tables.
pub async fn lock_finance_configuration_command_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_parties,finance_tax_codes,finance_budgets,finance_leases,\
         finance_loans,finance_revenue_contracts,finance_revenue_obligations IN SHARE MODE",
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

#[allow(dead_code)]
fn optional_string(value: &Option<String>) -> String {
    value
        .as_deref()
        .map_or_else(|| "null".to_owned(), json_string)
}

fn fingerprint(
    actor: &ConfigurationCommandActor,
    operation: &str,
    record_id: &str,
    input_json: &str,
) -> String {
    let authority = actor
        .authority
        .as_ref()
        .map_or_else(String::new, |value| format!(",\"authority\":{value}"));
    let branch = actor
        .branch_id
        .as_deref()
        .map_or_else(|| "null".to_owned(), json_string);
    let department = actor
        .department_id
        .as_deref()
        .map_or_else(|| "null".to_owned(), json_string);
    sha256_hex(&format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":{}{},\"company\":{},\"branch\":{},\"department\":{},\"operation\":{},\"recordId\":{},\"input\":{}}}",
        json_string(&actor.user_id),
        json_string(&actor.assignment_id),
        json_string(&actor.role),
        authority,
        json_string(&actor.company_id),
        branch,
        department,
        json_string(operation),
        json_string(record_id),
        input_json,
    ))
}

fn authority_value(actor: &ConfigurationCommandActor) -> Value {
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

fn actor_coherent(actor: &ConfigurationCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

fn authorize(facts: &ConfigurationCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    if !facts.has_write_permission {
        return Err(permission_required());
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

async fn json_exists(c: &mut PgConnection, kind: &str, binds: &[&str]) -> Result<bool, Error> {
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
    let rows = statement
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    Ok(!rows.is_empty())
}

/// Retained `requireFinanceMoneyScale`: ISO catalogue scale (or the
/// Company configured scale when the catalogue leaves it open) must be 2.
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

async fn new_uuid(c: &mut PgConnection) -> Result<String, Error> {
    sqlx::query_scalar::<_, String>("SELECT gen_random_uuid()::text")
        .fetch_one(&mut *c)
        .await
        .map_err(|_| unavailable())
}

struct CommitRequest<'a, T> {
    actor: &'a ConfigurationCommandActor,
    kind: &'a str,
    values: Vec<Value>,
    key: &'a CommandKey,
    now: i64,
    operation: &'a str,
    request_hash: &'a str,
    result: &'a T,
}

async fn commit<T>(c: &mut PgConnection, request: CommitRequest<'_, T>) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let CommitRequest {
        actor,
        kind,
        values,
        key,
        now,
        operation,
        request_hash,
        result,
    } = request;
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let expected = serde_json::to_value(result).map_err(|_| unavailable())?;
    let mut repository = PgFinanceOwnerWriteRepository::new(&mut *c, company);
    {
        let envelope = repository.envelope_mut();
        envelope.operation = Some(operation.to_owned());
        envelope.record_id = Some(key.as_str().to_owned());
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

fn len_range(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&utf16_len(value))
}

fn upper_currency(value: &str) -> Option<String> {
    (utf16_len(value) == 3).then(|| value.to_uppercase())
}

fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

/// Mirror `partySchema` (currency uppercased, terms/credit defaults).
pub fn validate_party_input(input: &PartyInput) -> Result<PartyResult, BusinessError> {
    let currency = upper_currency(&input.currency);
    let terms = input.payment_terms_days.unwrap_or(30);
    let credit_limit = input.credit_limit.clone().unwrap_or_else(|| "0".to_owned());
    if !matches!(input.kind.as_str(), "customer" | "supplier" | "employee")
        || !len_range(&input.code, 1, 64)
        || !len_range(&input.name, 1, 200)
        || currency.is_none()
        || input
            .tax_registration
            .as_ref()
            .is_some_and(|value| !len_range(value, 0, 100))
        || !(0..=365).contains(&terms)
        || !valid_money(&credit_limit)
    {
        return Err(validation("Invalid party."));
    }
    Ok(PartyResult {
        id: String::new(),
        kind: input.kind.clone(),
        code: input.code.clone(),
        name: input.name.clone(),
        currency: currency.unwrap(),
        tax_registration: input.tax_registration.clone(),
        payment_terms_days: terms,
        credit_limit,
        credit_limit_minor: 0,
    })
}

fn party_input_json(prepared: &PartyResult) -> String {
    let mut out = format!(
        "{{\"kind\":{},\"code\":{},\"name\":{},\"currency\":{}",
        json_string(&prepared.kind),
        json_string(&prepared.code),
        json_string(&prepared.name),
        json_string(&prepared.currency),
    );
    if let Some(tax) = &prepared.tax_registration {
        out.push_str(&format!(",\"taxRegistration\":{}", json_string(tax)));
    }
    out.push_str(&format!(
        ",\"paymentTermsDays\":{},\"creditLimit\":{}}}",
        prepared.payment_terms_days,
        json_string(&prepared.credit_limit),
    ));
    out
}

/// Mirror `taxCodeSchema` (recoverable default `1`).
pub fn validate_tax_code_input(input: &TaxCodeInput) -> Result<TaxCodeResult, BusinessError> {
    let recoverable = input.recoverable.clone().unwrap_or_else(|| "1".to_owned());
    if !len_range(&input.code, 1, 40)
        || !len_range(&input.name, 1, 160)
        || !valid_date(&input.effective_from)
        || input
            .effective_to
            .as_ref()
            .is_some_and(|value| !valid_date(value))
    {
        return Err(validation("Invalid tax code."));
    }
    Ok(TaxCodeResult {
        id: String::new(),
        code: input.code.clone(),
        name: input.name.clone(),
        rate: input.rate.clone(),
        recoverable,
        effective_from: input.effective_from.clone(),
        effective_to: input.effective_to.clone(),
        rate_micros: 0,
        recoverable_micros: 0,
    })
}

fn tax_code_input_json(prepared: &TaxCodeResult) -> String {
    let mut out = format!(
        "{{\"code\":{},\"name\":{},\"rate\":{},\"recoverable\":{},\"effectiveFrom\":{}",
        json_string(&prepared.code),
        json_string(&prepared.name),
        json_string(&prepared.rate),
        json_string(&prepared.recoverable),
        json_string(&prepared.effective_from),
    );
    if let Some(to) = &prepared.effective_to {
        out.push_str(&format!(",\"effectiveTo\":{}", json_string(to)));
    }
    out.push('}');
    out
}

/// Mirror `budgetSchema`.
pub fn validate_budget_input(input: &BudgetInput) -> Result<BudgetResult, BusinessError> {
    let currency = upper_currency(&input.currency);
    if !len_range(&input.name, 1, 160)
        || !(2000..=2200).contains(&input.fiscal_year)
        || currency.is_none()
    {
        return Err(validation("Invalid budget."));
    }
    Ok(BudgetResult {
        id: String::new(),
        name: input.name.clone(),
        fiscal_year: input.fiscal_year,
        currency: currency.unwrap(),
        status: "draft".to_owned(),
    })
}

fn budget_input_json(prepared: &BudgetResult) -> String {
    format!(
        "{{\"name\":{},\"fiscalYear\":{},\"currency\":{}}}",
        json_string(&prepared.name),
        prepared.fiscal_year,
        json_string(&prepared.currency),
    )
}

/// Mirror `leaseSchema` (discount `0`, frequency `monthly` defaults).
pub fn validate_lease_input(input: &LeaseInput) -> Result<LeaseResult, BusinessError> {
    let currency = upper_currency(&input.currency);
    if !len_range(&input.lease_number, 1, 64)
        || !len_range(&input.counterparty, 1, 200)
        || currency.is_none()
        || !valid_date(&input.commencement_date)
        || !valid_date(&input.end_date)
        || !valid_money(&input.payment)
    {
        return Err(validation("Invalid lease."));
    }
    Ok(LeaseResult {
        id: String::new(),
        status: "draft".to_owned(),
        payment: input.payment.clone(),
    })
}

fn lease_input_json(input: &LeaseInput, currency: &str) -> String {
    format!(
        "{{\"leaseNumber\":{},\"counterparty\":{},\"currency\":{},\"commencementDate\":{},\"endDate\":{},\"payment\":{},\"discountRate\":{},\"paymentFrequency\":{}}}",
        json_string(&input.lease_number),
        json_string(&input.counterparty),
        json_string(currency),
        json_string(&input.commencement_date),
        json_string(&input.end_date),
        json_string(&input.payment),
        json_string(input.discount_rate.as_deref().unwrap_or("0")),
        json_string(input.payment_frequency.as_deref().unwrap_or("monthly")),
    )
}

/// Mirror `loanSchema` (annual rate default `0`).
pub fn validate_loan_input(input: &LoanInput) -> Result<LoanResult, BusinessError> {
    let currency = upper_currency(&input.currency);
    if !len_range(&input.loan_number, 1, 64)
        || !len_range(&input.lender, 1, 200)
        || currency.is_none()
        || !valid_money(&input.principal)
        || !valid_date(&input.commencement_date)
        || !valid_date(&input.maturity_date)
    {
        return Err(validation("Invalid loan."));
    }
    Ok(LoanResult {
        id: String::new(),
        status: "draft".to_owned(),
        principal: input.principal.clone(),
    })
}

fn loan_input_json(input: &LoanInput, currency: &str) -> String {
    format!(
        "{{\"loanNumber\":{},\"lender\":{},\"currency\":{},\"principal\":{},\"annualRate\":{},\"commencementDate\":{},\"maturityDate\":{}}}",
        json_string(&input.loan_number),
        json_string(&input.lender),
        json_string(currency),
        json_string(&input.principal),
        json_string(input.annual_rate.as_deref().unwrap_or("0")),
        json_string(&input.commencement_date),
        json_string(&input.maturity_date),
    )
}

/// Mirror `revenueContractSchema`.
pub fn validate_revenue_contract_input(
    input: &RevenueContractInput,
) -> Result<RevenueContractResult, BusinessError> {
    let currency = upper_currency(&input.currency);
    if !len_range(&input.contract_number, 1, 64)
        || currency.is_none()
        || !valid_money(&input.transaction_price)
    {
        return Err(validation("Invalid revenue contract."));
    }
    Ok(RevenueContractResult {
        id: String::new(),
        status: "draft".to_owned(),
        transaction_price: input.transaction_price.clone(),
    })
}

fn revenue_contract_input_json(input: &RevenueContractInput, currency: &str) -> String {
    format!(
        "{{\"customerId\":{},\"contractNumber\":{},\"currency\":{},\"transactionPrice\":{}}}",
        json_string(&input.customer_id),
        json_string(&input.contract_number),
        json_string(currency),
        json_string(&input.transaction_price),
    )
}

/// Mirror `revenueObligationSchema`.
pub fn validate_revenue_obligation_input(
    input: &RevenueObligationInput,
) -> Result<RevenueObligationResult, BusinessError> {
    if !len_range(&input.description, 1, 200)
        || !valid_money(&input.allocated)
        || !matches!(
            input.recognition_method.as_str(),
            "point_in_time" | "over_time" | "milestone"
        )
        || !valid_date(&input.start_date)
        || input
            .end_date
            .as_ref()
            .is_some_and(|value| !valid_date(value))
    {
        return Err(validation("Invalid revenue obligation."));
    }
    Ok(RevenueObligationResult {
        id: String::new(),
        status: "pending".to_owned(),
        allocated: input.allocated.clone(),
    })
}

fn revenue_obligation_input_json(input: &RevenueObligationInput) -> String {
    let mut out = format!(
        "{{\"contractId\":{},\"description\":{},\"allocated\":{},\"recognitionMethod\":{},\"startDate\":{}",
        json_string(&input.contract_id),
        json_string(&input.description),
        json_string(&input.allocated),
        json_string(&input.recognition_method),
        json_string(&input.start_date),
    );
    if let Some(end) = &input.end_date {
        out.push_str(&format!(",\"endDate\":{}", json_string(end)));
    }
    out.push_str(&format!(
        ",\"revenueAccountId\":{},\"deferredAccountId\":{}}}",
        json_string(&input.revenue_account_id),
        json_string(&input.deferred_account_id),
    ));
    out
}

/// Create a party. Retained order: purchase (configuration) + write,
/// schema, replay, money scale, commit.
pub async fn create_party(
    c: &mut PgConnection,
    actor: &ConfigurationCommandActor,
    facts: &ConfigurationCommandFacts,
    command: &CommandKey,
    input: &PartyInput,
    now: i64,
) -> Result<PartyResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize(facts)?;
    let mut prepared = validate_party_input(input).map_err(Error::from)?;
    let request_hash = fingerprint(
        actor,
        "finance.party.create",
        command.as_str(),
        &party_input_json(&prepared),
    );
    if let Some(previous) =
        replay::<PartyResult>(c, command, "finance.party.create", &request_hash).await?
    {
        return Ok(previous);
    }
    require_money_scale(c, &actor.company_id, &prepared.currency).await?;
    let party_id = format!("party-{}", new_uuid(c).await?);
    let credit_minor = decimal_to_minor(&prepared.credit_limit, 2)?;
    prepared.id = party_id.clone();
    prepared.credit_limit_minor = credit_minor;
    commit(
        c,
        CommitRequest {
            actor,
            kind: "finance_stmt_5",
            values: vec![
                json!(party_id),
                json!(actor.company_id),
                json!(prepared.kind),
                json!(prepared.code),
                json!(prepared.name),
                json!(prepared.currency),
                json!(prepared.tax_registration),
                json!(prepared.payment_terms_days),
                json!(credit_minor),
                json!(now),
                json!(now),
            ],
            key: command,
            now,
            operation: "finance.party.create",
            request_hash: &request_hash,
            result: &prepared,
        },
    )
    .await
}

/// Create a tax code. Retained order: purchase (configuration) +
/// write, schema, replay, rate micros validation, commit.
pub async fn create_tax_code(
    c: &mut PgConnection,
    actor: &ConfigurationCommandActor,
    facts: &ConfigurationCommandFacts,
    command: &CommandKey,
    input: &TaxCodeInput,
) -> Result<TaxCodeResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize(facts)?;
    let mut prepared = validate_tax_code_input(input).map_err(Error::from)?;
    let request_hash = fingerprint(
        actor,
        "finance.taxCode.create",
        command.as_str(),
        &tax_code_input_json(&prepared),
    );
    if let Some(previous) =
        replay::<TaxCodeResult>(c, command, "finance.taxCode.create", &request_hash).await?
    {
        return Ok(previous);
    }
    let rate_micros = decimal_to_minor(&prepared.rate, 6)?;
    let recoverable_micros = decimal_to_minor(&prepared.recoverable, 6)?;
    if rate_micros < 0 || !(0..=1_000_000).contains(&recoverable_micros) {
        return Err(invalid(
            "INVALID_TAX_RATE",
            "Tax rates must be non-negative and recoverable share at most 1.",
        ));
    }
    let tax_code_id = format!("tax-code-{}", new_uuid(c).await?);
    prepared.id = tax_code_id.clone();
    prepared.rate_micros = rate_micros;
    prepared.recoverable_micros = recoverable_micros;
    commit(
        c,
        CommitRequest {
            actor,
            kind: "finance_stmt_6",
            values: vec![
                json!(tax_code_id),
                json!(actor.company_id),
                json!(prepared.code),
                json!(prepared.name),
                json!(rate_micros),
                json!(recoverable_micros),
                json!(prepared.effective_from),
                json!(prepared.effective_to),
                json!("active"),
            ],
            key: command,
            now: 0,
            operation: "finance.taxCode.create",
            request_hash: &request_hash,
            result: &prepared,
        },
    )
    .await
}

/// Create a budget.
pub async fn create_budget(
    c: &mut PgConnection,
    actor: &ConfigurationCommandActor,
    facts: &ConfigurationCommandFacts,
    command: &CommandKey,
    input: &BudgetInput,
    now: i64,
) -> Result<BudgetResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize(facts)?;
    let mut prepared = validate_budget_input(input).map_err(Error::from)?;
    let request_hash = fingerprint(
        actor,
        "finance.budget.create",
        command.as_str(),
        &budget_input_json(&prepared),
    );
    if let Some(previous) =
        replay::<BudgetResult>(c, command, "finance.budget.create", &request_hash).await?
    {
        return Ok(previous);
    }
    let budget_id = format!("budget-{}", new_uuid(c).await?);
    prepared.id = budget_id.clone();
    commit(
        c,
        CommitRequest {
            actor,
            kind: "finance_stmt_7",
            values: vec![
                json!(budget_id),
                json!(actor.company_id),
                json!(prepared.name),
                json!(prepared.fiscal_year),
                json!(prepared.currency),
                json!(actor.user_id),
                json!(now),
                json!(now),
            ],
            key: command,
            now,
            operation: "finance.budget.create",
            request_hash: &request_hash,
            result: &prepared,
        },
    )
    .await
}

/// Create a lease. Retained order: purchase (advanced) + write, schema,
/// replay, term check, money scale, commit.
pub async fn create_lease(
    c: &mut PgConnection,
    actor: &ConfigurationCommandActor,
    facts: &ConfigurationCommandFacts,
    command: &CommandKey,
    input: &LeaseInput,
    now: i64,
) -> Result<LeaseResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize(facts)?;
    let mut prepared = validate_lease_input(input).map_err(Error::from)?;
    let currency = upper_currency(&input.currency).unwrap_or_default();
    let request_hash = fingerprint(
        actor,
        "finance.lease.create",
        command.as_str(),
        &lease_input_json(input, &currency),
    );
    if let Some(previous) =
        replay::<LeaseResult>(c, command, "finance.lease.create", &request_hash).await?
    {
        return Ok(previous);
    }
    if input.end_date <= input.commencement_date {
        return Err(invalid(
            "INVALID_LEASE_TERM",
            "Lease end date must follow commencement.",
        ));
    }
    require_money_scale(c, &actor.company_id, &currency).await?;
    let lease_id = format!("lease-{}", new_uuid(c).await?);
    let payment_minor = decimal_to_minor(&input.payment, 2)?;
    let discount_micros = decimal_to_minor(input.discount_rate.as_deref().unwrap_or("0"), 6)?;
    prepared.id = lease_id.clone();
    commit(
        c,
        CommitRequest {
            actor,
            kind: "finance_stmt_8",
            values: vec![
                json!(lease_id),
                json!(actor.company_id),
                json!(input.lease_number),
                json!(input.counterparty),
                json!(currency),
                json!(input.commencement_date),
                json!(input.end_date),
                json!(input.payment_frequency.as_deref().unwrap_or("monthly")),
                json!(payment_minor),
                json!(discount_micros),
                json!(actor.user_id),
                json!(now),
                json!(now),
            ],
            key: command,
            now,
            operation: "finance.lease.create",
            request_hash: &request_hash,
            result: &prepared,
        },
    )
    .await
}

/// Create a loan. Retained order: purchase (advanced) + write, schema,
/// replay, term check, money scale, commit.
pub async fn create_loan(
    c: &mut PgConnection,
    actor: &ConfigurationCommandActor,
    facts: &ConfigurationCommandFacts,
    command: &CommandKey,
    input: &LoanInput,
    now: i64,
) -> Result<LoanResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize(facts)?;
    let mut prepared = validate_loan_input(input).map_err(Error::from)?;
    let currency = upper_currency(&input.currency).unwrap_or_default();
    let request_hash = fingerprint(
        actor,
        "finance.loan.create",
        command.as_str(),
        &loan_input_json(input, &currency),
    );
    if let Some(previous) =
        replay::<LoanResult>(c, command, "finance.loan.create", &request_hash).await?
    {
        return Ok(previous);
    }
    if input.maturity_date <= input.commencement_date {
        return Err(invalid(
            "INVALID_LOAN_TERM",
            "Loan maturity must follow commencement.",
        ));
    }
    require_money_scale(c, &actor.company_id, &currency).await?;
    let loan_id = format!("loan-{}", new_uuid(c).await?);
    let principal_minor = decimal_to_minor(&input.principal, 2)?;
    let annual_micros = decimal_to_minor(input.annual_rate.as_deref().unwrap_or("0"), 6)?;
    prepared.id = loan_id.clone();
    commit(
        c,
        CommitRequest {
            actor,
            kind: "finance_stmt_9",
            values: vec![
                json!(loan_id),
                json!(actor.company_id),
                json!(input.loan_number),
                json!(input.lender),
                json!(currency),
                json!(principal_minor),
                json!(annual_micros),
                json!(input.commencement_date),
                json!(input.maturity_date),
                json!(principal_minor),
                json!(actor.user_id),
                json!(now),
                json!(now),
            ],
            key: command,
            now,
            operation: "finance.loan.create",
            request_hash: &request_hash,
            result: &prepared,
        },
    )
    .await
}

/// Create a revenue contract. Retained order: purchase + write, schema,
/// replay, customer proof, money scale, commit.
pub async fn create_revenue_contract(
    c: &mut PgConnection,
    actor: &ConfigurationCommandActor,
    facts: &ConfigurationCommandFacts,
    command: &CommandKey,
    input: &RevenueContractInput,
    now: i64,
) -> Result<RevenueContractResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize(facts)?;
    let mut prepared = validate_revenue_contract_input(input).map_err(Error::from)?;
    let currency = upper_currency(&input.currency).unwrap_or_default();
    let request_hash = fingerprint(
        actor,
        "finance.revenueContract.create",
        command.as_str(),
        &revenue_contract_input_json(input, &currency),
    );
    if let Some(previous) =
        replay::<RevenueContractResult>(c, command, "finance.revenueContract.create", &request_hash)
            .await?
    {
        return Ok(previous);
    }
    if !json_exists(
        c,
        RD_FIN4_CUSTOMER_PARTY,
        &[&input.customer_id, &actor.company_id],
    )
    .await?
    {
        return Err(not_found(
            "REVENUE_CUSTOMER_NOT_FOUND",
            "Choose a Company customer for this revenue contract.",
        ));
    }
    require_money_scale(c, &actor.company_id, &currency).await?;
    let contract_id = format!("revenue-contract-{}", new_uuid(c).await?);
    let price_minor = decimal_to_minor(&input.transaction_price, 2)?;
    prepared.id = contract_id.clone();
    commit(
        c,
        CommitRequest {
            actor,
            kind: "finance_stmt_10",
            values: vec![
                json!(contract_id),
                json!(actor.company_id),
                json!(input.customer_id),
                json!(input.contract_number),
                json!(currency),
                json!(price_minor),
                json!(actor.user_id),
                json!(now),
                json!(now),
            ],
            key: command,
            now,
            operation: "finance.revenueContract.create",
            request_hash: &request_hash,
            result: &prepared,
        },
    )
    .await
}

/// Create a revenue obligation. Retained order: purchase + write,
/// schema, replay, contract proof, commit.
pub async fn create_revenue_obligation(
    c: &mut PgConnection,
    actor: &ConfigurationCommandActor,
    facts: &ConfigurationCommandFacts,
    command: &CommandKey,
    input: &RevenueObligationInput,
) -> Result<RevenueObligationResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize(facts)?;
    let mut prepared = validate_revenue_obligation_input(input).map_err(Error::from)?;
    let request_hash = fingerprint(
        actor,
        "finance.revenueObligation.create",
        command.as_str(),
        &revenue_obligation_input_json(input),
    );
    if let Some(previous) = replay::<RevenueObligationResult>(
        c,
        command,
        "finance.revenueObligation.create",
        &request_hash,
    )
    .await?
    {
        return Ok(previous);
    }
    if !json_exists(
        c,
        RD_FIN4_REVENUE_CONTRACT_ROW,
        &[&input.contract_id, &actor.company_id],
    )
    .await?
    {
        return Err(not_found(
            "REVENUE_CONTRACT_NOT_FOUND",
            "Choose a Company revenue contract for this obligation.",
        ));
    }
    let obligation_id = format!("revenue-obligation-{}", new_uuid(c).await?);
    let allocated_minor = decimal_to_minor(&input.allocated, 2)?;
    prepared.id = obligation_id.clone();
    commit(
        c,
        CommitRequest {
            actor,
            kind: "finance_stmt_11",
            values: vec![
                json!(obligation_id),
                json!(input.contract_id),
                json!(input.description),
                json!(allocated_minor),
                json!(input.recognition_method),
                json!(input.start_date),
                json!(input.end_date),
                json!(input.revenue_account_id),
                json!(input.deferred_account_id),
            ],
            key: command,
            now: 0,
            operation: "finance.revenueObligation.create",
            request_hash: &request_hash,
            result: &prepared,
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn party_schema_mirror_defaults_terms_and_credit() {
        let prepared = validate_party_input(&PartyInput {
            kind: "customer".to_owned(),
            code: "C-1".to_owned(),
            name: "Acme".to_owned(),
            currency: "thb".to_owned(),
            tax_registration: None,
            payment_terms_days: None,
            credit_limit: None,
        })
        .unwrap();
        assert_eq!(prepared.currency, "THB");
        assert_eq!(prepared.payment_terms_days, 30);
        assert_eq!(prepared.credit_limit, "0");
        assert_eq!(
            party_input_json(&prepared),
            "{\"kind\":\"customer\",\"code\":\"C-1\",\"name\":\"Acme\",\"currency\":\"THB\",\"paymentTermsDays\":30,\"creditLimit\":\"0\"}"
        );
    }

    #[test]
    fn tax_code_defaults_recoverable_and_validates_bounds() {
        let prepared = validate_tax_code_input(&TaxCodeInput {
            code: "VAT7".to_owned(),
            name: "VAT 7%".to_owned(),
            rate: "0.07".to_owned(),
            recoverable: None,
            effective_from: "2025-01-01".to_owned(),
            effective_to: None,
        })
        .unwrap();
        assert_eq!(prepared.recoverable, "1");
        assert_eq!(decimal_to_minor("0.07", 6).unwrap(), 70_000);
        assert!(decimal_to_minor("0.07", 2).is_ok());
        assert!(decimal_to_minor("1.234", 2).is_err());
    }
}

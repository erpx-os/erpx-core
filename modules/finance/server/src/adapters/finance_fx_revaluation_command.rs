//! Native Finance period-end FX revaluation commands.
//!
//! Owner successors of the retained TS chain
//! `application/fx-revaluation.ts` (`prepareFxRevaluation` /
//! `decideFxRevaluation` over `adapters/finance.ts` `fxService`)
//! for `POST .../finance/fx-revaluations` (201) and
//! `POST .../finance/fx-revaluations/{id}/approve|reject` (200).
//! The reads execute the registered plans
//! `finance_rd_fin_open_period`,
//! `finance_rd_fin4_active_chart_row`,
//! `finance_rd_fin5_fx_exposure_rows`,
//! `finance_rd_adjustment_accounts`,
//! `finance_rd_fin3_fx_run_period` and
//! `finance_rd_fin3_period_by_id` verbatim on the caller's
//! serializable unit. FX math (`fxMicros` / `convertAtFx`) is
//! ported from `domain/finance-policy.ts`; the approval journal
//! reuses the landed C5c posted-journal insert
//! (`insert_posted_journal` in
//! `finance_billing_correction_command`).
//!
//! Write shape: every write executes with typed binds on the
//! caller's unit using the exact admitted statement SQL
//! (`finance_stmt_45` run insert, `finance_stmt_46` line
//! inserts, `finance_stmt_47` reject update,
//! `finance_stmt_48` invoice base adjustments,
//! `finance_stmt_49` approve update;
//! `adapters/finance_owner_write.rs`), the retained guard
//! conditions rechecked through `guard_statement` before the
//! writes (landed D3 shape: the serializable unit plus the
//! SHARE lock makes the recheck equivalent to the TS commit
//! steps), decision evidence through the landed C5c insert,
//! and each workflow receipt envelope committed through the
//! admitted `finance_command_receipt` kind with the retained
//! TS `nativeFinanceCommit` values
//! `[operation, recordId, version, userId, now, command, receipt, key]`
//! (landed C2/C3 shape). Prepare record ids are fresh UUIDs
//! (`fx-revaluation-{uuid}`, TS `ports.id()`), exactly like the
//! TS `commitPreparation` step. The source hash is the TS
//! `hash` input byte-for-byte (`SHA-256` over
//! `JSON.stringify({chartId, periodId, periodEnd, exposures})`)
//! so TS-prepared runs recompute identically; cross-cutover
//! parity is probed before pinning (REPORT W-FX1).
//! Composition owns the session, the `finance.write` /
//! `finance.approve` permissions, the `finance.close` purchase
//! decisions (explicit capability in the TS wrappers,
//! settle-existing for both operations) and the serializable
//! unit; this module rechecks the decided facts, the Company
//! (no branch/department) scope and the retained guard
//! conditions through its row reads.
use super::finance_billing_correction_command::{
    JournalLineDraft, decision_evidence_insert, fresh_id, insert_posted_journal, sha256_hex,
};
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use crate::domain::money::{decimal_to_units, js_trim, units_to_decimal};
use erpx_platform_runtime_server::public::postgres::{
    PersistenceError, PgTransactionError,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use num_bigint::BigInt;
use num_traits::{Signed, ToPrimitive, Zero};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) type Error = PgTransactionError<BusinessError>;

const RECEIPT_KIND: &str = "finance_command_receipt";
const PREPARE_OPERATION: &str = "finance.fx-revaluation.prepare";
const APPROVE_OPERATION: &str = "finance.fx-revaluation.approve";
const REJECT_OPERATION: &str = "finance.fx-revaluation.reject";

/// Organization-id actor for the owner fingerprint and the
/// independent-approver rule. Carries no session proof.
#[derive(Clone, Debug)]
pub struct FinanceFxRevaluationCommandActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub authority: Option<Value>,
    pub iam: Option<Value>,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub person_user_ids: Vec<String>,
}

/// Facts composition already proved: the `finance.read` /
/// `finance.write` / `finance.approve` grants and the purchase
/// decision (`withFinancePurchasedCommand`, explicit
/// `finance.close`, settle-existing). When package enforcement
/// is disabled the purchase fact is ignored, exactly like the
/// TS boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinanceFxRevaluationCommandFacts {
    pub has_read_permission: bool,
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// One closing-rate row (`prepareFxRevaluationSchema`,
/// `domain/finance.ts:51`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FxRateInput {
    pub currency: String,
    pub rate: String,
}

/// Prepare wire input (`prepareFxRevaluationSchema`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FxRevaluationPrepareInput {
    pub chart_id: String,
    pub period_id: String,
    pub entry_date: String,
    pub rates: Vec<FxRateInput>,
    pub gain_account_id: String,
    pub loss_account_id: String,
    pub proof: String,
}

/// Decide wire input (`decideFxRevaluationSchema`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FxRevaluationDecisionInput {
    #[serde(deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_u64")]
    pub expected_version: u64,
    pub proof: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedFxRevaluationResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub source_hash: String,
    pub lines: i64,
    pub net_adjustment: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PostedFxRevaluationResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub journal_id: Option<String>,
    pub gain: String,
    pub loss: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RejectedFxRevaluationResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_FX_REVALUATION_COMMAND_UNAVAILABLE",
        "The fx revaluation command is unavailable.",
    )
    .into()
}

fn invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::invalid(code, message).into()
}

fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

fn rule(status: u16, code: &'static str, message: &'static str) -> Error {
    let kind = if status == 403 {
        FailureKind::Forbidden
    } else if status == 404 {
        FailureKind::NotFound
    } else if status == 409 {
        FailureKind::Conflict
    } else {
        FailureKind::InvalidInput
    };
    BusinessError::new(kind, code, message).into()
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

/// Snapshot lock for every table these commands read or write.
pub async fn lock_finance_fx_revaluation_command_sources(
    c: &mut PgConnection,
) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_fx_revaluation_runs,finance_fx_revaluation_lines,finance_invoices,finance_charts,finance_periods,finance_accounts,finance_journals,finance_journal_lines,decision_evidence IN SHARE MODE",
    )
    .execute(c)
    .await?;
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

fn trimmed_in_range(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = js_trim(value);
    (min..=max).contains(&utf16_len(trimmed)).then(|| trimmed.to_owned())
}

fn check_positive_u64(value: u64) -> Result<i64, Error> {
    i64::try_from(value)
        .ok()
        .filter(|version| *version >= 1)
        .ok_or_else(|| invalid("VALIDATION_FAILED", "Review the fx revaluation decision."))
}

/// Mirror `prepareFxRevaluationSchema` structural bounds.
/// Currency transform (length 3, upper-case) and `rate`
/// validation run in `fx_micros`, exactly like the TS schema
/// (which leaves `rate` an unvalidated string) plus the
/// `fxMicros` gate in the application. Returns the trimmed
/// proof and the upper-cased rate currencies in input order.
pub fn validate_prepare_input(input: &FxRevaluationPrepareInput) -> Result<String, Error> {
    let fail = || invalid("VALIDATION_FAILED", "Review the fx revaluation details.");
    if utf16_len(&input.chart_id) < 1
        || utf16_len(&input.period_id) < 1
        || utf16_len(&input.gain_account_id) < 1
        || utf16_len(&input.loss_account_id) < 1
        || !valid_date(&input.entry_date)
        || input.rates.is_empty()
        || input.rates.len() > 50
    {
        return Err(fail());
    }
    for row in &input.rates {
        if row.currency.encode_utf16().count() != 3 {
            return Err(fail());
        }
    }
    trimmed_in_range(&input.proof, 3, 2000).ok_or_else(fail)
}

/// Mirror `decideFxRevaluationSchema` (`expectedVersion`
/// positive int, `proof` trimmed 3..2000). Returns the trimmed
/// proof.
pub fn validate_decision_input(input: &FxRevaluationDecisionInput) -> Result<String, Error> {
    check_positive_u64(input.expected_version)?;
    trimmed_in_range(&input.proof, 3, 2000)
        .ok_or_else(|| invalid("VALIDATION_FAILED", "Review the fx revaluation decision."))
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn optional_string(value: &Option<String>) -> String {
    value.as_ref().map_or_else(|| "null".to_owned(), |text| json_string(text))
}

/// TS `fingerprint` shape (landed C2/C3): `authority`/`iam`
/// unset in this slice, so a TS-minted key replayed on Rust
/// fails closed 409 (REPORT W-FX3).
fn fingerprint(
    actor: &FinanceFxRevaluationCommandActor,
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

fn authority_value(actor: &FinanceFxRevaluationCommandActor) -> Value {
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

fn authorize_purchase(facts: &FinanceFxRevaluationCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    Ok(())
}

fn authorize_write(facts: &FinanceFxRevaluationCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    Ok(())
}

/// TS decide: `authorize(finance.approve)` plus
/// `requireFinanceRole(actor, true)` (`finance.read` and
/// `finance.approve`).
fn authorize_decide(facts: &FinanceFxRevaluationCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_approve_permission || !facts.has_read_permission {
        return Err(permission_required());
    }
    Ok(())
}

fn require_company_scope(
    actor: &FinanceFxRevaluationCommandActor,
    message: &'static str,
) -> Result<(), Error> {
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(rule(403, "COMPANY_FINANCE_REQUIRED", message));
    }
    Ok(())
}

fn same_person(actor: &FinanceFxRevaluationCommandActor, prepared_by: &str) -> bool {
    actor.user_id == prepared_by
        || actor
            .person_user_ids
            .iter()
            .any(|linked| linked == prepared_by)
}

fn actor_coherent(actor: &FinanceFxRevaluationCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

struct ReceiptRow {
    operation: String,
    request_hash: String,
    record_id: String,
    result_json: String,
}

async fn read_receipt(
    c: &mut PgConnection,
    command: &CommandKey,
) -> Result<Option<ReceiptRow>, Error> {
    let saved = sqlx::query(
        "SELECT operation,request_hash,record_id,result_json FROM command_receipts \
         WHERE command_id=$1 FOR UPDATE",
    )
    .bind(command.as_str())
    .fetch_optional(&mut *c)
    .await?;
    saved
        .map(|row| {
            Ok(ReceiptRow {
                operation: row.try_get("operation")?,
                request_hash: row.try_get("request_hash")?,
                record_id: row.try_get("record_id")?,
                result_json: row
                    .try_get::<Option<String>, _>("result_json")?
                    .ok_or_else(unavailable)?,
            })
        })
        .transpose()
}

/// Prepare replay (TS `priorCommand` port).
async fn replay_stored(
    c: &mut PgConnection,
    actor: &FinanceFxRevaluationCommandActor,
    command: &CommandKey,
    operation: &str,
    input_json: &str,
) -> Result<Option<String>, Error> {
    let Some(receipt) = read_receipt(c, command).await? else {
        return Ok(None);
    };
    let expected = fingerprint(actor, operation, &receipt.record_id, input_json);
    if receipt.operation != operation || receipt.request_hash != expected {
        return Err(idempotency_conflict());
    }
    Ok(Some(receipt.result_json))
}

/// Decide replay (TS `replayCommand` port): binds the run id.
async fn replay_decide(
    c: &mut PgConnection,
    actor: &FinanceFxRevaluationCommandActor,
    command: &CommandKey,
    operation: &str,
    record_id: &str,
    input_json: &str,
) -> Result<Option<String>, Error> {
    let Some(receipt) = read_receipt(c, command).await? else {
        return Ok(None);
    };
    let expected = fingerprint(actor, operation, record_id, input_json);
    if receipt.operation != operation || receipt.request_hash != expected {
        return Err(idempotency_conflict());
    }
    Ok(Some(receipt.result_json))
}

struct ReceiptCommit<'a, T> {
    actor: &'a FinanceFxRevaluationCommandActor,
    operation: &'a str,
    record_id: &'a str,
    version: i64,
    request_hash: &'a str,
    command: &'a CommandKey,
    now: i64,
    result: &'a T,
}

async fn commit_receipt<T>(c: &mut PgConnection, commit: ReceiptCommit<'_, T>) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let ReceiptCommit {
        actor,
        operation,
        record_id,
        version,
        request_hash,
        command,
        now,
        result,
    } = commit;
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
    let values = vec![
        json!(operation),
        json!(record_id),
        json!(version.to_string()),
        json!(actor.user_id),
        json!(now.to_string()),
        json!("command"),
        json!("receipt"),
        json!(command.as_str()),
    ];
    let outcome = execute_command(RECEIPT_KIND, values, command.as_str(), now, &mut repository)
        .await
        .map_err(Error::from)?;
    if outcome.result.as_ref() != Some(&expected) {
        return Err(unavailable());
    }
    Ok(result.clone())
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

async fn plan_sql(kind: &str, binds: usize) -> Result<String, Error> {
    let plan = super::native_finance_read_sql::read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds {
        return Err(unavailable());
    }
    Ok(postgres_sql(plan.sql))
}

/// Recheck one retained guard condition on this unit (landed
/// D3 shape). A false condition aborts the command closed;
/// the raced surface is probed (REPORT W-FX4).
async fn guard_ok(c: &mut PgConnection, kind: &str, binds: Vec<&str>) -> Result<bool, Error> {
    let guard = super::native_finance_read_sql::guard_statement(kind).ok_or_else(unavailable)?;
    if guard.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = format!("SELECT ({})", postgres_sql(guard.condition));
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        query = query.bind(bind);
    }
    let holds: bool = query.fetch_one(&mut *c).await?.try_get(0)?;
    Ok(holds)
}

/// TS `decimalToMinor` error mapping (`finance-policy.ts`):
/// parse failures keep the TS codes (places checked first so
/// the Rust scale message maps to `MONEY_SCALE`; REPORT W-FX5).
fn decimal_minor(value: &str, scale: u8) -> Result<BigInt, Error> {
    decimal_to_units(value, scale).map_err(|cause| {
        let message = cause.0.as_str();
        let code = if message.contains("places") {
            "MONEY_SCALE"
        } else if message.contains("decimal") {
            "INVALID_MONEY"
        } else {
            "MONEY_OVERFLOW"
        };
        invalid(code, Box::leak(message.to_owned().into_boxed_str()))
    })
}

/// TS `fxMicros` port: base currency is 1.0, otherwise the
/// supplied rate at scale 6, bounded to 1..=1e12 micros.
fn fx_micros(currency: &str, base_currency: &str, value: Option<&str>) -> Result<i64, Error> {
    let rate: BigInt = if currency == base_currency {
        BigInt::from(1_000_000)
    } else if value.is_some_and(|text| !text.is_empty()) {
        decimal_minor(value.unwrap_or_default(), 6)?
    } else {
        BigInt::zero()
    };
    let micros = rate.to_i64().filter(|micros| *micros >= 1 && *micros <= 1_000_000_000_000);
    micros.ok_or_else(|| {
        rule(
            422,
            "FX_RATE_REQUIRED",
            Box::leak(
                format!("Provide a positive {base_currency} per {currency} exchange rate.")
                    .into_boxed_str(),
            ),
        )
    })
}

/// TS `convertAtFx` port: half-up (away from zero) division by
/// 1e6 over `BigInt`, safe-integer bound.
fn convert_at_fx(amount: i64, rate: i64) -> Result<i64, Error> {
    let product = BigInt::from(amount) * BigInt::from(rate);
    let negative = product.is_negative();
    let absolute = product.abs();
    let converted = (absolute + BigInt::from(500_000)) / BigInt::from(1_000_000);
    let signed = if negative { -converted } else { converted };
    signed
        .to_i64()
        .ok_or_else(|| invalid("MONEY_OVERFLOW", "The converted amount exceeds supported precision."))
}

fn minor_text(minor: i64) -> Result<String, Error> {
    units_to_decimal(&BigInt::from(minor), 2).map_err(|_| unavailable())
}

/// Canonical prepare fingerprint input (TS parsed input field
/// order; rates upper-cased, proof trimmed).
fn prepare_input_json(input: &FxRevaluationPrepareInput, proof: &str) -> String {
    let mut rates = String::from("[");
    for (index, row) in input.rates.iter().enumerate() {
        if index > 0 {
            rates.push(',');
        }
        rates.push_str(&format!(
            "{{\"currency\":{},\"rate\":{}}}",
            json_string(&row.currency.to_uppercase()),
            json_string(&row.rate),
        ));
    }
    rates.push(']');
    format!(
        "{{\"chartId\":{},\"periodId\":{},\"entryDate\":{},\"rates\":{},\"gainAccountId\":{},\"lossAccountId\":{},\"proof\":{}}}",
        json_string(&input.chart_id),
        json_string(&input.period_id),
        json_string(&input.entry_date),
        rates,
        json_string(&input.gain_account_id),
        json_string(&input.loss_account_id),
        json_string(proof),
    )
}

/// Canonical decide fingerprint / evidence input (TS parsed
/// input field order; proof trimmed).
fn decision_input_json(input: &FxRevaluationDecisionInput, proof: &str) -> String {
    format!(
        "{{\"expectedVersion\":{},\"proof\":{}}}",
        input.expected_version,
        json_string(proof),
    )
}

/// Stored `rates_json` (TS `JSON.stringify(rates)` over
/// `Object.fromEntries` in input order, currencies upper-cased).
fn rates_json(input: &FxRevaluationPrepareInput) -> String {
    let mut out = String::from("{");
    for (index, row) in input.rates.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{}:{}",
            json_string(&row.currency.to_uppercase()),
            json_string(&row.rate),
        ));
    }
    out.push('}');
    out
}

#[derive(Clone, Debug)]
struct FxExposure {
    invoice_id: String,
    kind: String,
    currency: String,
    control_account_id: String,
    transaction_outstanding: i64,
    prior_base: i64,
    revalued_base: i64,
    adjustment: i64,
    rate_micros: i64,
    version: i64,
}

struct FxCalculation {
    base_currency: String,
    exposures: Vec<FxExposure>,
    source_hash: String,
}

/// TS `hash` input, byte-for-byte: `JSON.stringify` over
/// `{chartId, periodId, periodEnd, exposures}` with exposure
/// keys in TS insertion order (REPORT D-hash).
fn source_hash_json(
    chart_id: &str,
    period_id: &str,
    period_end: &str,
    exposures: &[FxExposure],
) -> String {
    let mut rows = String::from("[");
    for (index, row) in exposures.iter().enumerate() {
        if index > 0 {
            rows.push(',');
        }
        rows.push_str(&format!(
            "{{\"invoiceId\":{},\"kind\":{},\"currency\":{},\"controlAccountId\":{},\"transactionOutstanding\":{},\"priorBase\":{},\"revaluedBase\":{},\"adjustment\":{},\"rateMicros\":{},\"version\":{}}}",
            json_string(&row.invoice_id),
            json_string(&row.kind),
            json_string(&row.currency),
            json_string(&row.control_account_id),
            row.transaction_outstanding,
            row.prior_base,
            row.revalued_base,
            row.adjustment,
            row.rate_micros,
            row.version,
        ));
    }
    rows.push(']');
    format!(
        "{{\"chartId\":{},\"periodId\":{},\"periodEnd\":{},\"exposures\":{}}}",
        json_string(chart_id),
        json_string(period_id),
        json_string(period_end),
        rows,
    )
}

/// TS `fxExposures` port: active chart row, exposure rows at
/// the period end, `fxMicros`/`convertAtFx` per open row.
async fn fx_calculation(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
    period_id: &str,
    period_end: &str,
    rates: &BTreeMap<String, String>,
) -> Result<FxCalculation, Error> {
    let chart_sql = plan_sql("finance_rd_fin4_active_chart_row", 2).await?;
    let chart = sqlx::query(sqlx::AssertSqlSafe(chart_sql))
        .bind(chart_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    let Some(chart) = chart else {
        return Err(rule(404, "CHART_NOT_FOUND", "Active ledger chart not found."));
    };
    let base_currency: String = chart.try_get("base_currency")?;
    let rows_sql = plan_sql("finance_rd_fin5_fx_exposure_rows", 7).await?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(rows_sql))
        .bind(period_end)
        .bind(period_end)
        .bind(period_end)
        .bind(company)
        .bind(chart_id)
        .bind(&base_currency)
        .bind(period_end)
        .fetch_all(&mut *c)
        .await?;
    let mut exposures = Vec::new();
    for row in &rows {
        let outstanding: i64 = row.try_get("transaction_outstanding")?;
        if outstanding <= 0 {
            continue;
        }
        let currency: String = row.try_get("currency")?;
        let prior_base: i64 = row.try_get("prior_base")?;
        let rate = fx_micros(&currency, &base_currency, rates.get(&currency).map(String::as_str))?;
        let revalued_base = convert_at_fx(outstanding, rate)?;
        let adjustment = revalued_base
            .checked_sub(prior_base)
            .ok_or_else(|| invalid("MONEY_OVERFLOW", "The converted amount exceeds supported precision."))?;
        exposures.push(FxExposure {
            invoice_id: row.try_get("id")?,
            kind: row.try_get("kind")?,
            currency,
            control_account_id: row.try_get("control_account_id")?,
            transaction_outstanding: outstanding,
            prior_base,
            revalued_base,
            adjustment,
            rate_micros: rate,
            version: row.try_get("version")?,
        });
    }
    let source_hash = sha256_hex(&source_hash_json(chart_id, period_id, period_end, &exposures));
    Ok(FxCalculation {
        base_currency,
        exposures,
        source_hash,
    })
}

struct PeriodRow {
    end_date: String,
}

async fn read_open_period(
    c: &mut PgConnection,
    company: &str,
    period_id: &str,
) -> Result<Option<PeriodRow>, Error> {
    let sql = plan_sql("finance_rd_fin_open_period", 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(period_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(PeriodRow {
            end_date: row.try_get("end_date")?,
        })
    })
    .transpose()
}

async fn read_period_end(
    c: &mut PgConnection,
    period_id: &str,
) -> Result<Option<PeriodRow>, Error> {
    let sql = plan_sql("finance_rd_fin3_period_by_id", 1).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(period_id)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(PeriodRow {
            end_date: row.try_get("end_date")?,
        })
    })
    .transpose()
}

struct RunRow {
    chart_id: String,
    period_id: String,
    entry_date: String,
    base_currency: String,
    rates_json: String,
    source_hash: String,
    gain_account_id: String,
    loss_account_id: String,
    status: String,
    version: i64,
    created_by: String,
    period_state: String,
}

async fn read_run(
    c: &mut PgConnection,
    company: &str,
    run_id: &str,
) -> Result<Option<RunRow>, Error> {
    let sql = plan_sql("finance_rd_fin3_fx_run_period", 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(run_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(RunRow {
            chart_id: row.try_get("chart_id")?,
            period_id: row.try_get("period_id")?,
            entry_date: row.try_get("entry_date")?,
            base_currency: row.try_get("base_currency")?,
            rates_json: row.try_get("rates_json")?,
            source_hash: row.try_get("source_hash")?,
            gain_account_id: row.try_get("gain_account_id")?,
            loss_account_id: row.try_get("loss_account_id")?,
            status: row.try_get("status")?,
            version: row.try_get("version")?,
            created_by: row.try_get("created_by")?,
            period_state: row.try_get("period_state")?,
        })
    })
    .transpose()
}

/// TS `prepareFxRevaluation`, in TS order on this unit:
/// write permission, Company scope, schema, replay, duplicate
/// rates, open period, period-end date, exposures, adjustment
/// accounts, guards, run + lines, receipt.
pub async fn prepare_fx_revaluation(
    c: &mut PgConnection,
    actor: &FinanceFxRevaluationCommandActor,
    facts: &FinanceFxRevaluationCommandFacts,
    command: &CommandKey,
    input: &FxRevaluationPrepareInput,
    now: i64,
) -> Result<PreparedFxRevaluationResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    require_company_scope(
        actor,
        "Use a Company finance assignment to prepare revaluation.",
    )?;
    let proof = validate_prepare_input(input)?;
    let request_json = prepare_input_json(input, &proof);
    if let Some(raw) = replay_stored(c, actor, command, PREPARE_OPERATION, &request_json).await? {
        let value: Value = serde_json::from_str(&raw).map_err(|_| unavailable())?;
        return Ok(PreparedFxRevaluationResult {
            id: value
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            status: value
                .get("status")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            version: value
                .get("version")
                .and_then(Value::as_i64)
                .ok_or_else(unavailable)?,
            source_hash: value
                .get("sourceHash")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            lines: value
                .get("lines")
                .and_then(Value::as_i64)
                .ok_or_else(unavailable)?,
            net_adjustment: value
                .get("netAdjustment")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
        });
    }
    let currencies: BTreeSet<String> = input
        .rates
        .iter()
        .map(|row| row.currency.to_uppercase())
        .collect();
    if currencies.len() != input.rates.len() {
        return Err(invalid(
            "DUPLICATE_FX_RATE",
            "Provide one closing rate per currency.",
        ));
    }
    let period = read_open_period(c, &actor.company_id, &input.period_id)
        .await?
        .ok_or_else(|| conflict("PERIOD_NOT_OPEN", "Revaluation requires an open period."))?;
    if input.entry_date != period.end_date {
        return Err(invalid(
            "REVALUATION_DATE_INVALID",
            "Post revaluation on the period end date.",
        ));
    }
    let rates: BTreeMap<String, String> = input
        .rates
        .iter()
        .map(|row| (row.currency.to_uppercase(), row.rate.clone()))
        .collect();
    let calculated = fx_calculation(
        c,
        &actor.company_id,
        &input.chart_id,
        &input.period_id,
        &period.end_date,
        &rates,
    )
    .await?;
    if calculated.exposures.is_empty() {
        return Err(invalid(
            "NO_FOREIGN_EXPOSURE",
            "No open foreign monetary items require revaluation for this ledger and period.",
        ));
    }
    let valid_sql = plan_sql("finance_rd_adjustment_accounts", 5).await?;
    let valid = sqlx::query(sqlx::AssertSqlSafe(valid_sql))
        .bind(&actor.company_id)
        .bind(&input.chart_id)
        .bind(&calculated.base_currency)
        .bind(&input.gain_account_id)
        .bind(&input.loss_account_id)
        .fetch_all(&mut *c)
        .await?;
    let gain_category: Option<String> = valid
        .iter()
        .find(|row| row.try_get::<String, _>("id").ok().as_deref() == Some(input.gain_account_id.as_str()))
        .and_then(|row| row.try_get("category").ok());
    let loss_category: Option<String> = valid
        .iter()
        .find(|row| row.try_get::<String, _>("id").ok().as_deref() == Some(input.loss_account_id.as_str()))
        .and_then(|row| row.try_get("category").ok());
    if valid.len() != 2
        || gain_category.as_deref() != Some("other_income")
        || loss_category.as_deref() != Some("other_expense")
    {
        return Err(invalid(
            "FX_ACCOUNT_INVALID",
            "Select functional-currency other-income and other-expense accounts from this ledger.",
        ));
    }
    if !guard_ok(
        c,
        "finance_guard_period_open_end_date",
        vec![&input.period_id, &actor.company_id, &input.entry_date],
    )
    .await?
        || !guard_ok(
            c,
            "finance_guard_fx_run_posted",
            vec![&input.period_id, &input.chart_id],
        )
        .await?
    {
        return Err(unavailable());
    }
    let run_id = format!("fx-revaluation-{}", fresh_id(c).await?);
    let inserted = sqlx::query(
        "INSERT INTO finance_fx_revaluation_runs(id,company_id,chart_id,period_id,entry_date,base_currency,rates_json,source_hash,gain_account_id,loss_account_id,preparation_proof,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)",
    )
    .bind(&run_id)
    .bind(&actor.company_id)
    .bind(&input.chart_id)
    .bind(&input.period_id)
    .bind(&input.entry_date)
    .bind(&calculated.base_currency)
    .bind(rates_json(input))
    .bind(&calculated.source_hash)
    .bind(&input.gain_account_id)
    .bind(&input.loss_account_id)
    .bind(&proof)
    .bind(&actor.user_id)
    .bind(now)
    .bind(now)
    .execute(&mut *c)
    .await?;
    if inserted.rows_affected() != 1 {
        return Err(unavailable());
    }
    for (index, row) in calculated.exposures.iter().enumerate() {
        let line_id = format!("{run_id}-{index}");
        let inserted = sqlx::query(
            "INSERT INTO finance_fx_revaluation_lines(id,run_id,invoice_id,kind,currency,control_account_id,transaction_outstanding_minor,prior_base_minor,revalued_base_minor,adjustment_minor,rate_micros) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
        )
        .bind(&line_id)
        .bind(&run_id)
        .bind(&row.invoice_id)
        .bind(&row.kind)
        .bind(&row.currency)
        .bind(&row.control_account_id)
        .bind(row.transaction_outstanding)
        .bind(row.prior_base)
        .bind(row.revalued_base)
        .bind(row.adjustment)
        .bind(row.rate_micros)
        .execute(&mut *c)
        .await?;
        if inserted.rows_affected() != 1 {
            return Err(unavailable());
        }
    }
    let mut net: i64 = 0;
    for row in &calculated.exposures {
        net = net.checked_add(row.adjustment).ok_or_else(unavailable)?;
    }
    let result = PreparedFxRevaluationResult {
        id: run_id.clone(),
        status: "prepared".to_owned(),
        version: 1,
        source_hash: calculated.source_hash.clone(),
        lines: i64::try_from(calculated.exposures.len()).map_err(|_| unavailable())?,
        net_adjustment: minor_text(net)?,
    };
    let request_hash = fingerprint(actor, PREPARE_OPERATION, &run_id, &request_json);
    commit_receipt(
        c,
        ReceiptCommit {
            actor,
            operation: PREPARE_OPERATION,
            record_id: &run_id,
            version: 1,
            request_hash: &request_hash,
            command,
            now,
            result: &result,
        },
    )
    .await?;
    Ok(result)
}

fn stored_string(value: &Value, key: &str) -> Result<String, Error> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(unavailable)
}

fn stored_i64(value: &Value, key: &str) -> Result<i64, Error> {
    value.get(key).and_then(Value::as_i64).ok_or_else(unavailable)
}

/// TS decide row checks after replay: run exists, prepared at
/// the expected version, independent approver.
async fn load_prepared_run(
    c: &mut PgConnection,
    actor: &FinanceFxRevaluationCommandActor,
    run_id: &str,
    input: &FxRevaluationDecisionInput,
) -> Result<RunRow, Error> {
    let run = read_run(c, &actor.company_id, run_id)
        .await?
        .ok_or_else(|| rule(404, "FX_REVALUATION_NOT_FOUND", "Revaluation run not found."))?;
    let expected = i64::try_from(input.expected_version).map_err(|_| unavailable())?;
    if run.status != "prepared" || run.version != expected {
        return Err(conflict(
            "VERSION_CONFLICT",
            "Revaluation changed. Refresh before deciding.",
        ));
    }
    if same_person(actor, &run.created_by) {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "A different Finance approver must decide revaluation.",
        ));
    }
    Ok(run)
}

/// TS `decideFxRevaluation` reject arm: no recompute;
/// `fx_run_prepared_simple` guard, predicated reject update,
/// decision evidence, receipt.
pub async fn reject_fx_revaluation(
    c: &mut PgConnection,
    actor: &FinanceFxRevaluationCommandActor,
    facts: &FinanceFxRevaluationCommandFacts,
    command: &CommandKey,
    run_id: &str,
    input: &FxRevaluationDecisionInput,
    now: i64,
) -> Result<RejectedFxRevaluationResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_decide(facts)?;
    require_company_scope(
        actor,
        "Use a Company finance assignment to approve revaluation.",
    )?;
    let proof = validate_decision_input(input)?;
    let input_json = decision_input_json(input, &proof);
    if let Some(raw) =
        replay_decide(c, actor, command, REJECT_OPERATION, run_id, &input_json).await?
    {
        let value: Value = serde_json::from_str(&raw).map_err(|_| unavailable())?;
        return Ok(RejectedFxRevaluationResult {
            id: stored_string(&value, "id")?,
            status: stored_string(&value, "status")?,
            version: stored_i64(&value, "version")?,
        });
    }
    load_prepared_run(c, actor, run_id, input).await?;
    if !guard_ok(
        c,
        "finance_guard_fx_run_prepared_simple",
        vec![run_id, &actor.company_id, &actor.user_id],
    )
    .await?
    {
        return Err(unavailable());
    }
    let updated = sqlx::query(
        "UPDATE finance_fx_revaluation_runs SET status='rejected',decision_proof=$1,approved_by=$2,version=2,updated_at=$3 WHERE id=$4",
    )
    .bind(&proof)
    .bind(&actor.user_id)
    .bind(now)
    .bind(run_id)
    .execute(&mut *c)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(unavailable());
    }
    let evidence_id = fresh_id(c).await?;
    decision_evidence_insert(
        c,
        &evidence_id,
        command.as_str(),
        run_id,
        REJECT_OPERATION,
        &actor.user_id,
        &actor.assignment_id,
        1,
        &sha256_hex(&input_json),
        now,
    )
    .await?;
    let result = RejectedFxRevaluationResult {
        id: run_id.to_owned(),
        status: "rejected".to_owned(),
        version: 2,
    };
    let hash = fingerprint(actor, REJECT_OPERATION, run_id, &input_json);
    commit_receipt(
        c,
        ReceiptCommit {
            actor,
            operation: REJECT_OPERATION,
            record_id: run_id,
            version: 2,
            request_hash: &hash,
            command,
            now,
            result: &result,
        },
    )
    .await?;
    Ok(result)
}

/// TS `decideFxRevaluation` approve arm, in TS order on this
/// unit: period still open, stored-rate recompute + hash,
/// adjustment journal, guards, invoice base updates (every
/// exposure, bug-for-bug), posted update, evidence, receipt.
pub async fn approve_fx_revaluation(
    c: &mut PgConnection,
    actor: &FinanceFxRevaluationCommandActor,
    facts: &FinanceFxRevaluationCommandFacts,
    command: &CommandKey,
    run_id: &str,
    input: &FxRevaluationDecisionInput,
    now: i64,
) -> Result<PostedFxRevaluationResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_decide(facts)?;
    require_company_scope(
        actor,
        "Use a Company finance assignment to approve revaluation.",
    )?;
    let proof = validate_decision_input(input)?;
    let input_json = decision_input_json(input, &proof);
    if let Some(raw) =
        replay_decide(c, actor, command, APPROVE_OPERATION, run_id, &input_json).await?
    {
        let value: Value = serde_json::from_str(&raw).map_err(|_| unavailable())?;
        return Ok(PostedFxRevaluationResult {
            id: stored_string(&value, "id")?,
            status: stored_string(&value, "status")?,
            version: stored_i64(&value, "version")?,
            journal_id: value.get("journalId").and_then(Value::as_str).map(str::to_owned),
            gain: stored_string(&value, "gain")?,
            loss: stored_string(&value, "loss")?,
        });
    }
    let run = load_prepared_run(c, actor, run_id, input).await?;
    if run.period_state != "open" {
        return Err(conflict(
            "PERIOD_NOT_OPEN",
            "The revaluation period is no longer open.",
        ));
    }
    let rates_value: Value = serde_json::from_str(&run.rates_json).map_err(|_| unavailable())?;
    let rates_object = rates_value.as_object().ok_or_else(unavailable)?;
    let mut rates = BTreeMap::new();
    for (currency, rate) in rates_object {
        rates.insert(
            currency.clone(),
            rate.as_str().ok_or_else(unavailable)?.to_owned(),
        );
    }
    let period = read_period_end(c, &run.period_id)
        .await?
        .ok_or_else(unavailable)?;
    let calculated = fx_calculation(
        c,
        &actor.company_id,
        &run.chart_id,
        &run.period_id,
        &period.end_date,
        &rates,
    )
    .await?;
    if calculated.source_hash != run.source_hash {
        return Err(conflict(
            "FX_REVALUATION_STALE",
            "Foreign balances changed after preparation. Reject this run and prepare it again.",
        ));
    }
    let mut gain: i64 = 0;
    let mut loss: i64 = 0;
    let mut lines: Vec<JournalLineDraft> = Vec::new();
    for row in &calculated.exposures {
        let is_gain = if row.kind == "receivable" {
            row.adjustment > 0
        } else {
            row.adjustment < 0
        };
        if row.adjustment != 0 {
            let magnitude = row.adjustment.abs();
            let (debit, credit) = if is_gain { (magnitude, 0) } else { (0, magnitude) };
            lines.push(JournalLineDraft {
                account_id: row.control_account_id.clone(),
                description: format!("Period-end FX revaluation {}", row.invoice_id),
                debit_minor: debit,
                credit_minor: credit,
                dimensions_json: "{}".to_owned(),
            });
            if is_gain {
                gain = gain.checked_add(magnitude).ok_or_else(unavailable)?;
            } else {
                loss = loss.checked_add(magnitude).ok_or_else(unavailable)?;
            }
        }
    }
    if gain != 0 {
        lines.push(JournalLineDraft {
            account_id: run.gain_account_id.clone(),
            description: "Unrealized foreign exchange gain".to_owned(),
            debit_minor: 0,
            credit_minor: gain,
            dimensions_json: "{}".to_owned(),
        });
    }
    if loss != 0 {
        lines.push(JournalLineDraft {
            account_id: run.loss_account_id.clone(),
            description: "Unrealized foreign exchange loss".to_owned(),
            debit_minor: loss,
            credit_minor: 0,
            dimensions_json: "{}".to_owned(),
        });
    }
    let journal_id = if lines.is_empty() {
        None
    } else {
        let journal_key = format!("{}-journal", command.as_str());
        Some(
            insert_posted_journal(
                c,
                &actor.company_id,
                &actor.user_id,
                &run.chart_id,
                &run.period_id,
                &run.entry_date,
                &run.base_currency,
                "fx_revaluation",
                run_id,
                &format!("Period-end FX revaluation {}", run.entry_date),
                &lines,
                &journal_key,
                now,
            )
            .await?,
        )
    };
    if !guard_ok(
        c,
        "finance_guard_fx_run_prepared",
        vec![run_id, &actor.company_id, &actor.user_id],
    )
    .await?
        || !guard_ok(
            c,
            "finance_guard_fx_run_posted",
            vec![&run.period_id, &run.chart_id],
        )
        .await?
    {
        return Err(unavailable());
    }
    for row in &calculated.exposures {
        let version_text = row.version.to_string();
        let outstanding_text = row.transaction_outstanding.to_string();
        if !guard_ok(
            c,
            "finance_guard_invoice_outstanding_equal",
            vec![&row.invoice_id, &actor.company_id, &version_text, &outstanding_text],
        )
        .await?
        {
            return Err(unavailable());
        }
    }
    for row in &calculated.exposures {
        let updated = sqlx::query(
            "UPDATE finance_invoices SET base_outstanding_minor=base_outstanding_minor+$1,version=version+1,updated_at=$2 WHERE id=$3",
        )
        .bind(row.adjustment)
        .bind(now)
        .bind(&row.invoice_id)
        .execute(&mut *c)
        .await?;
        if updated.rows_affected() != 1 {
            return Err(unavailable());
        }
    }
    let posted = sqlx::query(
        "UPDATE finance_fx_revaluation_runs SET status='posted',journal_id=$1,decision_proof=$2,approved_by=$3,version=2,updated_at=$4 WHERE id=$5",
    )
    .bind(&journal_id)
    .bind(&proof)
    .bind(&actor.user_id)
    .bind(now)
    .bind(run_id)
    .execute(&mut *c)
    .await?;
    if posted.rows_affected() != 1 {
        return Err(unavailable());
    }
    let evidence_id = fresh_id(c).await?;
    decision_evidence_insert(
        c,
        &evidence_id,
        command.as_str(),
        run_id,
        APPROVE_OPERATION,
        &actor.user_id,
        &actor.assignment_id,
        1,
        &sha256_hex(&input_json),
        now,
    )
    .await?;
    let result = PostedFxRevaluationResult {
        id: run_id.to_owned(),
        status: "posted".to_owned(),
        version: 2,
        journal_id,
        gain: minor_text(gain)?,
        loss: minor_text(loss)?,
    };
    let hash = fingerprint(actor, APPROVE_OPERATION, run_id, &input_json);
    commit_receipt(
        c,
        ReceiptCommit {
            actor,
            operation: APPROVE_OPERATION,
            record_id: run_id,
            version: 2,
            request_hash: &hash,
            command,
            now,
            result: &result,
        },
    )
    .await?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exposure(invoice_id: &str, adjustment: i64) -> FxExposure {
        FxExposure {
            invoice_id: invoice_id.to_owned(),
            kind: "receivable".to_owned(),
            currency: "USD".to_owned(),
            control_account_id: "control-1".to_owned(),
            transaction_outstanding: 10_000,
            prior_base: 10_000 - adjustment,
            revalued_base: 10_000,
            adjustment,
            rate_micros: 31_000,
            version: 3,
        }
    }

    #[test]
    fn source_hash_json_matches_ts_stringify_shape() {
        let rows = [exposure("invoice-1", 250)];
        let text = source_hash_json("chart-1", "period-1", "2026-09-30", &rows);
        assert_eq!(
            text,
            "{\"chartId\":\"chart-1\",\"periodId\":\"period-1\",\"periodEnd\":\"2026-09-30\",\"exposures\":[{\"invoiceId\":\"invoice-1\",\"kind\":\"receivable\",\"currency\":\"USD\",\"controlAccountId\":\"control-1\",\"transactionOutstanding\":10000,\"priorBase\":9750,\"revaluedBase\":10000,\"adjustment\":250,\"rateMicros\":31000,\"version\":3}]}"
        );
    }

    #[test]
    fn fx_math_matches_policy_ports() {
        assert_eq!(fx_micros("THB", "THB", None).unwrap(), 1_000_000);
        assert_eq!(
            fx_micros("USD", "THB", Some("0.031")).unwrap(),
            31_000
        );
        assert!(fx_micros("USD", "THB", None).is_err());
        assert_eq!(convert_at_fx(10_000, 31_000).unwrap(), 310);
        assert_eq!(convert_at_fx(1, 1_500_000).unwrap(), 2);
        assert_eq!(convert_at_fx(-1, 1_500_000).unwrap(), -2);
    }

    #[test]
    fn validators_mirror_schemas() {
        let valid = FxRevaluationPrepareInput {
            chart_id: "chart-1".to_owned(),
            period_id: "period-1".to_owned(),
            entry_date: "2026-09-30".to_owned(),
            rates: vec![FxRateInput {
                currency: "usd".to_owned(),
                rate: "0.031".to_owned(),
            }],
            gain_account_id: "gain-1".to_owned(),
            loss_account_id: "loss-1".to_owned(),
            proof: "  Reviewed closing rates  ".to_owned(),
        };
        assert_eq!(validate_prepare_input(&valid).unwrap(), "Reviewed closing rates");
        let short = FxRevaluationDecisionInput {
            expected_version: 1,
            proof: "no".to_owned(),
        };
        assert!(validate_decision_input(&short).is_err());
        let zero = FxRevaluationDecisionInput {
            expected_version: 0,
            proof: "Independent review done".to_owned(),
        };
        assert!(validate_decision_input(&zero).is_err());
    }

    #[test]
    fn canonical_json_builders_keep_field_order() {
        let input = FxRevaluationPrepareInput {
            chart_id: "chart-1".to_owned(),
            period_id: "period-1".to_owned(),
            entry_date: "2026-09-30".to_owned(),
            rates: vec![
                FxRateInput {
                    currency: "usd".to_owned(),
                    rate: "0.031".to_owned(),
                },
                FxRateInput {
                    currency: "EUR".to_owned(),
                    rate: "0.034".to_owned(),
                },
            ],
            gain_account_id: "gain-1".to_owned(),
            loss_account_id: "loss-1".to_owned(),
            proof: "unused".to_owned(),
        };
        assert_eq!(
            rates_json(&input),
            "{\"USD\":\"0.031\",\"EUR\":\"0.034\"}"
        );
        let decision = FxRevaluationDecisionInput {
            expected_version: 1,
            proof: "unused".to_owned(),
        };
        assert_eq!(
            decision_input_json(&decision, "Independent review"),
            "{\"expectedVersion\":1,\"proof\":\"Independent review\"}"
        );
    }
}


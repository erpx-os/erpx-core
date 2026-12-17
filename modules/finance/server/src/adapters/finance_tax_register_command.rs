//! Native Finance VAT tax register (entries, corrections,
//! monthly packages).
//!
//! Owner successors of the retained TS chain
//! `application/vat-register.ts` over
//! `adapters/finance-tax-register.ts` for
//! `POST .../finance/tax-entries` (201),
//! `POST .../finance/tax-entries/{id}/{approve,reject}` (200),
//! `POST .../finance/tax-entries/{id}/corrections` (201),
//! `POST .../finance/vat-corrections/{id}/{approve,reject}` (200),
//! `POST .../finance/vat-packages` (201) and
//! `POST .../finance/vat-packages/{id}/{approve,export,file,supersede}`
//! (200). Reads execute the registered
//! `finance_rd_tax_register_*`, family-evidence and
//! reconciliation plans verbatim on the caller's serializable
//! unit; source facts, plan arithmetic and package snapshots
//! are ported faithfully. Commits execute the admitted
//! `collab_tax_*`/`collab_vat_*` kinds with retained-layout
//! decision evidence inserted directly on the unit (the landed
//! accounting-profiles precedent). Retained guard conditions
//! are executed from the registered guard conditions on the
//! locked unit.
//!
//! The Commerce return source-version guard is a port
//! ([`VatCommerceReturnGuardPort`]); composition wires the
//! Commerce guard registry and the command fails closed
//! (unavailable) while it is absent. Composition owns the
//! session, the Finance permissions, the `finance.tax`
//! purchase decisions and the serializable unit; this module
//! rechecks the decided facts and never mints authority.
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::native_finance_read_sql::{
    FINANCE_GUARD_TAX_CALCULATION_PREPARED, FINANCE_GUARD_TAX_CORRECTION_FAMILY,
    FINANCE_GUARD_TAX_CURRENT_ENTRY_APPROVED, FINANCE_GUARD_TAX_ENTRY_PREPARED,
    FINANCE_GUARD_TAX_FAMILY_CORRECTION_ABSENT, FINANCE_GUARD_TAX_FAMILY_EVIDENCE,
    FINANCE_GUARD_TAX_MISSING_SOURCES, FINANCE_GUARD_TAX_PARTY_VERSION,
    FINANCE_GUARD_TAX_PENDING_CORRECTIONS, FINANCE_GUARD_TAX_PROFILE_APPROVED,
    FINANCE_GUARD_TAX_PROFILE_STATUTORY, FINANCE_GUARD_TAX_RECONCILIATION_EVIDENCE,
    FINANCE_GUARD_TAX_REGISTER_JSON, FINANCE_GUARD_TAX_SOURCE_VERSION_BILLING,
    FINANCE_GUARD_TAX_SOURCE_VERSION_INVOICE,
    FINANCE_GUARD_TAX_STATUTORY_PACKAGE_APPROVED_FOR_EXPORT,
    FINANCE_GUARD_TAX_STATUTORY_PACKAGE_EXPORTED, FINANCE_GUARD_TAX_STATUTORY_PACKAGE_OPEN,
    FINANCE_GUARD_TAX_STATUTORY_PACKAGE_PREPARED, FINANCE_GUARD_TAX_VAT_CORRECTION_PREPARED,
    FINANCE_GUARD_TAX_VAT_CORRECTION_VOLUME, FINANCE_RD_TAX_REGISTER_SOURCE_COMMERCE_RETURN,
    RD_TAX_CORRECTION, RD_TAX_ENTRY, RD_TAX_FAMILY_EVIDENCE, RD_TAX_ORIGINAL_ENTRY, RD_TAX_PACKAGE,
    RD_TAX_PENDING_CORRECTION_COUNT, RD_TAX_PENDING_FAMILY, RD_TAX_PREVIOUS_ENTRY, RD_TAX_PROFILE,
    RD_TAX_REGISTER_JSON, RD_TAX_REGISTER_MISSING_SOURCES, RD_TAX_REGISTER_RECONCILIATION_ROWS,
    RD_TAX_REGISTER_REPLACEMENT_ENTRIES, RD_TAX_REGISTER_SOURCE_BILLING_CREDIT,
    RD_TAX_REGISTER_SOURCE_INVOICE, guard_statement, read_statement,
};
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

const ENTRY_INSERT_KIND: &str = "collab_tax_entry_insert";
const ENTRY_DECISION_KIND: &str = "collab_tax_entry_decision";
const CORRECTION_PREPARE_KIND: &str = "collab_vat_correction_prepare";
const CORRECTION_DECIDE_KIND: &str = "collab_vat_correction_decide";
const PACKAGE_PREPARE_KIND: &str = "collab_tax_package_prepare";
const PACKAGE_APPROVE_KIND: &str = "collab_tax_package_approve";
const PACKAGE_EXPORT_KIND: &str = "collab_tax_package_export";
const PACKAGE_FILE_KIND: &str = "collab_tax_package_file";
const PACKAGE_SUPERSEDE_KIND: &str = "collab_tax_package_supersede";

/// Exact browser request shape of `vatEntrySchema`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct VatEntryInput {
    pub source_type: String,
    pub source_id: String,
    pub expected_source_version: i64,
    pub tax_point_date: String,
    pub claim_month: String,
    pub document_reference: String,
    pub treatment: String,
    pub deductible_bps: i64,
    pub legal_basis: String,
    pub tax_point_evidence: String,
    pub document_evidence: String,
}

/// Exact browser request shape of `taxReviewSchema`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct VatReviewInput {
    pub expected_version: i64,
    pub reason: String,
}

/// Exact browser request shape of `vatCorrectionSchema`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct VatCorrectionInput {
    pub expected_source_version: i64,
    pub tax_point_date: String,
    pub claim_month: String,
    pub document_reference: String,
    pub treatment: String,
    pub deductible_bps: i64,
    pub legal_basis: String,
    pub tax_point_evidence: String,
    pub document_evidence: String,
    pub expected_entry_version: i64,
    pub reason: String,
}

/// Exact browser request shape of `vatPackageSchema`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct VatPackageInput {
    pub chart_id: String,
    pub filing_month: String,
    pub filing_kind: String,
    pub original_package_id: Option<String>,
    pub reason: String,
}

/// Exact browser request shape of `vatFilingSchema`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct VatFilingInput {
    pub expected_version: i64,
    pub reason: String,
    pub filing_reference: String,
    pub filed_date: String,
    pub receipt_evidence: String,
}

/// Entry prepare result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct VatEntryResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "taxMinor")]
    pub tax_minor: i64,
    #[serde(rename = "deductibleMinor")]
    pub deductible_minor: i64,
}

/// Review result retained by the TS commits.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct VatReviewResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// Correction prepare/decide result retained by the TS commits.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct VatCorrectionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "entryCount")]
    pub entry_count: i64,
}

/// Package result retained by the TS prepare commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct VatPackageResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub result: VatResultFacts,
}

/// Monthly VAT result facts (`VatResult`).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct VatResultFacts {
    #[serde(rename = "outputVatMinor")]
    pub output_vat_minor: i64,
    #[serde(rename = "inputVatMinor")]
    pub input_vat_minor: i64,
    #[serde(rename = "deductibleInputMinor")]
    pub deductible_input_minor: i64,
    #[serde(rename = "disallowedInputMinor")]
    pub disallowed_input_minor: i64,
    #[serde(rename = "netMinor")]
    pub net_minor: i64,
    #[serde(rename = "payableMinor")]
    pub payable_minor: i64,
    #[serde(rename = "creditMinor")]
    pub credit_minor: i64,
}

/// Export result retained by the TS export commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct VatExportResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub filename: String,
    pub content: String,
    #[serde(rename = "exportHash")]
    pub export_hash: String,
}

/// The decided Finance actor (organization ids only).
#[derive(Clone, Debug)]
pub struct VatCommandActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub authority: Option<Value>,
    pub iam: Option<Value>,
    pub company_id: String,
    pub holding_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Facts composition already proved: the Finance grants and
/// the `finance.tax` purchase decisions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VatCommandFacts {
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// Commerce return source-version guard port.
pub trait VatCommerceReturnGuardPort: Send + Sync {
    fn guard_ok<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a VatCommandActor,
        command: &'a CommandKey,
        source_id: &'a str,
        version: i64,
    ) -> Pin<Box<dyn Future<Output = Result<bool, Error>> + Send + 'a>>;
}

/// Cross-owner ports composition wires for this family.
pub struct VatPorts<'a> {
    pub commerce_return_guard: Option<&'a dyn VatCommerceReturnGuardPort>,
}

impl VatPorts<'_> {
    /// No cross-owner ports wired (fail-closed where required).
    pub fn none() -> Self {
        Self {
            commerce_return_guard: None,
        }
    }
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_TAX_REGISTER_COMMAND_UNAVAILABLE",
        "The tax register command is unavailable.",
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

/// Snapshot lock for the tax register tables.
pub async fn lock_finance_tax_register_command_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_tax_entries,finance_current_tax_entries,finance_vat_corrections,finance_statutory_packages,finance_statutory_package_events,finance_calculation_runs,finance_invoices,finance_billing_corrections,commerce_returns IN SHARE MODE",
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

/// Execute a registered guard condition verbatim on the locked unit.
async fn guard_ok(c: &mut PgConnection, kind: &str, binds: &[Value]) -> Result<bool, Error> {
    let guard = guard_statement(kind).ok_or_else(unavailable)?;
    if guard.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = postgres_sql(guard.condition);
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
    actor: &VatCommandActor,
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

fn authority_value(actor: &VatCommandActor) -> Value {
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

fn actor_coherent(actor: &VatCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

fn forbidden(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Forbidden, code, message).into()
}

fn same_person(actor: &VatCommandActor, user_id: Option<&str>) -> bool {
    let Some(user_id) = user_id else {
        return false;
    };
    if actor.user_id == user_id {
        return true;
    }
    actor
        .iam
        .as_ref()
        .and_then(|iam| iam.get("personUserIds"))
        .and_then(Value::as_array)
        .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(user_id)))
}

/// TS `companyFinance`: the Finance grant plus Company scope,
/// behind the `finance.tax` purchase decision.
fn authorize_company(
    actor: &VatCommandActor,
    facts: &VatCommandFacts,
    permission: &str,
) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    let permitted = if permission == "finance.approve" {
        facts.has_approve_permission
    } else {
        facts.has_write_permission
    };
    if !permitted {
        return Err(permission_required());
    }
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(forbidden(
            "COMPANY_FINANCE_REQUIRED",
            "Use a Company Finance assignment for the statutory register.",
        ));
    }
    Ok(())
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

/// Single-kind commit through the admitted owner-write kinds
/// with the workflow receipt envelope.
#[allow(clippy::too_many_arguments)]
async fn commit_kind<T>(
    c: &mut PgConnection,
    actor: &VatCommandActor,
    kind: &str,
    values: Vec<Value>,
    key: &CommandKey,
    now: i64,
    operation: &str,
    record_id: &str,
    version: i64,
    request_hash: &str,
    result: &T,
) -> Result<T, Error>
where
    T: Clone + Serialize,
{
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
    let _ = version;
    Ok(result.clone())
}

/// Retained-layout decision evidence (`wf_native_finance_owner_
/// decision_effects_6`, the landed accounting-profiles shape):
/// the XID is not serialized for this statement family, so one
/// statement is staged before the main kind executes.
struct DecisionEvidenceRequest<'a> {
    actor: &'a VatCommandActor,
    command: &'a CommandKey,
    record_id: &'a str,
    operation: &'a str,
    reviewed_version: i64,
    input_json: &'a str,
    now: i64,
}

async fn decision_evidence(
    c: &mut PgConnection,
    request: DecisionEvidenceRequest<'_>,
) -> Result<(), Error> {
    let DecisionEvidenceRequest {
        actor,
        command,
        record_id,
        operation,
        reviewed_version,
        input_json,
        now,
    } = request;
    let effect_id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
        .fetch_one(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    sqlx::query(
        "INSERT INTO decision_evidence \
         (id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(&effect_id)
    .bind(command.as_str())
    .bind(record_id)
    .bind(operation)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind(reviewed_version)
    .bind(sha256_hex(input_json))
    .bind(now)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    Ok(())
}

async fn new_uuid(c: &mut PgConnection) -> Result<String, Error> {
    sqlx::query_scalar::<_, String>("SELECT gen_random_uuid()::text")
        .fetch_one(&mut *c)
        .await
        .map_err(|_| unavailable())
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

/// Retained `minorToDecimal(minor)` at the two-decimal ledger scale.
fn minor_to_decimal(minor: i64) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

fn reason_text(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    (min..=max)
        .contains(&utf16_len(trimmed))
        .then(|| trimmed.to_owned())
}

fn valid_month(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 7
        && bytes.get(4) == Some(&b'-')
        && bytes[..4].iter().all(|b| b.is_ascii_digit())
        && matches!(
            &value[5..7],
            "01" | "02" | "03" | "04" | "05" | "06" | "07" | "08" | "09" | "10" | "11" | "12"
        )
}

fn month_dates(month: &str) -> (String, String) {
    let year: i64 = month[..4].parse().unwrap_or(0);
    let n: u32 = month[5..7].parse().unwrap_or(0);
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match n {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => 31,
    };
    (format!("{month}-01"), format!("{month}-{days:02}"))
}

const TREATMENTS: [&str; 5] = ["standard", "zero", "exempt", "disallowed", "allocated"];

/// Mirror `vatEntrySchema` (trimmed references/reasons).
pub fn validate_vat_entry(input: &VatEntryInput) -> Result<VatEntryInput, BusinessError> {
    let legal = reason_text(&input.legal_basis, 10, 4000);
    let point = reason_text(&input.tax_point_evidence, 10, 4000);
    let document = reason_text(&input.document_evidence, 10, 4000);
    let reference = input.document_reference.trim();
    let valid = matches!(
        input.source_type.as_str(),
        "invoice" | "commerce_return" | "billing_credit"
    ) && (1..=128).contains(&utf16_len(&input.source_id))
        && input.expected_source_version >= 1
        && valid_date(&input.tax_point_date)
        && valid_month(&input.claim_month)
        && (1..=200).contains(&utf16_len(reference))
        && TREATMENTS.contains(&input.treatment.as_str())
        && (0..=10000).contains(&input.deductible_bps)
        && legal.is_some()
        && point.is_some()
        && document.is_some();
    if !valid {
        return Err(validation("Invalid VAT tax entry."));
    }
    Ok(VatEntryInput {
        source_type: input.source_type.clone(),
        source_id: input.source_id.clone(),
        expected_source_version: input.expected_source_version,
        tax_point_date: input.tax_point_date.clone(),
        claim_month: input.claim_month.clone(),
        document_reference: reference.to_owned(),
        treatment: input.treatment.clone(),
        deductible_bps: input.deductible_bps,
        legal_basis: legal.unwrap(),
        tax_point_evidence: point.unwrap(),
        document_evidence: document.unwrap(),
    })
}

/// Mirror `taxReviewSchema`.
pub fn validate_vat_review(input: &VatReviewInput) -> Result<VatReviewInput, BusinessError> {
    let reason = reason_text(&input.reason, 10, 4000);
    if input.expected_version < 1 || reason.is_none() {
        return Err(validation("Invalid VAT review."));
    }
    Ok(VatReviewInput {
        expected_version: input.expected_version,
        reason: reason.unwrap(),
    })
}

/// Mirror `vatCorrectionSchema`.
pub fn validate_vat_correction(
    input: &VatCorrectionInput,
) -> Result<VatCorrectionInput, BusinessError> {
    let legal = reason_text(&input.legal_basis, 10, 4000);
    let point = reason_text(&input.tax_point_evidence, 10, 4000);
    let document = reason_text(&input.document_evidence, 10, 4000);
    let reason = reason_text(&input.reason, 10, 4000);
    let reference = input.document_reference.trim();
    let valid = input.expected_source_version >= 1
        && input.expected_entry_version >= 1
        && valid_date(&input.tax_point_date)
        && valid_month(&input.claim_month)
        && (1..=200).contains(&utf16_len(reference))
        && TREATMENTS.contains(&input.treatment.as_str())
        && (0..=10000).contains(&input.deductible_bps)
        && legal.is_some()
        && point.is_some()
        && document.is_some()
        && reason.is_some();
    if !valid {
        return Err(validation("Invalid VAT correction."));
    }
    Ok(VatCorrectionInput {
        expected_source_version: input.expected_source_version,
        tax_point_date: input.tax_point_date.clone(),
        claim_month: input.claim_month.clone(),
        document_reference: reference.to_owned(),
        treatment: input.treatment.clone(),
        deductible_bps: input.deductible_bps,
        legal_basis: legal.unwrap(),
        tax_point_evidence: point.unwrap(),
        document_evidence: document.unwrap(),
        expected_entry_version: input.expected_entry_version,
        reason: reason.unwrap(),
    })
}

/// Mirror `vatPackageSchema`.
pub fn validate_vat_package(input: &VatPackageInput) -> Result<VatPackageInput, BusinessError> {
    let reason = reason_text(&input.reason, 10, 4000);
    let valid = !input.chart_id.is_empty()
        && valid_month(&input.filing_month)
        && matches!(input.filing_kind.as_str(), "original" | "additional")
        && input
            .original_package_id
            .as_ref()
            .is_none_or(|value| !value.is_empty())
        && reason.is_some();
    if !valid {
        return Err(validation("Invalid VAT package."));
    }
    Ok(VatPackageInput {
        chart_id: input.chart_id.clone(),
        filing_month: input.filing_month.clone(),
        filing_kind: input.filing_kind.clone(),
        original_package_id: input.original_package_id.clone(),
        reason: reason.unwrap(),
    })
}

/// Mirror `vatFilingSchema`.
pub fn validate_vat_filing(input: &VatFilingInput) -> Result<VatFilingInput, BusinessError> {
    let reason = reason_text(&input.reason, 10, 4000);
    let receipt = reason_text(&input.receipt_evidence, 10, 4000);
    let reference = input.filing_reference.trim();
    if input.expected_version < 1
        || reason.is_none()
        || !(1..=200).contains(&utf16_len(reference))
        || !valid_date(&input.filed_date)
        || receipt.is_none()
    {
        return Err(validation("Invalid VAT filing."));
    }
    Ok(VatFilingInput {
        expected_version: input.expected_version,
        reason: reason.unwrap(),
        filing_reference: reference.to_owned(),
        filed_date: input.filed_date.clone(),
        receipt_evidence: receipt.unwrap(),
    })
}

fn entry_input_json(input: &VatEntryInput) -> String {
    format!(
        "{{\"sourceType\":{},\"sourceId\":{},\"expectedSourceVersion\":{},\"taxPointDate\":{},\"claimMonth\":{},\"documentReference\":{},\"treatment\":{},\"deductibleBps\":{},\"legalBasis\":{},\"taxPointEvidence\":{},\"documentEvidence\":{}}}",
        json_string(&input.source_type),
        json_string(&input.source_id),
        input.expected_source_version,
        json_string(&input.tax_point_date),
        json_string(&input.claim_month),
        json_string(&input.document_reference),
        json_string(&input.treatment),
        input.deductible_bps,
        json_string(&input.legal_basis),
        json_string(&input.tax_point_evidence),
        json_string(&input.document_evidence),
    )
}

fn review_input_json(input: &VatReviewInput) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{}}}",
        input.expected_version,
        json_string(&input.reason)
    )
}

fn correction_input_json(entry_id: &str, input: &VatCorrectionInput) -> String {
    format!(
        "{{\"entryId\":{},\"expectedSourceVersion\":{},\"taxPointDate\":{},\"claimMonth\":{},\"documentReference\":{},\"treatment\":{},\"deductibleBps\":{},\"legalBasis\":{},\"taxPointEvidence\":{},\"documentEvidence\":{},\"expectedEntryVersion\":{},\"reason\":{}}}",
        json_string(entry_id),
        input.expected_source_version,
        json_string(&input.tax_point_date),
        json_string(&input.claim_month),
        json_string(&input.document_reference),
        json_string(&input.treatment),
        input.deductible_bps,
        json_string(&input.legal_basis),
        json_string(&input.tax_point_evidence),
        json_string(&input.document_evidence),
        input.expected_entry_version,
        json_string(&input.reason),
    )
}

fn package_input_json(input: &VatPackageInput) -> String {
    let mut out = format!(
        "{{\"chartId\":{},\"filingMonth\":{},\"filingKind\":{}",
        json_string(&input.chart_id),
        json_string(&input.filing_month),
        json_string(&input.filing_kind),
    );
    if let Some(original) = &input.original_package_id {
        out.push_str(&format!(",\"originalPackageId\":{}", json_string(original)));
    }
    out.push_str(&format!(",\"reason\":{}}}", json_string(&input.reason)));
    out
}

fn filing_input_json(input: &VatFilingInput) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{},\"filingReference\":{},\"filedDate\":{},\"receiptEvidence\":{}}}",
        input.expected_version,
        json_string(&input.reason),
        json_string(&input.filing_reference),
        json_string(&input.filed_date),
        json_string(&input.receipt_evidence),
    )
}

/// Resolved VAT source document (`VatSource`).
#[derive(Clone, Debug)]
pub struct VatSource {
    pub source: Value,
    pub source_hash: String,
    pub direction: String,
    pub sign: i64,
    pub ledger: i64,
}

async fn vat_source_row(
    c: &mut PgConnection,
    actor: &VatCommandActor,
    source_type: &str,
    id: &str,
) -> Result<Option<Value>, Error> {
    let kind = match source_type {
        "invoice" => RD_TAX_REGISTER_SOURCE_INVOICE,
        "billing_credit" => RD_TAX_REGISTER_SOURCE_BILLING_CREDIT,
        _ => FINANCE_RD_TAX_REGISTER_SOURCE_COMMERCE_RETURN,
    };
    let rows = json_rows(c, kind, &[json!(id), json!(actor.company_id)]).await?;
    Ok(rows.into_iter().next())
}

/// Retained `vatSource`: posted THB document whose tax-account
/// ledger lines agree with the document VAT.
async fn vat_source(
    c: &mut PgConnection,
    actor: &VatCommandActor,
    source_type: &str,
    id: &str,
) -> Result<VatSource, Error> {
    let Some(source) = vat_source_row(c, actor, source_type, id).await? else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "POSTED_TAX_SOURCE_REQUIRED",
            "A posted document and its immutable journal evidence are required.",
        )
        .into());
    };
    if !matches!(
        opt_text(&source, "journal_status").as_deref(),
        Some("posted" | "reversed")
    ) {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "POSTED_TAX_SOURCE_REQUIRED",
            "A posted document and its immutable journal evidence are required.",
        )
        .into());
    }
    if opt_text(&source, "currency").as_deref() != Some("THB")
        || opt_text(&source, "journal_currency").as_deref() != Some("THB")
        || opt_text(&source, "base_currency").as_deref() != Some("THB")
    {
        return Err(invalid(
            "VAT_FX_ADAPTER_REQUIRED",
            "This register currently accepts THB documents in the approved THB statutory ledger.",
        ));
    }
    let Some(tax_account_id) = opt_text(&source, "tax_account_id") else {
        return Err(invalid(
            "TAX_ACCOUNT_REQUIRED",
            "The originating document must identify its posted VAT account.",
        ));
    };
    let negative = source_type != "invoice";
    let sign: i64 = if negative { -1 } else { 1 };
    let direction = if opt_text(&source, "kind").as_deref() == Some("receivable") {
        "output"
    } else {
        "input"
    }
    .to_owned();
    let evidence_raw = text_of(&source, "financial_evidence")?;
    let evidence: Value = serde_json::from_str(&evidence_raw).map_err(|_| unavailable())?;
    let lines = evidence
        .get("lines")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut ledger: i64 = 0;
    for line in &lines {
        if opt_text(line, "account_id").as_deref() != Some(tax_account_id.as_str()) {
            continue;
        }
        let debit = num(line, "base_debit_minor").unwrap_or(0);
        let credit = num(line, "base_credit_minor").unwrap_or(0);
        ledger += if direction == "output" {
            credit - debit
        } else {
            debit - credit
        };
    }
    if ledger != sign * num(&source, "tax_minor")? {
        return Err(conflict(
            "TAX_SOURCE_GL_MISMATCH",
            "Document VAT does not agree with its posted tax-account lines. Correct the originating evidence first.",
        ));
    }
    let source_hash = sha256_hex(&source.to_string());
    Ok(VatSource {
        source,
        source_hash,
        direction,
        sign,
        ledger,
    })
}

async fn vat_profile(
    c: &mut PgConnection,
    actor: &VatCommandActor,
    chart_id: &str,
    date: &str,
) -> Result<Value, Error> {
    let rows = json_rows(
        c,
        RD_TAX_PROFILE,
        &[json!(actor.company_id), json!(chart_id), json!(date)],
    )
    .await?;
    rows.into_iter().next().ok_or_else(|| {
        conflict(
            "STATUTORY_PROFILE_REQUIRED",
            "Approve the Company's effective Thai statutory ledger and accounting policies first.",
        )
    })
}

async fn original_vat_entry(
    c: &mut PgConnection,
    actor: &VatCommandActor,
    source: &Value,
) -> Result<Option<Value>, Error> {
    let rows = json_rows(
        c,
        RD_TAX_ORIGINAL_ENTRY,
        &[
            json!(actor.company_id),
            json!(opt_text(source, "invoice_id")),
        ],
    )
    .await?;
    Ok(rows.into_iter().next())
}

/// Retained `validateVatFacts`.
fn validate_vat_facts(
    input: &VatEntryInput,
    direction: &str,
    ledger: i64,
    source: &Value,
    original: Option<&Value>,
) -> Result<(), Error> {
    let tax_month = input.tax_point_date.get(..7).unwrap_or("");
    if input.claim_month.as_str() < tax_month
        || (direction == "output" && input.claim_month != tax_month)
    {
        return Err(invalid(
            "VAT_CLAIM_MONTH_INVALID",
            "Output VAT belongs to its tax-point month; input VAT cannot be claimed before that month.",
        ));
    }
    if direction == "output"
        && (matches!(input.treatment.as_str(), "disallowed" | "allocated")
            || input.deductible_bps != 10000)
    {
        return Err(invalid(
            "OUTPUT_VAT_TREATMENT_INVALID",
            "Input-tax deductions do not apply to output VAT.",
        ));
    }
    if matches!(input.treatment.as_str(), "zero" | "exempt") && ledger != 0 {
        return Err(invalid(
            "VAT_TREATMENT_MISMATCH",
            "A zero-rated or exempt document must have zero posted VAT.",
        ));
    }
    let expected_deduction = if input.treatment == "disallowed" {
        0
    } else {
        10000
    };
    if input.treatment != "allocated" && input.deductible_bps != expected_deduction {
        return Err(invalid(
            "VAT_DEDUCTION_INVALID",
            "Use the treatment's full or prohibited deduction; proportional deduction requires allocated treatment.",
        ));
    }
    if input.source_type != "invoice" {
        let Some(original) = original else {
            return Err(conflict(
                "ORIGINAL_TAX_ENTRY_REQUIRED",
                "Review the original invoice's tax entry before its credit/debit note.",
            ));
        };
        if input.tax_point_date < text_of(original, "tax_point_date")?
            || input.tax_point_date < text_of(source, "document_date")?
        {
            return Err(invalid(
                "RETURN_TAX_DATE_INVALID",
                "A return tax adjustment cannot precede its original VAT point or return document date.",
            ));
        }
        if opt_text(original, "treatment").as_deref() != Some(input.treatment.as_str())
            || num(original, "deductible_bps").ok() != Some(input.deductible_bps)
        {
            return Err(invalid(
                "RETURN_VAT_POLICY_MISMATCH",
                "The return must retain the original document's reviewed deduction policy.",
            ));
        }
    }
    Ok(())
}

/// One planned tax entry (`VatTaxEntryPlan` values image).
#[derive(Clone, Debug)]
pub struct VatEntryPlan {
    pub values: Vec<Value>,
    pub tax_minor: i64,
    pub deductible_minor: i64,
}

fn entry_plan(
    id: &str,
    input: &VatEntryInput,
    current: &VatSource,
    original: Option<&Value>,
    created_at: i64,
    correction: Option<(&str, &str, &str)>,
    actor: &VatCommandActor,
) -> VatEntryPlan {
    let source = &current.source;
    let deductible = current.sign * ((current.ledger.abs() * input.deductible_bps + 5000) / 10000);
    let taxable = current.sign * num(source, "subtotal_minor").unwrap_or(0);
    let correction_json = match correction {
        Some((cid, replaces, reason)) => format!(
            "{{\"id\":{},\"replacesId\":{},\"reason\":{}}}",
            json_string(cid),
            json_string(replaces),
            json_string(reason)
        ),
        None => "null".to_owned(),
    };
    let evidence_json = format!(
        "{{\"facts\":{},\"source\":{},\"originalDocumentReference\":{},\"correction\":{}}}",
        entry_input_json(input),
        source,
        original.map_or_else(
            || "null".to_owned(),
            |row| value_json(row, "document_reference")
        ),
        correction_json,
    );
    let values = vec![
        json!(id),
        json!(actor.company_id),
        source.get("chart_id").cloned().unwrap_or(Value::Null),
        source
            .get("financial_event_id")
            .cloned()
            .unwrap_or(Value::Null),
        source.get("tax_account_id").cloned().unwrap_or(Value::Null),
        json!(input.source_type),
        json!(input.source_id),
        source.get("version").cloned().unwrap_or(Value::Null),
        json!(original.and_then(|row| opt_text(row, "id"))),
        json!(current.direction),
        source.get("document_date").cloned().unwrap_or(Value::Null),
        source
            .get("accounting_date")
            .cloned()
            .unwrap_or(Value::Null),
        json!(input.tax_point_date),
        json!(input.claim_month),
        json!(input.document_reference),
        json!(input.treatment),
        json!(input.deductible_bps),
        json!(taxable),
        json!(current.ledger),
        json!(deductible),
        json!(current.source_hash),
        json!(evidence_json),
        json!(actor.user_id),
        json!(created_at),
        json!(correction.map(|(_, replaces, _)| replaces.to_owned())),
        json!(correction.map(|(cid, _, _)| cid.to_owned())),
    ];
    VatEntryPlan {
        values,
        tax_minor: current.ledger,
        deductible_minor: deductible,
    }
}

async fn source_guards_ok(
    c: &mut PgConnection,
    actor: &VatCommandActor,
    ports: &VatPorts<'_>,
    command: &CommandKey,
    source_type: &str,
    source: &Value,
) -> Result<(), Error> {
    let version_ok = match source_type {
        "invoice" => {
            guard_ok(
                c,
                FINANCE_GUARD_TAX_SOURCE_VERSION_INVOICE,
                &[
                    source.get("id").cloned().unwrap_or(Value::Null),
                    json!(actor.company_id),
                    source.get("version").cloned().unwrap_or(Value::Null),
                ],
            )
            .await?
        }
        "billing_credit" => {
            guard_ok(
                c,
                FINANCE_GUARD_TAX_SOURCE_VERSION_BILLING,
                &[
                    source.get("id").cloned().unwrap_or(Value::Null),
                    json!(actor.company_id),
                    source.get("version").cloned().unwrap_or(Value::Null),
                ],
            )
            .await?
        }
        _ => {
            let Some(port) = ports.commerce_return_guard else {
                return Err(unavailable());
            };
            let version = num(source, "version")?;
            port.guard_ok(c, actor, command, &text_of(source, "id")?, version)
                .await?
        }
    };
    if !version_ok
        || !guard_ok(
            c,
            FINANCE_GUARD_TAX_PARTY_VERSION,
            &[
                source.get("party_id").cloned().unwrap_or(Value::Null),
                json!(actor.company_id),
                source.get("party_version").cloned().unwrap_or(Value::Null),
            ],
        )
        .await?
        || !guard_ok(
            c,
            FINANCE_GUARD_TAX_PROFILE_STATUTORY,
            &[
                json!(actor.company_id),
                source.get("chart_id").cloned().unwrap_or(Value::Null),
                source
                    .get("accounting_date")
                    .cloned()
                    .unwrap_or(Value::Null),
            ],
        )
        .await?
    {
        return Err(unavailable());
    }
    Ok(())
}

/// Prepare one tax entry draft from a posted source document.
pub async fn prepare_vat_entry(
    c: &mut PgConnection,
    actor: &VatCommandActor,
    facts: &VatCommandFacts,
    command: &CommandKey,
    input: &VatEntryInput,
    now: i64,
    ports: &VatPorts<'_>,
) -> Result<VatEntryResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_company(actor, facts, "finance.write")?;
    let prepared = validate_vat_entry(input).map_err(Error::from)?;
    let id = format!("tax-entry-{}", command.as_str());
    let operation = "finance.tax.prepare";
    let request_hash = fingerprint(actor, operation, &id, &entry_input_json(&prepared));
    if let Some(previous) = replay::<VatEntryResult>(c, command, operation, &request_hash).await? {
        return Ok(previous);
    }
    let current = vat_source(c, actor, &prepared.source_type, &prepared.source_id).await?;
    if num(&current.source, "version")? != prepared.expected_source_version {
        return Err(conflict(
            "VERSION_CONFLICT",
            "The originating document changed. Review its latest evidence.",
        ));
    }
    vat_profile(
        c,
        actor,
        &text_of(&current.source, "chart_id")?,
        &text_of(&current.source, "accounting_date")?,
    )
    .await?;
    let original = if prepared.source_type != "invoice" {
        original_vat_entry(c, actor, &current.source).await?
    } else {
        None
    };
    validate_vat_facts(
        &prepared,
        &current.direction,
        current.ledger,
        &current.source,
        original.as_ref(),
    )?;
    let plan = entry_plan(
        &id,
        &prepared,
        &current,
        original.as_ref(),
        now,
        None,
        actor,
    );
    let family_id = if prepared.source_type == "invoice" {
        text_of(&current.source, "id")?
    } else {
        text_of(&current.source, "invoice_id")?
    };
    source_guards_ok(
        c,
        actor,
        ports,
        command,
        &prepared.source_type,
        &current.source,
    )
    .await?;
    if !guard_ok(
        c,
        FINANCE_GUARD_TAX_FAMILY_CORRECTION_ABSENT,
        &[json!(actor.company_id), json!(family_id)],
    )
    .await?
    {
        return Err(unavailable());
    }
    let result = VatEntryResult {
        id: id.clone(),
        status: "prepared".to_owned(),
        version: 1,
        tax_minor: plan.tax_minor,
        deductible_minor: plan.deductible_minor,
    };
    commit_kind(
        c,
        actor,
        ENTRY_INSERT_KIND,
        plan.values,
        command,
        now,
        operation,
        &id,
        1,
        &request_hash,
        &result,
    )
    .await
}

pub struct ReviewVatEntryRequest<'a> {
    pub actor: &'a VatCommandActor,
    pub facts: &'a VatCommandFacts,
    pub command: &'a CommandKey,
    pub id: &'a str,
    pub action: &'a str,
    pub input: &'a VatReviewInput,
    pub now: i64,
    pub ports: &'a VatPorts<'a>,
}

/// Review (approve/reject) one tax entry draft.
pub async fn review_vat_entry(
    c: &mut PgConnection,
    request: ReviewVatEntryRequest<'_>,
) -> Result<VatReviewResult, Error> {
    let ReviewVatEntryRequest {
        actor,
        facts,
        command,
        id,
        action,
        input,
        now,
        ports,
    } = request;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_company(actor, facts, "finance.approve")?;
    let prepared = validate_vat_review(input).map_err(Error::from)?;
    let operation = format!("finance.tax.{action}");
    let request_hash = fingerprint(actor, &operation, id, &review_input_json(&prepared));
    if let Some(previous) = replay::<VatReviewResult>(c, command, &operation, &request_hash).await?
    {
        return Ok(previous);
    }
    let rows = json_rows(c, RD_TAX_ENTRY, &[json!(id), json!(actor.company_id)]).await?;
    let Some(entry) = rows.into_iter().next() else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "TAX_ENTRY_NOT_FOUND",
            "Tax entry not found in this Company.",
        )
        .into());
    };
    if entry
        .get("correction_id")
        .is_some_and(|value| !value.is_null())
    {
        return Err(conflict(
            "VAT_CORRECTION_WORKFLOW_REQUIRED",
            "Review the complete linked correction together; individual replacement review is unavailable.",
        ));
    }
    if opt_text(&entry, "status").as_deref() != Some("prepared")
        || num(&entry, "version").ok() != Some(prepared.expected_version)
    {
        return Err(conflict(
            "VERSION_CONFLICT",
            "Refresh the tax entry before reviewing it.",
        ));
    }
    if same_person(actor, opt_text(&entry, "prepared_by").as_deref()) {
        return Err(forbidden(
            "INDEPENDENT_APPROVER_REQUIRED",
            "A different Finance person must review tax facts and source evidence.",
        ));
    }
    let mut verified: Option<VatSource> = None;
    if action == "approve" {
        let current = vat_source(
            c,
            actor,
            &opt_text(&entry, "source_type").unwrap_or_default(),
            &text_of(&entry, "source_id")?,
        )
        .await?;
        if current.source_hash != text_of(&entry, "source_hash")? {
            return Err(conflict(
                "TAX_SOURCE_CHANGED",
                "The source changed after preparation. Reject this draft and prepare the current source.",
            ));
        }
        verified = Some(current);
    }
    if !guard_ok(
        c,
        FINANCE_GUARD_TAX_ENTRY_PREPARED,
        &[
            json!(id),
            json!(actor.company_id),
            json!(prepared.expected_version),
        ],
    )
    .await?
    {
        return Err(unavailable());
    }
    if let Some(current) = &verified {
        source_guards_ok(
            c,
            actor,
            ports,
            command,
            &opt_text(&entry, "source_type").unwrap_or_default(),
            &current.source,
        )
        .await?;
    }
    decision_evidence(
        c,
        DecisionEvidenceRequest {
            actor,
            command,
            record_id: id,
            operation: &operation,
            reviewed_version: prepared.expected_version,
            input_json: &review_input_json(&prepared),
            now,
        },
    )
    .await?;
    let status = if action == "approve" {
        "approved"
    } else {
        "rejected"
    };
    let result = VatReviewResult {
        id: id.to_owned(),
        status: status.to_owned(),
        version: prepared.expected_version + 1,
    };
    commit_kind(
        c,
        actor,
        ENTRY_DECISION_KIND,
        vec![
            json!(status),
            json!(actor.user_id),
            json!(prepared.reason),
            json!(now),
            json!(id),
        ],
        command,
        now,
        &operation,
        id,
        prepared.expected_version + 1,
        &request_hash,
        &result,
    )
    .await
}

async fn family_evidence_json(
    c: &mut PgConnection,
    actor: &VatCommandActor,
    family_id: &str,
) -> Result<String, Error> {
    let binds: Vec<Value> = (0..5)
        .flat_map(|_| vec![json!(actor.company_id), json!(family_id)])
        .collect();
    let rows = json_rows(c, RD_TAX_FAMILY_EVIDENCE, &binds).await?;
    let Some(row) = rows.into_iter().next() else {
        return Err(unavailable());
    };
    // The plan returns one `value` text column holding the
    // family JSON; json_rows already parsed the outer row.
    match row.get("value") {
        Some(Value::String(text)) => Ok(text.clone()),
        Some(other) => Ok(other.to_string()),
        None => Ok(row.to_string()),
    }
}

async fn family_guard_ok(
    c: &mut PgConnection,
    actor: &VatCommandActor,
    family_id: &str,
    json: &str,
) -> Result<(), Error> {
    let mut binds: Vec<Value> = (0..5)
        .flat_map(|_| vec![json!(actor.company_id), json!(family_id)])
        .collect();
    binds.push(json!(json));
    if !guard_ok(c, FINANCE_GUARD_TAX_FAMILY_EVIDENCE, &binds).await? {
        return Err(unavailable());
    }
    Ok(())
}

struct CorrectionMember {
    current: VatSource,
    facts: VatEntryInput,
    plan: VatEntryPlan,
}

pub struct PrepareVatCorrectionRequest<'a> {
    pub actor: &'a VatCommandActor,
    pub facts: &'a VatCommandFacts,
    pub command: &'a CommandKey,
    pub entry_id: &'a str,
    pub input: &'a VatCorrectionInput,
    pub now: i64,
    pub ports: &'a VatPorts<'a>,
}

/// Prepare one VAT correction replacing the current approved
/// entry (and its linked return entries together).
pub async fn prepare_vat_correction(
    c: &mut PgConnection,
    request: PrepareVatCorrectionRequest<'_>,
) -> Result<VatCorrectionResult, Error> {
    let PrepareVatCorrectionRequest {
        actor,
        facts,
        command,
        entry_id,
        input,
        now,
        ports,
    } = request;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_company(actor, facts, "finance.write")?;
    let prepared = validate_vat_correction(input).map_err(Error::from)?;
    let id = format!("vat-correction-{}", command.as_str());
    let operation = "finance.vat-correction.prepare";
    let request_hash = fingerprint(
        actor,
        operation,
        &id,
        &correction_input_json(entry_id, &prepared),
    );
    if let Some(previous) =
        replay::<VatCorrectionResult>(c, command, operation, &request_hash).await?
    {
        return Ok(previous);
    }
    let previous_rows = json_rows(
        c,
        RD_TAX_PREVIOUS_ENTRY,
        &[json!(entry_id), json!(actor.company_id)],
    )
    .await?;
    let Some(previous) = previous_rows.into_iter().next() else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "CURRENT_APPROVED_TAX_ENTRY_REQUIRED",
            "Select the latest approved entry in this Company.",
        )
        .into());
    };
    if num(&previous, "version")? != prepared.expected_entry_version {
        return Err(conflict(
            "VERSION_CONFLICT",
            "The reviewed entry changed. Refresh its current revision.",
        ));
    }
    let previous_type = opt_text(&previous, "source_type").unwrap_or_default();
    let current = vat_source(c, actor, &previous_type, &text_of(&previous, "source_id")?).await?;
    if num(&current.source, "version")? != prepared.expected_source_version {
        return Err(conflict(
            "VERSION_CONFLICT",
            "The originating document changed. Review its latest evidence.",
        ));
    }
    vat_profile(
        c,
        actor,
        &text_of(&previous, "chart_id")?,
        &text_of(&previous, "accounting_date")?,
    )
    .await?;
    let family_id = if previous_type == "invoice" {
        text_of(&previous, "source_id")?
    } else {
        text_of(&current.source, "invoice_id")?
    };
    let family_json = family_evidence_json(c, actor, &family_id).await?;
    let family: Value = serde_json::from_str(&family_json).map_err(|_| unavailable())?;
    let pending = json_rows(
        c,
        RD_TAX_PENDING_FAMILY,
        &[json!(actor.company_id), json!(family_id)],
    )
    .await?;
    if !pending.is_empty() {
        return Err(conflict(
            "VAT_CORRECTION_PENDING",
            "Review or reject the pending correction for this document family first.",
        ));
    }
    let entries = family
        .get("entries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let returns = family
        .get("returns")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let billing_credits = family
        .get("billingCredits")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let has_entry = |source_type: &str, source_id: &str| {
        entries.iter().any(|entry| {
            opt_text(entry, "source_type").as_deref() == Some(source_type)
                && opt_text(entry, "source_id").as_deref() == Some(source_id)
        })
    };
    let family_blocked = billing_credits.iter().any(|row| {
        opt_text(row, "status").as_deref() == Some("posted")
            && !has_entry("billing_credit", &opt_text(row, "id").unwrap_or_default())
    }) || entries
        .iter()
        .any(|entry| opt_text(entry, "status").as_deref() == Some("prepared"))
        || returns.iter().any(|row| {
            opt_text(row, "status").as_deref() == Some("posted")
                && !has_entry("commerce_return", &opt_text(row, "id").unwrap_or_default())
        });
    if family_blocked {
        return Err(conflict(
            "VAT_FAMILY_REVIEW_REQUIRED",
            "Review every posted invoice/return VAT entry before correcting this document family.",
        ));
    }
    if returns.len() > 1000 {
        return Err(invalid(
            "VAT_CORRECTION_LIMIT",
            "This document family requires a larger-volume correction adapter.",
        ));
    }
    let related: Vec<Value> = if previous_type == "invoice" {
        entries
            .iter()
            .filter(|entry| opt_text(entry, "source_type").as_deref() != Some("invoice"))
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    if related.len() >= 100 {
        return Err(invalid(
            "VAT_CORRECTION_LIMIT",
            "A correction may replace at most 100 linked VAT entries together.",
        ));
    }
    let make_facts = |source_type: &str,
                      source_id: &str,
                      expected_version: i64,
                      treatment: &str,
                      deductible_bps: i64,
                      legal_basis: &str|
     -> VatEntryInput {
        VatEntryInput {
            source_type: source_type.to_owned(),
            source_id: source_id.to_owned(),
            expected_source_version: expected_version,
            tax_point_date: prepared.tax_point_date.clone(),
            claim_month: prepared.claim_month.clone(),
            document_reference: prepared.document_reference.clone(),
            treatment: treatment.to_owned(),
            deductible_bps,
            legal_basis: legal_basis.to_owned(),
            tax_point_evidence: prepared.tax_point_evidence.clone(),
            document_evidence: prepared.document_evidence.clone(),
        }
    };
    let root_facts = make_facts(
        &previous_type,
        &text_of(&previous, "source_id")?,
        prepared.expected_source_version,
        &prepared.treatment,
        prepared.deductible_bps,
        &prepared.legal_basis,
    );
    let root_original = if previous_type != "invoice" {
        original_vat_entry(c, actor, &current.source).await?
    } else {
        None
    };
    validate_vat_facts(
        &root_facts,
        &current.direction,
        current.ledger,
        &current.source,
        root_original.as_ref(),
    )?;
    let root_id = format!("{id}-entry-0");
    let mut replacement_original = previous.clone();
    if let Some(object) = replacement_original.as_object_mut() {
        object.insert("id".to_owned(), json!(root_id));
        object.insert("tax_point_date".to_owned(), json!(prepared.tax_point_date));
        object.insert("claim_month".to_owned(), json!(prepared.claim_month));
        object.insert(
            "document_reference".to_owned(),
            json!(prepared.document_reference),
        );
        object.insert("treatment".to_owned(), json!(prepared.treatment));
        object.insert("deductible_bps".to_owned(), json!(prepared.deductible_bps));
    }
    let root_plan = entry_plan(
        &root_id,
        &root_facts,
        &current,
        root_original.as_ref(),
        now,
        Some((&id, &text_of(&previous, "id")?, &prepared.reason)),
        actor,
    );
    let mut members = vec![CorrectionMember {
        current,
        facts: root_facts,
        plan: root_plan,
    }];
    for old in related {
        let old_type = opt_text(&old, "source_type").unwrap_or_default();
        let old_source = vat_source(c, actor, &old_type, &text_of(&old, "source_id")?).await?;
        let evidence: Value =
            serde_json::from_str(&text_of(&old, "evidence_json")?).map_err(|_| unavailable())?;
        let old_facts = evidence.get("facts").cloned().unwrap_or(Value::Null);
        let mut new_facts = VatEntryInput {
            source_type: old_type.clone(),
            source_id: text_of(&old, "source_id")?,
            expected_source_version: num(&old_source.source, "version")?,
            tax_point_date: opt_text(&old_facts, "taxPointDate").unwrap_or_default(),
            claim_month: opt_text(&old_facts, "claimMonth").unwrap_or_default(),
            document_reference: opt_text(&old_facts, "documentReference").unwrap_or_default(),
            treatment: prepared.treatment.clone(),
            deductible_bps: prepared.deductible_bps,
            legal_basis: prepared.legal_basis.clone(),
            tax_point_evidence: opt_text(&old_facts, "taxPointEvidence").unwrap_or_default(),
            document_evidence: opt_text(&old_facts, "documentEvidence").unwrap_or_default(),
        };
        validate_vat_entry(&new_facts).map_err(Error::from)?;
        let validated = validate_vat_entry(&new_facts).map_err(Error::from)?;
        new_facts = validated;
        validate_vat_facts(
            &new_facts,
            &old_source.direction,
            old_source.ledger,
            &old_source.source,
            Some(&replacement_original),
        )?;
        let member_id = format!("{id}-entry-{}", members.len());
        let plan = entry_plan(
            &member_id,
            &new_facts,
            &old_source,
            Some(&replacement_original),
            now,
            Some((&id, &text_of(&old, "id")?, &prepared.reason)),
            actor,
        );
        members.push(CorrectionMember {
            current: old_source,
            facts: new_facts,
            plan,
        });
    }
    family_guard_ok(c, actor, &family_id, &family_json).await?;
    if !guard_ok(
        c,
        FINANCE_GUARD_TAX_CURRENT_ENTRY_APPROVED,
        &[
            json!(entry_id),
            json!(actor.company_id),
            json!(prepared.expected_entry_version),
        ],
    )
    .await?
        || !guard_ok(
            c,
            FINANCE_GUARD_TAX_VAT_CORRECTION_VOLUME,
            &[json!(actor.company_id)],
        )
        .await?
    {
        return Err(unavailable());
    }
    for member in &members {
        source_guards_ok(
            c,
            actor,
            ports,
            command,
            &member.facts.source_type,
            &member.current.source,
        )
        .await?;
    }
    let mut values: Vec<Value> = vec![
        json!(id),
        json!(actor.company_id),
        previous.get("chart_id").cloned().unwrap_or(Value::Null),
        json!(entry_id),
        json!(family_id),
        json!(prepared.reason),
        json!(family_json),
        json!(actor.user_id),
        json!(now),
        json!(members.len() as i64),
    ];
    for member in &members {
        values.extend(member.plan.values.iter().cloned());
    }
    let result = VatCorrectionResult {
        id: id.clone(),
        status: "prepared".to_owned(),
        version: 1,
        entry_count: members.len() as i64,
    };
    commit_kind(
        c,
        actor,
        CORRECTION_PREPARE_KIND,
        values,
        command,
        now,
        operation,
        &id,
        1,
        &request_hash,
        &result,
    )
    .await
}

pub struct ReviewVatCorrectionRequest<'a> {
    pub actor: &'a VatCommandActor,
    pub facts: &'a VatCommandFacts,
    pub command: &'a CommandKey,
    pub id: &'a str,
    pub action: &'a str,
    pub input: &'a VatReviewInput,
    pub now: i64,
    pub ports: &'a VatPorts<'a>,
}

/// Review (approve/reject) one VAT correction.
pub async fn review_vat_correction(
    c: &mut PgConnection,
    request: ReviewVatCorrectionRequest<'_>,
) -> Result<VatCorrectionResult, Error> {
    let ReviewVatCorrectionRequest {
        actor,
        facts,
        command,
        id,
        action,
        input,
        now,
        ports,
    } = request;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_company(actor, facts, "finance.approve")?;
    let prepared = validate_vat_review(input).map_err(Error::from)?;
    let operation = format!("finance.vat-correction.{action}");
    let request_hash = fingerprint(actor, &operation, id, &review_input_json(&prepared));
    if let Some(previous) =
        replay::<VatCorrectionResult>(c, command, &operation, &request_hash).await?
    {
        return Ok(previous);
    }
    let rows = json_rows(c, RD_TAX_CORRECTION, &[json!(id), json!(actor.company_id)]).await?;
    let Some(correction) = rows.into_iter().next() else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "VAT_CORRECTION_NOT_FOUND",
            "VAT correction not found in this Company.",
        )
        .into());
    };
    if opt_text(&correction, "status").as_deref() != Some("prepared")
        || num(&correction, "version").ok() != Some(prepared.expected_version)
    {
        return Err(conflict(
            "VERSION_CONFLICT",
            "Refresh the correction before reviewing it.",
        ));
    }
    if same_person(actor, opt_text(&correction, "prepared_by").as_deref()) {
        return Err(forbidden(
            "INDEPENDENT_APPROVER_REQUIRED",
            "A different Finance person must review the complete linked correction.",
        ));
    }
    let entries = json_rows(c, RD_TAX_REGISTER_REPLACEMENT_ENTRIES, &[json!(id)]).await?;
    if entries.is_empty()
        || entries.len() > 100
        || entries
            .iter()
            .any(|entry| opt_text(entry, "status").as_deref() != Some("prepared"))
    {
        return Err(conflict(
            "VAT_CORRECTION_INCOMPLETE",
            "The correction's replacement entries are incomplete.",
        ));
    }
    let mut verified_sources: Vec<VatSource> = Vec::new();
    let mut verified_family_json: Option<String> = None;
    if action == "approve" {
        let family_id = text_of(&correction, "family_source_id")?;
        let json = family_evidence_json(c, actor, &family_id).await?;
        if json != text_of(&correction, "family_evidence_json")? {
            return Err(conflict(
                "VAT_CORRECTION_STALE",
                "The source family changed. Reject this correction and prepare the current evidence.",
            ));
        }
        verified_family_json = Some(json);
        for entry in &entries {
            let current = vat_source(
                c,
                actor,
                &opt_text(entry, "source_type").unwrap_or_default(),
                &text_of(entry, "source_id")?,
            )
            .await?;
            if current.source_hash != text_of(entry, "source_hash")? {
                return Err(conflict(
                    "TAX_SOURCE_CHANGED",
                    "A source changed after preparation. Reject the complete correction and prepare it again.",
                ));
            }
            verified_sources.push(current);
        }
    }
    if !guard_ok(
        c,
        FINANCE_GUARD_TAX_VAT_CORRECTION_PREPARED,
        &[
            json!(id),
            json!(actor.company_id),
            json!(prepared.expected_version),
        ],
    )
    .await?
        || !guard_ok(
            c,
            FINANCE_GUARD_TAX_CORRECTION_FAMILY,
            &[
                json!(id),
                json!(serde_json::to_string(&entries).map_err(|_| unavailable())?),
            ],
        )
        .await?
    {
        return Err(unavailable());
    }
    if let Some(json) = &verified_family_json {
        family_guard_ok(c, actor, &text_of(&correction, "family_source_id")?, json).await?;
        for (index, current) in verified_sources.iter().enumerate() {
            source_guards_ok(
                c,
                actor,
                ports,
                command,
                &opt_text(&entries[index], "source_type").unwrap_or_default(),
                &current.source,
            )
            .await?;
        }
    }
    decision_evidence(
        c,
        DecisionEvidenceRequest {
            actor,
            command,
            record_id: id,
            operation: &operation,
            reviewed_version: prepared.expected_version,
            input_json: &review_input_json(&prepared),
            now,
        },
    )
    .await?;
    let status = if action == "approve" {
        "approved"
    } else {
        "rejected"
    };
    let result = VatCorrectionResult {
        id: id.to_owned(),
        status: status.to_owned(),
        version: prepared.expected_version + 1,
        entry_count: entries.len() as i64,
    };
    commit_kind(
        c,
        actor,
        CORRECTION_DECIDE_KIND,
        vec![
            json!(status),
            json!(actor.user_id),
            json!(prepared.reason),
            json!(now),
            json!(id),
            json!(status),
            json!(actor.user_id),
            json!(prepared.reason),
            json!(now),
            json!(id),
        ],
        command,
        now,
        &operation,
        id,
        prepared.expected_version + 1,
        &request_hash,
        &result,
    )
    .await
}

struct VatRegisterFacts {
    json: String,
    entries: Vec<Value>,
    source_hash: String,
}

async fn full_register(
    c: &mut PgConnection,
    actor: &VatCommandActor,
    chart_id: &str,
    filing_month: &str,
) -> Result<VatRegisterFacts, Error> {
    let rows = json_rows(
        c,
        RD_TAX_REGISTER_JSON,
        &[
            json!(actor.company_id),
            json!(chart_id),
            json!(filing_month),
        ],
    )
    .await?;
    let Some(row) = rows.into_iter().next() else {
        return Err(unavailable());
    };
    let json_text = match row.get("value") {
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
        None => row.to_string(),
    };
    let entries: Vec<Value> = serde_json::from_str(&json_text).map_err(|_| unavailable())?;
    if entries.len() > 1000 {
        return Err(invalid(
            "VAT_PACKAGE_LIMIT",
            "Split/review this register through a larger-volume adapter before preparing more than 1,000 records.",
        ));
    }
    let source_hash = sha256_hex(&json_text);
    Ok(VatRegisterFacts {
        json: json_text,
        entries,
        source_hash,
    })
}

struct VatReconciliationFacts {
    rows: Vec<Value>,
    ready: bool,
    json: String,
}

async fn vat_reconciliation(
    c: &mut PgConnection,
    actor: &VatCommandActor,
    chart_id: &str,
    effective_date: &str,
    end_date: &str,
) -> Result<VatReconciliationFacts, Error> {
    let args = [json!(actor.company_id),
        json!(chart_id),
        json!(effective_date),
        json!(end_date)];
    let binds: Vec<Value> = args.iter().cloned().cycle().take(16).collect();
    let rows = json_rows(c, RD_TAX_REGISTER_RECONCILIATION_ROWS, &binds).await?;
    let missing_binds: Vec<Value> = args.iter().cloned().cycle().take(12).collect();
    let missing_rows = json_rows(c, RD_TAX_REGISTER_MISSING_SOURCES, &missing_binds).await?;
    let missing = missing_rows
        .first()
        .and_then(|row| row.get("count").cloned())
        .and_then(|value| match value {
            Value::Number(number) => number.as_i64(),
            Value::String(text) => text.parse().ok(),
            _ => None,
        })
        .unwrap_or(0);
    let pending_rows = json_rows(
        c,
        RD_TAX_PENDING_CORRECTION_COUNT,
        &[json!(actor.company_id), json!(chart_id), json!(end_date)],
    )
    .await?;
    let pending = pending_rows
        .first()
        .and_then(|row| row.get("count").cloned())
        .and_then(|value| match value {
            Value::Number(number) => number.as_i64(),
            Value::String(text) => text.parse().ok(),
            _ => None,
        })
        .unwrap_or(0);
    let ready = missing == 0
        && pending == 0
        && rows.iter().all(|row| {
            let ledger = row.get("ledger_minor").and_then(Value::as_i64);
            let register = row.get("register_minor").and_then(Value::as_i64);
            ledger.is_some() && ledger == register
        });
    let json = format!(
        "{{\"rows\":{},\"missing\":{},\"pendingCorrections\":{},\"ready\":{}}}",
        Value::Array(rows.clone()),
        missing,
        pending,
        ready
    );
    Ok(VatReconciliationFacts { rows, ready, json })
}

async fn reconciliation_guards_ok(
    c: &mut PgConnection,
    actor: &VatCommandActor,
    chart_id: &str,
    effective_date: &str,
    end_date: &str,
    rows: &[Value],
) -> Result<(), Error> {
    let args = [json!(actor.company_id),
        json!(chart_id),
        json!(effective_date),
        json!(end_date)];
    let evidence_binds: Vec<Value> = args
        .iter()
        .cloned()
        .cycle()
        .take(16)
        .chain(std::iter::once(json!(
            serde_json::to_string(&Value::Array(rows.to_vec())).map_err(|_| unavailable())?
        )))
        .collect();
    if !guard_ok(
        c,
        FINANCE_GUARD_TAX_RECONCILIATION_EVIDENCE,
        &evidence_binds,
    )
    .await?
        || !guard_ok(
            c,
            FINANCE_GUARD_TAX_MISSING_SOURCES,
            &args.iter().cloned().cycle().take(12).collect::<Vec<_>>(),
        )
        .await?
        || !guard_ok(
            c,
            FINANCE_GUARD_TAX_PENDING_CORRECTIONS,
            &[json!(actor.company_id), json!(chart_id), json!(end_date)],
        )
        .await?
    {
        return Err(unavailable());
    }
    Ok(())
}

fn result_facts_json(result: &VatResultFacts) -> String {
    format!(
        "{{\"outputVatMinor\":{},\"inputVatMinor\":{},\"deductibleInputMinor\":{},\"disallowedInputMinor\":{},\"netMinor\":{},\"payableMinor\":{},\"creditMinor\":{}}}",
        result.output_vat_minor,
        result.input_vat_minor,
        result.deductible_input_minor,
        result.disallowed_input_minor,
        result.net_minor,
        result.payable_minor,
        result.credit_minor,
    )
}

async fn package_row(
    c: &mut PgConnection,
    actor: &VatCommandActor,
    id: &str,
) -> Result<Option<Value>, Error> {
    let rows = json_rows(c, RD_TAX_PACKAGE, &[json!(id), json!(actor.company_id)]).await?;
    Ok(rows.into_iter().next())
}

fn required_package(row: Option<Value>) -> Result<Value, Error> {
    row.ok_or_else(|| {
        BusinessError::new(
            FailureKind::NotFound,
            "VAT_PACKAGE_NOT_FOUND",
            "VAT preparation package not found in this Company.",
        )
        .into()
    })
}

/// Prepare one monthly VAT package draft.
pub async fn prepare_vat_package(
    c: &mut PgConnection,
    actor: &VatCommandActor,
    facts: &VatCommandFacts,
    command: &CommandKey,
    input: &VatPackageInput,
    now: i64,
) -> Result<VatPackageResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_company(actor, facts, "finance.write")?;
    let prepared = validate_vat_package(input).map_err(Error::from)?;
    let id = format!("vat-package-{}", command.as_str());
    let operation = "finance.vat-package.prepare";
    let request_hash = fingerprint(actor, operation, &id, &package_input_json(&prepared));
    if let Some(previous) = replay::<VatPackageResult>(c, command, operation, &request_hash).await?
    {
        return Ok(previous);
    }
    let (start, end) = month_dates(&prepared.filing_month);
    let profile = vat_profile(c, actor, &prepared.chart_id, &start).await?;
    let register = full_register(c, actor, &prepared.chart_id, &prepared.filing_month).await?;
    if register
        .entries
        .iter()
        .any(|entry| opt_text(entry, "status").as_deref() != Some("approved"))
    {
        return Err(conflict(
            "VAT_REVIEW_REQUIRED",
            "Review or reject every prepared entry in the filing month first.",
        ));
    }
    let effective_date = text_of(&profile, "effective_date")?;
    let reconciliation =
        vat_reconciliation(c, actor, &prepared.chart_id, &effective_date, &end).await?;
    if !reconciliation.ready {
        return Err(conflict(
            "VAT_GL_RECONCILIATION_REQUIRED",
            "Review all source VAT records and resolve tax-account differences before preparing the return.",
        ));
    }
    let mut original: Option<Value> = None;
    if prepared.filing_kind == "additional" {
        let Some(original_id) = &prepared.original_package_id else {
            return Err(invalid(
                "ORIGINAL_PACKAGE_REQUIRED",
                "Select the previously filed original return.",
            ));
        };
        let row = required_package(package_row(c, actor, original_id).await?)?;
        let ok = matches!(opt_text(&row, "status").as_deref(), Some("filed" | "paid"))
            && opt_text(&row, "chart_id").as_deref() == Some(prepared.chart_id.as_str())
            && opt_text(&row, "filing_month").as_deref() == Some(prepared.filing_month.as_str())
            && opt_text(&row, "filing_kind").as_deref() == Some("original");
        if !ok {
            return Err(conflict(
                "ORIGINAL_PACKAGE_NOT_FILED",
                "An additional return must reference the filed original for the same ledger and month.",
            ));
        }
        original = Some(row);
    } else if prepared.original_package_id.is_some() {
        return Err(invalid(
            "ORIGINAL_PACKAGE_INVALID",
            "An original return cannot reference another package.",
        ));
    }
    let total = |direction: &str, column: &str| -> i64 {
        register
            .entries
            .iter()
            .filter(|entry| opt_text(entry, "direction").as_deref() == Some(direction))
            .map(|entry| num(entry, column).unwrap_or(0))
            .sum()
    };
    let output_vat = total("output", "tax_minor");
    let input_vat = total("input", "tax_minor");
    let deductible_input = total("input", "deductible_minor");
    let net = output_vat - deductible_input;
    let result = VatResultFacts {
        output_vat_minor: output_vat,
        input_vat_minor: input_vat,
        deductible_input_minor: deductible_input,
        disallowed_input_minor: input_vat - deductible_input,
        net_minor: net,
        payable_minor: net.max(0),
        credit_minor: (-net).max(0),
    };
    let prior_filed = original
        .as_ref()
        .and_then(|row| text_of(row, "snapshot_json").ok())
        .and_then(|json| serde_json::from_str::<Value>(&json).ok())
        .and_then(|snapshot| snapshot.get("result").cloned())
        .unwrap_or(Value::Null);
    let snapshot_json = format!(
        "{{\"register\":{},\"reconciliation\":{},\"profileId\":{},\"result\":{},\"priorFiledResult\":{},\"preparationOnly\":true,\"officialFormatValidated\":false,\"priorCreditsIncluded\":false}}",
        register.json,
        reconciliation.json,
        value_json(&profile, "id"),
        result_facts_json(&result),
        prior_filed,
    );
    if !guard_ok(
        c,
        FINANCE_GUARD_TAX_REGISTER_JSON,
        &[
            json!(actor.company_id),
            json!(prepared.chart_id),
            json!(prepared.filing_month),
            json!(register.json),
        ],
    )
    .await?
    {
        return Err(unavailable());
    }
    reconciliation_guards_ok(
        c,
        actor,
        &prepared.chart_id,
        &effective_date,
        &end,
        &reconciliation.rows,
    )
    .await?;
    if !guard_ok(
        c,
        FINANCE_GUARD_TAX_PROFILE_APPROVED,
        &[
            profile.get("id").cloned().unwrap_or(Value::Null),
            json!(actor.company_id),
        ],
    )
    .await?
    {
        return Err(unavailable());
    }
    let run_id = format!("vat-calc-{}", command.as_str());
    let register_ids: Vec<String> = register
        .entries
        .iter()
        .map(|entry| format!("\"{}\"", opt_text(entry, "id").unwrap_or_default()))
        .collect();
    let event_uuid = new_uuid(c).await?;
    let values = vec![
        json!(run_id),
        json!(actor.company_id),
        json!(actor.holding_id),
        json!(register.source_hash),
        json!(format!(
            "{{\"registerEntryIds\":[{}]}}",
            register_ids.join(",")
        )),
        json!(result_facts_json(&result)),
        json!(
            "{\"engine\":\"source-vat-register-v1\",\"preparationOnly\":true,\"priorCreditsIncluded\":false}"
        ),
        json!(actor.user_id),
        json!(now),
        json!(now),
        json!(id),
        json!(actor.company_id),
        json!(prepared.filing_kind),
        json!(run_id),
        json!(end),
        json!(actor.user_id),
        json!(now),
        json!(now),
        json!(prepared.chart_id),
        json!(prepared.filing_month),
        json!(register.source_hash),
        json!(snapshot_json),
        json!(original.as_ref().and_then(|row| opt_text(row, "id"))),
        json!(format!(
            "{{\"preparationReason\":{}}}",
            json_string(&prepared.reason)
        )),
        json!(event_uuid),
        json!(id),
        json!(command.as_str()),
        json!(1),
        json!("prepare"),
        json!(actor.user_id),
        json!(format!(
            "{{\"sourceHash\":{},\"reason\":{}}}",
            json_string(&register.source_hash),
            json_string(&prepared.reason)
        )),
        json!(now),
    ];
    let package_result = VatPackageResult {
        id: id.clone(),
        status: "prepared".to_owned(),
        version: 1,
        result: result.clone(),
    };
    commit_kind(
        c,
        actor,
        PACKAGE_PREPARE_KIND,
        values,
        command,
        now,
        operation,
        &id,
        1,
        &request_hash,
        &package_result,
    )
    .await
}

async fn package_stale_rechecks(
    c: &mut PgConnection,
    actor: &VatCommandActor,
    pack: &Value,
) -> Result<(VatRegisterFacts, Value, VatReconciliationFacts), Error> {
    let register = full_register(
        c,
        actor,
        &text_of(pack, "chart_id")?,
        &text_of(pack, "filing_month")?,
    )
    .await?;
    if register.source_hash != text_of(pack, "source_hash")? {
        return Err(conflict(
            "VAT_PACKAGE_STALE",
            "The register changed after preparation. Supersede this package and prepare a new version.",
        ));
    }
    let snapshot: Value =
        serde_json::from_str(&text_of(pack, "snapshot_json")?).map_err(|_| unavailable())?;
    let (start, _end) = month_dates(&text_of(pack, "filing_month")?);
    let current_profile = vat_profile(c, actor, &text_of(pack, "chart_id")?, &start).await?;
    let current = vat_reconciliation(
        c,
        actor,
        &text_of(pack, "chart_id")?,
        &text_of(&current_profile, "effective_date")?,
        &text_of(pack, "effective_date")?,
    )
    .await?;
    let stored_reconciliation = snapshot
        .get("reconciliation")
        .map(Value::to_string)
        .unwrap_or_default();
    if !current.ready || sha256_hex(&current.json) != sha256_hex(&stored_reconciliation) {
        return Err(conflict(
            "VAT_PACKAGE_STALE",
            "The posted VAT evidence changed after preparation.",
        ));
    }
    Ok((register, current_profile, current))
}

/// Approve one prepared VAT package for export.
pub async fn approve_vat_package(
    c: &mut PgConnection,
    actor: &VatCommandActor,
    facts: &VatCommandFacts,
    command: &CommandKey,
    id: &str,
    input: &VatReviewInput,
    now: i64,
) -> Result<VatReviewResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_company(actor, facts, "finance.approve")?;
    let prepared = validate_vat_review(input).map_err(Error::from)?;
    let operation = "finance.vat-package.approve";
    let request_hash = fingerprint(actor, operation, id, &review_input_json(&prepared));
    if let Some(previous) = replay::<VatReviewResult>(c, command, operation, &request_hash).await? {
        return Ok(previous);
    }
    let pack = required_package(package_row(c, actor, id).await?)?;
    if opt_text(&pack, "status").as_deref() != Some("prepared")
        || num(&pack, "version").ok() != Some(prepared.expected_version)
    {
        return Err(conflict(
            "VERSION_CONFLICT",
            "Refresh the package before review.",
        ));
    }
    if same_person(actor, opt_text(&pack, "prepared_by").as_deref()) {
        return Err(forbidden(
            "INDEPENDENT_APPROVER_REQUIRED",
            "A different Finance approver must review the VAT package.",
        ));
    }
    let (register, current_profile, current) = package_stale_rechecks(c, actor, &pack).await?;
    if !guard_ok(
        c,
        FINANCE_GUARD_TAX_STATUTORY_PACKAGE_PREPARED,
        &[
            json!(id),
            json!(actor.company_id),
            json!(prepared.expected_version),
        ],
    )
    .await?
        || !guard_ok(
            c,
            FINANCE_GUARD_TAX_CALCULATION_PREPARED,
            &[
                pack.get("calculation_run_id")
                    .cloned()
                    .unwrap_or(Value::Null),
                json!(actor.company_id),
            ],
        )
        .await?
        || !guard_ok(
            c,
            FINANCE_GUARD_TAX_REGISTER_JSON,
            &[
                json!(actor.company_id),
                pack.get("chart_id").cloned().unwrap_or(Value::Null),
                pack.get("filing_month").cloned().unwrap_or(Value::Null),
                json!(register.json),
            ],
        )
        .await?
    {
        return Err(unavailable());
    }
    reconciliation_guards_ok(
        c,
        actor,
        &text_of(&pack, "chart_id")?,
        &text_of(&current_profile, "effective_date")?,
        &text_of(&pack, "effective_date")?,
        &current.rows,
    )
    .await?;
    decision_evidence(
        c,
        DecisionEvidenceRequest {
            actor,
            command,
            record_id: id,
            operation,
            reviewed_version: prepared.expected_version,
            input_json: &review_input_json(&prepared),
            now,
        },
    )
    .await?;
    let result = VatReviewResult {
        id: id.to_owned(),
        status: "approved_for_export".to_owned(),
        version: prepared.expected_version + 1,
    };
    commit_kind(
        c,
        actor,
        PACKAGE_APPROVE_KIND,
        vec![
            json!(actor.user_id),
            json!(actor.user_id),
            json!(prepared.reason),
            json!(now),
            json!(id),
            json!(actor.user_id),
            json!(actor.user_id),
            json!(now),
            pack.get("calculation_run_id")
                .cloned()
                .unwrap_or(Value::Null),
        ],
        command,
        now,
        operation,
        id,
        prepared.expected_version + 1,
        &request_hash,
        &result,
    )
    .await
}

fn export_csv_cell(value: &str) -> String {
    let mut text = value.to_owned();
    let trimmed = text.trim_start();
    let dangerous = trimmed.starts_with(['=', '+', '@', '-']);
    let numeric_negative = {
        let body = trimmed.strip_prefix('-').unwrap_or(trimmed);
        let (whole, fraction) = match body.split_once('.') {
            Some((whole, fraction)) => (whole, Some(fraction)),
            None => (body, None),
        };
        trimmed.starts_with('-')
            && !whole.is_empty()
            && whole.bytes().all(|byte| byte.is_ascii_digit())
            && fraction.is_none_or(|fraction| {
                !fraction.is_empty() && fraction.bytes().all(|byte| byte.is_ascii_digit())
            })
    };
    if dangerous && !numeric_negative {
        text = format!("'{text}");
    }
    format!("\"{}\"", text.replace('"', "\"\""))
}

/// Export the approved VAT workpaper CSV and record the export.
pub async fn export_vat_package(
    c: &mut PgConnection,
    actor: &VatCommandActor,
    facts: &VatCommandFacts,
    command: &CommandKey,
    id: &str,
    input: &VatReviewInput,
    now: i64,
) -> Result<VatExportResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_company(actor, facts, "finance.write")?;
    let prepared = validate_vat_review(input).map_err(Error::from)?;
    let operation = "finance.vat-package.export";
    let request_hash = fingerprint(actor, operation, id, &review_input_json(&prepared));
    if let Some(previous) = replay::<VatExportResult>(c, command, operation, &request_hash).await? {
        return Ok(previous);
    }
    let pack = required_package(package_row(c, actor, id).await?)?;
    if opt_text(&pack, "status").as_deref() != Some("approved_for_export")
        || num(&pack, "version").ok() != Some(prepared.expected_version)
    {
        return Err(conflict(
            "VERSION_CONFLICT",
            "Only the current independently approved package can be exported.",
        ));
    }
    let (register, current_profile, current) = package_stale_rechecks(c, actor, &pack).await?;
    let snapshot: Value =
        serde_json::from_str(&text_of(&pack, "snapshot_json")?).map_err(|_| unavailable())?;
    let snapshot_register = snapshot
        .get("register")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let snapshot_result = snapshot.get("result").cloned().unwrap_or(Value::Null);
    let num_field =
        |row: &Value, column: &str| -> String { minor_to_decimal(num(row, column).unwrap_or(0)) };
    let text_field = |row: &Value, column: &str| -> String {
        row.get(column)
            .map(|value| match value {
                Value::String(text) => text.clone(),
                Value::Null => String::new(),
                other => other.to_string(),
            })
            .unwrap_or_default()
    };
    let mut rows: Vec<Vec<String>> = vec![
        vec![
            "ERPX ภ.พ.30 กระดาษทำการเพื่อให้คนตรวจและกรอกยื่น".to_owned(),
            "THB".to_owned(),
            text_of(&pack, "filing_month")?,
            "ไม่รวมเครดิตยกมา / ไม่ใช่ไฟล์นำเข้ากรมสรรพากร".to_owned(),
        ],
        vec![
            "เอกสาร".into(),
            "วันที่เอกสาร".into(),
            "วันบัญชี".into(),
            "วันเกิด VAT".into(),
            "เดือนใช้สิทธิ".into(),
            "ประเภท".into(),
            "ฐานภาษี".into(),
            "VAT".into(),
            "ภาษีซื้อใช้สิทธิ".into(),
            "เหตุผลตรวจ".into(),
        ],
    ];
    for entry in &snapshot_register {
        rows.push(vec![
            text_field(entry, "document_reference"),
            text_field(entry, "document_date"),
            text_field(entry, "accounting_date"),
            text_field(entry, "tax_point_date"),
            text_field(entry, "claim_month"),
            text_field(entry, "treatment"),
            num_field(entry, "taxable_minor"),
            num_field(entry, "tax_minor"),
            if opt_text(entry, "direction").as_deref() == Some("input") {
                num_field(entry, "deductible_minor")
            } else {
                String::new()
            },
            text_field(entry, "review_reason"),
        ]);
    }
    let result_num =
        |column: &str| -> String { minor_to_decimal(num(&snapshot_result, column).unwrap_or(0)) };
    rows.push(vec!["ภาษีขาย".into(), result_num("outputVatMinor")]);
    rows.push(vec![
        "ภาษีซื้อใช้สิทธิ".into(),
        result_num("deductibleInputMinor"),
    ]);
    rows.push(vec![
        "ภาษีสุทธิก่อนเครดิตและปรับตามแบบ".into(),
        result_num("netMinor"),
    ]);
    let mut content = String::from("\u{feff}");
    content.push_str(
        &rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|cell| export_csv_cell(cell))
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .collect::<Vec<_>>()
            .join("\r\n"),
    );
    content.push_str("\r\n");
    let export_hash = sha256_hex(&content);
    if !guard_ok(
        c,
        FINANCE_GUARD_TAX_STATUTORY_PACKAGE_APPROVED_FOR_EXPORT,
        &[
            json!(id),
            json!(actor.company_id),
            json!(prepared.expected_version),
        ],
    )
    .await?
        || !guard_ok(
            c,
            FINANCE_GUARD_TAX_REGISTER_JSON,
            &[
                json!(actor.company_id),
                pack.get("chart_id").cloned().unwrap_or(Value::Null),
                pack.get("filing_month").cloned().unwrap_or(Value::Null),
                json!(register.json),
            ],
        )
        .await?
    {
        return Err(unavailable());
    }
    reconciliation_guards_ok(
        c,
        actor,
        &text_of(&pack, "chart_id")?,
        &text_of(&current_profile, "effective_date")?,
        &text_of(&pack, "effective_date")?,
        &current.rows,
    )
    .await?;
    let event_uuid = new_uuid(c).await?;
    let result = VatExportResult {
        id: id.to_owned(),
        status: "exported".to_owned(),
        version: prepared.expected_version + 1,
        filename: format!(
            "ERPX-PP30-workpaper-{}.csv",
            text_of(&pack, "filing_month")?
        ),
        content: content.clone(),
        export_hash: export_hash.clone(),
    };
    commit_kind(
        c,
        actor,
        PACKAGE_EXPORT_KIND,
        vec![
            json!(content),
            json!(export_hash),
            json!(now),
            json!(id),
            json!(event_uuid),
            json!(id),
            json!(command.as_str()),
            json!(prepared.expected_version + 1),
            json!("export"),
            json!(actor.user_id),
            json!(format!(
                "{{\"exportHash\":{},\"reason\":{}}}",
                json_string(&export_hash),
                json_string(&prepared.reason)
            )),
            json!(now),
        ],
        command,
        now,
        operation,
        id,
        prepared.expected_version + 1,
        &request_hash,
        &result,
    )
    .await
}

/// Days-from-civil (Howard Hinnant) for the filing timestamp.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = ((month + 9) % 12) as i64;
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Record the filing receipt against the exported package.
pub async fn file_vat_package(
    c: &mut PgConnection,
    actor: &VatCommandActor,
    facts: &VatCommandFacts,
    command: &CommandKey,
    id: &str,
    input: &VatFilingInput,
    now: i64,
) -> Result<VatReviewResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_company(actor, facts, "finance.write")?;
    let prepared = validate_vat_filing(input).map_err(Error::from)?;
    let operation = "finance.vat-package.file";
    let request_hash = fingerprint(actor, operation, id, &filing_input_json(&prepared));
    if let Some(previous) = replay::<VatReviewResult>(c, command, operation, &request_hash).await? {
        return Ok(previous);
    }
    let pack = required_package(package_row(c, actor, id).await?)?;
    if opt_text(&pack, "status").as_deref() != Some("exported")
        || num(&pack, "version").ok() != Some(prepared.expected_version)
    {
        return Err(conflict(
            "VERSION_CONFLICT",
            "Record a filing receipt against the exported package.",
        ));
    }
    if !guard_ok(
        c,
        FINANCE_GUARD_TAX_STATUTORY_PACKAGE_EXPORTED,
        &[
            json!(id),
            json!(actor.company_id),
            json!(prepared.expected_version),
        ],
    )
    .await?
    {
        return Err(unavailable());
    }
    let year: i64 = prepared.filed_date[..4].parse().unwrap_or(0);
    let month: u32 = prepared.filed_date[5..7].parse().unwrap_or(0);
    let day: u32 = prepared.filed_date[8..10].parse().unwrap_or(0);
    let filed_ms = days_from_civil(year, month, day) * 86_400_000 - 7 * 3_600_000;
    let event_uuid = new_uuid(c).await?;
    let input_json = filing_input_json(&prepared);
    let result = VatReviewResult {
        id: id.to_owned(),
        status: "filed".to_owned(),
        version: prepared.expected_version + 1,
    };
    commit_kind(
        c,
        actor,
        PACKAGE_FILE_KIND,
        vec![
            json!(prepared.filing_reference),
            json!(filed_ms),
            json!(format!("{{\"filing\":{input_json}}}")),
            json!(now),
            json!(id),
            json!(event_uuid),
            json!(id),
            json!(command.as_str()),
            json!(prepared.expected_version + 1),
            json!("file"),
            json!(actor.user_id),
            json!(input_json),
            json!(now),
        ],
        command,
        now,
        operation,
        id,
        prepared.expected_version + 1,
        &request_hash,
        &result,
    )
    .await
}

/// Supersede one unfiled VAT package.
pub async fn supersede_vat_package(
    c: &mut PgConnection,
    actor: &VatCommandActor,
    facts: &VatCommandFacts,
    command: &CommandKey,
    id: &str,
    input: &VatReviewInput,
    now: i64,
) -> Result<VatReviewResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let prepared = validate_vat_review(input).map_err(Error::from)?;
    let operation = "finance.vat-package.supersede";
    authorize_company(actor, facts, "finance.write")?;
    let request_hash = fingerprint(actor, operation, id, &review_input_json(&prepared));
    if let Some(previous) = replay::<VatReviewResult>(c, command, operation, &request_hash).await? {
        return Ok(previous);
    }
    let pack = required_package(package_row(c, actor, id).await?)?;
    if !matches!(
        opt_text(&pack, "status").as_deref(),
        Some("prepared" | "approved_for_export" | "exported")
    ) || num(&pack, "version").ok() != Some(prepared.expected_version)
    {
        return Err(conflict(
            "VERSION_CONFLICT",
            "Only an unfiled package can be superseded. Filed returns require an additional return.",
        ));
    }
    if !same_person(actor, opt_text(&pack, "prepared_by").as_deref()) {
        authorize_company(actor, facts, "finance.approve")?;
    }
    if !guard_ok(
        c,
        FINANCE_GUARD_TAX_STATUTORY_PACKAGE_OPEN,
        &[
            json!(id),
            json!(actor.company_id),
            json!(prepared.expected_version),
        ],
    )
    .await?
    {
        return Err(unavailable());
    }
    let event_uuid = new_uuid(c).await?;
    let result = VatReviewResult {
        id: id.to_owned(),
        status: "superseded".to_owned(),
        version: prepared.expected_version + 1,
    };
    commit_kind(
        c,
        actor,
        PACKAGE_SUPERSEDE_KIND,
        vec![
            json!(now),
            json!(id),
            json!(event_uuid),
            json!(id),
            json!(command.as_str()),
            json!(prepared.expected_version + 1),
            json!("supersede"),
            json!(actor.user_id),
            json!(review_input_json(&prepared)),
            json!(now),
        ],
        command,
        now,
        operation,
        id,
        prepared.expected_version + 1,
        &request_hash,
        &result,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry_input() -> VatEntryInput {
        VatEntryInput {
            source_type: "invoice".to_owned(),
            source_id: "inv-1".to_owned(),
            expected_source_version: 2,
            tax_point_date: "2026-09-15".to_owned(),
            claim_month: "2026-09".to_owned(),
            document_reference: "INV-1".to_owned(),
            treatment: "standard".to_owned(),
            deductible_bps: 10000,
            legal_basis: "Section 82 output tax evidence.".to_owned(),
            tax_point_evidence: "Delivery completed on the tax point date.".to_owned(),
            document_evidence: "Posted journal evidence reviewed.".to_owned(),
        }
    }

    #[test]
    fn validates_vat_entry_schema() {
        let prepared = validate_vat_entry(&entry_input()).unwrap();
        assert_eq!(prepared.document_reference, "INV-1");
        let mut bad = entry_input();
        bad.claim_month = "2026-13".to_owned();
        assert!(validate_vat_entry(&bad).is_err());
        let mut bad = entry_input();
        bad.treatment = "other".to_owned();
        assert!(validate_vat_entry(&bad).is_err());
    }

    #[test]
    fn month_dates_leap_years() {
        assert_eq!(
            month_dates("2026-02"),
            ("2026-02-01".into(), "2026-02-28".into())
        );
        assert_eq!(
            month_dates("2028-02"),
            ("2028-02-01".into(), "2028-02-29".into())
        );
        assert_eq!(
            month_dates("2026-12"),
            ("2026-12-01".into(), "2026-12-31".into())
        );
    }

    #[test]
    fn filing_timestamp_is_bangkok_midnight() {
        // 2026-09-30T00:00:00+07:00 == 2026-09-29T17:00:00Z.
        let days = days_from_civil(2026, 9, 30);
        assert_eq!(days * 86_400_000 - 7 * 3_600_000, 1_790_701_200_000);
    }

    #[test]
    fn csv_cell_neutralizes_formulas_only() {
        assert_eq!(export_csv_cell("=cmd"), "\"'=cmd\"");
        assert_eq!(export_csv_cell("-12.5"), "\"-12.5\"");
        assert_eq!(export_csv_cell("plain"), "\"plain\"");
        assert_eq!(export_csv_cell("a\"b"), "\"a\"\"b\"");
    }

    #[test]
    fn validates_package_and_filing_schemas() {
        let package = VatPackageInput {
            chart_id: "chart-1".to_owned(),
            filing_month: "2026-09".to_owned(),
            filing_kind: "original".to_owned(),
            original_package_id: None,
            reason: "Monthly VAT return preparation.".to_owned(),
        };
        assert!(validate_vat_package(&package).is_ok());
        let filing = VatFilingInput {
            expected_version: 4,
            reason: "Filed through the Revenue Department portal.".to_owned(),
            filing_reference: "PP30-9".to_owned(),
            filed_date: "2026-10-23".to_owned(),
            receipt_evidence: "Portal receipt screenshot retained.".to_owned(),
        };
        assert!(validate_vat_filing(&filing).is_ok());
    }
}

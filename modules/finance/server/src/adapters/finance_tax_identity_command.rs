//! Native Finance statutory tax-identity commands (prepare, edit, decide).
//!
//! Owner successors of the retained TS chain
//! `application/tax-identities.ts` over
//! `adapters/finance-tax-identities.ts` for
//! `POST .../finance/tax-identities` (201),
//! `POST .../finance/tax-identities/{id}` (200, edit) and
//! `POST .../finance/tax-identities/{id}/decide` (200).
//! Reads execute the registered `finance_rd_tax_identity_*` plans
//! verbatim on the caller's serializable unit; writes commit through
//! the admitted `collab_finance_tax_identity_*` owner-write kinds with
//! the workflow receipt envelope. Retained guard conditions are
//! executed from the registered guard conditions on the locked unit,
//! and the decide path takes the retained
//! `finance_lock_advisory_xact_hashed` taxpayer lock.
//!
//! The scanned-signature legs (metadata, content hash, signature
//! guard) are Files-owner facts supplied through
//! [`TaxSignaturePort`]; composition implements it with the Files
//! attachment reads and fails closed when absent. Composition owns
//! the session, permissions, the configuration purchase decision and
//! the serializable unit; this module rechecks the decided facts and
//! never mints authority.
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::native_finance_lock_sql::{FINANCE_LOCK_ADVISORY_XACT_HASHED, lock_statement};
use super::native_finance_read_sql::{
    FINANCE_GUARD_TAX_IDENTITY_ACTIVE_PARTY, FINANCE_GUARD_TAX_IDENTITY_DRAFT_VERSION,
    FINANCE_GUARD_TAX_IDENTITY_ONE_CURRENT, FINANCE_GUARD_TAX_IDENTITY_PREVIOUS,
    FINANCE_GUARD_TAX_IDENTITY_STATUS_VERSION, RD_TAX_IDENTITY_ACTIVE_PARTY,
    RD_TAX_IDENTITY_PREDECESSOR, RD_TAX_IDENTITY_ROW, guard_statement, read_statement,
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

const INSERT_KIND: &str = "collab_finance_tax_identity_insert";
const UPDATE_KIND: &str = "collab_finance_tax_identity_update";
const DECIDE_KIND: &str = "collab_finance_tax_identity_decide";
const APPROVE_KIND: &str = "collab_finance_tax_identity_approve";

/// Retained Thai rule-pack version (`thaiFinanceTaxPack.version`); the
/// schema pins inputs to this literal.
pub const THAI_TAX_PACK_VERSION: &str = "TH-WHT-2026-10-03-r1";

/// Exact browser request shape of `taxIdentitySchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TaxIdentityInput {
    pub party_id: Option<String>,
    pub legal_name: String,
    pub tax_id: String,
    pub address: String,
    pub branch_code: String,
    pub entity_kind: String,
    pub vat_registered: Option<bool>,
    pub vat_registration_evidence: Option<String>,
    pub effective_from: String,
    pub effective_to: String,
    pub previous_identity_id: Option<String>,
    pub signer_name: Option<String>,
    pub signer_authority: Option<String>,
    pub evidence_ref: String,
    pub rule_pack_version: String,
    pub expected_version: Option<i64>,
}

/// Exact browser request shape of `taxIdentityDecisionSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TaxIdentityDecisionInput {
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
    pub signature_link_id: Option<String>,
}

/// Prepare/edit result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct TaxIdentityPrepareResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// Decide result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct TaxIdentityDecisionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "signatureSha256")]
    pub signature_sha256: Option<String>,
}

/// The decided Finance actor (organization ids only).
#[derive(Clone, Debug)]
pub struct TaxIdentityCommandActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub authority: Option<Value>,
    pub iam: Option<Value>,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Facts composition already proved: the grants and the configuration
/// purchase decision for the operation purpose (a decide against a
/// stored receipt resolves to `history` there). When package
/// enforcement is disabled the purchase fact is ignored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TaxIdentityCommandFacts {
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// Files-owner signature facts for one scanned signature link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxSignatureMetadata {
    pub checksum_sha256: String,
    pub media_type: String,
    pub bytes: i64,
}

pub type TaxSignatureContent = (String, String);

/// Files-owner signature port: metadata read, content hash, and the
/// retained `files_guard_tax_signature` condition. Composition
/// implements it with the Files attachment reads; absent ports fail
/// closed only on the company-payer approve path that needs them.
pub trait TaxSignaturePort: Send + Sync {
    fn metadata<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        identity_id: &'a str,
        link_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Option<TaxSignatureMetadata>, Error>> + Send + 'a>>;

    /// Returns `(sha256, base64)` of the original attachment content.
    fn content<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a TaxIdentityCommandActor,
        link_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<TaxSignatureContent, Error>> + Send + 'a>>;

    fn guard_ok<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a TaxIdentityCommandActor,
        link_id: &'a str,
        identity_id: &'a str,
        sha256: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<bool, Error>> + Send + 'a>>;
}

/// Validated prepare facts (schema output: defaults applied, trimmed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedTaxIdentity {
    pub party_id: Option<String>,
    pub legal_name: String,
    pub tax_id: String,
    pub address: String,
    pub branch_code: String,
    pub entity_kind: String,
    pub vat_registered: bool,
    pub vat_registration_evidence: Option<String>,
    pub effective_from: String,
    pub effective_to: String,
    pub previous_identity_id: Option<String>,
    pub signer_name: Option<String>,
    pub signer_authority: Option<String>,
    pub evidence_ref: String,
    pub rule_pack_version: String,
    pub expected_version: Option<i64>,
}

/// Validated decision facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedTaxIdentityDecision {
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
    pub signature_link_id: Option<String>,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_TAX_IDENTITY_COMMAND_UNAVAILABLE",
        "The tax identity command is unavailable.",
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

/// Snapshot lock for the tax-identity tables.
pub async fn lock_finance_tax_identity_command_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query("LOCK TABLE finance_tax_identities,finance_parties IN SHARE MODE")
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

fn trimmed_range(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    (min..=max)
        .contains(&utf16_len(trimmed))
        .then(|| trimmed.to_owned())
}

/// Retained Thai tax-id check digit (`validThaiTaxId`).
fn valid_thai_tax_id(value: &str) -> bool {
    if value.chars().count() != 13
        || !value.bytes().all(|byte| byte.is_ascii_digit())
        || value == "0000000000000"
    {
        return false;
    }
    let digits: Vec<i64> = value.bytes().map(|b| i64::from(b - b'0')).collect();
    let sum: i64 = digits[..12]
        .iter()
        .enumerate()
        .map(|(index, digit)| digit * (13 - index as i64))
        .sum();
    (11 - (sum % 11)) % 10 == digits[12]
}

/// Mirror `taxIdentitySchema` including its super-refinements.
pub fn validate_tax_identity_input(
    input: &TaxIdentityInput,
) -> Result<PreparedTaxIdentity, BusinessError> {
    let legal_name = trimmed_range(&input.legal_name, 2, 300);
    let address = trimmed_range(&input.address, 10, 2000);
    let evidence_ref = trimmed_range(&input.evidence_ref, 10, 2000);
    let vat_evidence: Option<Option<String>> = match &input.vat_registration_evidence {
        Some(value) => trimmed_range(value, 10, 2000).map(Some),
        None => Some(None),
    };
    let signer_name: Option<Option<String>> = match &input.signer_name {
        Some(value) => trimmed_range(value, 2, 200).map(Some),
        None => Some(None),
    };
    let signer_authority: Option<Option<String>> = match &input.signer_authority {
        Some(value) => trimmed_range(value, 10, 2000).map(Some),
        None => Some(None),
    };
    let branch_ok =
        input.branch_code.chars().count() == 5 && input.branch_code.bytes().all(|byte| byte.is_ascii_digit());
    let party_ok = input
        .party_id
        .as_ref()
        .is_none_or(|value| !value.is_empty());
    let previous_ok = input
        .previous_identity_id
        .as_ref()
        .is_none_or(|value| !value.is_empty());
    let expected_ok = input.expected_version.is_none_or(|version| version >= 1);
    let valid = legal_name.is_some()
        && address.is_some()
        && evidence_ref.is_some()
        && vat_evidence.is_some()
        && signer_name.is_some()
        && signer_authority.is_some()
        && branch_ok
        && party_ok
        && previous_ok
        && expected_ok
        && valid_thai_tax_id(&input.tax_id)
        && matches!(
            input.entity_kind.as_str(),
            "domestic_company" | "resident_individual"
        )
        && valid_date(&input.effective_from)
        && valid_date(&input.effective_to)
        && input.effective_to.as_str() >= input.effective_from.as_str()
        && input.rule_pack_version == THAI_TAX_PACK_VERSION;
    let payer_ok = input.party_id.is_some()
        || (input.entity_kind == "domestic_company"
            && signer_name.as_ref().is_some_and(Option::is_some)
            && signer_authority.as_ref().is_some_and(Option::is_some));
    let vat_ok = !input.vat_registered.unwrap_or(false)
        || vat_evidence.as_ref().is_some_and(Option::is_some);
    if !valid || !payer_ok || !vat_ok {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the statutory identity details.",
        ));
    }
    Ok(PreparedTaxIdentity {
        party_id: input.party_id.clone(),
        legal_name: legal_name.unwrap(),
        tax_id: input.tax_id.clone(),
        address: address.unwrap(),
        branch_code: input.branch_code.clone(),
        entity_kind: input.entity_kind.clone(),
        vat_registered: input.vat_registered.unwrap_or(false),
        vat_registration_evidence: vat_evidence.flatten(),
        effective_from: input.effective_from.clone(),
        effective_to: input.effective_to.clone(),
        previous_identity_id: input.previous_identity_id.clone(),
        signer_name: signer_name.flatten(),
        signer_authority: signer_authority.flatten(),
        evidence_ref: evidence_ref.unwrap(),
        rule_pack_version: input.rule_pack_version.clone(),
        expected_version: input.expected_version,
    })
}

/// Mirror `taxIdentityDecisionSchema`.
pub fn validate_tax_identity_decision(
    input: &TaxIdentityDecisionInput,
) -> Result<PreparedTaxIdentityDecision, BusinessError> {
    let reason = trimmed_range(&input.reason, 10, 2000);
    let link_ok = input
        .signature_link_id
        .as_ref()
        .is_none_or(|value| !value.is_empty());
    if input.expected_version < 1
        || !matches!(input.action.as_str(), "approve" | "reject" | "cancel")
        || reason.is_none()
        || !link_ok
    {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the tax identity decision details.",
        ));
    }
    Ok(PreparedTaxIdentityDecision {
        expected_version: input.expected_version,
        action: input.action.clone(),
        reason: reason.unwrap(),
        signature_link_id: input.signature_link_id.clone(),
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
    actor: &TaxIdentityCommandActor,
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

fn authority_value(actor: &TaxIdentityCommandActor) -> Value {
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

fn actor_coherent(actor: &TaxIdentityCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

fn same_person(actor: &TaxIdentityCommandActor, user_id: Option<&str>) -> bool {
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

/// TS `requireCompanyTaxAuthority`: permission plus Company scope.
fn authorize_company_tax(
    actor: &TaxIdentityCommandActor,
    facts: &TaxIdentityCommandFacts,
    approve: bool,
) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    let permitted = if approve {
        facts.has_approve_permission
    } else {
        facts.has_write_permission
    };
    if !permitted {
        return Err(permission_required());
    }
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(forbidden(
            "COMPANY_TAX_AUTHORITY_REQUIRED",
            "Use a Company Finance assignment for statutory identities and documents.",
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

fn guard_sql(condition: &str) -> String {
    format!("SELECT ({})", postgres_sql(condition))
}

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

struct Commit<'a, T> {
    kind: &'a str,
    values: Vec<Value>,
    key: &'a CommandKey,
    now: i64,
    operation: &'a str,
    record_id: &'a str,
    request_hash: &'a str,
    result: &'a T,
}

async fn commit<T>(
    c: &mut PgConnection,
    actor: &TaxIdentityCommandActor,
    input: Commit<'_, T>,
) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let Commit {
        kind,
        values,
        key,
        now,
        operation,
        record_id,
        request_hash,
        result,
    } = input;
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
    let outcome = execute_command(kind, values, key.as_str(), now, &mut repository)
        .await
        .map_err(Error::from)?;
    if outcome.rows == 0 || outcome.result.as_ref() != Some(&expected) {
        return Err(unavailable());
    }
    Ok(result.clone())
}

fn prepare_input_json(prepared: &PreparedTaxIdentity) -> String {
    let mut out = format!(
        "{{\"partyId\":{},\"legalName\":{},\"taxId\":{},\"address\":{},\"branchCode\":{},\"entityKind\":{},\"vatRegistered\":{},\"vatRegistrationEvidence\":{},\"effectiveFrom\":{},\"effectiveTo\":{},\"previousIdentityId\":{},\"signerName\":{},\"signerAuthority\":{},\"evidenceRef\":{},\"rulePackVersion\":{}",
        optional_string(&prepared.party_id),
        json_string(&prepared.legal_name),
        json_string(&prepared.tax_id),
        json_string(&prepared.address),
        json_string(&prepared.branch_code),
        json_string(&prepared.entity_kind),
        prepared.vat_registered,
        optional_string(&prepared.vat_registration_evidence),
        json_string(&prepared.effective_from),
        json_string(&prepared.effective_to),
        optional_string(&prepared.previous_identity_id),
        optional_string(&prepared.signer_name),
        optional_string(&prepared.signer_authority),
        json_string(&prepared.evidence_ref),
        json_string(&prepared.rule_pack_version),
    );
    if let Some(version) = prepared.expected_version {
        out.push_str(&format!(",\"expectedVersion\":{version}"));
    }
    out.push('}');
    out
}

fn decision_input_json(decision: &PreparedTaxIdentityDecision) -> String {
    let mut out = format!(
        "{{\"expectedVersion\":{},\"action\":{},\"reason\":{}",
        decision.expected_version,
        json_string(&decision.action),
        json_string(&decision.reason),
    );
    if let Some(link) = &decision.signature_link_id {
        out.push_str(&format!(",\"signatureLinkId\":{}", json_string(link)));
    }
    out.push('}');
    out
}

fn upsert_values(
    actor: &TaxIdentityCommandActor,
    prepared: &PreparedTaxIdentity,
    now: i64,
    id: &str,
) -> Vec<Value> {
    vec![
        json!(prepared.party_id),
        json!(prepared.legal_name),
        json!(prepared.tax_id),
        json!(prepared.address),
        json!(prepared.branch_code),
        json!(prepared.entity_kind),
        json!(prepared.vat_registered),
        json!(prepared.vat_registration_evidence),
        json!(prepared.effective_from),
        json!(prepared.effective_to),
        json!(prepared.previous_identity_id),
        json!(prepared.signer_name),
        json!(prepared.signer_authority),
        json!(prepared.rule_pack_version),
        json!(prepared.evidence_ref),
        json!(actor.user_id),
        json!(now),
        json!(now),
        json!(id),
    ]
}

/// Prepare a new draft or edit the caller's own draft. Retained order:
/// purchase + write + Company scope, schema validation, replay,
/// active-party and predecessor proofs, draft-version guard (edit),
/// commit.
pub async fn prepare_tax_identity(
    c: &mut PgConnection,
    actor: &TaxIdentityCommandActor,
    facts: &TaxIdentityCommandFacts,
    command: &CommandKey,
    existing_id: Option<&str>,
    input: &TaxIdentityInput,
    now: i64,
) -> Result<TaxIdentityPrepareResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_company_tax(actor, facts, false)?;
    let prepared = validate_tax_identity_input(input).map_err(Error::from)?;
    let id = existing_id
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("tax-identity-{}", command.as_str()));
    let expected_version = prepared.expected_version.unwrap_or(0);
    let request_hash = fingerprint(
        actor,
        "finance.taxIdentity.prepare",
        &id,
        &prepare_input_json(&prepared),
    );
    if let Some(previous) =
        replay::<TaxIdentityPrepareResult>(c, command, "finance.taxIdentity.prepare", &request_hash)
            .await?
    {
        return Ok(previous);
    }
    if let Some(party_id) = &prepared.party_id {
        let found = json_rows(
            c,
            RD_TAX_IDENTITY_ACTIVE_PARTY,
            &[json!(party_id), json!(actor.company_id)],
        )
        .await?;
        if found.is_empty() {
            return Err(invalid(
                "TAX_IDENTITY_PARTY_INVALID",
                "Choose an active Company party for this statutory identity.",
            ));
        }
        if !guard_ok(
            c,
            FINANCE_GUARD_TAX_IDENTITY_ACTIVE_PARTY,
            &[json!(party_id), json!(actor.company_id)],
        )
        .await?
        {
            return Err(invalid(
                "TAX_IDENTITY_PARTY_INVALID",
                "Choose an active Company party for this statutory identity.",
            ));
        }
    }
    if let Some(previous_id) = &prepared.previous_identity_id {
        let found = json_rows(
            c,
            RD_TAX_IDENTITY_PREDECESSOR,
            &[
                json!(previous_id),
                json!(actor.company_id),
                json!(prepared.party_id),
            ],
        )
        .await?;
        if found.is_empty() {
            return Err(invalid(
                "TAX_IDENTITY_PREDECESSOR_INVALID",
                "Choose the approved statutory identity this draft supersedes.",
            ));
        }
    }
    if existing_id.is_some()
        && !guard_ok(
            c,
            FINANCE_GUARD_TAX_IDENTITY_DRAFT_VERSION,
            &[
                json!(id),
                json!(actor.company_id),
                json!(expected_version),
                json!(actor.user_id),
            ],
        )
        .await?
    {
        return Err(unavailable());
    }
    let (kind, values) = match existing_id {
        None => {
            let mut all = vec![json!(id), json!(actor.company_id)];
            all.extend(
                upsert_values(actor, &prepared, now, &id)[..18]
                    .iter()
                    .cloned(),
            );
            (INSERT_KIND, all)
        }
        Some(_) => {
            // update shape: the fifteen facts, then updated_at + id
            let values = upsert_values(actor, &prepared, now, &id);
            let mut update: Vec<Value> = values[..15].to_vec();
            update.push(json!(now));
            update.push(json!(id));
            (UPDATE_KIND, update)
        }
    };
    let result = TaxIdentityPrepareResult {
        id: id.clone(),
        status: "draft".to_owned(),
        version: expected_version + 1,
    };
    commit(
        c,
        actor,
        Commit {
            kind,
            values,
            key: command,
            now,
            operation: "finance.taxIdentity.prepare",
            record_id: &id,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

/// Decide a draft (`approve` / `reject` / `cancel`). Retained order:
/// purchase + authority (approve needs `finance.approve`), schema
/// validation, replay, row + version + independent approver, signature
/// capture for company payers, taxpayer advisory lock, retained
/// guards, commit (approve supersedes the previous approved identity).
pub struct DecideTaxIdentity<'a> {
    pub actor: &'a TaxIdentityCommandActor,
    pub facts: &'a TaxIdentityCommandFacts,
    pub signature: Option<&'a dyn TaxSignaturePort>,
    pub command: &'a CommandKey,
    pub identity_id: &'a str,
    pub input: &'a TaxIdentityDecisionInput,
    pub now: i64,
}

pub async fn decide_tax_identity(
    c: &mut PgConnection,
    params: DecideTaxIdentity<'_>,
) -> Result<TaxIdentityDecisionResult, Error> {
    let DecideTaxIdentity {
        actor,
        facts,
        signature,
        command,
        identity_id,
        input,
        now,
    } = params;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let decision = validate_tax_identity_decision(input).map_err(Error::from)?;
    let approve = decision.action == "approve";
    authorize_company_tax(actor, facts, approve)?;
    let request_hash = fingerprint(
        actor,
        "finance.taxIdentity.decide",
        identity_id,
        &decision_input_json(&decision),
    );
    if let Some(previous) =
        replay::<TaxIdentityDecisionResult>(c, command, "finance.taxIdentity.decide", &request_hash)
            .await?
    {
        return Ok(previous);
    }
    let rows = json_rows(
        c,
        RD_TAX_IDENTITY_ROW,
        &[json!(identity_id), json!(actor.company_id)],
    )
    .await?;
    let Some(row) = rows.into_iter().next() else {
        return Err(not_found(
            "TAX_IDENTITY_NOT_FOUND",
            "Statutory tax identity not found.",
        ));
    };
    if opt_text(&row, "status").as_deref() != Some("draft")
        || num(&row, "version")? != decision.expected_version
    {
        return Err(conflict(
            "TAX_IDENTITY_CHANGED",
            "Refresh the statutory identity before deciding it.",
        ));
    }
    if approve && same_person(actor, opt_text(&row, "created_by").as_deref()) {
        return Err(forbidden(
            "INDEPENDENT_APPROVER_REQUIRED",
            "A different Finance approver must approve this statutory identity.",
        ));
    }
    let status = match decision.action.as_str() {
        "approve" => "approved",
        "reject" => "rejected",
        _ => "cancelled",
    };
    let mut link_id: Option<String> = None;
    let mut media_type: Option<String> = None;
    let mut data_uri: Option<String> = None;
    let mut signature_sha256: Option<String> = None;
    if approve && opt_text(&row, "party_id").is_none() {
        let port = signature.ok_or_else(unavailable)?;
        let link = decision.signature_link_id.clone().ok_or_else(|| {
            invalid(
                "SIGNATURE_LINK_REQUIRED",
                "Attach the signer authority evidence before approval.",
            )
        })?;
        let metadata = port
            .metadata(c, &actor.company_id, identity_id, &link)
            .await?
            .ok_or_else(|| {
                invalid(
                    "SIGNATURE_EVIDENCE_INVALID",
                    "Choose a retained scanned signature for this exact identity.",
                )
            })?;
        if !(metadata.bytes > 0 && (100_000..=2_000_000).contains(&metadata.bytes)) {
            return Err(invalid(
                "SIGNATURE_EVIDENCE_INVALID",
                "Choose a retained scanned signature for this exact identity.",
            ));
        }
        let (sha256, base64) = port.content(c, actor, &link).await?;
        if sha256 != metadata.checksum_sha256 {
            return Err(invalid(
                "SIGNATURE_EVIDENCE_INVALID",
                "Choose a retained scanned signature for this exact identity.",
            ));
        }
        link_id = Some(link);
        media_type = Some(metadata.media_type.clone());
        data_uri = Some(format!("data:{};base64,{}", metadata.media_type, base64));
        signature_sha256 = Some(sha256);
    }
    let lock = lock_statement(FINANCE_LOCK_ADVISORY_XACT_HASHED).ok_or_else(unavailable)?;
    if lock.bind_count != 1 {
        return Err(unavailable());
    }
    let lock_sql = postgres_sql(lock.sql);
    let lock_bind = format!("finance-taxpayer:{}", actor.company_id);
    bind_all(
        sqlx::query(sqlx::AssertSqlSafe(lock_sql.as_str())),
        &[json!(lock_bind)],
    )
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    if !guard_ok(
        c,
        FINANCE_GUARD_TAX_IDENTITY_STATUS_VERSION,
        &[
            json!(identity_id),
            json!(actor.company_id),
            json!(decision.expected_version),
        ],
    )
    .await?
    {
        return Err(unavailable());
    }
    if approve && link_id.is_some() {
        let port = signature.ok_or_else(unavailable)?;
        if !port
            .guard_ok(
                c,
                actor,
                link_id.as_deref().unwrap_or_default(),
                identity_id,
                signature_sha256.as_deref().unwrap_or_default(),
            )
            .await?
        {
            return Err(unavailable());
        }
    }
    let previous_id = opt_text(&row, "previous_identity_id");
    if approve && previous_id.is_some()
        && !guard_ok(
            c,
            FINANCE_GUARD_TAX_IDENTITY_PREVIOUS,
            &[
                json!(previous_id),
                json!(actor.company_id),
                json!(opt_text(&row, "party_id")),
            ],
        )
        .await?
        {
            return Err(unavailable());
        }
    if approve
        && !guard_ok(
            c,
            FINANCE_GUARD_TAX_IDENTITY_ONE_CURRENT,
            &[json!(actor.company_id), json!(opt_text(&row, "party_id"))],
        )
        .await?
    {
        return Err(unavailable());
    }
    let result = TaxIdentityDecisionResult {
        id: identity_id.to_owned(),
        status: status.to_owned(),
        version: decision.expected_version + 1,
        signature_sha256: signature_sha256.clone(),
    };
    let decide_values = vec![
        json!(status),
        json!(actor.user_id),
        json!(decision.reason),
        json!(now),
        json!(link_id),
        json!(signature_sha256),
        json!(media_type),
        json!(data_uri),
        json!(now),
        json!(identity_id),
    ];
    let (kind, values) = if approve && previous_id.is_some() {
        let mut all = vec![json!(now), json!(previous_id)];
        all.extend(decide_values);
        (APPROVE_KIND, all)
    } else {
        (DECIDE_KIND, decide_values)
    };
    commit(
        c,
        actor,
        Commit {
            kind,
            values,
            key: command,
            now,
            operation: "finance.taxIdentity.decide",
            record_id: identity_id,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_input() -> TaxIdentityInput {
        TaxIdentityInput {
            party_id: Some("party-1".to_owned()),
            legal_name: " Acme Co ".to_owned(),
            tax_id: "0107555000007".to_owned(),
            address: " 123 Road, Bangkok 10110 ".to_owned(),
            branch_code: "00000".to_owned(),
            entity_kind: "domestic_company".to_owned(),
            vat_registered: Some(false),
            vat_registration_evidence: None,
            effective_from: "2025-01-01".to_owned(),
            effective_to: "2025-12-31".to_owned(),
            previous_identity_id: None,
            signer_name: None,
            signer_authority: None,
            evidence_ref: " DBD affidavit reference ".to_owned(),
            rule_pack_version: THAI_TAX_PACK_VERSION.to_owned(),
            expected_version: None,
        }
    }

    #[test]
    fn thai_tax_id_check_digit_matches_retained_rule() {
        assert!(valid_thai_tax_id("0107555000007"));
        assert!(!valid_thai_tax_id("0107555000002"));
        assert!(!valid_thai_tax_id("0000000000000"));
        assert!(!valid_thai_tax_id("010755500001"));
    }

    #[test]
    fn schema_mirror_trims_and_refines() {
        let prepared = validate_tax_identity_input(&valid_input()).unwrap();
        assert_eq!(prepared.legal_name, "Acme Co");
        let mut bad = valid_input();
        bad.tax_id = "0107555000002".to_owned();
        assert!(validate_tax_identity_input(&bad).is_err());
        let mut bad = valid_input();
        bad.party_id = None;
        assert!(validate_tax_identity_input(&bad).is_err());
        let mut bad = valid_input();
        bad.vat_registered = Some(true);
        assert!(validate_tax_identity_input(&bad).is_err());
        let mut bad = valid_input();
        bad.effective_to = "2024-12-31".to_owned();
        assert!(validate_tax_identity_input(&bad).is_err());
    }

    #[test]
    fn guard_sql_wraps_condition_as_select() {
        assert_eq!(
            guard_sql("EXISTS(SELECT 1 FROM finance_parties WHERE id=? AND company_id=?)"),
            "SELECT (EXISTS(SELECT 1 FROM finance_parties WHERE id=$1 AND company_id=$2))"
        );
    }

    #[test]
    fn guard_sql_wraps_registered_tax_identity_guards() {
        let kinds = [
            FINANCE_GUARD_TAX_IDENTITY_ACTIVE_PARTY,
            FINANCE_GUARD_TAX_IDENTITY_DRAFT_VERSION,
            FINANCE_GUARD_TAX_IDENTITY_PREVIOUS,
            FINANCE_GUARD_TAX_IDENTITY_ONE_CURRENT,
            FINANCE_GUARD_TAX_IDENTITY_STATUS_VERSION,
        ];
        let mut saw_not_exists_cast = false;
        for kind in kinds {
            let guard = guard_statement(kind).unwrap();
            let sql = guard_sql(guard.condition);
            assert!(sql.starts_with("SELECT (") && sql.ends_with(')'), "{kind}: {sql}");
            assert!(!sql.contains('?'), "{kind}: {sql}");
            assert_eq!(guard.condition.matches('?').count(), guard.bind_count, "{kind}");
            assert_eq!(sql.matches('$').count(), guard.bind_count, "{kind}: {sql}");
            for index in 1..=guard.bind_count {
                assert!(sql.contains(&format!("${index}")), "{kind}: {sql}");
            }
            assert_eq!(
                sql.contains("::text"),
                guard.condition.contains("::text"),
                "{kind}: {sql}"
            );
            if guard.condition.contains("NOT EXISTS") && guard.condition.contains("::text") {
                saw_not_exists_cast = true;
            }
            if kind == FINANCE_GUARD_TAX_IDENTITY_ONE_CURRENT {
                assert_eq!(
                    sql,
                    "SELECT (NOT EXISTS(SELECT 1 FROM finance_tax_identities WHERE company_id=$1 AND party_id IS NOT DISTINCT FROM $2::text AND status='approved'))"
                );
            }
        }
        assert!(saw_not_exists_cast);
    }

    fn actor(user_id: &str, person_user_ids: &[&str]) -> TaxIdentityCommandActor {
        TaxIdentityCommandActor {
            user_id: user_id.to_owned(),
            assignment_id: "assignment-1".to_owned(),
            role: "finance_approver".to_owned(),
            authority: None,
            iam: Some(json!({"personUserIds": person_user_ids})),
            company_id: "company-1".to_owned(),
            branch_id: None,
            department_id: None,
        }
    }

    #[test]
    fn same_person_denies_alias_self_review() {
        let aliased = actor("reviewer", &["reviewer", "preparer"]);
        assert!(same_person(&aliased, Some("reviewer")));
        assert!(same_person(&aliased, Some("preparer")));
    }

    #[test]
    fn same_person_allows_independent_reviewer() {
        let independent = actor("reviewer", &["reviewer", "reviewer-alias"]);
        assert!(!same_person(&independent, Some("preparer")));
        assert!(!same_person(&independent, None));
        let unlinked = actor("reviewer", &[]);
        assert!(same_person(&unlinked, Some("reviewer")));
        assert!(!same_person(&unlinked, Some("preparer")));
    }

    #[test]
    fn fingerprint_ignores_iam_person_aliases() {
        let linked = actor("reviewer", &["preparer"]);
        let mut unlinked = actor("reviewer", &[]);
        unlinked.iam = None;
        assert_eq!(
            fingerprint(&linked, "finance.taxIdentity.decide", "identity-1", "{}"),
            fingerprint(&unlinked, "finance.taxIdentity.decide", "identity-1", "{}")
        );
    }
}

//! Native Finance Thai statutory documents (VAT tax-invoice issue,
//! document change prepare/decide).
//!
//! Owner successors of the retained TS chain
//! `application/thai-documents.ts` over
//! `adapters/finance-thai-documents.ts` for
//! `POST .../finance/invoices/{id}/issue-thai-tax-invoice` (201),
//! `POST .../finance/thai-documents/{id}/changes` (201) and
//! `POST .../finance/thai-document-changes/{id}/decide` (200).
//! Reads execute the registered `finance_rd_thai_*` and
//! tax-identity-reviewed plans verbatim on the caller's
//! serializable unit; the HTML rendering, Thai baht words and
//! tax-pack digests are ported byte-for-byte from the retained
//! finance-ui libraries. Writes execute the collaboration
//! Thai-document statements (sequence seed/bump, issue, events,
//! change decision) directly on the unit and write one receipt
//! through the ledger-only `finance_command_receipt` plan; the
//! change prepare commits through the single admitted
//! `collab_thai_doc_change_insert` kind. Retained guard
//! conditions are executed from the registered guard conditions
//! on the locked unit.
//!
//! Cross-owner legs are ports, never silently skipped:
//! Commerce delivered lines come through
//! [`ThaiCommerceLinesPort`] (the commerce lane-13 read) and the
//! scanned-signature check through the Files
//! [`TaxSignaturePort`] the tax-identity command already
//! defines. Composition owns the session, the tax permissions,
//! the `finance.tax` purchase decision and the serializable
//! unit; this module rechecks the decided facts and never
//! mints authority.
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::finance_tax_identity_command::{
    THAI_TAX_PACK_VERSION, TaxIdentityCommandActor, TaxSignaturePort,
};
use super::native_finance_lock_sql::{FINANCE_LOCK_ADVISORY_XACT_HASHED, lock_statement};
use super::native_finance_read_sql::{
    FINANCE_GUARD_TAX_IDENTITY_APPROVED_VERSION, FINANCE_GUARD_THAI_CHANGE_DRAFT_VERSION,
    FINANCE_GUARD_THAI_DOCUMENT_ACTIVE, FINANCE_GUARD_THAI_DOCUMENT_NUMBER,
    FINANCE_GUARD_THAI_INVOICE_POSTED, FINANCE_GUARD_THAI_INVOICE_SOURCE,
    FINANCE_GUARD_THAI_PAYMENT_SETTLED, FINANCE_GUARD_THAI_SINGLE_DOCUMENT,
    FINANCE_RD_SALES_LINE_INVOICE_ACCOUNTS, RD_TAX_IDENTITY_REVIEWED, RD_THAI_DOCUMENT_CHANGE_ROW,
    RD_THAI_DOCUMENT_POINT, RD_THAI_DOCUMENT_SEQUENCE, RD_THAI_INVOICE_DOCUMENT_EXISTS,
    RD_THAI_INVOICE_SOURCE, RD_THAI_PARTY_FROM_INVOICE, RD_THAI_PARTY_FROM_PAYMENT,
    RD_THAI_PARTY_STATUS_INVOICE, RD_THAI_PARTY_STATUS_PAYMENT, guard_statement, read_statement,
};
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use erpx_collaboration_server::public::notification_statement::{
    NotificationStatement, NotificationStatementInput, thai_doc_change_decision_statement,
    thai_doc_event_issued_statement, thai_doc_event_supersede_statement, thai_doc_issue_statement,
    thai_doc_sequence_bump_statement, thai_doc_sequence_seed_statement,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};
use std::future::Future;
use std::pin::Pin;

type Error = PgTransactionError<BusinessError>;

const CHANGE_INSERT_KIND: &str = "collab_thai_doc_change_insert";

/// Thai ordinary VAT rule (`thaiFinanceTaxPack.ordinaryVat`).
pub const THAI_ORDINARY_VAT: (&str, &str, i64) = ("2025-10-01", "2027-09-30", 700);
/// Thai rule-pack coverage window (`thaiFinanceTaxPack`).
pub const THAI_PACK_FROM: &str = "2026-01-01";
pub const THAI_PACK_TO: &str = "2026-12-31";

/// Exact browser request shape of `thaiInvoiceIssueSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ThaiInvoiceIssueInput {
    pub expected_version: i64,
    pub payer_identity_id: String,
    pub payee_identity_id: String,
    pub reason: String,
}

/// Exact browser request shape of `thaiDocumentChangeSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ThaiDocumentChangeInput {
    pub payer_identity_id: String,
    pub payee_identity_id: String,
    pub issue_date: String,
    pub reason: String,
}

/// Exact browser request shape of `thaiDocumentDecisionSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ThaiDocumentDecisionInput {
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
}

/// Tax-invoice issue result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ThaiTaxInvoiceIssueResult {
    pub id: String,
    #[serde(rename = "documentNumber")]
    pub document_number: String,
    pub sha256: String,
    pub status: String,
}

/// Change prepare result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ThaiDocumentChangeResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// Change decide result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ThaiDocumentDecisionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "replacementDocumentId")]
    pub replacement_document_id: Option<String>,
}

/// The decided Finance actor (organization ids only).
#[derive(Clone, Debug)]
pub struct ThaiDocumentCommandActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub authority: Option<Value>,
    pub iam: Option<Value>,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Facts composition already proved: the tax grants and the
/// `finance.tax` purchase decision.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThaiDocumentCommandFacts {
    pub has_read_permission: bool,
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// Reviewed statutory identity row (the
/// `finance_rd_tax_identity_reviewed` plan image).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThaiTaxIdentity {
    pub id: String,
    pub legal_name: String,
    pub tax_id: String,
    pub address: String,
    pub branch_code: String,
    pub entity_kind: String,
    pub vat_registered: bool,
    pub signer_name: Option<String>,
    pub signature_link_id: Option<String>,
    pub signature_sha256: Option<String>,
    pub signature_data_uri: Option<String>,
    pub version: i64,
    pub rule_pack_version: String,
    pub row: Value,
}

/// Commerce delivered-lines port: one invoice's raw commerce
/// sales-line objects (the lane-13 read behind
/// `commerceInvoiceSalesLines`).
pub trait ThaiCommerceLinesPort: Send + Sync {
    fn commerce_lines<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        invoice_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<Value>, Error>> + Send + 'a>>;
}

/// Cross-owner ports composition wires for this family.
pub struct ThaiDocumentPorts<'a> {
    pub commerce_lines: Option<&'a dyn ThaiCommerceLinesPort>,
    pub signature: Option<&'a dyn TaxSignaturePort>,
}

impl ThaiDocumentPorts<'_> {
    /// No cross-owner ports wired (fail-closed where required).
    pub fn none() -> Self {
        Self {
            commerce_lines: None,
            signature: None,
        }
    }
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_THAI_DOCUMENT_COMMAND_UNAVAILABLE",
        "The Thai document command is unavailable.",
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

/// Snapshot lock for the Thai document tables.
pub async fn lock_finance_thai_document_command_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_issued_thai_documents,finance_thai_document_changes,finance_thai_document_events,finance_tax_identities,finance_invoices IN SHARE MODE",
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

struct ReceiptCommit<'a, T> {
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
    actor: &ThaiDocumentCommandActor,
    arg: ReceiptCommit<'_, T>,
) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let ReceiptCommit {
        key,
        now,
        operation,
        record_id,
        version,
        request_hash,
        result,
    } = arg;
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
    actor: &ThaiDocumentCommandActor,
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

fn authority_value(actor: &ThaiDocumentCommandActor) -> Value {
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

fn actor_coherent(actor: &ThaiDocumentCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

fn forbidden(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Forbidden, code, message).into()
}

fn same_person(actor: &ThaiDocumentCommandActor, user_id: Option<&str>) -> bool {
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

/// TS `requireCompanyTaxAuthority`: the tax grant plus Company
/// scope, behind the `finance.tax` purchase decision.
fn authorize_tax(
    actor: &ThaiDocumentCommandActor,
    facts: &ThaiDocumentCommandFacts,
    permission: &str,
) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    let permitted = match permission {
        "finance.read" => facts.has_read_permission,
        "finance.write" => facts.has_write_permission,
        _ => facts.has_approve_permission,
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

fn signature_actor(actor: &ThaiDocumentCommandActor) -> TaxIdentityCommandActor {
    TaxIdentityCommandActor {
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: actor.role.clone(),
        authority: actor.authority.clone(),
        iam: actor.iam.clone(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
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

/// Retained `minorToDecimal(minor)` at the two-decimal ledger scale.
fn minor_to_decimal(minor: i64) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

fn trimmed_reason(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (10..=2000)
        .contains(&utf16_len(trimmed))
        .then(|| trimmed.to_owned())
}

/// Mirror `thaiInvoiceIssueSchema`.
pub fn validate_thai_issue_input(
    input: &ThaiInvoiceIssueInput,
) -> Result<ThaiInvoiceIssueInput, BusinessError> {
    let reason = trimmed_reason(&input.reason);
    if input.expected_version < 1
        || input.payer_identity_id.is_empty()
        || input.payee_identity_id.is_empty()
        || reason.is_none()
    {
        return Err(validation("Invalid Thai tax invoice issue."));
    }
    Ok(ThaiInvoiceIssueInput {
        expected_version: input.expected_version,
        payer_identity_id: input.payer_identity_id.clone(),
        payee_identity_id: input.payee_identity_id.clone(),
        reason: reason.unwrap(),
    })
}

/// Mirror `thaiDocumentChangeSchema`.
pub fn validate_thai_change_input(
    input: &ThaiDocumentChangeInput,
) -> Result<ThaiDocumentChangeInput, BusinessError> {
    let reason = trimmed_reason(&input.reason);
    if input.payer_identity_id.is_empty()
        || input.payee_identity_id.is_empty()
        || !valid_date(&input.issue_date)
        || reason.is_none()
    {
        return Err(validation("Invalid Thai document change."));
    }
    Ok(ThaiDocumentChangeInput {
        payer_identity_id: input.payer_identity_id.clone(),
        payee_identity_id: input.payee_identity_id.clone(),
        issue_date: input.issue_date.clone(),
        reason: reason.unwrap(),
    })
}

/// Mirror `thaiDocumentDecisionSchema`.
pub fn validate_thai_decision_input(
    input: &ThaiDocumentDecisionInput,
) -> Result<ThaiDocumentDecisionInput, BusinessError> {
    let reason = trimmed_reason(&input.reason);
    if input.expected_version < 1
        || !matches!(input.action.as_str(), "approve" | "reject" | "cancel")
        || reason.is_none()
    {
        return Err(validation("Invalid Thai document decision."));
    }
    Ok(ThaiDocumentDecisionInput {
        expected_version: input.expected_version,
        action: input.action.clone(),
        reason: reason.unwrap(),
    })
}

fn issue_input_json(input: &ThaiInvoiceIssueInput) -> String {
    format!(
        "{{\"expectedVersion\":{},\"payerIdentityId\":{},\"payeeIdentityId\":{},\"reason\":{}}}",
        input.expected_version,
        json_string(&input.payer_identity_id),
        json_string(&input.payee_identity_id),
        json_string(&input.reason),
    )
}

fn change_input_json(input: &ThaiDocumentChangeInput) -> String {
    format!(
        "{{\"payerIdentityId\":{},\"payeeIdentityId\":{},\"issueDate\":{},\"reason\":{}}}",
        json_string(&input.payer_identity_id),
        json_string(&input.payee_identity_id),
        json_string(&input.issue_date),
        json_string(&input.reason),
    )
}

fn decision_input_json(input: &ThaiDocumentDecisionInput) -> String {
    format!(
        "{{\"expectedVersion\":{},\"action\":{},\"reason\":{}}}",
        input.expected_version,
        json_string(&input.action),
        json_string(&input.reason),
    )
}

/// Exact `JSON.stringify(thaiFinanceTaxPack)` (object insertion
/// order from the retained finance-ui pack literal).
pub fn thai_tax_pack_json() -> String {
    let sources = [
        (
            "ordinary_rates",
            "https://www.rd.go.th/3479.html",
            "fc34cd223117287b961d06f48d0115748b8dd7133b0fbe1d12f5517083ef2d46",
        ),
        (
            "certificate_timing",
            "https://www.rd.go.th/5937.html",
            "7c4b70b52f97b39e371284cdfdcab9f75b56a44b27cadd549bdf9934221e882a",
        ),
        (
            "certificate_form",
            "https://www.rd.go.th/3171.html",
            "7c0d649d21615722f9a749183ce124bfd21a633c36b701a97c6921d7935e8731",
        ),
        (
            "tax_invoice",
            "https://www.rd.go.th/5208.html",
            "2ea37b8583d096e90dea6d56290bd24e1ec8eb4dbb40f8f972a73f06cff2ad56",
        ),
        (
            "vat_rate_through_2026",
            "https://www.rd.go.th/fileadmin/user_upload/kormor/newlaw/dc799.pdf",
            "796b9aff527081720587dcf5b378833eb09bac731c3cc941fea382ce18302ba3",
        ),
        (
            "vat_rate_extension_2027",
            "https://www.rd.go.th/fileadmin/user_upload/kormor/newlaw/dc807.pdf",
            "a4e0c55a2324397af4079317d2a5138fa075fcd87eb9348771742ed7ad6dab70",
        ),
    ];
    let source_json: Vec<String> = sources
        .iter()
        .map(|(kind, url, sha)| {
            format!(
                "{{\"kind\":{},\"url\":{},\"sha256\":{}}}",
                json_string(kind),
                json_string(url),
                json_string(sha)
            )
        })
        .collect();
    format!(
        "{{\"adapter\":\"thai-domestic-nonpayroll-wht-v1\",\"version\":\"{THAI_TAX_PACK_VERSION}\",\"effectiveFrom\":\"{THAI_PACK_FROM}\",\"effectiveTo\":\"{THAI_PACK_TO}\",\"currency\":\"THB\",\"filingMode\":\"ordinary\",\"certified\":false,\"sources\":[{}],\"ordinaryVat\":{{\"effectiveFrom\":\"{}\",\"effectiveTo\":\"{}\",\"rateBps\":{}}},\"rates\":{{\"service\":{{\"label\":\"ค่าบริการอื่น\",\"section\":\"40(8)\",\"rateBps\":300,\"orderClause\":\"12/1\"}},\"hire_of_work\":{{\"label\":\"ค่าจ้างทำของ\",\"section\":\"40(7)/(8)\",\"rateBps\":300,\"orderClause\":\"8\"}},\"professional\":{{\"label\":\"ค่าวิชาชีพอิสระ\",\"section\":\"40(6)\",\"rateBps\":300,\"orderClause\":\"7\"}},\"rent\":{{\"label\":\"ค่าเช่าทรัพย์สิน\",\"section\":\"40(5)\",\"rateBps\":500,\"orderClause\":\"6\"}},\"advertising\":{{\"label\":\"ค่าโฆษณา\",\"section\":\"40(8)\",\"rateBps\":200,\"orderClause\":\"10\"}},\"transport\":{{\"label\":\"ค่าขนส่งที่มิใช่ค่าโดยสารสาธารณะ\",\"section\":\"40(8)\",\"rateBps\":100,\"orderClause\":\"12/4\"}},\"non_life_insurance\":{{\"label\":\"เบี้ยประกันวินาศภัย\",\"section\":\"40(8)\",\"rateBps\":100,\"orderClause\":\"12/3\"}},\"goods\":{{\"label\":\"ซื้อสินค้าทั่วไปที่ไม่เข้ารายการเฉพาะตามคำสั่ง\",\"section\":\"40(8)\",\"rateBps\":0,\"orderClause\":\"ordinary_goods_outside_list\"}},\"hotel_restaurant\":{{\"label\":\"ค่าบริการโรงแรมหรือภัตตาคาร\",\"section\":\"40(8)\",\"rateBps\":0,\"orderClause\":\"12/1_exclusion\"}},\"public_transport\":{{\"label\":\"ค่าโดยสารสำหรับการขนส่งสาธารณะ\",\"section\":\"40(8)\",\"rateBps\":0,\"orderClause\":\"12/4_exclusion\"}}}}}}",
        source_json.join(","),
        THAI_ORDINARY_VAT.0,
        THAI_ORDINARY_VAT.1,
        THAI_ORDINARY_VAT.2,
    )
}

/// Retained withholding rate table (`thaiFinanceTaxPack.rates`):
/// `(label, section, rateBps)` per category.
pub fn thai_withholding_rate(category: &str) -> Option<(&'static str, &'static str, i64)> {
    Some(match category {
        "service" => ("ค่าบริการอื่น", "40(8)", 300),
        "hire_of_work" => ("ค่าจ้างทำของ", "40(7)/(8)", 300),
        "professional" => ("ค่าวิชาชีพอิสระ", "40(6)", 300),
        "rent" => ("ค่าเช่าทรัพย์สิน", "40(5)", 500),
        "advertising" => ("ค่าโฆษณา", "40(8)", 200),
        "transport" => ("ค่าขนส่งที่มิใช่ค่าโดยสารสาธารณะ", "40(8)", 100),
        "non_life_insurance" => ("เบี้ยประกันวินาศภัย", "40(8)", 100),
        "goods" => ("ซื้อสินค้าทั่วไปที่ไม่เข้ารายการเฉพาะตามคำสั่ง", "40(8)", 0),
        "hotel_restaurant" => ("ค่าบริการโรงแรมหรือภัตตาคาร", "40(8)", 0),
        "public_transport" => ("ค่าโดยสารสำหรับการขนส่งสาธารณะ", "40(8)", 0),
        _ => return None,
    })
}

pub fn thai_withholding_categories() -> [&'static str; 10] {
    [
        "service",
        "hire_of_work",
        "professional",
        "rent",
        "advertising",
        "transport",
        "non_life_insurance",
        "goods",
        "hotel_restaurant",
        "public_transport",
    ]
}

/// Retained `thaiWithholdingAmount` (half-up rounding, sub-100k
/// contract exemption).
pub fn thai_withholding_amount(
    income_minor: i64,
    category: &str,
    contract_total_minor: i64,
) -> Result<(i64, i64), Error> {
    let (_, _, rule_bps) = thai_withholding_rate(category).ok_or_else(unavailable)?;
    if income_minor < 0 || contract_total_minor < income_minor {
        return Err(unavailable());
    }
    let rate_bps = if contract_total_minor < 100_000 {
        0
    } else {
        rule_bps
    };
    let tax = ((i128::from(income_minor) * i128::from(rate_bps) + 5000) / 10_000) as i64;
    Ok((rate_bps, tax))
}

fn thai_integer(value: i128) -> String {
    if value == 0 {
        return "ศูนย์".to_owned();
    }
    if value >= 1_000_000 {
        let head = thai_integer(value / 1_000_000);
        let tail = if value % 1_000_000 != 0 {
            thai_integer(value % 1_000_000)
        } else {
            String::new()
        };
        return format!("{head}ล้าน{tail}");
    }
    let digits = [
        "",
        "หนึ่ง",
        "สอง",
        "สาม",
        "สี่",
        "ห้า",
        "หก",
        "เจ็ด",
        "แปด",
        "เก้า",
    ];
    let places = ["", "สิบ", "ร้อย", "พัน", "หมื่น", "แสน"];
    let text = value.to_string();
    let mut result = String::new();
    for (index, ch) in text.chars().enumerate() {
        let digit = ch.to_digit(10).unwrap_or(0) as usize;
        let place = text.len() - index - 1;
        if digit == 0 {
            continue;
        }
        if place == 1 {
            match digit {
                1 => result.push_str("สิบ"),
                2 => result.push_str("ยี่สิบ"),
                _ => {
                    result.push_str(digits[digit]);
                    result.push_str("สิบ");
                }
            }
        } else if place == 0 {
            result.push_str(if digit == 1 && text.chars().count() > 1 {
                "เอ็ด"
            } else {
                digits[digit]
            });
        } else {
            result.push_str(digits[digit]);
            result.push_str(places[place]);
        }
    }
    result
}

/// Retained `thaiBahtWords`.
pub fn thai_baht_words(minor: i64) -> Result<String, Error> {
    if minor < 0 {
        return Err(unavailable());
    }
    let value = i128::from(minor);
    let satang = value % 100;
    Ok(format!(
        "{}บาท{}",
        thai_integer(value / 100),
        if satang != 0 {
            format!("{}สตางค์", thai_integer(satang))
        } else {
            "ถ้วน".to_owned()
        }
    ))
}

fn html_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 8);
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn thai_date(date: &str) -> String {
    let parts: Vec<&str> = date.split('-').collect();
    if parts.len() != 3 {
        return date.to_owned();
    }
    let year: i64 = parts[0].parse().unwrap_or(0);
    format!("{}/{}/{}", parts[2], parts[1], year + 543)
}

/// One rendered document line item.
#[derive(Clone, Debug, Default)]
pub struct ThaiItem {
    pub description: String,
    pub quantity: Option<String>,
    pub unit_price_minor: Option<i64>,
    pub income_minor: i64,
    pub tax_minor: i64,
    pub section: Option<String>,
    pub category: Option<String>,
    pub rate_bps: Option<i64>,
}

/// The complete snapshot an issue renders and stores.
#[derive(Clone, Debug)]
pub struct ThaiSnapshot {
    pub kind: String,
    pub issue_date: String,
    pub payment_date: Option<String>,
    pub payer: ThaiTaxIdentity,
    pub payee: ThaiTaxIdentity,
    pub form_kind: Option<String>,
    pub income_minor: i64,
    pub tax_minor: i64,
    pub gross_minor: i64,
    pub items: Vec<ThaiItem>,
    pub source_json: String,
    pub previous_document_number: Option<String>,
    pub edition: i64,
    pub reason: String,
}

fn identity_row_json(identity: &ThaiTaxIdentity) -> String {
    let row = &identity.row;
    format!(
        "{{\"id\":{},\"company_id\":{},\"party_id\":{},\"legal_name\":{},\"tax_id\":{},\"address\":{},\"branch_code\":{},\"entity_kind\":{},\"vat_registered\":{},\"effective_from\":{},\"effective_to\":{},\"previous_identity_id\":{},\"signer_name\":{},\"signature_link_id\":{},\"signature_sha256\":{},\"signature_media_type\":{},\"signature_data_uri\":{},\"status\":{},\"version\":{},\"created_by\":{},\"reviewed_by\":{},\"rule_pack_version\":{}}}",
        value_json(row, "id"),
        value_json(row, "company_id"),
        value_json(row, "party_id"),
        value_json(row, "legal_name"),
        value_json(row, "tax_id"),
        value_json(row, "address"),
        value_json(row, "branch_code"),
        value_json(row, "entity_kind"),
        value_json(row, "vat_registered"),
        value_json(row, "effective_from"),
        value_json(row, "effective_to"),
        value_json(row, "previous_identity_id"),
        value_json(row, "signer_name"),
        value_json(row, "signature_link_id"),
        value_json(row, "signature_sha256"),
        value_json(row, "signature_media_type"),
        value_json(row, "signature_data_uri"),
        value_json(row, "status"),
        value_json(row, "version"),
        value_json(row, "created_by"),
        value_json(row, "reviewed_by"),
        value_json(row, "rule_pack_version"),
    )
}

fn item_json(item: &ThaiItem) -> String {
    let mut out = format!("{{\"description\":{}", json_string(&item.description));
    if let Some(quantity) = &item.quantity {
        out.push_str(&format!(",\"quantity\":{}", json_string(quantity)));
    }
    if let Some(price) = item.unit_price_minor {
        out.push_str(&format!(",\"unitPriceMinor\":{price}"));
    }
    out.push_str(&format!(
        ",\"incomeMinor\":{},\"taxMinor\":{}",
        item.income_minor, item.tax_minor
    ));
    if let Some(section) = &item.section {
        out.push_str(&format!(",\"section\":{}", json_string(section)));
    }
    if let Some(category) = &item.category {
        out.push_str(&format!(",\"category\":{}", json_string(category)));
    }
    if let Some(rate) = item.rate_bps {
        out.push_str(&format!(",\"rateBps\":{rate}"));
    }
    out.push('}');
    out
}

/// `JSON.stringify(complete)` reconstruction in retained key
/// order (documentNumber last, as the TS spread produces).
fn snapshot_complete_json(snapshot: &ThaiSnapshot, document_number: &str) -> String {
    let mut out = format!(
        "{{\"schema\":\"finance.thai.document.v1\",\"kind\":{},\"issueDate\":{}",
        json_string(&snapshot.kind),
        json_string(&snapshot.issue_date),
    );
    if let Some(payment_date) = &snapshot.payment_date {
        out.push_str(&format!(",\"paymentDate\":{}", json_string(payment_date)));
    }
    out.push_str(&format!(
        ",\"payer\":{},\"payee\":{}",
        identity_row_json(&snapshot.payer),
        identity_row_json(&snapshot.payee),
    ));
    if let Some(form_kind) = &snapshot.form_kind {
        out.push_str(&format!(",\"formKind\":{}", json_string(form_kind)));
    }
    let items: Vec<String> = snapshot.items.iter().map(item_json).collect();
    out.push_str(&format!(
        ",\"incomeMinor\":{},\"taxMinor\":{},\"grossMinor\":{},\"items\":[{}],\"source\":{}",
        snapshot.income_minor,
        snapshot.tax_minor,
        snapshot.gross_minor,
        items.join(","),
        snapshot.source_json,
    ));
    if let Some(previous) = &snapshot.previous_document_number {
        out.push_str(&format!(
            ",\"previousDocumentNumber\":{}",
            json_string(previous)
        ));
    }
    out.push_str(&format!(
        ",\"edition\":{},\"reason\":{},\"documentNumber\":{}}}",
        snapshot.edition,
        json_string(&snapshot.reason),
        json_string(document_number),
    ));
    out
}

/// Byte-for-byte port of the retained `renderThaiDocument`.
fn render_thai_document(snapshot: &ThaiSnapshot, document_number: &str) -> Result<String, Error> {
    let wht = snapshot.kind == "withholding_certificate";
    let title = if wht {
        "หนังสือรับรองการหักภาษี ณ ที่จ่าย"
    } else {
        "ใบกำกับภาษี"
    };
    let copies: [&str; 3] = if wht {
        [
            "ฉบับที่ 1 สำหรับผู้ถูกหักภาษี ณ ที่จ่าย ใช้แนบพร้อมกับแบบแสดงรายการ",
            "ฉบับที่ 2 สำหรับผู้ถูกหักภาษี ณ ที่จ่าย เก็บไว้เป็นหลักฐาน",
            "สำเนาคู่ฉบับ สำหรับผู้หักภาษี ณ ที่จ่าย เก็บไว้เป็นหลักฐาน",
        ]
    } else {
        [
            "ต้นฉบับ สำหรับผู้ซื้อสินค้าหรือผู้รับบริการ",
            "สำเนา สำหรับผู้ประกอบการจดทะเบียน เก็บไว้เป็นหลักฐาน",
            "",
        ]
    };
    let copy_count = if wht { 3 } else { 2 };
    let identity = |value: &ThaiTaxIdentity, label: &str| -> String {
        let branch = if value.branch_code == "00000" {
            "สำนักงานใหญ่".to_owned()
        } else {
            format!("สาขาที่ {}", html_escape(&value.branch_code))
        };
        format!(
            "<section><h2>{label}</h2><p>{}</p><p>เลขประจำตัวผู้เสียภาษีอากร {} · {}</p><p>ที่อยู่ {}</p></section>",
            html_escape(&value.legal_name),
            html_escape(&value.tax_id),
            branch,
            html_escape(&value.address),
        )
    };
    let source_tail = {
        let source: Value = serde_json::from_str(&snapshot.source_json).unwrap_or(Value::Null);
        let head = source
            .get("assessmentId")
            .and_then(Value::as_str)
            .or_else(|| source.get("invoiceId").and_then(Value::as_str))
            .unwrap_or("");
        let _ = head;
        source
    };
    let source_head = source_tail
        .get("assessmentId")
        .and_then(Value::as_str)
        .or_else(|| source_tail.get("invoiceId").and_then(Value::as_str))
        .unwrap_or("")
        .to_owned();
    let source_version = source_tail
        .get("rulePackVersion")
        .and_then(Value::as_str)
        .unwrap_or("");
    let mut articles = String::new();
    for (index, copy) in copies.iter().take(copy_count).enumerate() {
        let items_html: Vec<String> = snapshot
            .items
            .iter()
            .map(|item| {
                let section = item.section.as_ref().map_or_else(String::new, |value| {
                    format!(" · มาตรา {}", html_escape(value))
                });
                let second = if wht {
                    thai_date(snapshot.payment_date.as_deref().unwrap_or(""))
                } else {
                    format!(
                        "{} / {}",
                        html_escape(item.quantity.as_deref().unwrap_or("")),
                        minor_to_decimal(item.unit_price_minor.unwrap_or(0))
                    )
                };
                format!(
                    "<tr><td>{}{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                    html_escape(&item.description),
                    section,
                    second,
                    minor_to_decimal(item.income_minor),
                    minor_to_decimal(item.tax_minor),
                )
            })
            .collect();
        let wht_block = if wht {
            format!(
                "<p>ลำดับที่ในการยื่นแบบ {} · แบบแสดงรายการภาษีที่ใช้ {}</p>",
                html_escape(document_number),
                if snapshot.form_kind.as_deref() == Some("PND3") {
                    "☑ ภ.ง.ด.3 ☐ ภ.ง.ด.53"
                } else {
                    "☐ ภ.ง.ด.3 ☑ ภ.ง.ด.53"
                }
            )
        } else {
            String::new()
        };
        let total_words = if wht {
            format!(
                "รวมเงินภาษีที่หักนำส่ง (ตัวอักษร): {}",
                thai_baht_words(snapshot.tax_minor)?
            )
        } else {
            format!(
                "จำนวนเงินรวมทั้งสิ้น: {} บาท ({})",
                minor_to_decimal(snapshot.gross_minor),
                thai_baht_words(snapshot.gross_minor)?
            )
        };
        let signature_block = if wht {
            format!(
                "<p>ผู้จ่ายเงิน ☑ หัก ณ ที่จ่าย ☐ ออกให้ตลอดไป ☐ ออกให้ครั้งเดียว ☐ อื่น ๆ</p><p>ขอรับรองว่าข้อความและตัวเลขดังกล่าวข้างต้นถูกต้องตรงกับความจริงทุกประการ</p><img class=\"signature\" alt=\"ลายมือชื่อผู้จ่ายเงิน\" src=\"{}\"/><p>ลงชื่อ {} (ผู้จ่ายเงิน) · {}</p><p>คำเตือน: ผู้มีหน้าที่ออกหนังสือรับรองการหักภาษี ณ ที่จ่าย ต้องปฏิบัติตามมาตรา 50 ทวิ แห่งประมวลรัษฎากร</p>",
                html_escape(snapshot.payer.signature_data_uri.as_deref().unwrap_or("")),
                html_escape(snapshot.payer.signer_name.as_deref().unwrap_or("")),
                thai_date(&snapshot.issue_date),
            )
        } else {
            String::new()
        };
        let previous_block =
            snapshot
                .previous_document_number
                .as_ref()
                .map_or_else(String::new, |previous| {
                    format!(
                        "<p>ออกแทนฉบับเลขที่ {} · เหตุผล {}</p>",
                        html_escape(previous),
                        html_escape(&snapshot.reason),
                    )
                });
        let table = format!(
            "<table><thead><tr><th>{}</th><th>{}</th><th>{}</th><th>{}</th></tr></thead><tbody>{}</tbody><tfoot><tr><th colspan=\"2\">รวม</th><td>{}</td><td>{}</td></tr></tfoot></table><p>{}</p>{}",
            if wht {
                "ประเภทเงินได้พึงประเมินที่จ่าย"
            } else {
                "ชื่อ ชนิด หรือประเภทสินค้า/บริการ"
            },
            if wht {
                "วัน เดือน ปี ที่จ่าย"
            } else {
                "ปริมาณ / ราคาต่อหน่วย"
            },
            if wht {
                "จำนวนเงินที่จ่าย"
            } else {
                "มูลค่าก่อนภาษี"
            },
            if wht {
                "ภาษีที่หักและนำส่งไว้"
            } else {
                "ภาษีมูลค่าเพิ่ม"
            },
            items_html.join(""),
            minor_to_decimal(snapshot.income_minor),
            minor_to_decimal(snapshot.tax_minor),
            total_words,
            signature_block,
        );
        articles.push_str(&format!(
            "<article data-copy=\"{}\"><p class=\"copy\">{copy}</p><h1>{title}</h1>{}<p>เลขที่ {} · วันที่ออก {}</p>{}\n    {}{}\n    {}\n    {}<small>รุ่นเอกสาร {} · หลักฐานต้นทาง {} · กฎ {}</small></article>",
            index + 1,
            if wht {
                "<p>ตามมาตรา 50 ทวิ แห่งประมวลรัษฎากร</p>"
            } else {
                ""
            },
            html_escape(document_number),
            thai_date(&snapshot.issue_date),
            previous_block,
            identity(
                &snapshot.payer,
                if wht {
                    "ผู้มีหน้าที่หักภาษี ณ ที่จ่าย"
                } else {
                    "ผู้ประกอบการจดทะเบียน"
                }
            ),
            identity(
                &snapshot.payee,
                if wht {
                    "ผู้ถูกหักภาษี ณ ที่จ่าย"
                } else {
                    "ผู้ซื้อสินค้าหรือผู้รับบริการ"
                }
            ),
            wht_block,
            table,
            snapshot.edition,
            html_escape(&source_head),
            html_escape(source_version),
        ));
    }
    Ok(format!(
        "<!doctype html><html lang=\"th\"><head><meta charset=\"utf-8\"><title>{title} {}</title><style>body{{font-family:\"Noto Sans Thai\",Tahoma,sans-serif;color:#111;margin:0}}article{{padding:24px;max-width:760px;margin:auto;break-after:page}}h1{{text-align:center;font-size:24px}}h2{{font-size:15px;margin-bottom:4px}}p{{font-size:13px;line-height:1.5;margin:5px 0}}section{{border:1px solid #444;padding:10px;margin:10px 0}}table{{border-collapse:collapse;width:100%;margin:14px 0;font-size:12px}}th,td{{border:1px solid #444;padding:8px;text-align:left}}td:nth-last-child(-n+2){{text-align:right}}.signature{{max-width:200px;max-height:70px}}.copy{{text-align:right;font-size:11px}}small{{font-size:10px}}@page{{size:A4;margin:10mm}}@media print{{article{{padding:0}}}}</style></head><body>{articles}</body></html>",
        html_escape(document_number),
    ))
}

fn stmt_input(values: Vec<Value>) -> Result<NotificationStatementInput, Error> {
    Ok(NotificationStatementInput {
        values_json: Some(serde_json::to_string(&values).map_err(|_| unavailable())?),
        ..Default::default()
    })
}

async fn exec_built(c: &mut PgConnection, built: NotificationStatement) -> Result<u64, Error> {
    if built.sql.matches('?').count() != built.values.len() {
        return Err(unavailable());
    }
    let sql = postgres_sql(&built.sql);
    let result = bind_all(
        sqlx::query(sqlx::AssertSqlSafe(sql.as_str())),
        &built.values,
    )
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    Ok(result.rows_affected())
}

async fn exec_lock(c: &mut PgConnection, bind: &str) -> Result<(), Error> {
    let lock = lock_statement(FINANCE_LOCK_ADVISORY_XACT_HASHED).ok_or_else(unavailable)?;
    if lock.bind_count != 1 {
        return Err(unavailable());
    }
    let sql = postgres_sql(lock.sql);
    bind_all(
        sqlx::query(sqlx::AssertSqlSafe(sql.as_str())),
        &[json!(bind)],
    )
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    Ok(())
}

struct KindCommit<'a, T> {
    kind: &'a str,
    values: Vec<Value>,
    key: &'a CommandKey,
    now: i64,
    operation: &'a str,
    record_id: &'a str,
    version: i64,
    request_hash: &'a str,
    result: &'a T,
}

/// Single-kind commit through the admitted owner-write kinds
/// with the workflow receipt envelope.
async fn commit_kind<T>(
    c: &mut PgConnection,
    actor: &ThaiDocumentCommandActor,
    arg: KindCommit<'_, T>,
) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let KindCommit {
        kind,
        values,
        key,
        now,
        operation,
        record_id,
        version,
        request_hash,
        result,
    } = arg;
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
    let _ = version;
    Ok(result.clone())
}

pub(crate) async fn identity_guards_ok(
    c: &mut PgConnection,
    actor: &ThaiDocumentCommandActor,
    payer: &ThaiTaxIdentity,
    payee: &ThaiTaxIdentity,
) -> Result<(), Error> {
    for identity in [payer, payee] {
        if !guard_ok(
            c,
            FINANCE_GUARD_TAX_IDENTITY_APPROVED_VERSION,
            &[
                json!(identity.id),
                json!(actor.company_id),
                json!(identity.version),
                json!(identity.rule_pack_version),
            ],
        )
        .await?
        {
            return Err(unavailable());
        }
    }
    Ok(())
}

pub(crate) async fn reviewed_identity(
    c: &mut PgConnection,
    actor: &ThaiDocumentCommandActor,
    id: &str,
    party_id: Option<&str>,
    date: &str,
) -> Result<ThaiTaxIdentity, Error> {
    let rows = json_rows(
        c,
        RD_TAX_IDENTITY_REVIEWED,
        &[
            json!(id),
            json!(actor.company_id),
            json!(party_id),
            json!(date),
            json!(date),
            json!(THAI_TAX_PACK_VERSION),
        ],
    )
    .await?;
    let Some(row) = rows.into_iter().next() else {
        return Err(invalid(
            "TAX_IDENTITY_NOT_READY",
            "A current independently reviewed Thai legal identity is required for the source date.",
        ));
    };
    Ok(ThaiTaxIdentity {
        id: text_of(&row, "id")?,
        legal_name: text_of(&row, "legal_name")?,
        tax_id: text_of(&row, "tax_id")?,
        address: text_of(&row, "address")?,
        branch_code: text_of(&row, "branch_code")?,
        entity_kind: text_of(&row, "entity_kind")?,
        vat_registered: matches!(row.get("vat_registered"), Some(Value::Bool(true))),
        signer_name: opt_text(&row, "signer_name"),
        signature_link_id: opt_text(&row, "signature_link_id"),
        signature_sha256: opt_text(&row, "signature_sha256"),
        signature_data_uri: opt_text(&row, "signature_data_uri"),
        version: num(&row, "version")?,
        rule_pack_version: text_of(&row, "rule_pack_version")?,
        row,
    })
}

/// Persisted invoice line (native lane-3 image or the Commerce
/// mapping `salesInvoiceLines` produces).
#[derive(Clone, Debug)]
pub struct ThaiInvoiceLine {
    pub id: String,
    pub description: String,
    pub quantity_millis: Option<i64>,
    pub unit_price_minor: Option<i64>,
    pub tax_bps: i64,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub source_snapshot_json: String,
    pub origin_kind: String,
}

/// The lane-3 current invoice-line statement, the same read the
/// TS `currentInvoiceLines` transport executes.
const INVOICE_LINES_SQL: &str = "SELECT to_jsonb(l)::text FROM (SELECT * FROM finance_invoice_line_versions WHERE invoice_id=$1 AND company_id=$2 AND source_version=$3 ORDER BY ordinal) l";

pub(crate) async fn current_invoice_lines(
    c: &mut PgConnection,
    company_id: &str,
    invoice_id: &str,
    revision: i64,
) -> Result<Vec<Value>, Error> {
    let rows = sqlx::query_scalar::<_, String>(INVOICE_LINES_SQL)
        .bind(invoice_id)
        .bind(company_id)
        .bind(revision)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    rows.into_iter()
        .map(|text| serde_json::from_str(&text).map_err(|_| unavailable()))
        .collect()
}

fn num_or(row: &Value, column: &str) -> Option<i64> {
    match row.get(column) {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_u64().map(|v| v as i64)),
        Some(Value::String(value)) => value.parse().ok(),
        _ => None,
    }
}

/// Retained `salesInvoiceLines`: native revisions first;
/// Commerce delivered lines only through the wired port.
async fn sales_invoice_lines(
    c: &mut PgConnection,
    actor: &ThaiDocumentCommandActor,
    ports: &ThaiDocumentPorts<'_>,
    invoice_id: &str,
    revision: i64,
) -> Result<Vec<ThaiInvoiceLine>, Error> {
    let native = current_invoice_lines(c, &actor.company_id, invoice_id, revision).await?;
    let has_native_line = native
        .iter()
        .any(|row| opt_text(row, "origin_kind").as_deref() == Some("native_line"));
    let map_native = |rows: &[Value]| -> Result<Vec<ThaiInvoiceLine>, Error> {
        rows.iter()
            .map(|row| {
                Ok(ThaiInvoiceLine {
                    id: text_of(row, "id")?,
                    description: text_of(row, "description")?,
                    quantity_millis: num_or(row, "quantity_millis"),
                    unit_price_minor: num_or(row, "unit_price_minor"),
                    tax_bps: num(row, "tax_bps")?,
                    subtotal_minor: num(row, "subtotal_minor")?,
                    tax_minor: num(row, "tax_minor")?,
                    source_snapshot_json: opt_text(row, "source_snapshot_json")
                        .unwrap_or_else(|| "null".to_owned()),
                    origin_kind: opt_text(row, "origin_kind").unwrap_or_default(),
                })
            })
            .collect()
    };
    if !native.is_empty() && has_native_line {
        return map_native(&native);
    }
    let accounts = json_rows(
        c,
        FINANCE_RD_SALES_LINE_INVOICE_ACCOUNTS,
        &[json!(invoice_id), json!(actor.company_id)],
    )
    .await?;
    let Some(accounts_row) = accounts.into_iter().next() else {
        return map_native(&native);
    };
    let Some(port) = ports.commerce_lines else {
        return Err(unavailable());
    };
    let sources = port
        .commerce_lines(c, &actor.company_id, invoice_id)
        .await?;
    let _currency = text_of(&accounts_row, "currency")?;
    sources
        .iter()

        .map(|line| {
            let subtotal = num(line, "subtotal_minor")?;
            let tax = num(line, "tax_minor")?;
            Ok(ThaiInvoiceLine {
                id: text_of(line, "id")?,
                description: text_of(line, "description")?,
                quantity_millis: num_or(line, "quantity_milli"),
                unit_price_minor: num_or(line, "price_minor"),
                tax_bps: num(line, "tax_bps")?,
                subtotal_minor: subtotal,
                tax_minor: tax,
                source_snapshot_json: line.to_string(),
                origin_kind: "commerce_line".to_owned(),
            })
        })
        .collect()
}

fn items_from_value(items: &Value) -> Vec<ThaiItem> {
    let Some(rows) = items.as_array() else {
        return Vec::new();
    };
    rows.iter()
        .map(|row| ThaiItem {
            description: opt_text(row, "description").unwrap_or_default(),
            quantity: opt_text(row, "quantity"),
            unit_price_minor: num_or(row, "unitPriceMinor"),
            income_minor: num_or(row, "incomeMinor").unwrap_or(0),
            tax_minor: num_or(row, "taxMinor").unwrap_or(0),
            section: opt_text(row, "section"),
            category: opt_text(row, "category"),
            rate_bps: num_or(row, "rateBps"),
        })
        .collect()
}

fn item_value_json(row: &Value) -> String {
    let mut out = format!("{{\"description\":{}", value_json(row, "description"));
    for key in ["quantity", "unitPriceMinor"] {
        if let Some(value) = row.get(key) {
            out.push_str(&format!(",\"{key}\":{value}"));
        }
    }
    out.push_str(&format!(
        ",\"incomeMinor\":{},\"taxMinor\":{}",
        value_json(row, "incomeMinor"),
        value_json(row, "taxMinor"),
    ));
    for key in ["section", "category", "rateBps"] {
        if let Some(value) = row.get(key) {
            out.push_str(&format!(",\"{key}\":{value}"));
        }
    }
    out.push('}');
    out
}

/// Rebuild a stored snapshot's JSON in retained key order with
/// the payer/payee/issue-date/reason/edition substitutions the
/// change workflow applies. Order-sensitive fields are emitted
/// from the parsed image; nested identity/source objects keep
/// their stored bytes via `value_json`.
struct SnapshotRebuild<'a> {
    payer_json: &'a str,
    payee_json: &'a str,
    issue_date: &'a str,
    previous_document_number: &'a str,
    edition: i64,
    reason: &'a str,
    source_json: Option<&'a str>,
}

fn rebuild_snapshot_json(stored: &Value, arg: SnapshotRebuild<'_>) -> String {
    let SnapshotRebuild {
        payer_json,
        payee_json,
        issue_date,
        previous_document_number,
        edition,
        reason,
        source_json,
    } = arg;
    let mut out = format!(
        "{{\"schema\":{},\"kind\":{},\"issueDate\":{}",
        value_json(stored, "schema"),
        value_json(stored, "kind"),
        json_string(issue_date),
    );
    if let Some(value) = stored.get("paymentDate") {
        out.push_str(&format!(",\"paymentDate\":{value}"));
    }
    if let Some(number) = stored.get("documentNumber") {
        out.push_str(&format!(",\"documentNumber\":{number}"));
    }
    out.push_str(&format!(",\"payer\":{payer_json},\"payee\":{payee_json}"));
    if let Some(value) = stored.get("formKind") {
        out.push_str(&format!(",\"formKind\":{value}"));
    }
    let items: Vec<String> = stored
        .get("items")
        .and_then(Value::as_array)
        .map(|rows| rows.iter().map(item_value_json).collect())
        .unwrap_or_default();
    out.push_str(&format!(
        ",\"incomeMinor\":{},\"taxMinor\":{},\"grossMinor\":{},\"items\":[{}],\"source\":{},\"previousDocumentNumber\":{},\"edition\":{},\"reason\":{}}}",
        value_json(stored, "incomeMinor"),
        value_json(stored, "taxMinor"),
        value_json(stored, "grossMinor"),
        items.join(","),
        source_json
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| value_json(stored, "source")),
        json_string(previous_document_number),
        edition,
        json_string(reason),
    ));
    out
}

/// One prepared issue (retained `IssueSummary` plus its id).
#[derive(Clone, Debug)]
pub struct ThaiIssuePlan {
    pub id: String,
    pub document_number: String,
    pub sha256: String,
}

async fn document_point(
    c: &mut PgConnection,
    actor: &ThaiDocumentCommandActor,
    id: &str,
) -> Result<Option<Value>, Error> {
    let rows = json_rows(
        c,
        RD_THAI_DOCUMENT_POINT,
        &[json!(id), json!(actor.company_id)],
    )
    .await?;
    Ok(rows.into_iter().next())
}

/// Retained `prepareThaiDocumentIssue` steps on the unit:
/// withholding-certificate lock/signer legs, identity guards,
/// sequence seed + number guard + bump, issue insert, issued
/// event. The caller has already rechecked its own source
/// guards (the retained commit batch asserts them first).
#[allow(clippy::too_many_arguments)]
async fn prepare_issue(
    c: &mut PgConnection,
    actor: &ThaiDocumentCommandActor,
    ports: &ThaiDocumentPorts<'_>,
    snapshot: &ThaiSnapshot,
    payment_id: Option<&str>,
    invoice_id: Option<&str>,
    assessment_id: Option<&str>,
    previous_id: Option<&str>,
    command: &CommandKey,
    now: i64,
) -> Result<ThaiIssuePlan, Error> {
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let year: i64 = snapshot
        .issue_date
        .get(..4)
        .and_then(|head| head.parse().ok())
        .ok_or_else(unavailable)?;
    let seq_rows = json_rows(
        c,
        RD_THAI_DOCUMENT_SEQUENCE,
        &[json!(actor.company_id), json!(snapshot.kind), json!(year)],
    )
    .await?;
    let last = seq_rows
        .first()
        .map_or(0, |row| num(row, "last_number").unwrap_or(0));
    let sequence = last + 1;
    let prefix = if snapshot.kind == "withholding_certificate" {
        "WHT"
    } else {
        "VAT"
    };
    let document_number = format!("{prefix}-{year}-{sequence:06}");
    let id = format!("thai-document-{}", command.as_str());
    let complete_json = snapshot_complete_json(snapshot, &document_number);
    let html = render_thai_document(snapshot, &document_number)?;
    let sha256 = sha256_hex(&html);
    let fingerprint = sha256_hex(&snapshot.source_json);
    let wht = snapshot.kind == "withholding_certificate";
    if wht {
        let payment_date = snapshot.payment_date.as_deref().unwrap_or("");
        let month = payment_date.get(..7).unwrap_or("");
        exec_lock(
            c,
            &format!(
                "finance-withholding-month:{}:{}:{}",
                actor.company_id,
                month,
                snapshot.form_kind.as_deref().unwrap_or("")
            ),
        )
        .await?;
        let (Some(link_id), Some(expected_sha)) = (
            snapshot.payer.signature_link_id.as_deref(),
            snapshot.payer.signature_sha256.as_deref(),
        ) else {
            return Err(invalid(
                "TAX_SIGNATURE_NOT_READY",
                "The reviewed payer needs its exact scanned signer source.",
            ));
        };
        let port = ports.signature.ok_or_else(unavailable)?;
        let sig_actor = signature_actor(actor);
        let (current_sha, _) = port.content(c, &sig_actor, link_id).await?;
        if current_sha != expected_sha {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "TAX_SIGNATURE_CHECKSUM_MISMATCH",
                "The signer source no longer matches the independently reviewed signature.",
            )
            .into());
        }
        if !port
            .guard_ok(c, &sig_actor, link_id, &snapshot.payer.id, expected_sha)
            .await?
        {
            return Err(unavailable());
        }
    }
    identity_guards_ok(c, actor, &snapshot.payer, &snapshot.payee).await?;
    let seed = thai_doc_sequence_seed_statement(
        c,
        &company,
        &stmt_input(vec![
            json!(actor.company_id),
            json!(snapshot.kind),
            json!(year),
        ])?,
    )
    .await
    .map_err(|_| unavailable())?;
    exec_built(c, seed).await?;
    if !guard_ok(
        c,
        FINANCE_GUARD_THAI_DOCUMENT_NUMBER,
        &[
            json!(actor.company_id),
            json!(snapshot.kind),
            json!(year),
            json!(last),
        ],
    )
    .await?
    {
        return Err(unavailable());
    }
    let bump = thai_doc_sequence_bump_statement(
        c,
        &company,
        &stmt_input(vec![
            json!(actor.company_id),
            json!(snapshot.kind),
            json!(year),
            json!(last),
        ])?,
    )
    .await
    .map_err(|_| unavailable())?;
    if exec_built(c, bump).await? == 0 {
        return Err(unavailable());
    }
    let issue = thai_doc_issue_statement(
        c,
        &company,
        &stmt_input(vec![
            json!(id),
            json!(actor.company_id),
            json!(snapshot.kind),
            json!(document_number),
            json!(snapshot.issue_date),
            json!(payment_id),
            json!(invoice_id),
            json!(assessment_id),
            json!(previous_id),
            json!(snapshot.edition),
            json!(snapshot.payer.id),
            json!(snapshot.payee.id),
            json!(fingerprint),
            json!(complete_json),
            json!(html),
            json!(sha256),
            json!(snapshot.reason),
            json!(actor.user_id),
            json!(command.as_str()),
            json!(now),
        ])?,
    )
    .await
    .map_err(|_| unavailable())?;
    exec_built(c, issue).await?;
    let event = thai_doc_event_issued_statement(
        c,
        &company,
        &stmt_input(vec![
            json!(format!("thai-event-{}", command.as_str())),
            json!(id),
            json!(actor.company_id),
            json!(snapshot.reason),
            json!(actor.user_id),
            json!(command.as_str()),
            json!(now),
        ])?,
    )
    .await
    .map_err(|_| unavailable())?;
    exec_built(c, event).await?;
    Ok(ThaiIssuePlan {
        id,
        document_number,
        sha256,
    })
}

fn millis_decimal(millis: i64) -> String {
    let sign = if millis < 0 { "-" } else { "" };
    let abs = millis.unsigned_abs();
    let whole = abs / 1000;
    let frac = abs % 1000;
    if frac == 0 {
        return format!("{sign}{whole}");
    }
    let frac_text = format!("{frac:03}").trim_end_matches('0').to_owned();
    format!("{sign}{whole}.{frac_text}")
}

pub struct ThaiTaxInvoiceIssue<'a> {
    pub command: &'a CommandKey,
    pub invoice_id: &'a str,
    pub input: &'a ThaiInvoiceIssueInput,
    pub now: i64,
}

/// Issue a VAT tax invoice for one posted THB invoice.
pub async fn issue_thai_tax_invoice(
    c: &mut PgConnection,
    actor: &ThaiDocumentCommandActor,
    facts: &ThaiDocumentCommandFacts,
    arg: ThaiTaxInvoiceIssue<'_>,
    ports: &ThaiDocumentPorts<'_>,
) -> Result<ThaiTaxInvoiceIssueResult, Error> {
    let ThaiTaxInvoiceIssue {
        command,
        invoice_id,
        input,
        now,
    } = arg;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_tax(actor, facts, "finance.approve")?;
    let prepared = validate_thai_issue_input(input).map_err(Error::from)?;
    let operation = "finance.thai-tax-invoice.issue";
    let request_hash = fingerprint(actor, operation, invoice_id, &issue_input_json(&prepared));
    if let Some(previous) =
        replay::<ThaiTaxInvoiceIssueResult>(c, command, operation, &request_hash).await?
    {
        return Ok(previous);
    }
    let invoice_rows = json_rows(
        c,
        RD_THAI_INVOICE_SOURCE,
        &[json!(invoice_id), json!(actor.company_id)],
    )
    .await?;
    let Some(invoice) = invoice_rows.into_iter().next() else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "TAX_INVOICE_SOURCE_NOT_FOUND",
            "A posted Company invoice is required.",
        )
        .into());
    };
    let status_ok = matches!(
        opt_text(&invoice, "status").as_deref(),
        Some("posted" | "partially_paid" | "paid")
    ) && opt_text(&invoice, "journal_status").as_deref() == Some("posted")
        && num(&invoice, "version").ok() == Some(prepared.expected_version);
    if !status_ok {
        return Err(conflict(
            "TAX_INVOICE_SOURCE_CHANGED",
            "Refresh the recognized invoice before issuing a VAT invoice.",
        ));
    }
    let adapter_ok = opt_text(&invoice, "kind").as_deref() == Some("receivable")
        && opt_text(&invoice, "currency").as_deref() == Some("THB")
        && (opt_text(&invoice, "source_type").as_deref() == Some("commerce_fulfillment")
            || (opt_text(&invoice, "source_type").as_deref() == Some("standalone")
                && opt_text(&invoice, "line_mode").as_deref() == Some("native_lines")));
    if !adapter_ok {
        return Err(invalid(
            "TAX_INVOICE_ADAPTER_UNSUPPORTED",
            "The native ordinary VAT adapter requires an itemized standalone or delivered Commerce THB customer invoice; other source modules retain their owner-issued documents.",
        ));
    }
    if same_person(actor, opt_text(&invoice, "created_by").as_deref()) {
        return Err(forbidden(
            "INDEPENDENT_TAX_REVIEW_REQUIRED",
            "A different Finance approver must issue the VAT invoice.",
        ));
    }
    let date = text_of(&invoice, "invoice_date")?;
    let payer = reviewed_identity(c, actor, &prepared.payer_identity_id, None, &date).await?;
    let party_id = text_of(&invoice, "party_id").unwrap_or_default();
    let payee = reviewed_identity(
        c,
        actor,
        &prepared.payee_identity_id,
        Some(&party_id),
        &date,
    )
    .await?;
    if !payer.vat_registered {
        return Err(invalid(
            "VAT_REGISTRATION_REQUIRED",
            "The issuer must have independently reviewed VAT registration evidence.",
        ));
    }
    let revision = num(&invoice, "line_revision")?;
    let lines = sales_invoice_lines(c, actor, ports, invoice_id, revision).await?;
    let rules_ok = date.as_str() >= THAI_ORDINARY_VAT.0
        && date.as_str() <= THAI_ORDINARY_VAT.1
        && !lines.is_empty()
        && lines.iter().all(|line| {
            matches!(line.origin_kind.as_str(), "native_line" | "commerce_line")
                && line.tax_bps == THAI_ORDINARY_VAT.2
        });
    if !rules_ok {
        return Err(invalid(
            "VAT_RULES_NOT_READY",
            "This ordinary VAT adapter supports the source-dated 7% rate and explicit quantities; exemptions and special VAT regimes need their owner adapter.",
        ));
    }
    let subtotal: i64 = lines.iter().map(|line| line.subtotal_minor).sum();
    let tax: i64 = lines.iter().map(|line| line.tax_minor).sum();
    if subtotal != num(&invoice, "subtotal_minor")? || tax != num(&invoice, "tax_minor")? {
        return Err(conflict(
            "TAX_INVOICE_SOURCE_CHANGED",
            "Itemized source amounts no longer match the recognized invoice.",
        ));
    }
    let issued = json_rows(c, RD_THAI_INVOICE_DOCUMENT_EXISTS, &[json!(invoice_id)]).await?;
    if !issued.is_empty() {
        return Err(conflict(
            "TAX_INVOICE_ALREADY_ISSUED",
            "Review a linked document amendment instead of issuing the same source again.",
        ));
    }
    if !guard_ok(
        c,
        FINANCE_GUARD_THAI_INVOICE_SOURCE,
        &[
            json!(invoice_id),
            json!(actor.company_id),
            json!(prepared.expected_version),
        ],
    )
    .await?
        || !guard_ok(c, FINANCE_GUARD_THAI_SINGLE_DOCUMENT, &[json!(invoice_id)]).await?
    {
        return Err(unavailable());
    }
    let line_sources: Vec<String> = lines
        .iter()
        .map(|line| {
            let snapshot: Value =
                serde_json::from_str(&line.source_snapshot_json).unwrap_or(Value::Null);
            format!(
                "{{\"id\":{},\"snapshot\":{}}}",
                json_string(&line.id),
                snapshot
            )
        })
        .collect();
    let source_json = format!(
        "{{\"invoiceId\":{},\"invoiceVersion\":{},\"lineRevision\":{},\"journalId\":{},\"lineSources\":[{}],\"rulePackVersion\":{},\"rulePackDigest\":{}}}",
        json_string(invoice_id),
        value_json(&invoice, "version"),
        value_json(&invoice, "line_revision"),
        value_json(&invoice, "journal_id"),
        line_sources.join(","),
        json_string(THAI_TAX_PACK_VERSION),
        json_string(&sha256_hex(&thai_tax_pack_json())),
    );
    let items: Vec<ThaiItem> = lines
        .iter()
        .map(|line| ThaiItem {
            description: line.description.clone(),
            quantity: Some(millis_decimal(line.quantity_millis.unwrap_or(0))),
            unit_price_minor: line.unit_price_minor,
            income_minor: line.subtotal_minor,
            tax_minor: line.tax_minor,
            section: None,
            category: None,
            rate_bps: None,
        })
        .collect();
    let snapshot = ThaiSnapshot {
        kind: "tax_invoice".to_owned(),
        issue_date: date,
        payment_date: None,
        payer,
        payee,
        form_kind: None,
        income_minor: num(&invoice, "subtotal_minor")?,
        tax_minor: num(&invoice, "tax_minor")?,
        gross_minor: num(&invoice, "total_minor")?,
        items,
        source_json,
        previous_document_number: None,
        edition: 1,
        reason: prepared.reason.clone(),
    };
    let plan = prepare_issue(
        c,
        actor,
        ports,
        &snapshot,
        None,
        Some(invoice_id),
        None,
        None,
        command,
        now,
    )
    .await?;
    let result = ThaiTaxInvoiceIssueResult {
        id: plan.id,
        document_number: plan.document_number,
        sha256: plan.sha256,
        status: "issued".to_owned(),
    };
    commit_receipt(
        c,
        actor,
        ReceiptCommit {
            key: command,
            now,
            operation,
            record_id: invoice_id,
            version: prepared.expected_version,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

/// Prepare one document amendment draft.
pub async fn prepare_thai_document_change(
    c: &mut PgConnection,
    actor: &ThaiDocumentCommandActor,
    facts: &ThaiDocumentCommandFacts,
    command: &CommandKey,
    document_id: &str,
    input: &ThaiDocumentChangeInput,
    now: i64,
) -> Result<ThaiDocumentChangeResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_tax(actor, facts, "finance.write")?;
    let prepared = validate_thai_change_input(input).map_err(Error::from)?;
    let id = format!("thai-document-change-{}", command.as_str());
    let operation = "finance.thai-document.change.prepare";
    let request_hash = fingerprint(actor, operation, &id, &change_input_json(&prepared));
    if let Some(previous) =
        replay::<ThaiDocumentChangeResult>(c, command, operation, &request_hash).await?
    {
        return Ok(previous);
    }
    let Some(original) = document_point(c, actor, document_id).await? else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "THAI_DOCUMENT_NOT_FOUND",
            "Select an issued Company document.",
        )
        .into());
    };
    let original_issue_date = text_of(&original, "issue_date")?;
    if prepared.issue_date < original_issue_date {
        return Err(invalid(
            "DOCUMENT_CHANGE_BEFORE_SOURCE",
            "An amendment cannot precede the issued source.",
        ));
    }
    let stored_raw = text_of(&original, "snapshot_json")?;
    let stored: Value = serde_json::from_str(&stored_raw).map_err(|_| unavailable())?;
    let payer = reviewed_identity(
        c,
        actor,
        &prepared.payer_identity_id,
        None,
        &prepared.issue_date,
    )
    .await?;
    let payment_id = opt_text(&original, "payment_id");
    let source_id = payment_id
        .clone()
        .or_else(|| opt_text(&original, "invoice_id"))
        .unwrap_or_default();
    let party_rows = json_rows(
        c,
        if payment_id.is_some() {
            RD_THAI_PARTY_FROM_PAYMENT
        } else {
            RD_THAI_PARTY_FROM_INVOICE
        },
        &[json!(source_id), json!(actor.company_id)],
    )
    .await?;
    let Some(party_row) = party_rows.into_iter().next() else {
        return Err(conflict(
            "THAI_DOCUMENT_SOURCE_CHANGED",
            "The source legal party is unavailable.",
        ));
    };
    let party_text = party_row.get("party_id").cloned().unwrap_or(Value::Null);
    let party_id = party_text.as_str().unwrap_or_default().to_owned();
    let payee = reviewed_identity(
        c,
        actor,
        &prepared.payee_identity_id,
        Some(&party_id),
        &prepared.issue_date,
    )
    .await?;
    if opt_text(&original, "document_kind").as_deref() == Some("tax_invoice")
        && !payer.vat_registered
    {
        return Err(invalid(
            "VAT_REGISTRATION_REQUIRED",
            "The corrected issuer requires reviewed VAT registration.",
        ));
    }
    let edition = num(&original, "edition")? + 1;
    let original_number = text_of(&original, "document_number")?;
    let changed_json = rebuild_snapshot_json(
        &stored,
        SnapshotRebuild {
            payer_json: &identity_row_json(&payer),
            payee_json: &identity_row_json(&payee),
            issue_date: &prepared.issue_date,
            previous_document_number: &original_number,
            edition,
            reason: &prepared.reason,
            source_json: None,
        },
    );
    let source_json = format!(
        "{{\"documentId\":{},\"originalSha256\":{},\"payerVersion\":{},\"payeeVersion\":{},\"snapshot\":{}}}",
        json_string(document_id),
        json_string(&text_of(&original, "export_sha256")?),
        payer.version,
        payee.version,
        changed_json,
    );
    identity_guards_ok(c, actor, &payer, &payee).await?;
    if !guard_ok(c, FINANCE_GUARD_THAI_DOCUMENT_ACTIVE, &[json!(document_id)]).await? {
        return Err(unavailable());
    }
    let result = ThaiDocumentChangeResult {
        id: id.clone(),
        status: "draft".to_owned(),
        version: 1,
    };
    commit_kind(
        c,
        actor,
        KindCommit {
            kind: CHANGE_INSERT_KIND,
            values: vec![
            json!(id),
            json!(actor.company_id),
            json!(document_id),
            json!(payer.id),
            json!(payee.id),
            json!(prepared.issue_date),
            json!(prepared.reason),
            json!(sha256_hex(&source_json)),
            json!(source_json),
            json!(actor.user_id),
            json!(now),
            json!(now),
            ],
            key: command,
            now,
            operation,
            record_id: &id,
            version: 1,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

fn extend_source_json(
    source: &Value,
    previous_id: &str,
    previous_sha256: &str,
    amendment_id: &str,
    payer_version: i64,
    payee_version: i64,
) -> String {
    let mut out = if source.get("invoiceId").is_some() {
        format!(
            "{{\"invoiceId\":{},\"invoiceVersion\":{},\"lineRevision\":{},\"journalId\":{},\"lineSources\":{},\"rulePackVersion\":{},\"rulePackDigest\":{}",
            value_json(source, "invoiceId"),
            value_json(source, "invoiceVersion"),
            value_json(source, "lineRevision"),
            value_json(source, "journalId"),
            value_json(source, "lineSources"),
            value_json(source, "rulePackVersion"),
            value_json(source, "rulePackDigest"),
        )
    } else {
        format!(
            "{{\"paymentId\":{},\"assessmentId\":{},\"assessmentVersion\":{},\"assessmentFingerprint\":{},\"bankTransactionId\":{},\"journalId\":{},\"allocations\":{},\"lineReceipts\":{},\"rulePackVersion\":{},\"rulePackDigest\":{}",
            value_json(source, "paymentId"),
            value_json(source, "assessmentId"),
            value_json(source, "assessmentVersion"),
            value_json(source, "assessmentFingerprint"),
            value_json(source, "bankTransactionId"),
            value_json(source, "journalId"),
            value_json(source, "allocations"),
            value_json(source, "lineReceipts"),
            value_json(source, "rulePackVersion"),
            value_json(source, "rulePackDigest"),
        )
    };
    out.push_str(&format!(
        ",\"previousDocumentId\":{},\"previousSha256\":{},\"amendmentId\":{},\"payerVersion\":{},\"payeeVersion\":{}}}",
        json_string(previous_id),
        json_string(previous_sha256),
        json_string(amendment_id),
        payer_version,
        payee_version,
    ));
    out
}

pub struct ThaiDocumentDecision<'a> {
    pub command: &'a CommandKey,
    pub change_id: &'a str,
    pub input: &'a ThaiDocumentDecisionInput,
    pub now: i64,
}

/// Decide (approve/reject/cancel) one document amendment.
pub async fn decide_thai_document_change(
    c: &mut PgConnection,
    actor: &ThaiDocumentCommandActor,
    facts: &ThaiDocumentCommandFacts,
    arg: ThaiDocumentDecision<'_>,
    ports: &ThaiDocumentPorts<'_>,
) -> Result<ThaiDocumentDecisionResult, Error> {
    let ThaiDocumentDecision {
        command,
        change_id,
        input,
        now,
    } = arg;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let prepared = validate_thai_decision_input(input).map_err(Error::from)?;
    authorize_tax(
        actor,
        facts,
        if prepared.action == "cancel" {
            "finance.write"
        } else {
            "finance.approve"
        },
    )?;
    let operation = format!("finance.thai-document.change.{}", prepared.action);
    let request_hash = fingerprint(
        actor,
        &operation,
        change_id,
        &decision_input_json(&prepared),
    );
    if let Some(previous) =
        replay::<ThaiDocumentDecisionResult>(c, command, &operation, &request_hash).await?
    {
        return Ok(previous);
    }
    let change_rows = json_rows(
        c,
        RD_THAI_DOCUMENT_CHANGE_ROW,
        &[json!(change_id), json!(actor.company_id)],
    )
    .await?;
    let Some(change) = change_rows.into_iter().next() else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "THAI_DOCUMENT_CHANGE_NOT_FOUND",
            "The document amendment was not found.",
        )
        .into());
    };
    if opt_text(&change, "status").as_deref() != Some("draft")
        || num(&change, "version").ok() != Some(prepared.expected_version)
    {
        return Err(conflict(
            "THAI_DOCUMENT_CHANGE_CHANGED",
            "Refresh the pending document amendment.",
        ));
    }
    let preparer = opt_text(&change, "prepared_by");
    let same = same_person(actor, preparer.as_deref());
    if (prepared.action == "cancel" && !same) || (prepared.action != "cancel" && same) {
        return Err(forbidden(
            "INDEPENDENT_TAX_REVIEW_REQUIRED",
            "Only the preparer may cancel; a different Finance approver must review this amendment.",
        ));
    }
    let document_id = text_of(&change, "document_id")?;
    let Some(original) = document_point(c, actor, &document_id).await? else {
        return Err(conflict(
            "THAI_DOCUMENT_SOURCE_CHANGED",
            "The immutable original document is unavailable.",
        ));
    };
    if !guard_ok(
        c,
        FINANCE_GUARD_THAI_CHANGE_DRAFT_VERSION,
        &[
            json!(change_id),
            json!(actor.company_id),
            json!(prepared.expected_version),
        ],
    )
    .await?
        || !guard_ok(
            c,
            FINANCE_GUARD_THAI_DOCUMENT_ACTIVE,
            &[json!(original.get("id").cloned().unwrap_or(Value::Null))],
        )
        .await?
    {
        return Err(unavailable());
    }
    let stored_source_raw = text_of(&change, "source_snapshot_json")?;
    let source_value: Value =
        serde_json::from_str(&stored_source_raw).map_err(|_| unavailable())?;
    let mut plan: Option<ThaiIssuePlan> = None;
    if prepared.action == "approve" {
        let payment_id = opt_text(&original, "payment_id");
        let invoice_id = opt_text(&original, "invoice_id");
        let source_id = payment_id
            .clone()
            .or_else(|| invoice_id.clone())
            .unwrap_or_default();
        let financial_rows = json_rows(
            c,
            if payment_id.is_some() {
                RD_THAI_PARTY_STATUS_PAYMENT
            } else {
                RD_THAI_PARTY_STATUS_INVOICE
            },
            &[json!(source_id), json!(actor.company_id)],
        )
        .await?;
        let financial = financial_rows.into_iter().next();
        let status_ok = match &financial {
            Some(row) => {
                if payment_id.is_some() {
                    opt_text(row, "status").as_deref() == Some("settled")
                } else {
                    matches!(
                        opt_text(row, "status").as_deref(),
                        Some("posted" | "partially_paid" | "paid")
                    )
                }
            }
            None => false,
        };
        let digest_ok = sha256_hex(&stored_source_raw)
            == text_of(&change, "source_fingerprint").unwrap_or_default()
            && opt_text(&source_value, "originalSha256") == opt_text(&original, "export_sha256");
        if !status_ok || !digest_ok {
            return Err(conflict(
                "THAI_DOCUMENT_SOURCE_CHANGED",
                "The retained document or settled source changed before amendment review.",
            ));
        }
        let party_id = financial
            .as_ref()
            .and_then(|row| opt_text(row, "party_id"))
            .unwrap_or_default();
        let issue_date = text_of(&change, "issue_date")?;
        let payer = reviewed_identity(
            c,
            actor,
            &text_of(&change, "corrected_payer_identity_id")?,
            None,
            &issue_date,
        )
        .await?;
        let payee = reviewed_identity(
            c,
            actor,
            &text_of(&change, "corrected_payee_identity_id")?,
            Some(&party_id),
            &issue_date,
        )
        .await?;
        if payer.version != num_or(&source_value, "payerVersion").unwrap_or(i64::MIN)
            || payee.version != num_or(&source_value, "payeeVersion").unwrap_or(i64::MIN)
        {
            return Err(conflict(
                "THAI_DOCUMENT_IDENTITY_CHANGED",
                "Review a new amendment against the current approved identities.",
            ));
        }
        let financial_guard = if payment_id.is_some() {
            guard_ok(
                c,
                FINANCE_GUARD_THAI_PAYMENT_SETTLED,
                &[json!(source_id), json!(actor.company_id)],
            )
            .await?
        } else {
            guard_ok(
                c,
                FINANCE_GUARD_THAI_INVOICE_POSTED,
                &[json!(source_id), json!(actor.company_id)],
            )
            .await?
        };
        if !financial_guard {
            return Err(unavailable());
        }
        let snap = source_value.get("snapshot").cloned().unwrap_or(Value::Null);
        let extended_source = extend_source_json(
            snap.get("source").unwrap_or(&Value::Null),
            &text_of(&original, "id")?,
            &text_of(&original, "export_sha256")?,
            change_id,
            payer.version,
            payee.version,
        );
        let snapshot = ThaiSnapshot {
            kind: opt_text(&snap, "kind").unwrap_or_default(),
            issue_date: opt_text(&snap, "issueDate").unwrap_or_default(),
            payment_date: opt_text(&snap, "paymentDate"),
            payer,
            payee,
            form_kind: opt_text(&snap, "formKind"),
            income_minor: num_or(&snap, "incomeMinor").unwrap_or(0),
            tax_minor: num_or(&snap, "taxMinor").unwrap_or(0),
            gross_minor: num_or(&snap, "grossMinor").unwrap_or(0),
            items: snap.get("items").map(items_from_value).unwrap_or_default(),
            source_json: extended_source,
            previous_document_number: opt_text(&snap, "previousDocumentNumber"),
            edition: num_or(&snap, "edition").unwrap_or(0),
            reason: opt_text(&snap, "reason").unwrap_or_default(),
        };
        let assessment_id = opt_text(&original, "assessment_id");
        plan = Some(
            prepare_issue(
                c,
                actor,
                ports,
                &snapshot,
                payment_id.as_deref(),
                invoice_id.as_deref(),
                assessment_id.as_deref(),
                Some(&text_of(&original, "id")?),
                command,
                now,
            )
            .await?,
        );
    }
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    if let Some(issued) = &plan {
        let event = thai_doc_event_supersede_statement(
            c,
            &company,
            &stmt_input(vec![
                json!(format!("thai-supersede-{}", command.as_str())),
                json!(text_of(&original, "id")?),
                json!(actor.company_id),
                json!(issued.id),
                json!(prepared.reason),
                json!(actor.user_id),
                json!(command.as_str()),
                json!(now),
            ])?,
        )
        .await
        .map_err(|_| unavailable())?;
        exec_built(c, event).await?;
    }
    let status = match prepared.action.as_str() {
        "approve" => "issued",
        "reject" => "rejected",
        _ => "cancelled",
    };
    let decision = thai_doc_change_decision_statement(
        c,
        &company,
        &stmt_input(vec![
            json!(status),
            json!(plan.as_ref().map(|issued| issued.id.clone())),
            json!(actor.user_id),
            json!(prepared.reason),
            json!(now),
            json!(now),
            json!(change_id),
        ])?,
    )
    .await
    .map_err(|_| unavailable())?;
    exec_built(c, decision).await?;
    let result = ThaiDocumentDecisionResult {
        id: change_id.to_owned(),
        status: status.to_owned(),
        version: prepared.expected_version + 1,
        replacement_document_id: plan.map(|issued| issued.id),
    };
    commit_receipt(
        c,
        actor,
        ReceiptCommit {
            key: command,
            now,
            operation: &operation,
            record_id: change_id,
            version: prepared.expected_version + 1,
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
    fn baht_words_match_retained_examples() {
        assert_eq!(thai_baht_words(0).unwrap(), "ศูนย์บาทถ้วน");
        assert_eq!(thai_baht_words(100).unwrap(), "หนึ่งบาทถ้วน");
        assert_eq!(thai_baht_words(150).unwrap(), "หนึ่งบาทห้าสิบสตางค์");
        assert_eq!(thai_baht_words(2_100_000).unwrap(), "สองหมื่นหนึ่งพันบาทถ้วน");
        assert_eq!(thai_baht_words(100_000_000).unwrap(), "หนึ่งล้านบาทถ้วน");
        assert_eq!(thai_baht_words(101).unwrap(), "หนึ่งบาทหนึ่งสตางค์");
    }

    #[test]
    fn pack_digest_is_stable_hex() {
        let digest = sha256_hex(&thai_tax_pack_json());
        assert_eq!(digest.len(), 64);
        assert!(thai_tax_pack_json().contains(THAI_TAX_PACK_VERSION));
    }

    #[test]
    fn validates_thai_schemas() {
        let issue = ThaiInvoiceIssueInput {
            expected_version: 1,
            payer_identity_id: "payer-1".to_owned(),
            payee_identity_id: "payee-1".to_owned(),
            reason: "  Issued for the September filing period.  ".to_owned(),
        };
        let prepared = validate_thai_issue_input(&issue).unwrap();
        assert_eq!(prepared.reason, "Issued for the September filing period.");
        let mut bad = issue.clone();
        bad.reason = "short".to_owned();
        assert!(validate_thai_issue_input(&bad).is_err());
        let mut bad = issue;
        bad.expected_version = 0;
        assert!(validate_thai_issue_input(&bad).is_err());
    }

    #[test]
    fn millis_decimal_matches_js_number_string() {
        assert_eq!(millis_decimal(2500), "2.5");
        assert_eq!(millis_decimal(1000), "1");
        assert_eq!(millis_decimal(1), "0.001");
        assert_eq!(millis_decimal(1234567), "1234.567");
        assert_eq!(millis_decimal(0), "0");
    }

    #[test]
    fn withholding_amount_rounds_half_up_below_threshold_free() {
        let (rate, tax) = thai_withholding_amount(999_99, "service", 999_99).unwrap();
        assert_eq!(rate, 0);
        assert_eq!(tax, 0);
        let (rate, tax) = thai_withholding_amount(100_000, "service", 100_000).unwrap();
        assert_eq!(rate, 300);
        assert_eq!(tax, 3000);
    }

    #[test]
    fn receipt_values_match_admitted_statement_arity() {
        let values = receipt_values(
            "finance.thai-tax-invoice.issue",
            "invoice-1",
            1,
            "fixture-a",
            123,
            "thai-document-key-0001",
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
            guard_sql("EXISTS(SELECT 1 FROM finance_thai_document_changes WHERE id=? AND company_id=? AND status='draft' AND version=?)"),
            "SELECT (EXISTS(SELECT 1 FROM finance_thai_document_changes WHERE id=$1 AND company_id=$2 AND status='draft' AND version=$3))"
        );
    }
}

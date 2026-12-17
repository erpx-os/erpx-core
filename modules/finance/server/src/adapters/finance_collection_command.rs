//! Native Finance collection-case commands (prepare + revise + decide).
//!
//! Owner successors of the retained TS chain
//! `application/collections.ts` (`prepareCollectionCase` /
//! `reviseCollectionCase` / `decideCollectionCase`) over
//! `adapters/finance-collections.ts` for
//! `POST .../finance/collection-cases`,
//! `POST .../finance/collection-cases/{id}/revise` and
//! `POST .../finance/collection-cases/{id}/approve|cancel|test-deliver`.
//! The reads execute the registered plans
//! `finance_rd_collection_invoice_row`,
//! `finance_rd_collection_existing_stage`,
//! `finance_rd_collection_case_by_id`,
//! `finance_rd_collection_case_child`,
//! `finance_rd_collection_case_delivery` and
//! `finance_rd_company_tool_enabled` (`native_finance_read_sql.rs`)
//! verbatim on the caller's serializable unit; the writes commit
//! through the admitted owner-write kinds
//! `collab_finance_collection_prepare` / `collab_finance_collection_revise`
//! / `collab_finance_collection_decide` /
//! `collab_finance_collection_deliver` with the workflow receipt
//! envelope, exactly like the TS `nativeFinanceCommit` transport.
//! Replay reads `command_receipts` first: prepare/revise recompute
//! the retained fingerprint (SHA-256 of the canonical
//! actor/operation/record/input JSON, in the TS key order) with the
//! stored record id, as the TS `replayCommand` ports do, and decide
//! binds the case id, so a key replayed across the TS/Rust cutover
//! returns the stored result and a mismatched key fails 409
//! `IDEMPOTENCY_CONFLICT`. The retained guard conditions (tool
//! enabled, invoice/party versions, case version, no child, no
//! delivery) are rechecked as the application reads above on the
//! same locked unit. Composition owns the session, permissions, the
//! `finance.receivables` purchase decision and the serializable
//! unit (see [`FinanceCollectionCommandFacts`]); this module
//! rechecks the decided facts and never mints authority.
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::native_finance_read_sql::{
    FINANCE_RD_COMPANY_TOOL_ENABLED, RD_COLLECTION_CASE_BY_ID, RD_COLLECTION_CASE_CHILD,
    RD_COLLECTION_CASE_DELIVERY, RD_COLLECTION_EXISTING_STAGE, RD_COLLECTION_INVOICE_ROW,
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

const PREPARE_KIND: &str = "collab_finance_collection_prepare";
const REVISE_KIND: &str = "collab_finance_collection_revise";
const DECIDE_KIND: &str = "collab_finance_collection_decide";
const DELIVER_KIND: &str = "collab_finance_collection_deliver";
const PREPARE_OPERATION: &str = "finance.collection.prepare";
const REVISE_OPERATION: &str = "finance.collection.revise";
const TOOL: &str = "collections";

/// Exact browser request shape of `collectionCaseSchema`. Unknown keys
/// are ignored (Zod strips them); the service validates lengths and
/// the calendar date.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
pub struct CollectionCaseInput {
    pub invoice_id: String,
    pub expected_version: i64,
    pub as_of: String,
    pub message: Option<String>,
}


/// Exact browser request shape of `reviseCollectionCaseSchema`.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
pub struct CollectionRevisionInput {
    pub expected_version: i64,
    pub as_of: String,
    pub message: Option<String>,
    pub expected_invoice_version: i64,
    pub reason: String,
}


/// Exact browser request shape of `financeReviewSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CollectionDecisionInput {
    pub expected_version: i64,
    pub reason: String,
}

/// Prepare result retained by the TS prepare commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PreparedCollectionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub message: String,
    pub stage: String,
}

/// Revise result retained by the TS revise commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RevisedCollectionResult {
    pub id: String,
    pub root_id: String,
    pub parent_id: String,
    pub revision: i64,
    pub version: i64,
    pub status: String,
    pub message: String,
    pub stage: String,
}

/// Decide result retained by the TS decide/deliver commits.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct DecidedCollectionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub adapter: Option<String>,
}

/// The decided Finance actor (organization ids only; no session or
/// permission is minted here). `authority` and `iam` mirror the TS
/// WorkContext facts the retained fingerprint binds; `person_user_ids`
/// mirrors `iam.personUserIds` for the independent-approver rule.
#[derive(Clone, Debug)]
pub struct FinanceCollectionCommandActor {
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

/// Facts composition already proved: the `finance.write` /
/// `finance.approve` grants and the `finance.receivables` purchase
/// decision (`withFinancePurchasedCommand` in TS) for the command
/// purpose. When package enforcement is disabled the purchase fact
/// is ignored, exactly like the TS boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinanceCollectionCommandFacts {
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// Validated prepare facts: trimmed message pinned when present.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedCollectionCase {
    pub invoice_id: String,
    pub expected_version: i64,
    pub as_of: String,
    pub message: Option<String>,
}

/// Validated revise facts: trimmed message and reason pinned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedCollectionRevision {
    pub expected_version: i64,
    pub as_of: String,
    pub message: Option<String>,
    pub expected_invoice_version: i64,
    pub reason: String,
}

/// Validated decision facts: trimmed reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedCollectionDecision {
    pub expected_version: i64,
    pub reason: String,
}

struct InvoiceRow {
    id: String,
    version: i64,
    status: String,
    outstanding_minor: i64,
    currency: String,
    due_date: String,
    invoice_number: String,
    party_name: String,
    party_version: i64,
}

struct CaseRow {
    root_id: String,
    revision_number: i64,
    version: i64,
    invoice_id: String,
    stage: String,
    status: String,
    as_of_date: String,
    source_hash: String,
    message: String,
    prepared_by: String,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_COLLECTION_COMMAND_UNAVAILABLE",
        "The collection case command is unavailable.",
    )
    .into()
}

fn invalid_decide() -> Error {
    BusinessError::invalid("VALIDATION_FAILED", "Review the collection case decision.").into()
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

fn invoice_not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "COLLECTION_INVOICE_NOT_FOUND",
        "Select an open Company customer invoice.",
    )
    .into()
}

fn case_not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "COLLECTION_CASE_NOT_FOUND",
        "Collection case not found.",
    )
    .into()
}

fn tool_disabled() -> Error {
    conflict(
        "FINANCE_TOOL_DISABLED",
        "Enable this Company tool in Finance setup before preparing new work.",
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

/// Snapshot lock for the tables every collection command reads and
/// writes. Shared mode matches the sibling owner commands; the
/// serializable unit plus this lock retire the TS guard races.
pub async fn lock_finance_collection_command_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_collection_cases,finance_collection_deliveries,finance_invoices,finance_parties,finance_company_tools IN SHARE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
}

/// Renumber plan `?` placeholders to Postgres `$n` (same rewrite as
/// the sibling owner reads; these plans carry no `?` in literals).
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
        && time::Date::parse(
            value,
            &time::macros::format_description!("[year]-[month]-[day]"),
        )
        .is_ok()
        && value.as_bytes().get(4) == Some(&b'-')
        && value.as_bytes().get(7) == Some(&b'-')
}

fn parse_date(value: &str) -> Option<time::Date> {
    valid_date(value).then(|| {
        time::Date::parse(
            value,
            &time::macros::format_description!("[year]-[month]-[day]"),
        )
        .ok()
    })?
}

/// Whole days from `due` to `as_of` (the TS `Math.floor` date diff
/// over two midnight-UTC calendar dates).
fn overdue_days(as_of: &str, due: &str) -> Option<i64> {
    let days = parse_date(as_of)? - parse_date(due)?;
    Some(days.whole_days())
}

/// Aging stage of an overdue invoice (`stage` in the TS domain).
fn stage(days: i64) -> &'static str {
    if days > 90 {
        "over_90"
    } else if days > 60 {
        "61_90"
    } else if days > 30 {
        "31_60"
    } else {
        "1_30"
    }
}

/// `minorToDecimal` at scale 2 (platform-contracts money), the
/// rendering the default collection message binds.
fn minor_to_decimal(value: i64) -> String {
    let absolute = value.unsigned_abs();
    format!(
        "{}{}.{:02}",
        if value < 0 { "-" } else { "" },
        absolute / 100,
        absolute % 100
    )
}

fn trimmed_in_range(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    (min..=max)
        .contains(&utf16_len(trimmed))
        .then(|| trimmed.to_owned())
}

/// Mirror `collectionCaseSchema`: invoice id of at least 1 UTF-16
/// unit, positive expected version, a real calendar date, and an
/// optional trimmed message of 3..=4000 UTF-16 units.
pub fn validate_prepare_input(
    input: &CollectionCaseInput,
) -> Result<PreparedCollectionCase, BusinessError> {
    let message = match &input.message {
        None => None,
        Some(value) => Some(trimmed_in_range(value, 3, 4000).ok_or_else(|| {
            BusinessError::invalid("VALIDATION_FAILED", "Review the collection case details.")
        })?),
    };
    if utf16_len(&input.invoice_id) < 1 || input.expected_version < 1 || !valid_date(&input.as_of) {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the collection case details.",
        ));
    }
    Ok(PreparedCollectionCase {
        invoice_id: input.invoice_id.clone(),
        expected_version: input.expected_version,
        as_of: input.as_of.clone(),
        message,
    })
}

/// Mirror `reviseCollectionCaseSchema`: the prepare fields without
/// the invoice id, plus a positive expected invoice version and a
/// trimmed reason of 3..=2000 UTF-16 units.
pub fn validate_revise_input(
    input: &CollectionRevisionInput,
) -> Result<PreparedCollectionRevision, BusinessError> {
    let message = match &input.message {
        None => None,
        Some(value) => Some(trimmed_in_range(value, 3, 4000).ok_or_else(|| {
            BusinessError::invalid("VALIDATION_FAILED", "Review the collection case revision.")
        })?),
    };
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(|| {
        BusinessError::invalid("VALIDATION_FAILED", "Review the collection case revision.")
    })?;
    if input.expected_version < 1 || input.expected_invoice_version < 1 || !valid_date(&input.as_of)
    {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the collection case revision.",
        ));
    }
    Ok(PreparedCollectionRevision {
        expected_version: input.expected_version,
        as_of: input.as_of.clone(),
        message,
        expected_invoice_version: input.expected_invoice_version,
        reason,
    })
}

/// Mirror `financeReviewSchema`: positive expected version and a
/// trimmed reason of 3..=2000 UTF-16 units.
pub fn validate_decision_input(
    input: &CollectionDecisionInput,
) -> Result<PreparedCollectionDecision, BusinessError> {
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(|| {
        BusinessError::invalid("VALIDATION_FAILED", "Review the collection case decision.")
    })?;
    if input.expected_version < 1 {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the collection case decision.",
        ));
    }
    Ok(PreparedCollectionDecision {
        expected_version: input.expected_version,
        reason,
    })
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// Canonical parsed-input JSON in TS schema key order (the byte
/// shape `JSON.stringify` hashes for replay). An absent optional
/// message omits its key, exactly like the parsed Zod output.
fn optional_message(prepared: &Option<String>) -> String {
    prepared.as_deref().map_or_else(String::new, |value| {
        format!(",\"message\":{}", json_string(value))
    })
}

fn prepare_input_json(prepared: &PreparedCollectionCase) -> String {
    format!(
        "{{\"invoiceId\":{},\"expectedVersion\":{},\"asOf\":{}{}}}",
        json_string(&prepared.invoice_id),
        prepared.expected_version,
        json_string(&prepared.as_of),
        optional_message(&prepared.message),
    )
}

fn revise_input_json(parent_id: &str, prepared: &PreparedCollectionRevision) -> String {
    format!(
        "{{\"parentId\":{},\"expectedVersion\":{},\"asOf\":{}{},\"expectedInvoiceVersion\":{},\"reason\":{}}}",
        json_string(parent_id),
        prepared.expected_version,
        json_string(&prepared.as_of),
        optional_message(&prepared.message),
        prepared.expected_invoice_version,
        json_string(&prepared.reason),
    )
}

fn decision_input_json(decision: &PreparedCollectionDecision) -> String {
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
/// authority omits its key; absent branch/department bind as null,
/// matching the landed sales fingerprint convention.
fn fingerprint(
    actor: &FinanceCollectionCommandActor,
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

/// Receipt authority object (TS envelope): role, assignment, iam,
/// the authority facts, then the Company scope (scope keys win
/// collisions).
fn authority_value(actor: &FinanceCollectionCommandActor) -> Value {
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

fn authorize_purchase(facts: &FinanceCollectionCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    Ok(())
}

fn authorize_write(facts: &FinanceCollectionCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    Ok(())
}

fn authorize_decide(
    facts: &FinanceCollectionCommandFacts,
    needs_approve: bool,
) -> Result<(), Error> {
    authorize_purchase(facts)?;
    // The TS application binds exactly one grant per action:
    // `finance.approve` for approve, `finance.write` otherwise.
    let granted = if needs_approve {
        facts.has_approve_permission
    } else {
        facts.has_write_permission
    };
    if !granted {
        return Err(permission_required());
    }
    Ok(())
}

/// TS `samePerson`: the preparer, or any linked person user id.
fn same_person(actor: &FinanceCollectionCommandActor, prepared_by: &str) -> bool {
    actor.user_id == prepared_by
        || actor
            .person_user_ids
            .iter()
            .any(|linked| linked == prepared_by)
}

fn actor_coherent(actor: &FinanceCollectionCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

/// Retained source hash: SHA-256 of the canonical invoice snapshot
/// JSON (`{version, amount, status, partyVersion}` in TS key order).
fn source_hash(invoice: &InvoiceRow) -> String {
    sha256_hex(&format!(
        "{{\"version\":{},\"amount\":{},\"status\":{},\"partyVersion\":{}}}",
        invoice.version,
        invoice.outstanding_minor,
        json_string(&invoice.status),
        invoice.party_version,
    ))
}

/// Default collection message when the caller supplies none (the TS
/// template over the invoice row).
fn default_message(invoice: &InvoiceRow, days: i64) -> String {
    format!(
        "{}: invoice {}, {} {}, was due {} ({} days overdue). Please check payment status and contact us to arrange settlement.",
        invoice.party_name,
        invoice.invoice_number,
        invoice.currency,
        minor_to_decimal(invoice.outstanding_minor),
        invoice.due_date,
        days,
    )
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

/// Prepare/revise replay (TS `replay` port): a stored receipt is
/// verified with its own record id; a miss returns `None` and the
/// caller mints the fresh record id.
async fn replay_stored(
    c: &mut PgConnection,
    actor: &FinanceCollectionCommandActor,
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

/// Decide replay (TS `reviewReplay` port): the fingerprint always
/// binds the case id the caller is deciding.
async fn replay_decide(
    c: &mut PgConnection,
    actor: &FinanceCollectionCommandActor,
    command: &CommandKey,
    operation: &str,
    case_id: &str,
    input_json: &str,
) -> Result<Option<String>, Error> {
    let Some(receipt) = read_receipt(c, command).await? else {
        return Ok(None);
    };
    let expected = fingerprint(actor, operation, case_id, input_json);
    if receipt.operation != operation || receipt.request_hash != expected {
        return Err(idempotency_conflict());
    }
    Ok(Some(receipt.result_json))
}

async fn plan_sql(kind: &str, binds: usize) -> Result<String, Error> {
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds {
        return Err(unavailable());
    }
    Ok(postgres_sql(plan.sql))
}

/// Current open receivable row (`finance_rd_collection_invoice_row`)
/// scoped to the Company; `None` is the TS 404 source miss.
async fn read_invoice(
    c: &mut PgConnection,
    id: &str,
    company: &str,
) -> Result<Option<InvoiceRow>, Error> {
    let sql = plan_sql(RD_COLLECTION_INVOICE_ROW, 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(InvoiceRow {
            id: row.try_get("id")?,
            version: row.try_get("version")?,
            status: row.try_get("status")?,
            outstanding_minor: row.try_get("outstanding_minor")?,
            currency: row.try_get("currency")?,
            due_date: row.try_get("due_date")?,
            invoice_number: row.try_get("invoice_number")?,
            party_name: row.try_get("party_name")?,
            party_version: row.try_get("party_version")?,
        })
    })
    .transpose()
}

/// Duplicate-stage probe (`finance_rd_collection_existing_stage`).
async fn read_existing_stage(
    c: &mut PgConnection,
    company: &str,
    invoice: &InvoiceRow,
    age_stage: &str,
) -> Result<bool, Error> {
    let sql = plan_sql(RD_COLLECTION_EXISTING_STAGE, 4).await?;
    let exists = sqlx::query_scalar::<_, Option<i32>>(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(&invoice.id)
        .bind(invoice.version)
        .bind(age_stage)
        .fetch_optional(&mut *c)
        .await?;
    Ok(exists.is_some())
}

/// Case row (`finance_rd_collection_case_by_id`) scoped to the
/// Company; `None` is the TS 404 case miss.
async fn read_case(
    c: &mut PgConnection,
    id: &str,
    company: &str,
) -> Result<Option<CaseRow>, Error> {
    let sql = plan_sql(RD_COLLECTION_CASE_BY_ID, 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(CaseRow {
            root_id: row.try_get("root_id")?,
            revision_number: row.try_get("revision_number")?,
            version: row.try_get("version")?,
            invoice_id: row.try_get("invoice_id")?,
            stage: row.try_get("stage")?,
            status: row.try_get("status")?,
            as_of_date: row.try_get("as_of_date")?,
            source_hash: row.try_get("source_hash")?,
            message: row.try_get("message")?,
            prepared_by: row.try_get("prepared_by")?,
        })
    })
    .transpose()
}

/// Child-exists probe (`finance_rd_collection_case_child`).
async fn read_has_child(c: &mut PgConnection, parent_id: &str) -> Result<bool, Error> {
    let sql = plan_sql(RD_COLLECTION_CASE_CHILD, 1).await?;
    let exists = sqlx::query_scalar::<_, Option<i32>>(sqlx::AssertSqlSafe(sql))
        .bind(parent_id)
        .fetch_optional(&mut *c)
        .await?;
    Ok(exists.is_some())
}

/// Delivery-exists probe (`finance_rd_collection_case_delivery`).
async fn read_has_delivery(c: &mut PgConnection, root_id: &str) -> Result<bool, Error> {
    let sql = plan_sql(RD_COLLECTION_CASE_DELIVERY, 1).await?;
    let exists = sqlx::query_scalar::<_, Option<i32>>(sqlx::AssertSqlSafe(sql))
        .bind(root_id)
        .fetch_optional(&mut *c)
        .await?;
    Ok(exists.is_some())
}

/// Collections tool-enable read (`finance_rd_company_tool_enabled`).
async fn read_tool_enabled(c: &mut PgConnection, company: &str) -> Result<bool, Error> {
    let sql = plan_sql(FINANCE_RD_COMPANY_TOOL_ENABLED, 2).await?;
    let exists = sqlx::query_scalar::<_, Option<i32>>(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(TOOL)
        .fetch_optional(&mut *c)
        .await?;
    Ok(exists.is_some())
}

async fn require_tool(c: &mut PgConnection, company: &str) -> Result<(), Error> {
    if !read_tool_enabled(c, company).await? {
        return Err(tool_disabled());
    }
    Ok(())
}

async fn fresh_id(c: &mut PgConnection) -> Result<String, Error> {
    let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
        .fetch_one(&mut *c)
        .await?;
    Ok(id)
}

struct Commit<'a, T> {
    actor: &'a FinanceCollectionCommandActor,
    kind: &'a str,
    values: Vec<Value>,
    key: &'a CommandKey,
    now: i64,
    operation: &'a str,
    record_id: &'a str,
    request_hash: &'a str,
    expected_rows: u64,
    result: &'a T,
}

/// Commit one admitted owner write with its workflow receipt
/// envelope on the caller's unit. `expected_rows` is the retained
/// statement count of the kind (revise and deliver write two rows).
async fn commit<T>(
    c: &mut PgConnection,
    req: Commit<'_, T>,
) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let Commit {
        actor, kind, values, key, now, operation, record_id, request_hash, expected_rows, result,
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
    if outcome.rows != expected_rows || outcome.result.as_ref() != Some(&expected) {
        return Err(unavailable());
    }
    Ok(result.clone())
}

struct PrepareValues<'a> {
    prepared: &'a PreparedCollectionCase,
    invoice: &'a InvoiceRow,
    age_stage: &'a str,
    message: &'a str,
    hash: &'a str,
    actor: &'a FinanceCollectionCommandActor,
    id: &'a str,
    now: i64,
}

/// Positional binds of `collab_finance_collection_prepare`, in the
/// retained TS order.
fn prepare_values(req: PrepareValues<'_>) -> Vec<Value> {
    let PrepareValues {
        prepared, invoice, age_stage, message, hash, actor, id, now,
    } = req;
    vec![
        json!(id),
        json!(actor.company_id),
        json!(invoice.id),
        json!(invoice.version),
        json!(prepared.as_of),
        json!(age_stage),
        json!(invoice.outstanding_minor),
        json!(invoice.currency),
        json!(message),
        json!(hash),
        json!(actor.user_id),
        json!(now),
        json!(id),
    ]
}

struct ReviseValues<'a> {
    prepared: &'a PreparedCollectionRevision,
    parent: &'a CaseRow,
    parent_id: &'a str,
    invoice: &'a InvoiceRow,
    message: &'a str,
    hash: &'a str,
    actor: &'a FinanceCollectionCommandActor,
    id: &'a str,
    now: i64,
}

/// Positional binds of `collab_finance_collection_revise`, in the
/// retained TS order (supersede parent, then insert the revision).
fn revise_values(req: ReviseValues<'_>) -> Vec<Value> {
    let ReviseValues {
        prepared, parent, parent_id, invoice, message, hash, actor, id, now,
    } = req;
    vec![
        json!(parent_id),
        json!(id),
        json!(actor.company_id),
        json!(invoice.id),
        json!(invoice.version),
        json!(prepared.as_of),
        json!(parent.stage),
        json!(invoice.outstanding_minor),
        json!(invoice.currency),
        json!(message),
        json!(hash),
        json!(actor.user_id),
        json!(now),
        json!(parent.root_id),
        json!(parent.revision_number + 1),
        json!(parent_id),
        json!(parent.version + 1),
        json!(prepared.reason),
    ]
}

/// Positional binds of `collab_finance_collection_decide`, in the
/// retained TS order.
fn decide_values(
    status: &str,
    decision: &PreparedCollectionDecision,
    actor: &FinanceCollectionCommandActor,
    id: &str,
    now: i64,
) -> Vec<Value> {
    vec![
        json!(status),
        json!(status),
        json!(actor.user_id),
        json!(status),
        json!(decision.reason),
        json!(status),
        json!(now),
        json!(id),
    ]
}

/// Positional binds of `collab_finance_collection_deliver`, in the
/// retained TS order (record the test delivery, then decide).
fn deliver_values(
    status: &str,
    decision: &PreparedCollectionDecision,
    payload_hash: &str,
    actor: &FinanceCollectionCommandActor,
    id: &str,
    now: i64,
) -> Vec<Value> {
    vec![
        json!(id),
        json!(actor.company_id),
        json!(actor.user_id),
        json!(payload_hash),
        json!(now),
        json!(status),
        json!(status),
        json!(actor.user_id),
        json!(status),
        json!(decision.reason),
        json!(status),
        json!(now),
        json!(id),
    ]
}

/// Prepare a collection-case draft for an overdue receivable on the
/// caller's open serializable transaction (lock the sources first
/// with [`lock_finance_collection_command_sources`]). Retained
/// order: purchase + write permission, schema validation, replay,
/// tool enabled, current invoice row, invoice version, overdue
/// aging, duplicate-stage probe, then the prepare commit.
pub async fn prepare_collection_case(
    c: &mut PgConnection,
    actor: &FinanceCollectionCommandActor,
    facts: &FinanceCollectionCommandFacts,
    command: &CommandKey,
    input: &CollectionCaseInput,
    now: i64,
) -> Result<PreparedCollectionResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    let prepared = validate_prepare_input(input).map_err(Error::from)?;
    let input_json = prepare_input_json(&prepared);
    if let Some(raw) = replay_stored(c, actor, command, PREPARE_OPERATION, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    require_tool(c, &actor.company_id).await?;
    let Some(invoice) = read_invoice(c, &prepared.invoice_id, &actor.company_id).await? else {
        return Err(invoice_not_found());
    };
    if invoice.version != prepared.expected_version {
        return Err(conflict(
            "STALE_VERSION",
            "Reload the customer obligation before preparing a collection case.",
        ));
    }
    let days = overdue_days(&prepared.as_of, &invoice.due_date).ok_or_else(unavailable)?;
    if days <= 0 {
        return Err(BusinessError::invalid(
            "INVOICE_NOT_OVERDUE",
            "Collection cases require an overdue invoice.",
        )
        .into());
    }
    let age_stage = stage(days);
    if read_existing_stage(c, &actor.company_id, &invoice, age_stage).await? {
        return Err(conflict(
            "COLLECTION_CASE_ALREADY_PREPARED",
            "Open the existing collection case and revise its unsent message.",
        ));
    }
    let message = prepared
        .message
        .clone()
        .unwrap_or_else(|| default_message(&invoice, days));
    let hash = source_hash(&invoice);
    let id = fresh_id(c).await?;
    let request_hash = fingerprint(actor, PREPARE_OPERATION, &id, &input_json);
    let result = PreparedCollectionResult {
        id: id.clone(),
        status: "draft".to_owned(),
        version: 1,
        message: message.clone(),
        stage: age_stage.to_owned(),
    };
    commit(
        c,
        Commit {
            actor,
            kind: PREPARE_KIND,
            values: prepare_values(PrepareValues {
                prepared: &prepared,
                invoice: &invoice,
                age_stage,
                message: &message,
                hash: &hash,
                actor,
                id: &id,
                now,
            }),
            key: command,
            now,
            operation: PREPARE_OPERATION,
            record_id: &id,
            request_hash: &request_hash,
            expected_rows: 1,
            result: &result,
        },
    )
    .await
}

/// Revise an unsent collection case (supersede the parent, insert
/// the next revision) on the caller's open serializable
/// transaction. Retained order: purchase + write permission,
/// schema validation, replay, parent row, tool enabled, edition
/// checks (version, status, no child), no-delivery check, current
/// invoice row, invoice version, original-stage checks, then the
/// revise commit.
pub async fn revise_collection_case(
    c: &mut PgConnection,
    actor: &FinanceCollectionCommandActor,
    facts: &FinanceCollectionCommandFacts,
    command: &CommandKey,
    parent_id: &str,
    input: &CollectionRevisionInput,
    now: i64,
) -> Result<RevisedCollectionResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    let prepared = validate_revise_input(input).map_err(Error::from)?;
    let input_json = revise_input_json(parent_id, &prepared);
    if let Some(raw) = replay_stored(c, actor, command, REVISE_OPERATION, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let Some(parent) = read_case(c, parent_id, &actor.company_id).await? else {
        return Err(case_not_found());
    };
    require_tool(c, &actor.company_id).await?;
    if parent.version != prepared.expected_version
        || !matches!(parent.status.as_str(), "draft" | "approved" | "cancelled")
        || read_has_child(c, parent_id).await?
    {
        return Err(conflict(
            "COLLECTION_EDITION_CHANGED",
            "Open the current unsent collection edition before revising it.",
        ));
    }
    if read_has_delivery(c, &parent.root_id).await? {
        return Err(conflict(
            "COLLECTION_ALREADY_DELIVERED",
            "Delivered text is retained. A later invoice version or aging stage requires its own reviewed case.",
        ));
    }
    let Some(invoice) = read_invoice(c, &parent.invoice_id, &actor.company_id).await? else {
        return Err(invoice_not_found());
    };
    if invoice.version != prepared.expected_invoice_version {
        return Err(conflict(
            "STALE_VERSION",
            "Reload the current customer obligation before revising its message.",
        ));
    }
    let days = overdue_days(&prepared.as_of, &invoice.due_date).ok_or_else(unavailable)?;
    if prepared.as_of < parent.as_of_date || days <= 0 || stage(days) != parent.stage {
        return Err(BusinessError::invalid(
            "COLLECTION_STAGE_CHANGED",
            "Use the original aging stage and a current date, or prepare the next stage as a new case.",
        )
        .into());
    }
    let message = prepared
        .message
        .clone()
        .unwrap_or_else(|| default_message(&invoice, days));
    let hash = source_hash(&invoice);
    let id = fresh_id(c).await?;
    let request_hash = fingerprint(actor, REVISE_OPERATION, &id, &input_json);
    let result = RevisedCollectionResult {
        id: id.clone(),
        root_id: parent.root_id.clone(),
        parent_id: parent_id.to_owned(),
        revision: parent.revision_number + 1,
        version: 1,
        status: "draft".to_owned(),
        message: message.clone(),
        stage: parent.stage.clone(),
    };
    commit(
        c,
        Commit {
            actor,
            kind: REVISE_KIND,
            values: revise_values(ReviseValues {
                prepared: &prepared,
                parent: &parent,
                parent_id,
                invoice: &invoice,
                message: &message,
                hash: &hash,
                actor,
                id: &id,
                now,
            }),
            key: command,
            now,
            operation: REVISE_OPERATION,
            record_id: &id,
            request_hash: &request_hash,
            expected_rows: 2,
            result: &result,
        },
    )
    .await
}

pub struct DecideCollection<'a> {
    pub actor: &'a FinanceCollectionCommandActor,
    pub facts: &'a FinanceCollectionCommandFacts,
    pub command: &'a CommandKey,
    pub case_id: &'a str,
    pub action: &'a str,
    pub input: &'a CollectionDecisionInput,
    pub now: i64,
}

/// Decide a collection case (`approve` / `cancel` / `test-deliver`)
/// on the caller's open serializable transaction. Retained order:
/// purchase + write/approve permissions by action, schema
/// validation, replay, Company-scoped case row, expected version
/// and status, independent approver (approve only), current
/// invoice evidence (non-cancel), then the decide or deliver
/// commit.
pub async fn decide_collection_case(
    c: &mut PgConnection,
    req: DecideCollection<'_>,
) -> Result<DecidedCollectionResult, Error> {
    let DecideCollection {
        actor, facts, command, case_id, action, input, now,
    } = req;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let (status, operation, needs_approve) = match action {
        "approve" => ("approved", "finance.collection.approve", true),
        "cancel" => ("cancelled", "finance.collection.cancel", false),
        "test-deliver" => ("test_delivered", "finance.collection.test-deliver", false),
        _ => return Err(invalid_decide()),
    };
    authorize_decide(facts, needs_approve)?;
    let decision = validate_decision_input(input).map_err(Error::from)?;
    let input_json = decision_input_json(&decision);
    if let Some(raw) = replay_decide(c, actor, command, operation, case_id, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let Some(row) = read_case(c, case_id, &actor.company_id).await? else {
        return Err(case_not_found());
    };
    if row.version != decision.expected_version
        || matches!(
            row.status.as_str(),
            "cancelled" | "superseded" | "test_delivered"
        )
        || (action == "approve" && row.status != "draft")
        || (action == "test-deliver" && row.status != "approved")
    {
        return Err(conflict(
            "STALE_VERSION",
            "Reload the collection case before continuing.",
        ));
    }
    if action == "approve" && same_person(actor, &row.prepared_by) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "SELF_REVIEW_FORBIDDEN",
            "Another person must approve this customer message.",
        )
        .into());
    }
    if action != "cancel" {
        let Some(invoice) = read_invoice(c, &row.invoice_id, &actor.company_id).await? else {
            return Err(invoice_not_found());
        };
        if source_hash(&invoice) != row.source_hash {
            return Err(conflict(
                "STALE_COLLECTION_EVIDENCE",
                "The customer or amount changed. Prepare a fresh collection case.",
            ));
        }
    }
    let result = DecidedCollectionResult {
        id: case_id.to_owned(),
        status: status.to_owned(),
        version: decision.expected_version + 1,
        adapter: (action == "test-deliver").then(|| "test".to_owned()),
    };
    let request_hash = fingerprint(actor, operation, case_id, &input_json);
    if action == "test-deliver" {
        let payload_hash = sha256_hex(&row.message);
        commit(
            c,
            Commit {
                actor,
                kind: DELIVER_KIND,
                values: deliver_values(status, &decision, &payload_hash, actor, case_id, now),
                key: command,
                now,
                operation,
                record_id: case_id,
                request_hash: &request_hash,
                expected_rows: 2,
                result: &result,
            },
        )
        .await
    } else {
        commit(
            c,
            Commit {
                actor,
                kind: DECIDE_KIND,
                values: decide_values(status, &decision, actor, case_id, now),
                key: command,
                now,
                operation,
                record_id: case_id,
                request_hash: &request_hash,
                expected_rows: 1,
                result: &result,
            },
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_prepare() -> CollectionCaseInput {
        CollectionCaseInput {
            invoice_id: "invoice-1".to_owned(),
            expected_version: 3,
            as_of: "2026-02-15".to_owned(),
            message: Some("  Please settle invoice INV-1 soon.  ".to_owned()),
        }
    }

    fn valid_revise() -> CollectionRevisionInput {
        CollectionRevisionInput {
            expected_version: 2,
            as_of: "2026-02-20".to_owned(),
            message: None,
            expected_invoice_version: 4,
            reason: "  Updated wording after a call.  ".to_owned(),
        }
    }

    fn actor() -> FinanceCollectionCommandActor {
        FinanceCollectionCommandActor {
            user_id: "user-1".to_owned(),
            assignment_id: "assignment-1".to_owned(),
            role: "collector".to_owned(),
            authority: None,
            iam: None,
            company_id: "company-1".to_owned(),
            branch_id: None,
            department_id: None,
            person_user_ids: Vec::new(),
        }
    }

    fn invoice() -> InvoiceRow {
        InvoiceRow {
            id: "invoice-1".to_owned(),
            version: 3,
            status: "posted".to_owned(),
            outstanding_minor: 125_050,
            currency: "THB".to_owned(),
            due_date: "2026-01-01".to_owned(),
            invoice_number: "INV-1".to_owned(),
            party_name: "Acme Co".to_owned(),
            party_version: 2,
        }
    }

    fn code(error: &Error) -> (&str, Option<FailureKind>) {
        match error {
            Error::Business(error) => (&error.code, Some(error.kind)),
            Error::Persistence(error) => (error.code, None),
        }
    }

    #[test]
    fn prepare_validation_mirrors_the_zod_schema() {
        let prepared = validate_prepare_input(&valid_prepare()).unwrap();
        assert_eq!(
            prepared.message.as_deref(),
            Some("Please settle invoice INV-1 soon.")
        );
        let reject = |mutate: &dyn Fn(&mut CollectionCaseInput)| {
            let mut input = valid_prepare();
            mutate(&mut input);
            let error = validate_prepare_input(&input).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        };
        reject(&|input| input.invoice_id = String::new());
        reject(&|input| input.expected_version = 0);
        reject(&|input| input.expected_version = -1);
        reject(&|input| input.as_of = "2026-02-30".to_owned());
        reject(&|input| input.as_of = "15/02/2026".to_owned());
        reject(&|input| input.message = Some("ab".to_owned()));
        reject(&|input| input.message = Some("   ".to_owned()));
        reject(&|input| input.message = Some("x".repeat(4001)));
        // UTF-16 units: 2001 astral characters measure 4002 units.
        reject(&|input| input.message = Some("\u{1f600}".repeat(2001)));
        assert!(
            validate_prepare_input(&CollectionCaseInput {
                message: None,
                ..valid_prepare()
            })
            .is_ok()
        );
    }

    #[test]
    fn revise_and_decision_validation_mirror_the_zod_schemas() {
        let prepared = validate_revise_input(&valid_revise()).unwrap();
        assert_eq!(prepared.reason, "Updated wording after a call.");
        let reject_revise = |mutate: &dyn Fn(&mut CollectionRevisionInput)| {
            let mut input = valid_revise();
            mutate(&mut input);
            assert_eq!(
                validate_revise_input(&input).unwrap_err().code,
                "VALIDATION_FAILED"
            );
        };
        reject_revise(&|input| input.expected_version = 0);
        reject_revise(&|input| input.expected_invoice_version = 0);
        reject_revise(&|input| input.as_of = "2026-13-01".to_owned());
        reject_revise(&|input| input.reason = "no".to_owned());
        reject_revise(&|input| input.reason = "x".repeat(2001));
        reject_revise(&|input| input.message = Some("ab".to_owned()));

        let decision = validate_decision_input(&CollectionDecisionInput {
            expected_version: 1,
            reason: "  Reviewed the customer message.  ".to_owned(),
        })
        .unwrap();
        assert_eq!(decision.reason, "Reviewed the customer message.");
        for bad in [
            CollectionDecisionInput {
                expected_version: 0,
                reason: "Reviewed the customer message.".to_owned(),
            },
            CollectionDecisionInput {
                expected_version: 1,
                reason: "short".to_owned(),
            },
        ] {
            assert_eq!(
                validate_decision_input(&bad).unwrap_err().code,
                "VALIDATION_FAILED"
            );
        }
    }

    #[test]
    fn canonical_input_json_uses_ts_schema_order() {
        let prepared = validate_prepare_input(&valid_prepare()).unwrap();
        assert_eq!(
            prepare_input_json(&prepared),
            r#"{"invoiceId":"invoice-1","expectedVersion":3,"asOf":"2026-02-15","message":"Please settle invoice INV-1 soon."}"#
        );
        let silent = validate_prepare_input(&CollectionCaseInput {
            message: None,
            ..valid_prepare()
        })
        .unwrap();
        assert_eq!(
            prepare_input_json(&silent),
            r#"{"invoiceId":"invoice-1","expectedVersion":3,"asOf":"2026-02-15"}"#
        );
        let revision = validate_revise_input(&valid_revise()).unwrap();
        assert_eq!(
            revise_input_json("case-1", &revision),
            r#"{"parentId":"case-1","expectedVersion":2,"asOf":"2026-02-20","expectedInvoiceVersion":4,"reason":"Updated wording after a call."}"#
        );
        assert_eq!(
            decision_input_json(&PreparedCollectionDecision {
                expected_version: 2,
                reason: "Approved for delivery.".to_owned(),
            }),
            r#"{"expectedVersion":2,"reason":"Approved for delivery."}"#
        );
    }

    #[test]
    fn stages_days_money_and_default_message_match_ts() {
        assert_eq!(stage(1), "1_30");
        assert_eq!(stage(30), "1_30");
        assert_eq!(stage(31), "31_60");
        assert_eq!(stage(60), "31_60");
        assert_eq!(stage(61), "61_90");
        assert_eq!(stage(90), "61_90");
        assert_eq!(stage(91), "over_90");
        assert_eq!(overdue_days("2026-02-15", "2026-01-01"), Some(45));
        assert_eq!(overdue_days("2026-01-01", "2026-02-15"), Some(-45));
        assert_eq!(overdue_days("2026-02-30", "2026-01-01"), None);
        assert_eq!(minor_to_decimal(0), "0.00");
        assert_eq!(minor_to_decimal(5), "0.05");
        assert_eq!(minor_to_decimal(125_050), "1250.50");
        assert_eq!(minor_to_decimal(-250), "-2.50");
        assert_eq!(
            default_message(&invoice(), 45),
            "Acme Co: invoice INV-1, THB 1250.50, was due 2026-01-01 (45 days overdue). Please check payment status and contact us to arrange settlement."
        );
        // Source hash binds the TS snapshot key order exactly.
        assert_eq!(
            source_hash(&invoice()),
            sha256_hex(r#"{"version":3,"amount":125050,"status":"posted","partyVersion":2}"#)
        );
    }

    #[test]
    fn fingerprint_pins_the_ts_canonical_shape() {
        let input_json = r#"{"expectedVersion":1,"reason":"Approved."}"#;
        let expected = sha256_hex(&format!(
            "{{\"actor\":\"user-1\",\"assignment\":\"assignment-1\",\"role\":\"collector\",\"company\":\"company-1\",\"branch\":null,\"department\":null,\"operation\":\"finance.collection.approve\",\"recordId\":\"case-1\",\"input\":{input_json}}}"
        ));
        assert_eq!(
            fingerprint(&actor(), "finance.collection.approve", "case-1", input_json),
            expected
        );
        let mut with_authority = actor();
        with_authority.authority = Some(json!({"revision":3,"assignmentVersion":2}));
        let hashed = fingerprint(
            &with_authority,
            "finance.collection.approve",
            "case-1",
            input_json,
        );
        let expected = sha256_hex(
            r#"{"actor":"user-1","assignment":"assignment-1","role":"collector","authority":{"assignmentVersion":2,"revision":3},"company":"company-1","branch":null,"department":null,"operation":"finance.collection.approve","recordId":"case-1","input":{"expectedVersion":1,"reason":"Approved."}}"#,
        );
        assert_eq!(hashed, expected);
    }

    #[test]
    fn retained_errors_pin_codes_kinds_and_messages() {
        let cases: Vec<(Error, FailureKind, &str, &str)> = vec![
            (
                invoice_not_found(),
                FailureKind::NotFound,
                "COLLECTION_INVOICE_NOT_FOUND",
                "Select an open Company customer invoice.",
            ),
            (
                case_not_found(),
                FailureKind::NotFound,
                "COLLECTION_CASE_NOT_FOUND",
                "Collection case not found.",
            ),
            (
                tool_disabled(),
                FailureKind::Conflict,
                "FINANCE_TOOL_DISABLED",
                "Enable this Company tool in Finance setup before preparing new work.",
            ),
            (
                permission_required(),
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
                "Your selected role does not grant this permission.",
            ),
            (
                package_required(),
                FailureKind::Forbidden,
                "PACKAGE_REQUIRED",
                "An accounting product or included foundation is required.",
            ),
            (
                idempotency_conflict(),
                FailureKind::Conflict,
                "IDEMPOTENCY_CONFLICT",
                "This command key belongs to a different request.",
            ),
        ];
        for (error, kind, error_code, message) in cases {
            match &error {
                Error::Business(business) => {
                    assert_eq!(business.kind, kind);
                    assert_eq!(business.code, error_code);
                    assert_eq!(business.message, message);
                }
                Error::Persistence(_) => panic!("{error_code} must stay a business error"),
            }
        }
        assert_eq!(
            code(&unavailable()).0,
            "FINANCE_COLLECTION_COMMAND_UNAVAILABLE"
        );
        assert_eq!(code(&invalid_decide()).0, "VALIDATION_FAILED");
    }

    #[test]
    fn authorize_checks_purchase_then_permissions() {
        let none = FinanceCollectionCommandFacts::default();
        assert_eq!(
            code(&authorize_write(&none).unwrap_err()).0,
            "PACKAGE_REQUIRED"
        );
        let purchased = FinanceCollectionCommandFacts {
            purchased: true,
            ..Default::default()
        };
        assert_eq!(
            code(&authorize_write(&purchased).unwrap_err()).0,
            "PERMISSION_REQUIRED"
        );
        let write_only = FinanceCollectionCommandFacts {
            has_write_permission: true,
            purchased: true,
            ..Default::default()
        };
        assert!(authorize_write(&write_only).is_ok());
        assert!(authorize_decide(&write_only, false).is_ok());
        // Approve binds only the approve grant (TS positions), so a
        // write-only actor fails approve but an approve-only actor
        // passes it while still failing cancel/test-deliver.
        assert_eq!(
            code(&authorize_decide(&write_only, true).unwrap_err()).0,
            "PERMISSION_REQUIRED"
        );
        let approve_only = FinanceCollectionCommandFacts {
            has_approve_permission: true,
            purchased: true,
            ..Default::default()
        };
        assert!(authorize_decide(&approve_only, true).is_ok());
        assert_eq!(
            code(&authorize_decide(&approve_only, false).unwrap_err()).0,
            "PERMISSION_REQUIRED"
        );
        let disabled = FinanceCollectionCommandFacts {
            enforcement_disabled: true,
            has_write_permission: true,
            ..Default::default()
        };
        assert!(authorize_write(&disabled).is_ok());
    }

    #[test]
    fn same_person_covers_linked_person_ids() {
        let mut linked = actor();
        linked.person_user_ids = vec!["person-user-9".to_owned()];
        assert!(same_person(&linked, "user-1"));
        assert!(same_person(&linked, "person-user-9"));
        assert!(!same_person(&linked, "user-2"));
    }

    #[test]
    fn commit_values_match_the_collab_binds() {
        let prepared = validate_prepare_input(&valid_prepare()).unwrap();
        let created = prepare_values(PrepareValues {
            prepared: &prepared,
            invoice: &invoice(),
            age_stage: "31_60",
            message: "Please settle invoice INV-1 soon.",
            hash: "hash-1",
            actor: &actor(),
            id: "case-9",
            now: 42,
        });
        assert_eq!(created.len(), 13);
        assert_eq!(created[0], json!("case-9"));
        assert_eq!(created[3], json!(3));
        assert_eq!(created[5], json!("31_60"));
        assert_eq!(created[12], json!("case-9"));

        let parent = CaseRow {
            root_id: "root-1".to_owned(),
            revision_number: 2,
            version: 5,
            invoice_id: "invoice-1".to_owned(),
            stage: "31_60".to_owned(),
            status: "draft".to_owned(),
            as_of_date: "2026-02-10".to_owned(),
            source_hash: "hash-1".to_owned(),
            message: "old".to_owned(),
            prepared_by: "user-1".to_owned(),
        };
        let revision = validate_revise_input(&valid_revise()).unwrap();
        let revised = revise_values(ReviseValues {
            prepared: &revision,
            parent: &parent,
            parent_id: "case-1",
            invoice: &invoice(),
            message: "new message",
            hash: "hash-2",
            actor: &actor(),
            id: "case-2",
            now: 43,
        });
        assert_eq!(revised.len(), 18);
        assert_eq!(revised[0], json!("case-1"));
        assert_eq!(revised[13], json!("root-1"));
        assert_eq!(revised[14], json!(3));
        assert_eq!(revised[16], json!(6));
        assert_eq!(revised[17], json!("Updated wording after a call."));

        let decision = PreparedCollectionDecision {
            expected_version: 2,
            reason: "Approved for delivery.".to_owned(),
        };
        assert_eq!(
            decide_values("approved", &decision, &actor(), "case-1", 44),
            vec![
                json!("approved"),
                json!("approved"),
                json!("user-1"),
                json!("approved"),
                json!("Approved for delivery."),
                json!("approved"),
                json!(44),
                json!("case-1"),
            ]
        );
        let delivered = deliver_values(
            "test_delivered",
            &decision,
            "payload-hash",
            &actor(),
            "case-1",
            45,
        );
        assert_eq!(delivered.len(), 13);
        assert_eq!(delivered[3], json!("payload-hash"));
        assert_eq!(delivered[12], json!("case-1"));
    }

    #[test]
    fn read_plans_resolve_with_registered_bind_counts() {
        for (kind, binds) in [
            (RD_COLLECTION_INVOICE_ROW, 2),
            (RD_COLLECTION_EXISTING_STAGE, 4),
            (RD_COLLECTION_CASE_BY_ID, 2),
            (RD_COLLECTION_CASE_CHILD, 1),
            (RD_COLLECTION_CASE_DELIVERY, 1),
            (FINANCE_RD_COMPANY_TOOL_ENABLED, 2),
        ] {
            let plan = read_statement(kind).unwrap();
            assert_eq!(plan.bind_count, binds, "{kind}");
            assert_eq!(plan.sql.matches('?').count(), binds, "{kind}");
        }
        assert!(
            read_statement(RD_COLLECTION_INVOICE_ROW)
                .unwrap()
                .sql
                .contains("i.kind='receivable'")
        );
        assert!(crate::domain::finance_owner_write::supported(PREPARE_KIND));
        assert!(crate::domain::finance_owner_write::supported(REVISE_KIND));
        assert!(crate::domain::finance_owner_write::supported(DECIDE_KIND));
        assert!(crate::domain::finance_owner_write::supported(DELIVER_KIND));
    }

    #[test]
    fn postgres_sql_renumbers_placeholders_in_order() {
        assert_eq!(
            postgres_sql("SELECT * FROM t WHERE a=? AND b=?"),
            "SELECT * FROM t WHERE a=$1 AND b=$2"
        );
    }

    #[test]
    fn results_roundtrip_the_receipt_shapes() {
        let prepared: PreparedCollectionResult = serde_json::from_str(
            r#"{"id":"case-1","status":"draft","version":1,"message":"hi there all","stage":"31_60"}"#,
        )
        .unwrap();
        assert_eq!(prepared.stage, "31_60");
        let revised: RevisedCollectionResult = serde_json::from_str(
            r#"{"id":"case-2","rootId":"root-1","parentId":"case-1","revision":3,"version":1,"status":"draft","message":"hi there all","stage":"31_60"}"#,
        )
        .unwrap();
        assert_eq!((revised.root_id.as_str(), revised.revision), ("root-1", 3));
        let decided: DecidedCollectionResult = serde_json::from_str(
            r#"{"id":"case-1","status":"test_delivered","version":3,"adapter":"test"}"#,
        )
        .unwrap();
        assert_eq!(decided.adapter.as_deref(), Some("test"));
        let cancelled: DecidedCollectionResult = serde_json::from_str(
            r#"{"id":"case-1","status":"cancelled","version":3,"adapter":null}"#,
        )
        .unwrap();
        assert_eq!(cancelled.adapter, None);
        assert_eq!(authority_value(&actor())["companyId"], json!("company-1"));
        assert!(actor_coherent(&actor()));
        assert!(!actor_coherent(&FinanceCollectionCommandActor {
            user_id: String::new(),
            ..actor()
        }));
    }
}

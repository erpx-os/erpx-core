//! Native Finance refund instruction commands (approve, prepare,
//! export, exception, confirm) plus the scoped bank-evidence import.
//!
//! Owner successors of the retained TS chain
//! `application/refunds.ts` (`createRefunds`) over
//! `adapters/refunds.ts`, with the bank-evidence wrapper
//! (`adapters/refund-bank-evidence.ts`) for
//! `POST .../finance/refunds/{id}/approve|instructions`,
//! `POST .../finance/refund-instructions/export`,
//! `POST .../finance/refund-instructions/{id}/bank-evidence|confirm|exception`.
//! Reads execute the registered `finance_rd_refund_*` plans (and the
//! Commerce service-cash plans through the Commerce public registry)
//! verbatim on the caller's serializable unit; writes commit through
//! the admitted `collab_refund_*` owner-write kinds with the workflow
//! receipt envelope, and confirm executes its journal/payment/bank/
//! instruction/settlement/notification steps verbatim on the unit
//! before the single ledger receipt, exactly like the TS
//! `nativeFinanceCommandCommit` transport. Retained guard conditions
//! are executed from the registered guard conditions (Finance and
//! Commerce registries) on the locked unit.
//!
//! Two cross-owner legs arrive through ports supplied by composition:
//! the staged attachment-proof binding (Files) and the scoped bank
//! import execution (Banking, witness-augmented) — see
//! [`RefundAttachmentPort`] and [`RefundBankImportPort`]. Composition
//! owns the session, permissions, treasury scope, purchase decisions
//! (including the strict marked-evidence purchase and current-authority
//! rechecks) and the serializable unit; this module rechecks the
//! decided facts and never mints authority.
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::money_snapshot::{
    MoneySnapshotInput, lock_money_snapshot_sources, prepare_money_snapshot,
};
use super::native_finance_read_sql::{
    FINANCE_GUARD_REFUND_BANK_MATCH, FINANCE_GUARD_REFUND_INSTRUCTION_EXPORTED,
    FINANCE_GUARD_REFUND_INSTRUCTION_PREPARED, FINANCE_GUARD_REFUND_INSTRUCTION_STATUS_VERSION,
    FINANCE_GUARD_REFUND_OBLIGATION_APPROVED_FLOOR, FINANCE_GUARD_REFUND_OBLIGATION_AVAILABLE,
    FINANCE_GUARD_REFUND_OBLIGATION_PENDING, FINANCE_RD_REFUND_BANK_DUPLICATE_MARKER,
    FINANCE_RD_REFUND_OBLIGATION_EVIDENCE, FINANCE_RD_REFUND_OBLIGATION_POINT_OBLIGATION,
    FINANCE_RD_REFUND_REFERENCE_BOOK_RULES, FINANCE_RD_REFUND_REFERENCE_CURRENCY_SCALES,
    FINANCE_RD_REFUND_REFERENCE_FX_RATES, FINANCE_RD_REFUND_REFERENCE_MONEY_SETTINGS,
    RD_FIN4_BANK_TXN_ROW, RD_REFUND_ACTIVE_CHART_CURRENCY, RD_REFUND_BANK_ACCOUNT_ROW,
    RD_REFUND_BANK_CHART_ROW, RD_REFUND_BANK_EXPORT_RECEIPT, RD_REFUND_BANK_MAPPINGS,
    RD_REFUND_BANK_MARKED_INSTRUCTION, RD_REFUND_BANK_RETAINED_RECEIPT,
    RD_REFUND_BANK_TRANSACTION_COUNT, RD_REFUND_CONFIRM_REPLAY, RD_REFUND_FX_ACCOUNTS,
    RD_REFUND_INSTRUCTION_POINT, guard_statement, read_statement,
};
use super::postgres_journal::PgJournalStore;
use super::postgres_journal_facts::{PgJournalPreparation, embedded_currency_rules};
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use crate::application::journal::{
    FinanceActor, JournalAuthority, JournalDraft, JournalStatus, prepare_journal,
};
use crate::domain::company_money::FinanceCollation;
use crate::domain::journal::{JournalError, JournalLineInput};
use erpx_commerce_server::public::native_commerce_read_sql::read_statement as commerce_read_statement;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
    TimestampMillis, UserId,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};
use std::future::Future;
use std::pin::Pin;

type Error = PgTransactionError<BusinessError>;

const APPROVE_KIND: &str = "collab_refund_approve";
const PREPARE_KIND: &str = "collab_refund_prepare";
const EXPORT_KIND: &str = "collab_refund_export";
const EXCEPTION_KIND: &str = "collab_refund_exception";

const COMMERCE_RD_SERVICE_REFUND_CASH_OWNER_SHAPE: &str =
    "commerce_rd_service_refund_cash_owner_shape";
const COMMERCE_RD_SERVICE_REFUND_CASH_SOURCE: &str = "commerce_rd_service_refund_cash_source";
const COMMERCE_RD_GUARD_REFUND_CASH_ACCOUNT: &str = "commerce_rd_guard_refund_cash_account";
const COMMERCE_RD_GUARD_REFUND_FOREIGN_CREDIT: &str = "commerce_rd_guard_refund_foreign_credit";
const COMMERCE_RD_GUARD_SERVICE_REFUND_CASH_SOURCE: &str =
    "commerce_rd_guard_service_refund_cash_source";

/// Exact browser request shape of `refundApprovalSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RefundApprovalInput {
    pub expected_version: i64,
    pub reason: String,
    pub beneficiary_name: String,
    pub beneficiary_account: String,
}

/// Exact browser request shape of `refundInstructionSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RefundInstructionInput {
    pub expected_version: i64,
    pub amount: String,
    pub planned_date: String,
    pub bank_account: String,
    pub cash_account_id: String,
    pub fx_gain_account_id: Option<String>,
    pub fx_loss_account_id: Option<String>,
}

/// Exact browser request shape of `refundExportSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RefundExportInput {
    pub instructions: Vec<RefundExportItemInput>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RefundExportItemInput {
    pub id: String,
    pub expected_version: i64,
}

/// Exact browser request shape of `refundConfirmationSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RefundConfirmationInput {
    pub expected_version: i64,
    pub bank_transaction_id: String,
    pub bank_version: i64,
    pub period_id: String,
    pub bank_reference: String,
    pub evidence: String,
    #[serde(default)]
    pub attachment_set_ids: Vec<String>,
}

/// Exact browser request shape of `refundExceptionSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RefundExceptionInput {
    pub expected_version: i64,
    pub outcome: String,
    pub evidence: String,
}

/// Exact browser request shape of `refundBankEvidenceInputSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RefundBankEvidenceInput {
    pub expected_version: i64,
    pub bank_account_id: String,
    pub statement_number: String,
    pub statement_date: String,
    pub opening: String,
    pub closing: String,
    pub closing_fx_rate: Option<String>,
    pub source_hash: String,
    pub rows: Vec<RefundBankEvidenceRowInput>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RefundBankEvidenceRowInput {
    pub external_id: String,
    pub transaction_date: String,
    pub description: Option<String>,
    pub amount: String,
    pub currency: String,
}

/// Approve result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct RefundApproveResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// Prepare result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct RefundPrepareResult {
    pub id: String,
    #[serde(rename = "obligationId")]
    pub obligation_id: String,
    pub status: String,
    pub version: i64,
}

/// Export result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct RefundExportResult {
    pub id: String,
    pub format: String,
    pub content: String,
    pub sha256: String,
    pub rows: i64,
    #[serde(rename = "confirmationRequired")]
    pub confirmation_required: bool,
}

/// Exception result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct RefundExceptionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// Confirm result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct RefundConfirmResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "paymentId")]
    pub payment_id: String,
    #[serde(rename = "journalId")]
    pub journal_id: String,
    #[serde(rename = "fxJournalId")]
    pub fx_journal_id: Option<String>,
    #[serde(rename = "baseCarryingMinor")]
    pub base_carrying_minor: i64,
    #[serde(rename = "cashBaseMinor")]
    pub cash_base_minor: i64,
    #[serde(rename = "realizedFxMinor")]
    pub realized_fx_minor: i64,
    #[serde(rename = "bankTransactionId")]
    pub bank_transaction_id: String,
}

/// The decided Finance actor (organization ids only; no session or
/// permission is minted here).
#[derive(Clone, Debug)]
pub struct RefundCommandActor {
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

/// Facts composition already proved: the grants, the obligation/instruction
/// purchase decision (`purchased`), the strict marked-evidence purchase
/// (`strict_purchased`, enforced mode only), and whether the current
/// authority still matches the queued authority the marked path captured
/// (`authority_current`). When package enforcement is disabled the
/// purchase facts are ignored, exactly like the TS boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RefundCommandFacts {
    pub has_read_permission: bool,
    pub has_pay_permission: bool,
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub purchased: bool,
    pub strict_purchased: bool,
    pub authority_current: bool,
    pub holding_scoped: bool,
    pub enforcement_disabled: bool,
}

/// One attachment-set fact row for the refund-proof purpose check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefundProofSet {
    pub id: String,
    pub purpose_key: String,
    pub component_kind: String,
    pub component_ref: Option<String>,
}

/// Staged attachment-proof binding facts for [`RefundAttachmentPort`].
#[derive(Clone, Debug)]
pub struct RefundAttachmentFacts<'a> {
    pub command_key: &'a str,
    pub binding_id: &'a str,
    pub target_id: &'a str,
    pub expected_target_version: i64,
    pub attachment_set_ids: Vec<String>,
}

/// Files-owner staged binding port: executes the retained
/// `prepareAttachmentBinding` guards and steps on the caller's
/// connection inside the confirm command (no second receipt).
/// Composition implements it with the Files staged binder; absent or
/// failing ports fail closed only when attachment sets are supplied.
pub trait RefundAttachmentPort: Send + Sync {
    fn prepare<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a RefundCommandActor,
        facts: RefundAttachmentFacts<'a>,
    ) -> Pin<Box<dyn Future<Output = Result<(), Error>> + Send + 'a>>;

    /// Retained `RD_FINANCE_REFUND_PROOF_SETS` read (Files owner): the
    /// attachment sets for `company_id` among `ids`.
    fn proof_sets<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        ids: &'a [String],
    ) -> Pin<Box<dyn Future<Output = Result<Vec<RefundProofSet>, Error>> + Send + 'a>>;
}

/// Scoped bank-import witness built from the verified source fingerprint.
#[derive(Clone, Debug)]
pub struct RefundBankWitness {
    pub instruction_id: String,
    pub obligation_id: String,
    pub expected_version: i64,
    pub source_fingerprint: String,
}

/// Banking-owner scoped import port: executes the retained bank import
/// on the caller's connection with the witness-augmented input and
/// returns the stored receipt result JSON (including the
/// `__refundInstructionBankEvidence` marker built with the retained
/// digest formulas). Composition implements it with the bank import
/// service; the marker construction is contract, not suggestion.
pub trait RefundBankImportPort: Send + Sync {
    fn import<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a RefundCommandActor,
        key: &'a CommandKey,
        witness: &'a RefundBankWitness,
        input: &'a RefundBankEvidenceInput,
        now: i64,
    ) -> Pin<Box<dyn Future<Output = Result<Value, Error>> + Send + 'a>>;
}

/// Cross-owner ports composition supplies for confirm/bank-evidence.
#[derive(Default)]
pub struct RefundCommandPorts<'a> {
    pub attachment: Option<&'a dyn RefundAttachmentPort>,
    pub bank_import: Option<&'a dyn RefundBankImportPort>,
}

/// Validated approval facts: trimmed reason/beneficiary fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedRefundApproval {
    pub expected_version: i64,
    pub reason: String,
    pub beneficiary_name: String,
    pub beneficiary_account: String,
}

/// Validated prepare facts: trimmed bank account, raw id strings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedRefundInstruction {
    pub expected_version: i64,
    pub amount: String,
    pub planned_date: String,
    pub bank_account: String,
    pub cash_account_id: String,
    pub fx_gain_account_id: Option<String>,
    pub fx_loss_account_id: Option<String>,
}

/// Validated confirmation facts: trimmed reference/evidence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedRefundConfirmation {
    pub expected_version: i64,
    pub bank_transaction_id: String,
    pub bank_version: i64,
    pub period_id: String,
    pub bank_reference: String,
    pub evidence: String,
    pub attachment_set_ids: Vec<String>,
}

/// Validated exception facts: trimmed evidence, retained outcome literal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedRefundException {
    pub expected_version: i64,
    pub outcome: String,
    pub evidence: String,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_REFUND_COMMAND_UNAVAILABLE",
        "The refund command is unavailable.",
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

fn treasury_required() -> Error {
    forbidden(
        "COMPANY_TREASURY_REQUIRED",
        "Use a Company treasury assignment to access bank evidence.",
    )
}

fn idempotency_conflict() -> Error {
    conflict(
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

fn version_conflict() -> Error {
    conflict(
        "VERSION_CONFLICT",
        "The record changed. Refresh before continuing.",
    )
}

fn provenance_required() -> Error {
    invalid(
        "REFUND_BANK_PROVENANCE_REQUIRED",
        "Choose the original imported evidence for this exact refund instruction.",
    )
}

fn source_changed() -> Error {
    conflict(
        "REFUND_BANK_EVIDENCE_SOURCE_CHANGED",
        "The original refund instruction or its exact bank evidence changed. Review the original owner workflow.",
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

/// Snapshot lock for the tables the refund commands read and write.
pub async fn lock_finance_refund_command_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_refund_obligations,finance_refund_instructions,\
         finance_accounts,finance_charts,finance_book_rules,finance_book_account_mappings,\
         finance_bank_transactions,finance_bank_statements,finance_payments,\
         finance_journals,finance_journal_lines,money_transaction_snapshots,\
         finance_periods,finance_parties IN SHARE MODE",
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

fn trimmed_range(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    (min..=max)
        .contains(&utf16_len(trimmed))
        .then(|| trimmed.to_owned())
}

fn valid_decimal(value: &str, max_fraction: usize, signed: bool) -> bool {
    let unsigned = if signed {
        value.strip_prefix('-').unwrap_or(value)
    } else {
        value
    };
    let (whole, fraction) = match unsigned.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (unsigned, None),
    };
    !whole.is_empty()
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && fraction.is_none_or(|fraction| {
            (1..=max_fraction).contains(&fraction.chars().count())
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
}

/// Finance-policy `decimalToMinor(value, 2)` with retained error codes.
fn decimal_to_minor(value: &str) -> Result<i64, Error> {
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
    if fraction.chars().count() > 2 && fraction[2..].bytes().any(|byte| byte != b'0') {
        return Err(invalid(
            "MONEY_SCALE",
            "Money supports at most 2 decimal places.",
        ));
    }
    let mut padded = fraction.to_owned();
    while padded.len() < 2 {
        padded.push('0');
    }
    let whole_value: i128 = whole
        .parse()
        .map_err(|_| invalid("MONEY_OVERFLOW", "Money amount is too large."))?;
    let fraction_value: i128 = padded[..2]
        .parse()
        .map_err(|_| invalid("MONEY_OVERFLOW", "Money amount is too large."))?;
    let minor = whole_value * 100 + fraction_value;
    let signed = if negative { -minor } else { minor };
    i64::try_from(signed).map_err(|_| invalid("MONEY_OVERFLOW", "Money amount is too large."))
}

fn minor_decimal(value: i64) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let absolute = value.unsigned_abs();
    format!("{sign}{}.{:02}", absolute / 100, absolute % 100)
}

/// Retained `csvCell`: quote, neutralize leading formula characters, and
/// double embedded quotes.
fn csv_cell(value: &str) -> String {
    let mut text = value.to_owned();
    if text
        .chars()
        .next()
        .is_some_and(|ch| matches!(ch, '=' | '+' | '@' | '-' | '\t' | '\r'))
    {
        text.insert(0, '\'');
    }
    format!("\"{}\"", text.replace('"', "\"\""))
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
    actor: &RefundCommandActor,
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

fn authority_value(actor: &RefundCommandActor) -> Value {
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

fn actor_coherent(actor: &RefundCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

/// `samePerson(actor, userId)`: direct id or the actor's person-id set.
fn same_person(actor: &RefundCommandActor, user_id: Option<&str>) -> bool {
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

fn authorize_purchase(facts: &RefundCommandFacts, strict: bool) -> Result<(), Error> {
    let granted = if strict {
        facts.strict_purchased
    } else {
        facts.purchased
    };
    if !facts.enforcement_disabled && !granted {
        return Err(package_required());
    }
    Ok(())
}

/// TS `treasury(actor)`: `finance.pay` plus a Company (no branch/department)
/// assignment. The bank-evidence import variant uses its own message.
fn require_treasury(actor: &RefundCommandActor, facts: &RefundCommandFacts) -> Result<(), Error> {
    if !facts.has_pay_permission {
        return Err(permission_required());
    }
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(treasury_required());
    }
    Ok(())
}

fn require_payer(
    actor: &RefundCommandActor,
    facts: &RefundCommandFacts,
    owner_created_by: Option<&str>,
    owner_approved_by: Option<&str>,
) -> Result<(), Error> {
    require_treasury(actor, facts)?;
    if same_person(actor, owner_approved_by) || same_person(actor, owner_created_by) {
        return Err(forbidden(
            "INDEPENDENT_PAYER_REQUIRED",
            "A different treasury officer must execute the approved obligation.",
        ));
    }
    Ok(())
}

fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

/// Mirror `refundApprovalSchema`.
pub fn validate_approval_input(
    input: &RefundApprovalInput,
) -> Result<PreparedRefundApproval, BusinessError> {
    let reason = trimmed_range(&input.reason, 3, 1000);
    let name = trimmed_range(&input.beneficiary_name, 2, 160);
    let account = trimmed_range(&input.beneficiary_account, 3, 160);
    if input.expected_version < 1 || reason.is_none() || name.is_none() || account.is_none() {
        return Err(validation("Review the refund approval details."));
    }
    Ok(PreparedRefundApproval {
        expected_version: input.expected_version,
        reason: reason.unwrap(),
        beneficiary_name: name.unwrap(),
        beneficiary_account: account.unwrap(),
    })
}

/// Mirror `refundInstructionSchema`.
pub fn validate_instruction_input(
    input: &RefundInstructionInput,
) -> Result<PreparedRefundInstruction, BusinessError> {
    let bank_account = trimmed_range(&input.bank_account, 1, 160);
    let fx_gain_ok = input
        .fx_gain_account_id
        .as_ref()
        .is_none_or(|value| !value.is_empty());
    let fx_loss_ok = input
        .fx_loss_account_id
        .as_ref()
        .is_none_or(|value| !value.is_empty());
    if input.expected_version < 1
        || !valid_decimal(&input.amount, 2, false)
        || !valid_date(&input.planned_date)
        || bank_account.is_none()
        || input.cash_account_id.is_empty()
        || !fx_gain_ok
        || !fx_loss_ok
    {
        return Err(validation("Review the refund instruction details."));
    }
    Ok(PreparedRefundInstruction {
        expected_version: input.expected_version,
        amount: input.amount.clone(),
        planned_date: input.planned_date.clone(),
        bank_account: bank_account.unwrap(),
        cash_account_id: input.cash_account_id.clone(),
        fx_gain_account_id: input.fx_gain_account_id.clone(),
        fx_loss_account_id: input.fx_loss_account_id.clone(),
    })
}

/// Mirror `refundExportSchema` (duplicate detection is application logic).
pub fn validate_export_input(
    input: &RefundExportInput,
) -> Result<Vec<(String, i64)>, BusinessError> {
    if input.instructions.is_empty()
        || input.instructions.len() > 100
        || input
            .instructions
            .iter()
            .any(|item| item.id.is_empty() || item.expected_version < 1)
    {
        return Err(validation("Review the refund export selection."));
    }
    Ok(input
        .instructions
        .iter()
        .map(|item| (item.id.clone(), item.expected_version))
        .collect())
}

/// Mirror `refundConfirmationSchema`.
pub fn validate_confirmation_input(
    input: &RefundConfirmationInput,
) -> Result<PreparedRefundConfirmation, BusinessError> {
    let bank_reference = trimmed_range(&input.bank_reference, 2, 160);
    let evidence = trimmed_range(&input.evidence, 3, 1000);
    if input.expected_version < 1
        || input.bank_transaction_id.is_empty()
        || input.bank_version < 1
        || input.period_id.is_empty()
        || bank_reference.is_none()
        || evidence.is_none()
        || input.attachment_set_ids.len() > 20
        || input.attachment_set_ids.iter().any(|id| id.is_empty())
    {
        return Err(validation("Review the refund confirmation details."));
    }
    Ok(PreparedRefundConfirmation {
        expected_version: input.expected_version,
        bank_transaction_id: input.bank_transaction_id.clone(),
        bank_version: input.bank_version,
        period_id: input.period_id.clone(),
        bank_reference: bank_reference.unwrap(),
        evidence: evidence.unwrap(),
        attachment_set_ids: input.attachment_set_ids.clone(),
    })
}

/// Mirror `refundExceptionSchema`.
pub fn validate_exception_input(
    input: &RefundExceptionInput,
) -> Result<PreparedRefundException, BusinessError> {
    let evidence = trimmed_range(&input.evidence, 3, 1000);
    if input.expected_version < 1
        || !matches!(input.outcome.as_str(), "unknown" | "failed" | "cancelled")
        || evidence.is_none()
    {
        return Err(validation("Review the refund exception details."));
    }
    Ok(PreparedRefundException {
        expected_version: input.expected_version,
        outcome: input.outcome.clone(),
        evidence: evidence.unwrap(),
    })
}

/// Mirror `refundBankEvidenceInputSchema`.
pub fn validate_bank_evidence_input(
    input: &RefundBankEvidenceInput,
) -> Result<PreparedBankEvidence, BusinessError> {
    let statement_number = trimmed_range(&input.statement_number, 1, 120);
    let fx_ok = input
        .closing_fx_rate
        .as_ref()
        .is_none_or(|value| valid_decimal(value, 2, false));
    let source_ok = input.source_hash.chars().count() == 64
        && input
            .source_hash
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    let mut rows = Vec::with_capacity(input.rows.len());
    let mut valid = input.expected_version >= 1
        && !input.bank_account_id.is_empty()
        && statement_number.is_some()
        && valid_date(&input.statement_date)
        && valid_decimal(&input.opening, 2, true)
        && valid_decimal(&input.closing, 2, true)
        && fx_ok
        && source_ok
        && !input.rows.is_empty()
        && input.rows.len() <= 1000;
    if valid {
        for row in &input.rows {
            let external = trimmed_range(&row.external_id, 1, 160);
            let description = match &row.description {
                Some(value) => match trimmed_range(value, 0, 500) {
                    Some(trimmed) => Some(trimmed),
                    None => {
                        valid = false;
                        break;
                    }
                },
                None => None,
            };
            let currency_trimmed = row.currency.trim();
            if external.is_none()
                || !valid_date(&row.transaction_date)
                || !valid_decimal(&row.amount, 2, true)
                || utf16_len(currency_trimmed) != 3
            {
                valid = false;
                break;
            }
            rows.push(PreparedBankEvidenceRow {
                external_id: external.unwrap(),
                transaction_date: row.transaction_date.clone(),
                description,
                amount: row.amount.clone(),
                currency: currency_trimmed.to_uppercase(),
            });
        }
    }
    if !valid {
        return Err(validation("Review the refund bank evidence details."));
    }
    Ok(PreparedBankEvidence {
        expected_version: input.expected_version,
        bank_account_id: input.bank_account_id.clone(),
        statement_number: statement_number.unwrap(),
        statement_date: input.statement_date.clone(),
        opening: input.opening.clone(),
        closing: input.closing.clone(),
        closing_fx_rate: input.closing_fx_rate.clone(),
        source_hash: input.source_hash.clone(),
        rows,
    })
}

/// Validated bank-evidence facts: trimmed statement number, per-row
/// trimmed ids and uppercased currencies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedBankEvidence {
    pub expected_version: i64,
    pub bank_account_id: String,
    pub statement_number: String,
    pub statement_date: String,
    pub opening: String,
    pub closing: String,
    pub closing_fx_rate: Option<String>,
    pub source_hash: String,
    pub rows: Vec<PreparedBankEvidenceRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedBankEvidenceRow {
    pub external_id: String,
    pub transaction_date: String,
    pub description: Option<String>,
    pub amount: String,
    pub currency: String,
}

fn approval_input_json(prepared: &PreparedRefundApproval) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{},\"beneficiaryName\":{},\"beneficiaryAccount\":{}}}",
        prepared.expected_version,
        json_string(&prepared.reason),
        json_string(&prepared.beneficiary_name),
        json_string(&prepared.beneficiary_account),
    )
}

fn prepare_command_input_json(obligation_id: &str, prepared: &PreparedRefundInstruction) -> String {
    let mut out = format!(
        "{{\"obligationId\":{},\"expectedVersion\":{},\"amount\":{},\"plannedDate\":{},\"bankAccount\":{},\"cashAccountId\":{}",
        json_string(obligation_id),
        prepared.expected_version,
        json_string(&prepared.amount),
        json_string(&prepared.planned_date),
        json_string(&prepared.bank_account),
        json_string(&prepared.cash_account_id),
    );
    if let Some(gain) = &prepared.fx_gain_account_id {
        out.push_str(&format!(",\"fxGainAccountId\":{}", json_string(gain)));
    }
    if let Some(loss) = &prepared.fx_loss_account_id {
        out.push_str(&format!(",\"fxLossAccountId\":{}", json_string(loss)));
    }
    out.push('}');
    out
}

fn confirmation_input_json(prepared: &PreparedRefundConfirmation) -> String {
    let sets: Vec<String> = prepared
        .attachment_set_ids
        .iter()
        .map(|id| json_string(id))
        .collect();
    format!(
        "{{\"expectedVersion\":{},\"bankTransactionId\":{},\"bankVersion\":{},\"periodId\":{},\"bankReference\":{},\"evidence\":{},\"attachmentSetIds\":[{}]}}",
        prepared.expected_version,
        json_string(&prepared.bank_transaction_id),
        prepared.bank_version,
        json_string(&prepared.period_id),
        json_string(&prepared.bank_reference),
        json_string(&prepared.evidence),
        sets.join(","),
    )
}

fn exception_input_json(prepared: &PreparedRefundException) -> String {
    format!(
        "{{\"expectedVersion\":{},\"outcome\":{},\"evidence\":{}}}",
        prepared.expected_version,
        json_string(&prepared.outcome),
        json_string(&prepared.evidence),
    )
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

async fn json_rows_opt(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
) -> Result<Vec<Value>, Error> {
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

async fn commerce_json_rows(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Value],
) -> Result<Vec<Value>, Error> {
    let plan = commerce_read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = format!(
        "SELECT to_jsonb(t)::text FROM ({}) t",
        postgres_sql(plan.sql)
    );
    let statement = bind_all(sqlx::query(sqlx::AssertSqlSafe(sql.as_str())), binds);
    let rows = statement
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    rows.into_iter()
        .map(|row| {
            let text: String = row.try_get::<String, usize>(0).map_err(|_| unavailable())?;
            parse_row(text)
        })
        .collect()
}

fn guard_sql(condition: &str) -> String {
    let sql = postgres_sql(condition);
    let trimmed = sql.trim_start();
    if trimmed.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("select")) {
        sql
    } else {
        format!("SELECT ({})", sql)
    }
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

async fn commerce_guard_ok(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Value],
) -> Result<bool, Error> {
    let plan = commerce_read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = guard_sql(plan.sql);
    let row = bind_all(sqlx::query(sqlx::AssertSqlSafe(sql.as_str())), binds)
        .fetch_one(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    Ok(row.try_get::<bool, usize>(0).unwrap_or(false))
}

async fn exec_statement(c: &mut PgConnection, sql: &str, values: Vec<Value>) -> Result<(), Error> {
    if sql.matches('?').count() != values.len() {
        return Err(unavailable());
    }
    let sql = postgres_sql(sql);
    let result = bind_all(sqlx::query(sqlx::AssertSqlSafe(sql.as_str())), &values)
        .execute(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    if result.rows_affected() == 0 {
        return Err(unavailable());
    }
    Ok(())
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

fn opt_num(row: &Value, column: &str) -> Option<i64> {
    match row.get(column) {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_u64().map(|v| v as i64)),
        _ => None,
    }
}

fn value_json(row: &Value, column: &str) -> String {
    row.get(column)
        .map_or_else(|| "null".to_owned(), |value| value.to_string())
}

struct RefundCommit<'a, T> {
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
    actor: &RefundCommandActor,
    arg: RefundCommit<'_, T>,
) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let RefundCommit {
        kind,
        values,
        key,
        now,
        operation,
        record_id,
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
    Ok(result.clone())
}

struct RefundReceipt<'a, T> {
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

async fn commit_receipt<T>(
    c: &mut PgConnection,
    actor: &RefundCommandActor,
    arg: RefundReceipt<'_, T>,
) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let RefundReceipt {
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

struct FixedClock(TimestampMillis);

impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        self.0
    }
}

struct RefundJournalAuthority {
    company_id: String,
}

impl JournalAuthority for RefundJournalAuthority {
    type Error = PgTransactionError<JournalError>;

    fn authorize(
        &mut self,
        actor: &FinanceActor,
        _draft: &JournalDraft,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send {
        let expected = self.company_id.clone();
        let actual = actor.company_id.as_str().to_owned();
        async move {
            if actual == expected {
                Ok(())
            } else {
                Err(JournalError {
                    kind: FailureKind::Forbidden,
                    code: "JOURNAL_SCOPE_MISMATCH",
                    message: "The journal scope does not match the command scope.".to_owned(),
                }
                .into())
            }
        }
    }
}

fn journal_error(error: PgTransactionError<JournalError>) -> Error {
    match error {
        PgTransactionError::Business(inner) => {
            // BusinessError messages are static; keep the retained
            // code/kind and the landed preparation message shapes.
            let message = match inner.code {
                "PERIOD_NOT_FOUND" => "Accounting period not found.",
                "DATE_OUTSIDE_PERIOD" => "Entry date is outside the accounting period.",
                "PERIOD_CLOSED" => "The accounting period is closed.",
                _ => "The Finance journal request was rejected.",
            };
            BusinessError::new(inner.kind, inner.code, message).into()
        }
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

async fn persist_journal(
    c: &mut PgConnection,
    actor: &RefundCommandActor,
    draft: JournalDraft,
    key: &str,
    now: i64,
) -> Result<(String, i64), Error> {
    let holding = HoldingId::new(actor.holding_id.clone()).map_err(|_| unavailable())?;
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let finance_actor = FinanceActor {
        user_id: UserId::new(actor.user_id.clone()).map_err(|_| unavailable())?,
        holding_id: holding.clone(),
        company_id: company.clone(),
        assignment_id: AssignmentId::new(actor.assignment_id.clone()).map_err(|_| unavailable())?,
    };
    let command_key = CommandKey::new(key).map_err(|_| unavailable())?;
    let rules = embedded_currency_rules().map_err(|_| unavailable())?;
    let collation = FinanceCollation::english().map_err(|_| unavailable())?;
    let clock = FixedClock(TimestampMillis::new(now));
    let mut authority = RefundJournalAuthority {
        company_id: actor.company_id.clone(),
    };
    let mut ports = PgJournalPreparation::new(
        &mut *c,
        &finance_actor,
        &mut authority,
        &clock,
        &rules,
        &collation,
    )
    .map_err(journal_error)?;
    let plan = prepare_journal(
        &mut ports,
        &finance_actor,
        &draft,
        &command_key,
        JournalStatus::Posted,
    )
    .await
    .map_err(journal_error)?;
    let result = plan.result().clone();
    PgJournalStore::new(holding, company, c)
        .persist(&plan)
        .await
        .map_err(journal_error)?;
    Ok((result.id, result.fx_rate_micros))
}

async fn persist_money(
    c: &mut PgConnection,
    actor: &RefundCommandActor,
    input: MoneySnapshotInput,
    now: i64,
) -> Result<(), Error> {
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let clock = FixedClock(TimestampMillis::new(now));
    lock_money_snapshot_sources(c).await?;
    let prepared = prepare_money_snapshot(c, &company, input, &clock)
        .await
        .map_err(|_| unavailable())?;
    prepared.persist(c).await.map_err(|_| unavailable())?;
    Ok(())
}

/// Retained `fxAccounts` application helper: active chart (404) plus, when
/// gain/loss accounts are named, the functional-currency category proof.
async fn fx_chart(
    c: &mut PgConnection,
    actor: &RefundCommandActor,
    chart_id: &str,
    gain_id: Option<&str>,
    loss_id: Option<&str>,
) -> Result<String, Error> {
    let chart = json_row(
        c,
        RD_REFUND_ACTIVE_CHART_CURRENCY,
        &[chart_id, &actor.company_id],
    )
    .await?;
    let Some(chart) = chart else {
        return Err(not_found(
            "CHART_NOT_FOUND",
            "Active refund chart not found.",
        ));
    };
    let base_currency = text(&chart, "base_currency")?;
    let mut expected: Vec<&str> = Vec::new();
    if let Some(gain) = gain_id {
        expected.push(gain);
    }
    if let Some(loss) = loss_id {
        expected.push(loss);
    }
    if !expected.is_empty() {
        let rows = json_rows(
            c,
            RD_REFUND_FX_ACCOUNTS,
            &[
                &actor.company_id,
                chart_id,
                &base_currency,
                gain_id.unwrap_or(""),
                loss_id.unwrap_or(""),
            ],
        )
        .await?;
        let unique: std::collections::BTreeSet<&str> = expected.iter().copied().collect();
        if rows.len() != unique.len() {
            return Err(invalid(
                "FX_ACCOUNT_INVALID",
                "Refund FX gain and loss accounts must use the functional currency and matching category.",
            ));
        }
    }
    Ok(base_currency)
}

async fn read_obligation(
    c: &mut PgConnection,
    actor: &RefundCommandActor,
    obligation_id: &str,
) -> Result<Option<Value>, Error> {
    let branch = actor.branch_id.as_deref();
    let department = actor.department_id.as_deref();
    let rows = json_rows_opt(
        c,
        FINANCE_RD_REFUND_OBLIGATION_POINT_OBLIGATION,
        &[
            Some(obligation_id),
            Some(&actor.company_id),
            branch,
            branch,
            department,
            department,
        ],
    )
    .await?;
    Ok(rows.into_iter().next())
}

async fn require_obligation(
    c: &mut PgConnection,
    actor: &RefundCommandActor,
    facts: &RefundCommandFacts,
    obligation_id: &str,
) -> Result<Value, Error> {
    if !facts.has_read_permission {
        return Err(permission_required());
    }
    read_obligation(c, actor, obligation_id)
        .await?
        .ok_or_else(|| not_found("REFUND_NOT_FOUND", "Refund obligation not found."))
}

async fn read_instruction_row(
    c: &mut PgConnection,
    actor: &RefundCommandActor,
    instruction_id: &str,
) -> Result<Value, Error> {
    json_row(
        c,
        RD_REFUND_INSTRUCTION_POINT,
        &[instruction_id, &actor.company_id],
    )
    .await?
    .ok_or_else(|| {
        not_found(
            "REFUND_INSTRUCTION_NOT_FOUND",
            "Refund instruction not found.",
        )
    })
}

async fn read_instruction_pair(
    c: &mut PgConnection,
    actor: &RefundCommandActor,
    facts: &RefundCommandFacts,
    instruction_id: &str,
) -> Result<(Value, Value), Error> {
    let row = read_instruction_row(c, actor, instruction_id).await?;
    let obligation_id = text(&row, "obligation_id")?;
    let owner = require_obligation(c, actor, facts, &obligation_id).await?;
    Ok((row, owner))
}

fn check_version(row: &Value, expected: i64) -> Result<(), Error> {
    if num(row, "version")? != expected {
        return Err(version_conflict());
    }
    Ok(())
}

/// Approve a pending refund obligation. Retained order: purchase,
/// `finance.approve` + read, schema validation, replay, obligation,
/// version, independent approver, pending guard, commit.
pub async fn approve_refund_obligation(
    c: &mut PgConnection,
    actor: &RefundCommandActor,
    facts: &RefundCommandFacts,
    command: &CommandKey,
    obligation_id: &str,
    input: &RefundApprovalInput,
    now: i64,
) -> Result<RefundApproveResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_purchase(facts, false)?;
    if !facts.has_approve_permission || !facts.has_read_permission {
        return Err(permission_required());
    }
    let prepared = validate_approval_input(input).map_err(Error::from)?;
    let request_hash = fingerprint(
        actor,
        "finance.refund.approve",
        obligation_id,
        &approval_input_json(&prepared),
    );
    if let Some(previous) =
        replay::<RefundApproveResult>(c, command, "finance.refund.approve", &request_hash).await?
    {
        return Ok(previous);
    }
    let row = require_obligation(c, actor, facts, obligation_id).await?;
    check_version(&row, prepared.expected_version)?;
    if same_person(actor, opt_text(&row, "created_by").as_deref())
        || same_person(actor, opt_text(&row, "return_requested_by").as_deref())
    {
        return Err(forbidden(
            "INDEPENDENT_APPROVER_REQUIRED",
            "The refund requires independent review of its source, beneficiary and amount.",
        ));
    }
    if !guard_ok(
        c,
        FINANCE_GUARD_REFUND_OBLIGATION_PENDING,
        &[
            json!(obligation_id),
            json!(actor.company_id),
            json!(prepared.expected_version),
        ],
    )
    .await?
    {
        return Err(unavailable());
    }
    let result = RefundApproveResult {
        id: obligation_id.to_owned(),
        status: "approved".to_owned(),
        version: prepared.expected_version + 1,
    };
    commit(
        c,
        actor,
        RefundCommit {
            kind: APPROVE_KIND,
            values: vec![
            json!(prepared.beneficiary_name),
            json!(prepared.beneficiary_account),
            json!(prepared.reason),
            json!(actor.user_id),
            json!(now),
            json!(now),
            json!(obligation_id),
            ],
            key: command,
            now,
            operation: "finance.refund.approve",
            record_id: obligation_id,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

/// Prepare a cash instruction for an approved obligation. Retained
/// order: purchase, treasury + read (via payer), schema validation,
/// replay over `{obligationId, ...input}`, obligation, payer, version,
/// ledger/amount/date checks, FX chart proof, money snapshot, service
/// cash capture + cash/available guards, commit.
pub async fn prepare_refund_instruction(
    c: &mut PgConnection,
    actor: &RefundCommandActor,
    facts: &RefundCommandFacts,
    command: &CommandKey,
    obligation_id: &str,
    input: &RefundInstructionInput,
    now: i64,
) -> Result<RefundPrepareResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_purchase(facts, false)?;
    if !facts.has_read_permission {
        return Err(permission_required());
    }
    require_treasury(actor, facts)?;
    let prepared = validate_instruction_input(input).map_err(Error::from)?;
    let instruction_id = format!("refund-instruction-{}", command.as_str());
    let request_hash = fingerprint(
        actor,
        "finance.refund.prepare",
        &instruction_id,
        &prepare_command_input_json(obligation_id, &prepared),
    );
    if let Some(previous) =
        replay::<RefundPrepareResult>(c, command, "finance.refund.prepare", &request_hash).await?
    {
        return Ok(previous);
    }
    let row = require_obligation(c, actor, facts, obligation_id).await?;
    require_payer(
        actor,
        facts,
        opt_text(&row, "created_by").as_deref(),
        opt_text(&row, "approved_by").as_deref(),
    )?;
    check_version(&row, prepared.expected_version)?;
    if prepared.bank_account != prepared.cash_account_id {
        return Err(invalid(
            "BANK_LEDGER_MISMATCH",
            "Select the same bank ledger account used by the imported statement.",
        ));
    }
    let amount = decimal_to_minor(&prepared.amount)?;
    let return_date = opt_text(&row, "return_date");
    if amount <= 0
        || return_date
            .as_deref()
            .is_none_or(|date| prepared.planned_date.as_str() < date)
    {
        return Err(invalid(
            "INVALID_REFUND_AMOUNT_DATE",
            "Use a positive amount and a date on or after the return.",
        ));
    }
    let chart_id = text(&row, "chart_id")?;
    let _base = fx_chart(
        c,
        actor,
        &chart_id,
        prepared.fx_gain_account_id.as_deref(),
        prepared.fx_loss_account_id.as_deref(),
    )
    .await?;
    persist_money(
        c,
        actor,
        MoneySnapshotInput {
            source_type: "finance_refund_instruction".to_owned(),
            source_id: instruction_id.clone(),
            amount_kind: "prepared".to_owned(),
            transaction_date: prepared.planned_date.clone(),
            currency: text(&row, "currency")?,
            currency_scale: Some(2),
            amount_units: amount,
        },
        now,
    )
    .await?;
    if !guard_ok(
        c,
        FINANCE_GUARD_REFUND_OBLIGATION_AVAILABLE,
        &[
            json!(obligation_id),
            json!(actor.company_id),
            json!(prepared.expected_version),
            json!(amount),
        ],
    )
    .await?
    {
        return Err(unavailable());
    }
    let balance_account = text(&row, "balance_account_id")?;
    let billing_correction = opt_text(&row, "billing_correction_id");
    if !commerce_guard_ok(
        c,
        COMMERCE_RD_GUARD_REFUND_CASH_ACCOUNT,
        &[
            json!(prepared.cash_account_id),
            json!(actor.company_id),
            json!(chart_id),
            json!(balance_account),
            billing_correction.map_or(Value::Null, |value| json!(value)),
        ],
    )
    .await?
    {
        return Err(unavailable());
    }
    service_cash_guard(c, actor, obligation_id, &prepared.cash_account_id).await?;
    let result = RefundPrepareResult {
        id: instruction_id.clone(),
        obligation_id: obligation_id.to_owned(),
        status: "prepared".to_owned(),
        version: 1,
    };
    commit(
        c,
        actor,
        RefundCommit {
            kind: PREPARE_KIND,
            values: vec![
            json!(instruction_id),
            json!(obligation_id),
            json!(actor.company_id),
            json!(amount),
            json!(prepared.planned_date),
            json!(prepared.bank_account),
            json!(prepared.cash_account_id),
            json!(prepared.fx_gain_account_id),
            json!(prepared.fx_loss_account_id),
            json!(actor.user_id),
            json!(now),
            json!(now),
            json!(now),
            json!(obligation_id),
            ],
            key: command,
            now,
            operation: "finance.refund.prepare",
            record_id: &instruction_id,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

/// Service-source cash capture (retained `withServiceRefundCashPreparation`
/// capture): only a service-shaped obligation constrains the cash account
/// to the service cash sources; the origin image guard then rechecks.
async fn service_cash_guard(
    c: &mut PgConnection,
    actor: &RefundCommandActor,
    obligation_id: &str,
    cash_account_id: &str,
) -> Result<(), Error> {
    let shape = commerce_json_rows(
        c,
        COMMERCE_RD_SERVICE_REFUND_CASH_OWNER_SHAPE,
        &[json!(obligation_id), json!(actor.company_id)],
    )
    .await?;
    if shape.is_empty() {
        return Ok(());
    }
    let source = commerce_json_rows(
        c,
        COMMERCE_RD_SERVICE_REFUND_CASH_SOURCE,
        &[
            json!(actor.company_id),
            json!(obligation_id),
            json!(cash_account_id),
        ],
    )
    .await?;
    let Some(source_row) = source.into_iter().next() else {
        return Err(invalid(
            "REFUND_CASH_GUARD",
            "The refund cash account does not match the service cash source.",
        ));
    };
    let image = text(&source_row, "image")?;
    if !commerce_guard_ok(
        c,
        COMMERCE_RD_GUARD_SERVICE_REFUND_CASH_SOURCE,
        &[
            json!(actor.company_id),
            json!(obligation_id),
            json!(cash_account_id),
            json!(image),
        ],
    )
    .await?
    {
        return Err(invalid(
            "REFUND_CASH_GUARD",
            "The refund cash account does not match the service cash source.",
        ));
    }
    Ok(())
}

/// Export prepared instructions as CSV. Retained order: purchase,
/// treasury + read, schema validation, replay (record = command key),
/// duplicate detection, per-item instruction/payer/version/prepared
/// checks, CSV build, per-item prepared guards, commit.
pub async fn export_refund_instructions(
    c: &mut PgConnection,
    actor: &RefundCommandActor,
    facts: &RefundCommandFacts,
    command: &CommandKey,
    input: &RefundExportInput,
    now: i64,
) -> Result<RefundExportResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_purchase(facts, false)?;
    if !facts.has_read_permission {
        return Err(permission_required());
    }
    require_treasury(actor, facts)?;
    let items = validate_export_input(input).map_err(Error::from)?;
    let mut input_json = String::from("{\"instructions\":[");
    for (index, (id, version)) in items.iter().enumerate() {
        if index > 0 {
            input_json.push(',');
        }
        input_json.push_str(&format!(
            "{{\"id\":{},\"expectedVersion\":{}}}",
            json_string(id),
            version
        ));
    }
    input_json.push_str("]}");
    let request_hash = fingerprint(
        actor,
        "finance.refund.export",
        command.as_str(),
        &input_json,
    );
    if let Some(previous) =
        replay::<RefundExportResult>(c, command, "finance.refund.export", &request_hash).await?
    {
        return Ok(previous);
    }
    let mut sorted_ids: Vec<&str> = items.iter().map(|(id, _)| id.as_str()).collect();
    sorted_ids.sort();
    sorted_ids.dedup();
    if sorted_ids.len() != items.len() {
        return Err(invalid(
            "DUPLICATE_INSTRUCTION",
            "Select each instruction once.",
        ));
    }
    let mut rows: Vec<(Value, Value)> = Vec::with_capacity(items.len());
    for (id, expected_version) in &items {
        let (row, owner) = read_instruction_pair(c, actor, facts, id).await?;
        require_payer(
            actor,
            facts,
            opt_text(&owner, "created_by").as_deref(),
            opt_text(&owner, "approved_by").as_deref(),
        )?;
        check_version(&row, *expected_version)?;
        if text(&row, "status")? != "prepared" || text(&owner, "status")? != "approved" {
            return Err(conflict(
                "REFUND_NOT_PREPARED",
                "Only prepared instructions for approved obligations can be exported.",
            ));
        }
        rows.push((row, owner));
    }
    let headers = [
        "instruction_id",
        "source_return",
        "direction",
        "date",
        "currency",
        "amount",
        "company_bank_account",
        "counterparty",
        "counterparty_account",
    ];
    let mut lines: Vec<String> = vec![
        headers
            .iter()
            .map(|header| csv_cell(header))
            .collect::<Vec<_>>()
            .join(","),
    ];
    for (row, owner) in &rows {
        let values = [
            text(row, "id")?,
            opt_text(owner, "return_number").unwrap_or_default(),
            text(owner, "direction")?,
            opt_text(row, "planned_date").unwrap_or_default(),
            text(owner, "currency")?,
            minor_decimal(num(row, "amount_minor")?),
            text(row, "bank_account")?,
            opt_text(owner, "beneficiary_name").unwrap_or_default(),
            opt_text(owner, "beneficiary_account").unwrap_or_default(),
        ];
        lines.push(
            values
                .iter()
                .map(|value| csv_cell(value))
                .collect::<Vec<_>>()
                .join(","),
        );
    }
    let content = lines.join("\r\n");
    let sha256 = sha256_hex(&content);
    for (row, _) in &rows {
        if !guard_ok(
            c,
            FINANCE_GUARD_REFUND_INSTRUCTION_PREPARED,
            &[
                json!(text(row, "id")?),
                json!(actor.company_id),
                json!(num(row, "version")?),
            ],
        )
        .await?
        {
            return Err(unavailable());
        }
    }
    let mut values = vec![json!(sha256), json!(rows.len() as i64)];
    for (row, _) in &rows {
        values.push(json!(text(row, "id")?));
    }
    let result = RefundExportResult {
        id: command.as_str().to_owned(),
        format: "csv".to_owned(),
        content: content.clone(),
        sha256: sha256.clone(),
        rows: rows.len() as i64,
        confirmation_required: true,
    };
    commit(
        c,
        actor,
        RefundCommit {
            kind: EXPORT_KIND,
            values,
            key: command,
            now,
            operation: "finance.refund.export",
            record_id: command.as_str(),
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

/// Record a bank-result exception (`unknown` / `failed` / `cancelled`).
/// Retained order: purchase, `finance.read`, schema validation, replay,
/// instruction pair, version, per-outcome payer/reviewer + status gates,
/// status guard, commit.
pub async fn record_refund_exception(
    c: &mut PgConnection,
    actor: &RefundCommandActor,
    facts: &RefundCommandFacts,
    command: &CommandKey,
    instruction_id: &str,
    input: &RefundExceptionInput,
    now: i64,
) -> Result<RefundExceptionResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_purchase(facts, false)?;
    if !facts.has_read_permission {
        return Err(permission_required());
    }
    let prepared = validate_exception_input(input).map_err(Error::from)?;
    let request_hash = fingerprint(
        actor,
        "finance.refund.exception",
        instruction_id,
        &exception_input_json(&prepared),
    );
    if let Some(previous) =
        replay::<RefundExceptionResult>(c, command, "finance.refund.exception", &request_hash)
            .await?
    {
        return Ok(previous);
    }
    let (row, owner) = read_instruction_pair(c, actor, facts, instruction_id).await?;
    check_version(&row, prepared.expected_version)?;
    let status = text(&row, "status")?;
    match prepared.outcome.as_str() {
        "cancelled" => {
            require_payer(
                actor,
                facts,
                opt_text(&owner, "created_by").as_deref(),
                opt_text(&owner, "approved_by").as_deref(),
            )?;
            if status != "prepared" {
                return Err(conflict(
                    "EXPORTED_REFUND_REQUIRES_REVIEW",
                    "An exported instruction cannot be cancelled without reviewing the bank result.",
                ));
            }
        }
        "unknown" => {
            require_payer(
                actor,
                facts,
                opt_text(&owner, "created_by").as_deref(),
                opt_text(&owner, "approved_by").as_deref(),
            )?;
            if status != "exported" {
                return Err(conflict(
                    "REFUND_NOT_EXPORTED",
                    "Only exported instructions can have an uncertain bank result.",
                ));
            }
        }
        _ => {
            if !facts.has_approve_permission {
                return Err(permission_required());
            }
            if same_person(actor, opt_text(&row, "prepared_by").as_deref()) {
                return Err(forbidden(
                    "INDEPENDENT_FAILURE_REVIEW_REQUIRED",
                    "A different finance approver must verify definitive bank failure.",
                ));
            }
            if !matches!(status.as_str(), "exported" | "unknown") {
                return Err(conflict(
                    "REFUND_NOT_EXPORTED",
                    "Review an exported or uncertain instruction.",
                ));
            }
        }
    }
    if !guard_ok(
        c,
        FINANCE_GUARD_REFUND_INSTRUCTION_STATUS_VERSION,
        &[
            json!(instruction_id),
            json!(actor.company_id),
            json!(prepared.expected_version),
            json!(status),
        ],
    )
    .await?
    {
        return Err(unavailable());
    }
    let result = RefundExceptionResult {
        id: instruction_id.to_owned(),
        status: prepared.outcome.clone(),
        version: prepared.expected_version + 1,
    };
    commit(
        c,
        actor,
        RefundCommit {
            kind: EXCEPTION_KIND,
            values: vec![
            json!(prepared.outcome),
            json!(prepared.evidence),
            json!(actor.user_id),
            json!(now),
            json!(instruction_id),
            json!(now),
            json!(text(&owner, "id")?),
            ],
            key: command,
            now,
            operation: "finance.refund.exception",
            record_id: instruction_id,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

/// Minimal retained-CSV parser (quoted fields, doubled quotes, CRLF/LF).
fn parse_csv(content: &str) -> Result<Vec<Vec<String>>, Error> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut chars = content.chars().peekable();
    let mut quoted = false;
    let mut started = false;
    while let Some(ch) = chars.next() {
        started = true;
        if quoted {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                }
            } else {
                field.push(ch);
            }
        } else {
            match ch {
                '"' if field.is_empty() => quoted = true,
                ',' => {
                    row.push(std::mem::take(&mut field));
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                }
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                }
                _ => field.push(ch),
            }
        }
    }
    if quoted {
        return Err(source_changed());
    }
    if started && (!field.is_empty() || !row.is_empty()) {
        row.push(field);
        rows.push(row);
    }
    Ok(rows)
}

pub(super) struct SourceProof {
    pub(super) row: Value,
    pub(super) owner: Value,
    pub(super) account: Value,
    pub(super) chart: Value,
    pub(super) receipt: Value,
    pub(super) fingerprint: String,
}

fn business_instruction_json(row: &Value) -> String {
    let columns = [
        "id",
        "obligation_id",
        "company_id",
        "amount_minor",
        "planned_date",
        "bank_account",
        "cash_account_id",
        "fx_gain_account_id",
        "fx_loss_account_id",
        "prepared_by",
        "created_at",
        "export_hash",
        "export_command_id",
        "exported_at",
    ];
    let parts: Vec<String> = columns.iter().map(|c| value_json(row, c)).collect();
    format!("[{}]", parts.join(","))
}

fn business_owner_json(owner: &Value) -> String {
    let columns = [
        "id",
        "company_id",
        "branch_id",
        "department_id",
        "return_id",
        "billing_correction_id",
        "invoice_id",
        "source_credit_journal_id",
        "party_id",
        "currency",
        "chart_id",
        "balance_account_id",
        "amount_minor",
        "base_amount_minor",
        "created_by",
        "created_at",
        "approved_by",
        "approved_at",
        "beneficiary_name",
        "beneficiary_account",
        "approval_reason",
        "direction",
    ];
    let parts: Vec<String> = columns.iter().map(|c| value_json(owner, c)).collect();
    format!("[{}]", parts.join(","))
}

fn receipt_json(receipt: &Value) -> String {
    let columns = [
        "command_id",
        "operation",
        "actor_id",
        "request_hash",
        "record_id",
        "result_json",
        "authority_json",
        "created_at",
    ];
    let parts: Vec<String> = columns
        .iter()
        .map(|c| format!("\"{}\":{}", c, value_json(receipt, c)))
        .collect();
    format!("{{{}}}", parts.join(","))
}

fn parsed_object(raw: &Value, column: &str) -> Option<Value> {
    let text = raw.get(column)?.as_str()?;
    serde_json::from_str(text).ok()
}

/// Verified source bundle for the marked-evidence paths (retained
/// `source()`): instruction + obligation evidence + cash account + chart
/// + retained export receipt, with the source fingerprint.
pub(super) async fn source_proof(
    c: &mut PgConnection,
    actor: &RefundCommandActor,
    instruction_id: &str,
) -> Result<SourceProof, Error> {
    let row = json_row(
        c,
        RD_REFUND_INSTRUCTION_POINT,
        &[instruction_id, &actor.company_id],
    )
    .await?
    .ok_or_else(|| {
        not_found(
            "REFUND_INSTRUCTION_NOT_FOUND",
            "Refund instruction not found.",
        )
    })?;
    let obligation_id = text(&row, "obligation_id")?;
    let owner = json_row(
        c,
        FINANCE_RD_REFUND_OBLIGATION_EVIDENCE,
        &[&obligation_id, &actor.company_id],
    )
    .await?
    .ok_or_else(|| not_found("REFUND_NOT_FOUND", "Refund obligation not found."))?;
    let cash_account_id = opt_text(&row, "cash_account_id").ok_or_else(source_changed)?;
    let account = json_row(
        c,
        RD_REFUND_BANK_ACCOUNT_ROW,
        &[&cash_account_id, &actor.company_id],
    )
    .await?
    .ok_or_else(source_changed)?;
    let chart = json_row(
        c,
        RD_REFUND_BANK_CHART_ROW,
        &[&text(&owner, "chart_id")?, &actor.company_id],
    )
    .await?
    .ok_or_else(source_changed)?;
    let export_command_id = opt_text(&row, "export_command_id").ok_or_else(source_changed)?;
    let receipt = json_row(
        c,
        RD_REFUND_BANK_EXPORT_RECEIPT,
        &[&export_command_id, &actor.company_id],
    )
    .await?
    .ok_or_else(source_changed)?;
    if opt_text(&receipt, "record_id").as_deref() != Some(export_command_id.as_str())
        || opt_text(&row, "bank_account") != opt_text(&row, "cash_account_id")
        || opt_text(&account, "chart_id") != opt_text(&owner, "chart_id")
        || opt_text(&account, "currency") != opt_text(&owner, "currency")
    {
        return Err(source_changed());
    }
    let authority = parsed_object(&receipt, "authority_json").ok_or_else(source_changed)?;
    let exported = parsed_object(&receipt, "result_json").ok_or_else(source_changed)?;
    let content = exported
        .get("content")
        .and_then(Value::as_str)
        .ok_or_else(source_changed)?;
    let export_hash = opt_text(&row, "export_hash").ok_or_else(source_changed)?;
    if text(&receipt, "operation")? != "finance.refund.export"
        || authority.get("companyId").and_then(Value::as_str) != Some(actor.company_id.as_str())
        || !authority.get("branchId").is_some_and(Value::is_null)
        || !authority.get("departmentId").is_some_and(Value::is_null)
        || exported.get("id").and_then(Value::as_str)
            != Some(text(&receipt, "command_id")?.as_str())
        || exported.get("format").and_then(Value::as_str) != Some("csv")
        || exported.get("confirmationRequired") != Some(&Value::Bool(true))
        || exported.get("sha256").and_then(Value::as_str) != Some(export_hash.as_str())
        || sha256_hex(content) != export_hash
    {
        return Err(source_changed());
    }
    let parsed_rows = parse_csv(content)?;
    let headers = [
        "instruction_id",
        "source_return",
        "direction",
        "date",
        "currency",
        "amount",
        "company_bank_account",
        "counterparty",
        "counterparty_account",
    ];
    let expected_row = [
        text(&row, "id")?,
        opt_text(&owner, "return_number").unwrap_or_default(),
        text(&owner, "direction")?,
        opt_text(&row, "planned_date").unwrap_or_default(),
        text(&owner, "currency")?,
        minor_decimal(num(&row, "amount_minor")?),
        text(&row, "bank_account")?,
        opt_text(&owner, "beneficiary_name").unwrap_or_default(),
        opt_text(&owner, "beneficiary_account").unwrap_or_default(),
    ];
    let instruction_row_id = text(&row, "id")?;
    let selected: Vec<&Vec<String>> = parsed_rows
        .iter()
        .skip(1)
        .filter(|cells| {
            cells
                .first()
                .is_some_and(|first| first == &instruction_row_id)
        })
        .collect();
    let matches = parsed_rows.len() >= 2
        && parsed_rows[0] == headers
        && opt_num(&exported, "rows") == Some((parsed_rows.len() - 1) as i64)
        && selected.len() == 1
        && selected[0].len() == expected_row.len()
        && selected[0]
            .iter()
            .zip(expected_row.iter())
            .all(|(a, b)| a == b);
    if !matches {
        return Err(source_changed());
    }
    let fingerprint = sha256_hex(&format!(
        "[{},{},{}]",
        business_instruction_json(&row),
        business_owner_json(&owner),
        receipt_json(&receipt),
    ));
    Ok(SourceProof {
        row,
        owner,
        account,
        chart,
        receipt,
        fingerprint,
    })
}

fn statement_image_json(statement: &Value) -> String {
    let parts = [
        value_json(statement, "id"),
        value_json(statement, "company_id"),
        value_json(statement, "bank_account"),
        value_json(statement, "statement_number"),
        value_json(statement, "statement_date"),
        num(statement, "opening_minor").map_or_else(|_| "null".to_owned(), |v| v.to_string()),
        num(statement, "closing_minor").map_or_else(|_| "null".to_owned(), |v| v.to_string()),
        num(statement, "closing_fx_rate_micros")
            .map_or_else(|_| "null".to_owned(), |v| v.to_string()),
        num(statement, "base_closing_minor").map_or_else(|_| "null".to_owned(), |v| v.to_string()),
        value_json(statement, "source_hash"),
        value_json(statement, "imported_by"),
        num(statement, "created_at").map_or_else(|_| "null".to_owned(), |v| v.to_string()),
    ];
    format!("[{}]", parts.join(","))
}

fn row_image_json(row: &Value) -> String {
    let parts = [
        value_json(row, "id"),
        value_json(row, "statement_id"),
        value_json(row, "company_id"),
        value_json(row, "transaction_date"),
        value_json(row, "external_id"),
        value_json(row, "description"),
        num(row, "amount_minor").map_or_else(|_| "null".to_owned(), |v| v.to_string()),
        value_json(row, "currency"),
    ];
    format!("[{}]", parts.join(","))
}

pub(super) struct RetainedProof {
    pub(super) row: Value,
    pub(super) statement: Value,
    pub(super) fingerprint: String,
}

/// Retained scoped-import proof for one bank transaction (retained
/// `retained()`): marker, authority, image fingerprints and the
/// single-transaction statement count must all agree.
pub(super) async fn retained_proof(
    c: &mut PgConnection,
    actor: &RefundCommandActor,
    original: &SourceProof,
    bank_transaction_id: &str,
) -> Result<Option<RetainedProof>, Error> {
    let instruction_id = text(&original.row, "id")?;
    let found = json_row(
        c,
        RD_REFUND_BANK_RETAINED_RECEIPT,
        &[&actor.company_id, bank_transaction_id, &instruction_id],
    )
    .await?;
    let Some(found) = found else {
        return Ok(None);
    };
    let result = parsed_object(&found, "result_json");
    let statement = parsed_object(&found, "statement");
    let movement = parsed_object(&found, "movement");
    let authority = parsed_object(&found, "authority_json");
    let (Some(result), Some(statement), Some(movement), Some(authority)) =
        (result, statement, movement, authority)
    else {
        return Ok(None);
    };
    let marker = result.get("__refundInstructionBankEvidence");
    let owner_id = text(&original.owner, "id")?;
    let actor_id = opt_text(&found, "actor_id").unwrap_or_default();
    let bank_fingerprint = sha256_hex(&format!(
        "[{},{}]",
        statement_image_json(&statement),
        row_image_json(&movement)
    ));
    let command_link = opt_text(&found, "command_id").is_some_and(|command_id| {
        opt_text(&found, "record_id") == Some(format!("statement-{command_id}"))
            && opt_text(&movement, "id") == Some(format!("bankrow-{command_id}-0"))
    });
    let valid = marker.is_some_and(|marker| {
        marker.get("format").and_then(Value::as_str) == Some("refund-instruction-bank-evidence/v1")
            && marker.get("companyId").and_then(Value::as_str) == Some(actor.company_id.as_str())
            && marker.get("actorId").and_then(Value::as_str) == Some(actor_id.as_str())
            && marker.get("instructionId").and_then(Value::as_str) == Some(instruction_id.as_str())
            && marker.get("obligationId").and_then(Value::as_str) == Some(owner_id.as_str())
            && marker.get("sourceFingerprint").and_then(Value::as_str)
                == Some(original.fingerprint.as_str())
            && marker.get("bankFingerprint").and_then(Value::as_str)
                == Some(bank_fingerprint.as_str())
    }) && authority.get("companyId").and_then(Value::as_str)
        == Some(actor.company_id.as_str())
        && authority.get("branchId").is_some_and(Value::is_null)
        && authority.get("departmentId").is_some_and(Value::is_null)
        && command_link
        && result.get("refundInstructionId").and_then(Value::as_str)
            == Some(instruction_id.as_str())
        && result.get("refundObligationId").and_then(Value::as_str) == Some(owner_id.as_str())
        && result.get("bankTransactionId").and_then(Value::as_str)
            == movement.get("id").and_then(Value::as_str)
        && result.get("id").and_then(Value::as_str) == statement.get("id").and_then(Value::as_str)
        && result.get("imported").and_then(Value::as_i64) == Some(1)
        && result.get("status").and_then(Value::as_str) == Some("imported");
    if !valid {
        return Ok(None);
    }
    let statement_id = text(&statement, "id")?;
    let count = json_row(c, RD_REFUND_BANK_TRANSACTION_COUNT, &[&statement_id]).await?;
    if count.and_then(|row| opt_num(&row, "count")) != Some(1) {
        return Ok(None);
    }
    let mut row = movement.clone();
    if let (Value::Object(map), Some(account)) = (&mut row, statement.get("bank_account")) {
        map.insert("bank_account".to_owned(), account.clone());
    }
    let marker_json = marker.map_or_else(|| "null".to_owned(), |value| value.to_string());
    let fingerprint = sha256_hex(&format!(
        "[{},{},{}]",
        marker_json,
        statement_image_json(&statement),
        row_image_json(&movement),
    ));
    Ok(Some(RetainedProof {
        row,
        statement,
        fingerprint,
    }))
}

async fn reference_image(
    c: &mut PgConnection,
    actor: &RefundCommandActor,
) -> Result<String, Error> {
    let plans = [
        FINANCE_RD_REFUND_REFERENCE_MONEY_SETTINGS,
        FINANCE_RD_REFUND_REFERENCE_CURRENCY_SCALES,
        FINANCE_RD_REFUND_REFERENCE_FX_RATES,
        FINANCE_RD_REFUND_REFERENCE_BOOK_RULES,
        RD_REFUND_BANK_MAPPINGS,
    ];
    let mut parts = Vec::with_capacity(plans.len());
    for plan in plans {
        let rows = json_rows(c, plan, &[&actor.company_id]).await?;
        let images: Vec<String> = rows
            .iter()
            .map(|row| format!("{{\"image\":{}}}", value_json(row, "image")))
            .collect();
        parts.push(format!("[{}]", images.join(",")));
    }
    Ok(sha256_hex(&format!("[{}]", parts.join(","))))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum MarkedInstruction {
    Unmarked,
    Marked(Option<String>),
}

pub(super) async fn marked_instruction(
    c: &mut PgConnection,
    actor: &RefundCommandActor,
    bank_transaction_id: &str,
) -> Result<MarkedInstruction, Error> {
    let row = json_row(
        c,
        RD_REFUND_BANK_MARKED_INSTRUCTION,
        &[bank_transaction_id, &actor.company_id],
    )
    .await?;
    Ok(match row {
        None => MarkedInstruction::Unmarked,
        Some(row) => MarkedInstruction::Marked(opt_text(&row, "instruction_id")),
    })
}

fn row_digest(row: &Value) -> String {
    sha256_hex(&row.to_string())
}

fn digest_parts(parts: &[&str]) -> String {
    sha256_hex(&format!("[{}]", parts.join(",")))
}

fn proportional_carrying(base: i64, outstanding: i64, amount: i64) -> Result<i64, Error> {
    let safe = |v: i64| v.abs() <= 9_007_199_254_740_991;
    if !safe(base) || base < 0 || !safe(outstanding) || outstanding <= 0 || amount > outstanding {
        return Err(conflict(
            "REFUND_CARRYING_EVIDENCE_REQUIRED",
            "Reconcile the refund source carrying value before confirming cash.",
        ));
    }
    if amount == outstanding {
        return Ok(base);
    }
    Ok(
        ((i128::from(base) * i128::from(amount) + i128::from(outstanding / 2))
            / i128::from(outstanding)) as i64,
    )
}

struct ConfirmCore<'a> {
    command: &'a CommandKey,
    instruction_id: &'a str,
    prepared: &'a PreparedRefundConfirmation,
    strict: bool,
    now: i64,
}

/// Confirm core (retained `confirmRefundInstruction`): treasury replay,
/// bank evidence checks, optional proof binding, posted journals, money
/// snapshot, row lock, guards, payment/bank/instruction/settlement/
/// notification steps, single receipt.
async fn confirm_core(
    c: &mut PgConnection,
    actor: &RefundCommandActor,
    facts: &RefundCommandFacts,
    ports: &RefundCommandPorts<'_>,
    arg: ConfirmCore<'_>,
) -> Result<RefundConfirmResult, Error> {
    let ConfirmCore {
        command,
        instruction_id,
        prepared,
        strict,
        now,
    } = arg;
    authorize_purchase(facts, strict)?;
    if !facts.has_read_permission {
        return Err(permission_required());
    }
    require_treasury(actor, facts)?;
    let request_hash = fingerprint(
        actor,
        "finance.refund.confirm",
        instruction_id,
        &confirmation_input_json(prepared),
    );
    if let Some(previous) =
        replay::<RefundConfirmResult>(c, command, "finance.refund.confirm", &request_hash).await?
    {
        return Ok(previous);
    }
    let (row, owner) = read_instruction_pair(c, actor, facts, instruction_id).await?;
    require_payer(
        actor,
        facts,
        opt_text(&owner, "created_by").as_deref(),
        opt_text(&owner, "approved_by").as_deref(),
    )?;
    check_version(&row, prepared.expected_version)?;
    if !matches!(text(&row, "status")?.as_str(), "exported" | "unknown")
        || text(&owner, "status")? != "approved"
    {
        return Err(conflict(
            "REFUND_NOT_EXPORTED",
            "Confirm an approved exported instruction using bank evidence.",
        ));
    }
    let bank = json_row(
        c,
        RD_FIN4_BANK_TXN_ROW,
        &[&prepared.bank_transaction_id, &actor.company_id],
    )
    .await?;
    let Some(bank) = bank else {
        return Err(invalid(
            "BANK_EVIDENCE_MISMATCH",
            "Bank account, currency, direction, amount and payment date must match the instruction.",
        ));
    };
    let outgoing = text(&owner, "direction")? == "outgoing";
    let amount = num(&row, "amount_minor")?;
    let bank_amount = num(&bank, "amount_minor")?;
    let expected_bank_amount = if outgoing { -amount } else { amount };
    if text(&bank, "currency")? != text(&owner, "currency")?
        || text(&bank, "bank_account")? != text(&row, "bank_account")?
        || bank_amount != expected_bank_amount
        || text(&bank, "transaction_date")?
            < opt_text(&row, "planned_date").unwrap_or_else(|| "null".to_owned())
    {
        return Err(invalid(
            "BANK_EVIDENCE_MISMATCH",
            "Bank account, currency, direction, amount and payment date must match the instruction.",
        ));
    }
    if !prepared.attachment_set_ids.is_empty() {
        let port = ports.attachment.ok_or_else(unavailable)?;
        let sets = port
            .proof_sets(c, &actor.company_id, &prepared.attachment_set_ids)
            .await?;
        let unique: std::collections::BTreeSet<&str> = prepared
            .attachment_set_ids
            .iter()
            .map(String::as_str)
            .collect();
        let expected_ref = format!("refund-instruction:{instruction_id}");
        if sets.len() != unique.len()
            || sets.iter().any(|set| {
                set.purpose_key != "refund_proof"
                    || set.component_kind != "action"
                    || set.component_ref.as_deref() != Some(expected_ref.as_str())
            })
        {
            return Err(invalid(
                "REFUND_ATTACHMENT_PURPOSE",
                "Choose only refund proof prepared for this bank confirmation.",
            ));
        }
        port.prepare(
            c,
            actor,
            RefundAttachmentFacts {
                command_key: command.as_str(),
                binding_id: instruction_id,
                target_id: &text(&owner, "id")?,
                expected_target_version: num(&owner, "version")?,
                attachment_set_ids: prepared.attachment_set_ids.clone(),
            },
        )
        .await?;
    }
    let amount_decimal = minor_decimal(amount);
    let return_number = opt_text(&owner, "return_number").unwrap_or_default();
    let (journal_id, fx_micros) = persist_journal(
        c,
        actor,
        JournalDraft {
            chart_id: text(&owner, "chart_id")?,
            period_id: prepared.period_id.clone(),
            entry_date: text(&bank, "transaction_date")?,
            currency: text(&owner, "currency")?,
            fx_rate: None,
            is_opening: false,
            memo: format!(
                "Refund {return_number} \u{00b7} {}",
                prepared.bank_reference
            ),
            source_type: "return_refund".to_owned(),
            source_id: Some(instruction_id.to_owned()),
            lines: vec![
                JournalLineInput {
                    account_id: text(&owner, "balance_account_id")?,
                    description: None,
                    debit: if outgoing {
                        amount_decimal.clone()
                    } else {
                        "0".to_owned()
                    },
                    credit: if outgoing {
                        "0".to_owned()
                    } else {
                        amount_decimal.clone()
                    },
                    dimensions: None,
                },
                JournalLineInput {
                    account_id: text(&row, "cash_account_id")?,
                    description: None,
                    debit: if outgoing {
                        "0".to_owned()
                    } else {
                        amount_decimal.clone()
                    },
                    credit: if outgoing {
                        amount_decimal.clone()
                    } else {
                        "0".to_owned()
                    },
                    dimensions: None,
                },
            ],
        },
        command.as_str(),
        now,
    )
    .await?;
    let base_currency = fx_chart(
        c,
        actor,
        &text(&owner, "chart_id")?,
        opt_text(&row, "fx_gain_account_id").as_deref(),
        opt_text(&row, "fx_loss_account_id").as_deref(),
    )
    .await?;
    let outstanding = num(&owner, "outstanding_minor")?;
    let source_base: Option<i64> = match opt_num(&owner, "base_outstanding_minor") {
        Some(base) => Some(base),
        None if text(&owner, "currency")? == base_currency => Some(outstanding),
        None => None,
    };
    let Some(source_base) = source_base else {
        return Err(conflict(
            "REFUND_CARRYING_EVIDENCE_REQUIRED",
            "Reconcile the foreign refund source carrying value before confirming cash.",
        ));
    };
    let carrying = proportional_carrying(source_base, outstanding, amount)?;
    let cash_base_128 = (i128::from(amount) * i128::from(fx_micros) + 500_000) / 1_000_000;
    if cash_base_128.abs() > 9_007_199_254_740_991 {
        return Err(invalid(
            "MONEY_OVERFLOW",
            "Refund cash exceeds supported precision.",
        ));
    }
    let cash_base = cash_base_128 as i64;
    let difference = cash_base - carrying;
    let gain = if outgoing {
        if difference < 0 { -difference } else { 0 }
    } else if difference > 0 {
        difference
    } else {
        0
    };
    let loss = if outgoing {
        if difference > 0 { difference } else { 0 }
    } else if difference < 0 {
        -difference
    } else {
        0
    };
    let fx_account = if gain != 0 {
        opt_text(&row, "fx_gain_account_id")
    } else if loss != 0 {
        opt_text(&row, "fx_loss_account_id")
    } else {
        None
    };
    if (gain != 0 || loss != 0) && fx_account.is_none() {
        return Err(invalid(
            if gain != 0 {
                "FX_GAIN_ACCOUNT_REQUIRED"
            } else {
                "FX_LOSS_ACCOUNT_REQUIRED"
            },
            "Prepare the refund instruction with the required functional-currency realized FX account.",
        ));
    }
    let mut fx_journal_id: Option<String> = None;
    if difference != 0 {
        let control_debit = if outgoing {
            difference < 0
        } else {
            difference > 0
        };
        let difference_decimal = minor_decimal(difference.abs());
        let (fx_id, _) = persist_journal(
            c,
            actor,
            JournalDraft {
                chart_id: text(&owner, "chart_id")?,
                period_id: prepared.period_id.clone(),
                entry_date: text(&bank, "transaction_date")?,
                currency: base_currency.clone(),
                fx_rate: None,
                is_opening: false,
                memo: format!("Realized FX for refund {return_number}"),
                source_type: "return_refund_fx".to_owned(),
                source_id: Some(instruction_id.to_owned()),
                lines: vec![
                    JournalLineInput {
                        account_id: text(&owner, "balance_account_id")?,
                        description: None,
                        debit: if control_debit {
                            difference_decimal.clone()
                        } else {
                            "0".to_owned()
                        },
                        credit: if control_debit {
                            "0".to_owned()
                        } else {
                            difference_decimal.clone()
                        },
                        dimensions: None,
                    },
                    JournalLineInput {
                        account_id: fx_account.clone().ok_or_else(unavailable)?,
                        description: None,
                        debit: if loss != 0 {
                            minor_decimal(loss)
                        } else {
                            "0".to_owned()
                        },
                        credit: if gain != 0 {
                            minor_decimal(gain)
                        } else {
                            "0".to_owned()
                        },
                        dimensions: None,
                    },
                ],
            },
            &format!("{}-fx", command.as_str()),
            now,
        )
        .await?;
        fx_journal_id = Some(fx_id);
    }
    let payment_id = format!("refund-payment-{}", command.as_str());
    persist_money(
        c,
        actor,
        MoneySnapshotInput {
            source_type: "finance_payment".to_owned(),
            source_id: payment_id.clone(),
            amount_kind: "settled".to_owned(),
            transaction_date: text(&bank, "transaction_date")?,
            currency: text(&owner, "currency")?,
            currency_scale: Some(2),
            amount_units: amount,
        },
        now,
    )
    .await?;
    sqlx::query(
        "SELECT id FROM finance_refund_obligations WHERE id=$1 AND company_id=$2 FOR UPDATE",
    )
    .bind(text(&owner, "id")?)
    .bind(&actor.company_id)
    .fetch_one(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    if !guard_ok(
        c,
        FINANCE_GUARD_REFUND_INSTRUCTION_EXPORTED,
        &[
            json!(instruction_id),
            json!(actor.company_id),
            json!(prepared.expected_version),
        ],
    )
    .await?
    {
        return Err(unavailable());
    }
    if !guard_ok(
        c,
        FINANCE_GUARD_REFUND_OBLIGATION_APPROVED_FLOOR,
        &[
            json!(text(&owner, "id")?),
            json!(actor.company_id),
            json!(num(&owner, "version")?),
            json!(amount),
        ],
    )
    .await?
    {
        return Err(unavailable());
    }
    if text(&owner, "currency")? != base_currency
        && !commerce_guard_ok(
            c,
            COMMERCE_RD_GUARD_REFUND_FOREIGN_CREDIT,
            &[json!(text(&owner, "id")?), json!(source_base)],
        )
        .await?
    {
        return Err(unavailable());
    }
    if !guard_ok(
        c,
        FINANCE_GUARD_REFUND_BANK_MATCH,
        &[
            json!(prepared.bank_transaction_id),
            json!(actor.company_id),
            json!(prepared.bank_version),
            json!(expected_bank_amount),
            json!(text(&owner, "currency")?),
            json!(text(&row, "bank_account")?),
        ],
    )
    .await?
    {
        return Err(unavailable());
    }
    exec_statement(
        c,
        "INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,bank_account,status,journal_id,fx_rate_micros,base_amount_minor,fx_journal_id,created_by,approved_by,released_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,0,?,'settled',?,?,?,?,?,?,?,?,?)",
        vec![
            json!(payment_id),
            json!(actor.company_id),
            json!(text(&owner, "party_id")?),
            json!(if outgoing { "refund" } else { "receipt" }),
            json!(format!("RF-{}", command.as_str())),
            json!(text(&bank, "transaction_date")?),
            json!(text(&owner, "currency")?),
            json!(amount),
            json!(text(&row, "bank_account")?),
            json!(journal_id),
            json!(fx_micros),
            json!(cash_base),
            json!(fx_journal_id),
            json!(actor.user_id),
            json!(opt_text(&owner, "approved_by")),
            json!(actor.user_id),
            json!(now),
            json!(now),
        ],
    )
    .await?;
    exec_statement(
        c,
        "UPDATE finance_bank_transactions SET match_status='matched',matched_type='payment',matched_id=?,version=version+1 WHERE id=?",
        vec![json!(payment_id), json!(prepared.bank_transaction_id)],
    )
    .await?;
    exec_statement(
        c,
        "UPDATE finance_refund_instructions SET status='confirmed',bank_reference=?,evidence=?,payment_id=?,bank_transaction_id=?,resolved_by=?,base_carrying_minor=?,cash_base_minor=?,fx_journal_id=?,version=version+1,updated_at=? WHERE id=?",
        vec![
            json!(prepared.bank_reference),
            json!(prepared.evidence),
            json!(payment_id),
            json!(prepared.bank_transaction_id),
            json!(actor.user_id),
            json!(carrying),
            json!(cash_base),
            json!(fx_journal_id),
            json!(now),
            json!(instruction_id),
        ],
    )
    .await?;
    exec_statement(
        c,
        "UPDATE finance_refund_obligations SET outstanding_minor=outstanding_minor-?,base_outstanding_minor=COALESCE(base_outstanding_minor,?)-?,status=CASE WHEN outstanding_minor=? THEN 'settled' ELSE 'approved' END,version=version+1,updated_at=? WHERE id=?",
        vec![
            json!(amount),
            json!(source_base),
            json!(carrying),
            json!(amount),
            json!(now),
            json!(text(&owner, "id")?),
        ],
    )
    .await?;
    let notification = erpx_collaboration_server::public::notification_statement::finance_refund_notification_statement(
        c,
        &CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?,
        &text(&owner, "id")?,
        command.as_str(),
        "Refund bank evidence matched: review the remaining obligation",
        &actor.user_id,
        "completed",
    )
    .await
    .map_err(|_| unavailable())?;
    exec_statement(c, &notification.sql, notification.values.clone()).await?;
    let result = RefundConfirmResult {
        id: instruction_id.to_owned(),
        status: "confirmed".to_owned(),
        version: prepared.expected_version + 1,
        payment_id,
        journal_id,
        fx_journal_id,
        base_carrying_minor: carrying,
        cash_base_minor: cash_base,
        realized_fx_minor: gain - loss,
        bank_transaction_id: prepared.bank_transaction_id.clone(),
    };
    commit_receipt(
        c,
        actor,
        RefundReceipt {
            key: command,
            now,
            operation: "finance.refund.confirm",
            record_id: instruction_id,
            version: prepared.expected_version + 1,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

/// Confirm a refund instruction from bank evidence. Unmarked bank rows
/// take the retained fallback core; scoped rows take the strict marked
/// path (provenance, retained proof, reference image, authority and
/// post-state rechecks) exactly like the TS wrapper.
pub struct RefundConfirm<'a> {
    pub command: &'a CommandKey,
    pub instruction_id: &'a str,
    pub input: &'a RefundConfirmationInput,
    pub now: i64,
}

pub async fn confirm_refund_instruction(
    c: &mut PgConnection,
    actor: &RefundCommandActor,
    facts: &RefundCommandFacts,
    ports: &RefundCommandPorts<'_>,
    arg: RefundConfirm<'_>,
) -> Result<RefundConfirmResult, Error> {
    let RefundConfirm {
        command,
        instruction_id,
        input,
        now,
    } = arg;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let prepared = validate_confirmation_input(input).map_err(Error::from)?;
    if !facts.has_read_permission {
        return Err(permission_required());
    }
    require_treasury(actor, facts)?;
    match marked_instruction(c, actor, &prepared.bank_transaction_id).await? {
        MarkedInstruction::Unmarked => {
            confirm_core(
                c,
                actor,
                facts,
                ports,
                ConfirmCore {
                    command,
                    instruction_id,
                    prepared: &prepared,
                    strict: false,
                    now,
                },
            )
            .await
        }
        MarkedInstruction::Marked(Some(marked_id)) if marked_id == instruction_id => {
            let original = source_proof(c, actor, instruction_id).await?;
            let proof = retained_proof(c, actor, &original, &prepared.bank_transaction_id)
                .await?
                .ok_or_else(provenance_required)?;
            let references = reference_image(c, actor).await?;
            let prior = json_row(
                c,
                RD_REFUND_CONFIRM_REPLAY,
                &[command.as_str(), &actor.user_id, &actor.company_id],
            )
            .await?
            .is_some();
            let value = confirm_core(
                c,
                actor,
                facts,
                ports,
                ConfirmCore {
                    command,
                    instruction_id,
                    prepared: &prepared,
                    strict: true,
                    now,
                },
            )
            .await?;
            let after = source_proof(c, actor, instruction_id).await?;
            let final_proof =
                retained_proof(c, actor, &after, &prepared.bank_transaction_id).await?;
            let final_some = final_proof.as_ref();
            let account_chart_same =
                digest_parts(&[&row_digest(&after.account), &row_digest(&after.chart)])
                    == digest_parts(&[
                        &row_digest(&original.account),
                        &row_digest(&original.chart),
                    ]);
            let checks_ok = after.fingerprint == original.fingerprint
                && account_chart_same
                && references == reference_image(c, actor).await?
                && value.id == instruction_id
                && value.status == "confirmed"
                && value.version == prepared.expected_version + 1
                && value.payment_id == format!("refund-payment-{}", command.as_str())
                && value.bank_transaction_id == prepared.bank_transaction_id;
            if !checks_ok || final_some.is_none() {
                return Err(source_changed());
            }
            let final_ref = final_some.ok_or_else(source_changed)?;
            if row_digest(&final_ref.statement) != row_digest(&proof.statement)
                || final_ref.fingerprint != proof.fingerprint
            {
                return Err(source_changed());
            }
            if prior {
                let before = digest_parts(&[
                    &row_digest(&original.owner),
                    &row_digest(&original.row),
                    &row_digest(&proof.row),
                ]);
                let after_digest = digest_parts(&[
                    &row_digest(&after.owner),
                    &row_digest(&after.row),
                    &row_digest(&final_ref.row),
                ]);
                if before != after_digest {
                    return Err(source_changed());
                }
            } else {
                let amount = num(&original.row, "amount_minor")?;
                let remaining = num(&original.owner, "outstanding_minor")? - amount;
                let source_base: Option<i64> =
                    match opt_num(&original.owner, "base_outstanding_minor") {
                        Some(base) => Some(base),
                        None if text(&original.owner, "currency")?
                            == text(&original.chart, "base_currency")? =>
                        {
                            Some(num(&original.owner, "outstanding_minor")?)
                        }
                        None => None,
                    };
                let Some(source_base) = source_base else {
                    return Err(source_changed());
                };
                let carrying = proportional_carrying(
                    source_base,
                    num(&original.owner, "outstanding_minor")?,
                    amount,
                )
                .map_err(|_| source_changed())?;
                if value.base_carrying_minor != carrying
                    || opt_num(&after.row, "base_carrying_minor") != Some(carrying)
                    || num(&after.owner, "version")? != num(&original.owner, "version")? + 1
                    || num(&after.owner, "outstanding_minor")? != remaining
                    || opt_num(&after.owner, "base_outstanding_minor")
                        != Some(source_base - carrying)
                    || text(&after.owner, "status")?
                        != if remaining == 0 {
                            "settled"
                        } else {
                            "approved"
                        }
                    || num(&after.row, "version")? != num(&original.row, "version")? + 1
                    || text(&after.row, "status")? != "confirmed"
                    || opt_text(&after.row, "payment_id").as_deref()
                        != Some(value.payment_id.as_str())
                    || opt_text(&after.row, "bank_transaction_id").as_deref()
                        != Some(prepared.bank_transaction_id.as_str())
                {
                    return Err(source_changed());
                }
            }
            if !facts.authority_current {
                return Err(source_changed());
            }
            authorize_purchase(facts, true)?;
            Ok(value)
        }
        MarkedInstruction::Marked(_) => Err(invalid(
            "REFUND_BANK_PROVENANCE_REQUIRED",
            "This scoped bank row belongs to a different original refund instruction.",
        )),
    }
}

fn bank_evidence_command_input_json(
    prepared: &PreparedBankEvidence,
    witness: &RefundBankWitness,
) -> String {
    let mut rows = String::from("[");
    for (index, row) in prepared.rows.iter().enumerate() {
        if index > 0 {
            rows.push(',');
        }
        rows.push_str(&format!(
            "{{\"externalId\":{},\"transactionDate\":{}",
            json_string(&row.external_id),
            json_string(&row.transaction_date),
        ));
        if let Some(description) = &row.description {
            rows.push_str(&format!(",\"description\":{}", json_string(description)));
        }
        rows.push_str(&format!(
            ",\"amount\":{},\"currency\":{}}}",
            json_string(&row.amount),
            json_string(&row.currency),
        ));
    }
    rows.push(']');
    let mut out = format!(
        "{{\"bankAccountId\":{},\"statementNumber\":{},\"statementDate\":{},\"opening\":{},\"closing\":{}",
        json_string(&prepared.bank_account_id),
        json_string(&prepared.statement_number),
        json_string(&prepared.statement_date),
        json_string(&prepared.opening),
        json_string(&prepared.closing),
    );
    if let Some(fx_rate) = &prepared.closing_fx_rate {
        out.push_str(&format!(",\"closingFxRate\":{}", json_string(fx_rate)));
    }
    out.push_str(&format!(
        ",\"sourceHash\":{},\"rows\":{},\"refundInstructionId\":{},\"refundInstructionVersion\":{},\"refundInstructionSource\":{}}}",
        json_string(&prepared.source_hash),
        rows,
        json_string(&witness.instruction_id),
        witness.expected_version,
        json_string(&witness.source_fingerprint),
    ));
    out
}

/// Import the scoped bank evidence for one exported instruction through
/// the Banking port (retained `importRefundBankEvidence`). Retained
/// order: strict purchase + read/pay/write + Holding treasury scope,
/// verified source, independent payer, replay over the witness-augmented
/// bank input, evidence validation, duplicate-marker refusal, port
/// import, source/reference/retained/authority post-checks, then the
/// public receipt shape (marker stripped).
pub struct RefundEvidence<'a> {
    pub command: &'a CommandKey,
    pub instruction_id: &'a str,
    pub input: &'a RefundBankEvidenceInput,
    pub now: i64,
}

pub async fn import_refund_bank_evidence(
    c: &mut PgConnection,
    actor: &RefundCommandActor,
    facts: &RefundCommandFacts,
    ports: &RefundCommandPorts<'_>,
    arg: RefundEvidence<'_>,
) -> Result<Value, Error> {
    let RefundEvidence {
        command,
        instruction_id,
        input,
        now,
    } = arg;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_purchase(facts, true)?;
    if !facts.has_read_permission || !facts.has_pay_permission || !facts.has_write_permission {
        return Err(permission_required());
    }
    if !facts.holding_scoped || actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(forbidden(
            "COMPANY_TREASURY_REQUIRED",
            "Use the current Company Treasury assignment for this exact instruction.",
        ));
    }
    let before = source_proof(c, actor, instruction_id).await?;
    let references = reference_image(c, actor).await?;
    if same_person(actor, opt_text(&before.owner, "created_by").as_deref())
        || same_person(actor, opt_text(&before.owner, "approved_by").as_deref())
    {
        return Err(forbidden(
            "INDEPENDENT_PAYER_REQUIRED",
            "A different Company Treasury officer must import evidence for this approved obligation.",
        ));
    }
    let witness = RefundBankWitness {
        instruction_id: instruction_id.to_owned(),
        obligation_id: text(&before.owner, "id")?,
        expected_version: num(&before.row, "version")?,
        source_fingerprint: before.fingerprint.clone(),
    };
    let prepared = validate_bank_evidence_input(input).map_err(Error::from)?;
    let request_hash = fingerprint(
        actor,
        "finance.bank.import",
        &format!("statement-{}", command.as_str()),
        &bank_evidence_command_input_json(&prepared, &witness),
    );
    let (result, prior) = match replay::<Value>(c, command, "finance.bank.import", &request_hash)
        .await?
    {
        Some(previous) => (previous, true),
        None => {
            if prepared.expected_version != num(&before.row, "version")? {
                return Err(conflict(
                    "STALE_VERSION",
                    "The actual refund instruction changed. Refresh its evidence.",
                ));
            }
            if !matches!(
                text(&before.row, "status")?.as_str(),
                "exported" | "unknown"
            ) || text(&before.owner, "status")? != "approved"
            {
                return Err(conflict(
                    "REFUND_BANK_EVIDENCE_NOT_READY",
                    "Use an exported refund instruction whose original obligation remains approved.",
                ));
            }
            let bank_row = prepared.rows.first().ok_or_else(unavailable)?;
            let amount_minor = num(&before.row, "amount_minor")?;
            let observed = decimal_to_minor(&bank_row.amount)?;
            let expected_observed = if text(&before.owner, "direction")? == "outgoing" {
                -amount_minor
            } else {
                amount_minor
            };
            if amount_minor <= 0
                || text(&before.row, "bank_account")? != text(&before.row, "cash_account_id")?
                || prepared.bank_account_id != text(&before.row, "cash_account_id")?
                || bank_row.currency != text(&before.owner, "currency")?
                || observed != expected_observed
                || bank_row.transaction_date
                    < opt_text(&before.row, "planned_date").unwrap_or_default()
                || bank_row.transaction_date > prepared.statement_date
            {
                return Err(invalid(
                    "REFUND_BANK_EVIDENCE_MISMATCH",
                    "The bank observation must match this exact instruction account, direction, amount, currency and planned date.",
                ));
            }
            if json_row(
                c,
                FINANCE_RD_REFUND_BANK_DUPLICATE_MARKER,
                &[&actor.company_id, instruction_id],
            )
            .await?
            .is_some()
            {
                return Err(conflict(
                    "REFUND_BANK_EVIDENCE_ALREADY_IMPORTED",
                    "This exact instruction already has retained imported bank evidence. Review its original bank result.",
                ));
            }
            let port = ports.bank_import.ok_or_else(unavailable)?;
            let imported = port.import(c, actor, command, &witness, input, now).await?;
            (imported, false)
        }
    };
    let after = source_proof(c, actor, instruction_id).await?;
    let mut account_before = before.account.clone();
    let promoted = opt_text(&before.account, "control_kind").as_deref() == Some("none")
        && opt_text(&after.account, "control_kind").as_deref() == Some("bank")
        && opt_num(&after.account, "version") == opt_num(&before.account, "version").map(|v| v + 1)
        && opt_num(&after.account, "is_control") == Some(1);
    if promoted
        && let Value::Object(map) = &mut account_before {
            for field in ["control_kind", "is_control", "version", "updated_at"] {
                if let Some(value) = after.account.get(field) {
                    map.insert(field.to_owned(), value.clone());
                }
            }
        }
    let digest_before = digest_parts(&[
        &row_digest(&before.row),
        &row_digest(&before.owner),
        &row_digest(&before.chart),
        &row_digest(&before.receipt),
        &row_digest(&account_before),
    ]);
    let digest_after = digest_parts(&[
        &row_digest(&after.row),
        &row_digest(&after.owner),
        &row_digest(&after.chart),
        &row_digest(&after.receipt),
        &row_digest(&after.account),
    ]);
    if before.fingerprint != after.fingerprint || digest_before != digest_after {
        return Err(source_changed());
    }
    let proof =
        retained_proof(c, actor, &after, &format!("bankrow-{}-0", command.as_str())).await?;
    let Some(proof) = proof else {
        return Err(source_changed());
    };
    let clean = proof.statement.get("status").and_then(Value::as_str) == Some("imported")
        && opt_num(&proof.statement, "version") == Some(1)
        && opt_text(&proof.row, "match_status").as_deref() == Some("unmatched")
        && opt_num(&proof.row, "version") == Some(1)
        && proof.row.get("matched_type").is_some_and(Value::is_null)
        && proof.row.get("matched_id").is_some_and(Value::is_null);
    if references != reference_image(c, actor).await? || (!prior && !clean) {
        return Err(source_changed());
    }
    if !facts.authority_current {
        return Err(source_changed());
    }
    authorize_purchase(facts, true)?;
    let obligation_id = text(&before.owner, "id")?;
    if result.get("id").and_then(Value::as_str)
        != Some(format!("statement-{}", command.as_str()).as_str())
        || result.get("imported") != Some(&json!(1))
        || result.get("status").and_then(Value::as_str) != Some("imported")
        || result.get("refundInstructionId").and_then(Value::as_str) != Some(instruction_id)
        || result.get("refundObligationId").and_then(Value::as_str) != Some(obligation_id.as_str())
        || result.get("bankTransactionId").and_then(Value::as_str)
            != Some(format!("bankrow-{}-0", command.as_str()).as_str())
    {
        return Err(source_changed());
    }
    let mut public = result.clone();
    if let Value::Object(map) = &mut public {
        map.remove("__refundInstructionBankEvidence");
    }
    Ok(public)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_validation_mirrors_schemas() {
        let approval = validate_approval_input(&RefundApprovalInput {
            expected_version: 1,
            reason: "  Confirmed with beneficiary  ".to_owned(),
            beneficiary_name: "  Somsri ".to_owned(),
            beneficiary_account: " 123-456 ".to_owned(),
        })
        .unwrap();
        assert_eq!(approval.reason, "Confirmed with beneficiary");
        assert_eq!(
            approval_input_json(&approval),
            "{\"expectedVersion\":1,\"reason\":\"Confirmed with beneficiary\",\
             \"beneficiaryName\":\"Somsri\",\"beneficiaryAccount\":\"123-456\"}"
        );
        assert!(
            validate_approval_input(&RefundApprovalInput {
                expected_version: 0,
                reason: "Confirmed with beneficiary".to_owned(),
                beneficiary_name: "Somsri".to_owned(),
                beneficiary_account: "123-456".to_owned(),
            })
            .is_err()
        );
        let instruction = validate_instruction_input(&RefundInstructionInput {
            expected_version: 2,
            amount: "10.00".to_owned(),
            planned_date: "2025-01-15".to_owned(),
            bank_account: " cash-1 ".to_owned(),
            cash_account_id: "cash-1".to_owned(),
            fx_gain_account_id: None,
            fx_loss_account_id: Some("loss-1".to_owned()),
        })
        .unwrap();
        assert_eq!(
            prepare_command_input_json("obl-1", &instruction),
            "{\"obligationId\":\"obl-1\",\"expectedVersion\":2,\"amount\":\"10.00\",\
             \"plannedDate\":\"2025-01-15\",\"bankAccount\":\"cash-1\",\"cashAccountId\":\"cash-1\",\
             \"fxLossAccountId\":\"loss-1\"}"
                .replace(" ", "")
        );
        assert!(
            validate_exception_input(&RefundExceptionInput {
                expected_version: 1,
                outcome: "lost".to_owned(),
                evidence: "Bank said unknown".to_owned(),
            })
            .is_err()
        );
    }

    #[test]
    fn csv_cells_and_carrying_match_retained_rules() {
        assert_eq!(csv_cell("plain"), "\"plain\"");
        assert_eq!(csv_cell("=cmd"), "\"'=cmd\"");
        assert_eq!(csv_cell("a\"b"), "\"a\"\"b\"");
        assert_eq!(csv_cell("-5"), "\"'-5\"");
        assert_eq!(proportional_carrying(900, 300, 300).unwrap(), 900);
        assert_eq!(proportional_carrying(1000, 300, 100).unwrap(), 333);
        assert_eq!(proportional_carrying(1001, 300, 100).unwrap(), 334);
        assert!(proportional_carrying(100, 0, 1).is_err());
        assert_eq!(minor_decimal(105), "1.05");
        assert_eq!(decimal_to_minor("-12.30").unwrap(), -1230);
    }

    #[test]
    fn csv_parser_handles_quoted_cells() {
        let rows = parse_csv("\"a\",\"b\"\"c\"\r\n\"d\",\"e\nf\"\r\n").unwrap();
        assert_eq!(
            rows,
            vec![
                vec!["a".to_owned(), "b\"c".to_owned()],
                vec!["d".to_owned(), "e\nf".to_owned()]
            ]
        );
    }

    #[test]
    fn receipt_values_match_admitted_statement_arity() {
        let values = receipt_values(
            "finance.refund.confirm",
            "instruction-1",
            2,
            "fixture-a",
            123,
            "refund-key-0001",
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
            guard_sql("EXISTS(SELECT 1 FROM finance_refund_obligations WHERE id=? AND company_id=?)"),
            "SELECT (EXISTS(SELECT 1 FROM finance_refund_obligations WHERE id=$1 AND company_id=$2))"
        );
        assert_eq!(
            guard_sql("(SELECT image FROM t WHERE company_id=?)=?"),
            "SELECT ((SELECT image FROM t WHERE company_id=$1)=$2)"
        );
        assert_eq!(
            guard_sql("SELECT EXISTS(SELECT 1 FROM finance_refund_obligations WHERE id=?)"),
            "SELECT EXISTS(SELECT 1 FROM finance_refund_obligations WHERE id=$1)"
        );
    }

    #[test]
    fn commit_and_receipt_bind_authenticated_actor() {
        let source = include_str!("finance_refund_command.rs");
        let needle = ".set_actor(&actor.user_id, &actor.assignment_id)";
        let commit = source
            .split("async fn commit<T>(")
            .nth(1)
            .unwrap()
            .split("struct RefundReceipt")
            .next()
            .unwrap();
        assert!(commit.contains(needle));
        let receipt = source
            .split("async fn commit_receipt<T>(")
            .nth(1)
            .unwrap()
            .split("struct FixedClock")
            .next()
            .unwrap();
        assert!(receipt.contains(needle));
    }
}

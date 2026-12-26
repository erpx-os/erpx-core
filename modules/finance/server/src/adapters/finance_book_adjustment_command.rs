//! Native Finance book-adjustment commands (prepare, decide,
//! reverse).
//!
//! Owner successors of the retained TS chain
//! `application/book-adjustments.ts` (`prepareBookAdjustment` /
//! `decideBookAdjustment` / `reverseBookAdjustment`) over
//! `adapters/finance-book-adjustments.ts` for
//! `POST .../finance/book-adjustments` (201),
//! `POST .../finance/book-adjustments/{id}/post|reject` (200) and
//! `POST .../finance/book-adjustments/{id}/reverse` (200). The
//! reads execute the registered plans
//! `finance_rd_book_adj_journal_row`,
//! `finance_rd_book_adjustment_accounts`,
//! `finance_rd_book_adjustment_row`,
//! `finance_rd_active_chart_base_currency`,
//! `finance_rd_engine_period`,
//! `finance_rd_journal_closed_period_cover`,
//! `finance_rd_journal_active_account_ids` and
//! `finance_rd_owned_reversal_source_journal`
//! (`native_finance_read_sql.rs`) verbatim on the caller's
//! serializable unit.
//!
//! Write shape: the TS prepare commit binds the adjustment insert
//! and the decide/reverse commits bind the decision/reversal
//! steps through collaboration statement kinds that are not in
//! the Rust owner-write allow-list at HEAD, and every value would
//! in any case pass the owner-write validator's 8 KiB per-value
//! bound (`MAX_VALUE_BYTES`) that `content_json` (up to 500
//! journal lines) exceeds. Every business write therefore
//! executes here with typed binds on the caller's unit using the
//! exact collaboration statement SQL (`finance_book_adjustment_*`,
//! `finance_journal_create`, `finance_journal_line_create`,
//! `finance_reversal_journal`, `finance_reversal_lines`,
//! `finance_journal_reverse`), and the workflow receipt envelope
//! is committed through the admitted `finance_command_receipt`
//! kind with the retained TS `nativeFinanceCommandCommit` values
//! `[operation, recordId, version, userId, now, command, receipt, key]`.
//! The decide commits additionally write the retained
//! `decision_evidence` row (the TS
//! `wf_native_finance_book_adjustment_effects_4` step) after the
//! receipt so its `command_id` foreign key observes the ledger
//! row on the same unit.
//!
//! Prepares validate their draft journal (chart, period incl.
//! closed-period cover, money scales, line balance, active
//! accounts) but insert none, exactly like the TS port, which
//! builds and discards the draft journal steps; posts insert the
//! posted journal. The journal currency is always the secondary
//! chart base currency from the source evidence, so the
//! functional-currency rate is identically 1,000,000 micros and
//! no manual-rate read is needed, exactly like the TS
//! `confirmedFunctionalFx` short-circuit. Record and journal ids
//! are the TS key-derived ids (`book-adjustment-{key}`,
//! `journal-{key}` / `J-{key}`, `owned-reversal-{key}` /
//! `REV-{key}`). Replay reads `command_receipts` first: prepares
//! bind their deterministic record id and decides/reverse bind
//! the target id, recomputing the retained fingerprint (SHA-256
//! of the canonical actor/operation/record/input JSON, in the TS
//! key order), so a key replayed across the TS/Rust cutover
//! returns the stored result and a mismatched key fails 409
//! `IDEMPOTENCY_CONFLICT`. Composition owns the session, the
//! `finance.write`/`finance.approve` permissions, the
//! `finance.advanced` purchase decisions (all three operations
//! settle-existing, mirroring the TS wrappers) and the
//! serializable unit (see [`FinanceBookAdjustmentCommandFacts`]);
//! this module rechecks the decided facts and the retained guard
//! conditions through its row reads, and never mints authority.
use super::company_money_read::company_currency_scales;
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::money_snapshot::money_snapshot_scale;
use super::native_finance_read_sql::{
    FINANCE_RD_BOOK_ADJ_JOURNAL_ROW, FINANCE_RD_BOOK_ADJUSTMENT_ACCOUNTS,
    FINANCE_RD_JOURNAL_ACTIVE_ACCOUNT_IDS, FINANCE_RD_JOURNAL_CLOSED_PERIOD_COVER,
    FINANCE_RD_OWNED_REVERSAL_SOURCE_JOURNAL, RD_ACTIVE_CHART_BASE_CURRENCY, RD_BOOK_ADJUSTMENT_ROW,
    RD_ENGINE_PERIOD, read_statement,
};
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use crate::domain::money::decimal_to_units;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};
use std::collections::BTreeMap;

type Error = PgTransactionError<BusinessError>;

const RECEIPT_KIND: &str = "finance_command_receipt";
const PREPARE_OPERATION: &str = "finance.book-adjustment.prepare";
const MAX_SAFE: i64 = 9_007_199_254_740_991;

/// Exact browser request shape of one `createJournalSchema` line
/// (`lineSchema`). Unknown keys are ignored (Zod strips them);
/// the service validates ids, money strings and dimensions.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct BookAdjustmentLineInput {
    #[serde(rename = "accountId", default)]
    pub account_id: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub debit: String,
    #[serde(default)]
    pub credit: String,
    #[serde(default)]
    pub dimensions: Option<BTreeMap<String, String>>,
}

/// Exact browser request shape of `bookAdjustmentSchema`
/// (`createJournalSchema` picked to chart/period/date/lines,
/// extended with the source journal and reason).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BookAdjustmentPrepareInput {
    pub chart_id: String,
    pub period_id: String,
    pub entry_date: String,
    pub lines: Vec<BookAdjustmentLineInput>,
    pub primary_journal_id: String,
    pub reason: String,
}

/// Exact browser request shape of `financeReviewSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BookAdjustmentDecisionInput {
    pub expected_version: i64,
    pub reason: String,
}

/// Exact browser request shape of
/// `bookAdjustmentReversalSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BookAdjustmentReversalInput {
    pub expected_version: i64,
    pub reason: String,
    pub period_id: String,
    pub entry_date: String,
}

/// Validated prepare line facts: money strings pinned verbatim
/// (the TS schemas do not trim them; the money regex rejects
/// surrounding space).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedBookAdjustmentLine {
    pub account_id: String,
    pub description: Option<String>,
    pub debit: String,
    pub credit: String,
    pub dimensions: Option<BTreeMap<String, String>>,
}

/// Validated prepare facts: trimmed reason pinned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedBookAdjustment {
    pub chart_id: String,
    pub period_id: String,
    pub entry_date: String,
    pub lines: Vec<PreparedBookAdjustmentLine>,
    pub primary_journal_id: String,
    pub reason: String,
}

/// Validated decision facts: trimmed reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedBookAdjustmentDecision {
    pub expected_version: i64,
    pub reason: String,
}

/// Validated reversal facts: trimmed reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedBookAdjustmentReversal {
    pub expected_version: i64,
    pub reason: String,
    pub period_id: String,
    pub entry_date: String,
}

/// Prepare result retained by the TS prepare commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PreparedBookAdjustmentResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "sourceHash")]
    pub source_hash: String,
}

/// Decide result retained by the TS decision commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct DecidedBookAdjustmentResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "journalId")]
    pub journal_id: Option<String>,
}

/// Reverse result retained by the TS reversal commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ReversedBookAdjustmentResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "reversalJournalId")]
    pub reversal_journal_id: String,
}

/// The decided Finance actor (organization ids only; no session or
/// permission is minted here). `authority` and `iam` mirror the TS
/// WorkContext facts the retained fingerprint binds;
/// `person_user_ids` mirrors `iam.personUserIds` for the
/// independent-approver rule.
#[derive(Clone, Debug)]
pub struct FinanceBookAdjustmentCommandActor {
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
/// `finance.approve` grants and the `finance.advanced` purchase
/// decision (`withFinancePurchasedCommand` in TS) for the command
/// purpose. When package enforcement is disabled the purchase fact
/// is ignored, exactly like the TS boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinanceBookAdjustmentCommandFacts {
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

struct SourceRow {
    id: String,
    version: i64,
    status: String,
    entry_date: String,
    chart_id: String,
    base_currency: String,
}

struct EvidenceAccountRow {
    id: String,
    version: i64,
    category: String,
    currency: Option<String>,
}

struct AdjustmentRow {
    status: String,
    version: i64,
    content_json: String,
    source_hash: String,
    prepared_by: String,
    journal_id: Option<String>,
}

struct PeriodRow {
    start_date: String,
    end_date: String,
    state: String,
}

#[derive(Debug)]
struct JournalLineDraft {
    account_id: String,
    description: String,
    debit_minor: i64,
    credit_minor: i64,
    dimensions_json: String,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_BOOK_ADJUSTMENT_COMMAND_UNAVAILABLE",
        "The book adjustment command is unavailable.",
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

fn adjustment_not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "BOOK_ADJUSTMENT_NOT_FOUND",
        "Book adjustment not found.",
    )
    .into()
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

/// Snapshot lock for the tables the book-adjustment commands read
/// and write. Shared mode matches the sibling owner commands; the
/// serializable unit plus this lock retire the TS guard races.
/// The decide/reverse status+version guards are rechecked from
/// the locked row reads and predicated UPDATEs inside the
/// commands.
pub async fn lock_finance_book_adjustment_command_sources(
    c: &mut PgConnection,
) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_book_adjustments,finance_journals,finance_journal_lines,finance_charts,finance_accounts,finance_periods,finance_book_postings IN SHARE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
}

/// JS string length (UTF-16 code units), the unit Zod min/max measure.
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
    let trimmed = value.trim();
    (min..=max)
        .contains(&utf16_len(trimmed))
        .then(|| trimmed.to_owned())
}

fn id_in_range(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&utf16_len(value))
}

/// Mirror the TS `moneySchema` regex `^-?\d+(\.\d{1,6})?$`
/// (JS `\d` is ASCII digits only; no trimming).
fn valid_money(value: &str) -> bool {
    let unsigned = value.strip_prefix('-').unwrap_or(value);
    let (whole, fraction) = match unsigned.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (unsigned, None),
    };
    if whole.is_empty() || !whole.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    match fraction {
        None => true,
        Some(fraction) => {
            !fraction.is_empty()
                && fraction.chars().count() <= 6
                && !fraction.contains('.')
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        }
    }
}

/// Mirror `bookAdjustmentSchema`: chart/period ids 1..=128 UTF-16
/// units (untrimmed), a real calendar date, 2..=500 lines (account
/// ids 1..=128, descriptions at most 500, money strings, dimension
/// keys at most 80 and values at most 160), a source journal id of
/// at least one unit, and a trimmed reason of 3..=2000 units.
pub fn validate_book_adjustment_input(
    input: &BookAdjustmentPrepareInput,
) -> Result<PreparedBookAdjustment, BusinessError> {
    let fail = || BusinessError::invalid("VALIDATION_FAILED", "Review the book adjustment details.");
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(fail)?;
    if !id_in_range(&input.chart_id, 1, 128)
        || !id_in_range(&input.period_id, 1, 128)
        || !valid_date(&input.entry_date)
        || utf16_len(&input.primary_journal_id) < 1
        || !(2..=500).contains(&input.lines.len())
    {
        return Err(fail());
    }
    let mut lines = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        if !id_in_range(&line.account_id, 1, 128)
            || line
                .description
                .as_ref()
                .is_some_and(|value| utf16_len(value) > 500)
            || !valid_money(&line.debit)
            || !valid_money(&line.credit)
        {
            return Err(fail());
        }
        if let Some(dimensions) = &line.dimensions
            && dimensions
                .iter()
                .any(|(key, value)| utf16_len(key) > 80 || utf16_len(value) > 160)
            {
                return Err(fail());
            }
        lines.push(PreparedBookAdjustmentLine {
            account_id: line.account_id.clone(),
            description: line.description.clone(),
            debit: line.debit.clone(),
            credit: line.credit.clone(),
            dimensions: line.dimensions.clone(),
        });
    }
    Ok(PreparedBookAdjustment {
        chart_id: input.chart_id.clone(),
        period_id: input.period_id.clone(),
        entry_date: input.entry_date.clone(),
        lines,
        primary_journal_id: input.primary_journal_id.clone(),
        reason,
    })
}

/// Mirror `financeReviewSchema`: positive expected version and a
/// trimmed reason of 3..=2000 UTF-16 units.
pub fn validate_book_adjustment_decision_input(
    input: &BookAdjustmentDecisionInput,
) -> Result<PreparedBookAdjustmentDecision, BusinessError> {
    let fail = || BusinessError::invalid("VALIDATION_FAILED", "Review the book adjustment decision.");
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(fail)?;
    if input.expected_version < 1 {
        return Err(fail());
    }
    Ok(PreparedBookAdjustmentDecision {
        expected_version: input.expected_version,
        reason,
    })
}

/// Mirror `bookAdjustmentReversalSchema`: the review fields plus
/// a period id of at least one unit and a real calendar date.
pub fn validate_book_adjustment_reversal_input(
    input: &BookAdjustmentReversalInput,
) -> Result<PreparedBookAdjustmentReversal, BusinessError> {
    let fail = || BusinessError::invalid("VALIDATION_FAILED", "Review the book adjustment reversal.");
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(fail)?;
    if input.expected_version < 1
        || utf16_len(&input.period_id) < 1
        || !valid_date(&input.entry_date)
    {
        return Err(fail());
    }
    Ok(PreparedBookAdjustmentReversal {
        expected_version: input.expected_version,
        reason,
        period_id: input.period_id.clone(),
        entry_date: input.entry_date.clone(),
    })
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn optional_string(value: &Option<String>) -> String {
    value
        .as_deref()
        .map_or_else(|| "null".to_owned(), json_string)
}

fn dimensions_json(dimensions: &BTreeMap<String, String>) -> String {
    let items = dimensions
        .iter()
        .map(|(key, value)| format!("{}:{}", json_string(key), json_string(value)))
        .collect::<Vec<_>>()
        .join(",");
    format!("{{{items}}}")
}

/// Canonical parsed-input JSON in TS schema key order (the byte
/// shape `JSON.stringify` hashes for replay and stores as
/// `content_json`): chartId, periodId, entryDate, lines,
/// primaryJournalId, reason. Optional line keys appear only when
/// present, exactly like the Zod-parsed object.
fn prepare_input_json(prepared: &PreparedBookAdjustment) -> String {
    let lines = prepared
        .lines
        .iter()
        .map(|line| {
            let description = line
                .description
                .as_ref()
                .map_or_else(String::new, |value| format!(",\"description\":{}", json_string(value)));
            let dimensions = line
                .dimensions
                .as_ref()
                .map_or_else(String::new, |value| format!(",\"dimensions\":{}", dimensions_json(value)));
            format!(
                "{{\"accountId\":{}{},\"debit\":{},\"credit\":{}{}}}",
                json_string(&line.account_id),
                description,
                json_string(&line.debit),
                json_string(&line.credit),
                dimensions,
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\"chartId\":{},\"periodId\":{},\"entryDate\":{},\"lines\":[{}],\"primaryJournalId\":{},\"reason\":{}}}",
        json_string(&prepared.chart_id),
        json_string(&prepared.period_id),
        json_string(&prepared.entry_date),
        lines,
        json_string(&prepared.primary_journal_id),
        json_string(&prepared.reason),
    )
}

fn decision_input_json(decision: &PreparedBookAdjustmentDecision) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{}}}",
        decision.expected_version,
        json_string(&decision.reason),
    )
}

fn reversal_input_json(reversal: &PreparedBookAdjustmentReversal) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{},\"periodId\":{},\"entryDate\":{}}}",
        reversal.expected_version,
        json_string(&reversal.reason),
        json_string(&reversal.period_id),
        json_string(&reversal.entry_date),
    )
}

/// Source-row projection in plan column order (the
/// `finance_rd_book_adj_journal_row` aliases), the draft-defined
/// half of the retained source hash.
fn source_row_json(row: &SourceRow) -> String {
    format!(
        "{{\"id\":{},\"version\":{},\"status\":{},\"entry_date\":{},\"chart_id\":{},\"base_currency\":{}}}",
        json_string(&row.id),
        row.version,
        json_string(&row.status),
        json_string(&row.entry_date),
        json_string(&row.chart_id),
        json_string(&row.base_currency),
    )
}

/// Evidence-account projection in plan column order (the
/// `finance_rd_book_adjustment_accounts` aliases).
fn evidence_account_json(row: &EvidenceAccountRow) -> String {
    format!(
        "{{\"id\":{},\"version\":{},\"category\":{},\"currency\":{}}}",
        json_string(&row.id),
        row.version,
        json_string(&row.category),
        optional_string(&row.currency),
    )
}

/// Retained source hash shape: SHA-256 over
/// `{"input":…,"source":…,"accounts":[…]}`. Rust-to-Rust is
/// self-consistent; cross-cutover parity with the TS driver-row
/// projection is a lead probe (report D8).
fn source_hash_of(
    input_json: &str,
    source: &SourceRow,
    accounts: &[EvidenceAccountRow],
) -> String {
    let items = accounts
        .iter()
        .map(evidence_account_json)
        .collect::<Vec<_>>()
        .join(",");
    sha256_hex(&format!(
        "{{\"input\":{input_json},\"source\":{},\"accounts\":[{items}]}}",
        source_row_json(source),
    ))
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

/// Retained workflow fingerprint: SHA-256 of the canonical
/// actor/operation/record/input JSON in TS key order. An absent TS
/// authority omits its key; absent branch/department bind as null,
/// matching the landed collection fingerprint convention.
fn fingerprint(
    actor: &FinanceBookAdjustmentCommandActor,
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
fn authority_value(actor: &FinanceBookAdjustmentCommandActor) -> Value {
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

fn authorize_purchase(facts: &FinanceBookAdjustmentCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    Ok(())
}

fn authorize_write(facts: &FinanceBookAdjustmentCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    Ok(())
}

fn authorize_decide(facts: &FinanceBookAdjustmentCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_approve_permission {
        return Err(permission_required());
    }
    Ok(())
}

/// TS `samePerson`: the preparer, or any linked person user id.
fn same_person(actor: &FinanceBookAdjustmentCommandActor, prepared_by: &str) -> bool {
    actor.user_id == prepared_by
        || actor
            .person_user_ids
            .iter()
            .any(|linked| linked == prepared_by)
}

fn actor_coherent(actor: &FinanceBookAdjustmentCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

struct ReceiptRow {
    operation: String,
    request_hash: String,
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
                result_json: row
                    .try_get::<Option<String>, _>("result_json")?
                    .ok_or_else(unavailable)?,
            })
        })
        .transpose()
}

/// Replay port (TS `commandReplay` / `reviewReplay`): the
/// fingerprint always binds the record id the caller addresses
/// (the deterministic prepare id, or the decide/reverse target).
async fn replay_bound(
    c: &mut PgConnection,
    actor: &FinanceBookAdjustmentCommandActor,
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

struct CommitReceiptParams<'a, T> {
    c: &'a mut PgConnection,
    actor: &'a FinanceBookAdjustmentCommandActor,
    operation: &'a str,
    record_id: &'a str,
    version: i64,
    request_hash: &'a str,
    command: &'a CommandKey,
    now: i64,
    result: &'a T,
}

/// Commit the workflow receipt envelope on the caller's unit
/// through the admitted `finance_command_receipt` kind, with the
/// retained TS `nativeFinanceCommandCommit` values. The business
/// writes already executed on this unit share its transaction, so
/// receipt and effects commit or roll back together. The receipt
/// statement is a ledger-only `SELECT 1`, so only the stored
/// result is verified (the retained kind writes no business rows).
async fn commit_receipt<T>(params: CommitReceiptParams<'_, T>) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let CommitReceiptParams {
        c,
        actor,
        operation,
        record_id,
        version,
        request_hash,
        command,
        now,
        result,
    } = params;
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

async fn plan_sql(kind: &str, binds: usize) -> Result<String, Error> {
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds {
        return Err(unavailable());
    }
    Ok(postgres_sql(plan.sql))
}

async fn read_exists(c: &mut PgConnection, sql: String, binds: Vec<&str>) -> Result<bool, Error> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        query = query.bind(bind);
    }
    let exists = query.fetch_optional(&mut *c).await?;
    Ok(exists.is_some())
}

async fn fresh_id(c: &mut PgConnection) -> Result<String, Error> {
    let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
        .fetch_one(&mut *c)
        .await?;
    Ok(id)
}

/// Retained TS money-scale gate: the Company/ISO scale must
/// resolve and must be two decimals. The unresolved-scale message
/// collapses to the landed Rust static text (the TS application
/// forwards the dynamic `currencyScale` error message, which
/// `BusinessError` cannot carry); the code and status match.
async fn require_two_decimal_scale(
    c: &mut PgConnection,
    company: &str,
    currency: &str,
) -> Result<(), Error> {
    let scales = company_currency_scales(c, company).await?;
    let configured = scales.get(currency).copied();
    let scale = money_snapshot_scale(currency, configured)
        .map_err(|_| invalid("CURRENCY_SCALE_REQUIRED", "Use a configured ISO currency scale."))?;
    if scale != 2 {
        return Err(invalid(
            "FINANCE_CURRENCY_SCALE_UNSUPPORTED",
            "This Finance ledger currently accepts currencies with two minor-unit decimals. Historical amounts retain their recorded scale; use a supported currency for a new document.",
        ));
    }
    Ok(())
}

/// Posted primary journal projected into the secondary book
/// (`finance_rd_book_adj_journal_row`): the source evidence row.
async fn read_source(
    c: &mut PgConnection,
    company: &str,
    primary_journal_id: &str,
    chart_id: &str,
) -> Result<Option<SourceRow>, Error> {
    let sql = plan_sql(FINANCE_RD_BOOK_ADJ_JOURNAL_ROW, 3).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(primary_journal_id)
        .bind(company)
        .bind(chart_id)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(SourceRow {
            id: row.try_get("id")?,
            version: row.try_get("version")?,
            status: row.try_get("status")?,
            entry_date: row.try_get("entry_date")?,
            chart_id: row.try_get("chart_id")?,
            base_currency: row.try_get("base_currency")?,
        })
    })
    .transpose()
}

/// Evidence accounts (`finance_rd_book_adjustment_accounts`):
/// active, non-control accounts of the secondary chart. The
/// retained TS bind joins the deduplicated line account ids with
/// commas in first-seen order.
async fn read_evidence_accounts(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
    ids_csv: &str,
) -> Result<Vec<EvidenceAccountRow>, Error> {
    let sql = plan_sql(FINANCE_RD_BOOK_ADJUSTMENT_ACCOUNTS, 3).await?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(chart_id)
        .bind(ids_csv)
        .fetch_all(&mut *c)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(EvidenceAccountRow {
                id: row.try_get("id")?,
                version: row.try_get("version")?,
                category: row.try_get("category")?,
                currency: row.try_get("currency")?,
            })
        })
        .collect()
}

/// Adjustment row (`finance_rd_book_adjustment_row`, `SELECT *`).
async fn read_adjustment(
    c: &mut PgConnection,
    company: &str,
    id: &str,
) -> Result<Option<AdjustmentRow>, Error> {
    let sql = plan_sql(RD_BOOK_ADJUSTMENT_ROW, 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(AdjustmentRow {
            status: row.try_get("status")?,
            version: row.try_get("version")?,
            content_json: row.try_get("content_json")?,
            source_hash: row.try_get("source_hash")?,
            prepared_by: row.try_get("prepared_by")?,
            journal_id: row.try_get("journal_id")?,
        })
    })
    .transpose()
}

/// Accounting period (`finance_rd_engine_period`, `SELECT *`).
async fn read_period(
    c: &mut PgConnection,
    company: &str,
    period_id: &str,
) -> Result<Option<PeriodRow>, Error> {
    let sql = plan_sql(RD_ENGINE_PERIOD, 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(period_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(PeriodRow {
            start_date: row.try_get("start_date")?,
            end_date: row.try_get("end_date")?,
            state: row.try_get("state")?,
        })
    })
    .transpose()
}

/// Active chart base currency
/// (`finance_rd_active_chart_base_currency`); `None` is the TS
/// `CHART_NOT_FOUND` miss.
async fn read_chart_base(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
) -> Result<Option<String>, Error> {
    let sql = plan_sql(RD_ACTIVE_CHART_BASE_CURRENCY, 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(chart_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    match row {
        Some(row) => Ok(Some(row.try_get("base_currency")?)),
        None => Ok(None),
    }
}

struct Evidence {
    source: SourceRow,
    hash: String,
}

/// TS `evidence` port: posted projected source, adjustment date
/// on/after the source posting, every line account an active
/// non-control account in the source base currency, and the
/// retained source hash over input + source + accounts.
async fn evidence(
    c: &mut PgConnection,
    actor: &FinanceBookAdjustmentCommandActor,
    prepared: &PreparedBookAdjustment,
) -> Result<Evidence, Error> {
    let Some(source) = read_source(
        c,
        &actor.company_id,
        &prepared.primary_journal_id,
        &prepared.chart_id,
    )
    .await?
    else {
        return Err(conflict(
            "BOOK_SOURCE_REQUIRED",
            "Choose a currently posted source projected into this secondary book.",
        ));
    };
    if prepared.entry_date.as_str() < source.entry_date.as_str() {
        return Err(invalid(
            "BOOK_ADJUSTMENT_DATE",
            "Adjust on or after the source posting date.",
        ));
    }
    let mut ids: Vec<String> = Vec::new();
    for line in &prepared.lines {
        if !ids.contains(&line.account_id) {
            ids.push(line.account_id.clone());
        }
    }
    let accounts = read_evidence_accounts(
        c,
        &actor.company_id,
        &prepared.chart_id,
        &ids.join(","),
    )
    .await?;
    if accounts.len() != ids.len()
        || accounts
            .iter()
            .any(|account| account.currency.as_deref() != Some(source.base_currency.as_str()))
    {
        return Err(invalid(
            "BOOK_ADJUSTMENT_ACCOUNT_INVALID",
            "Use active noncontrol accounts in the secondary functional currency. Control differences require a dedicated subledger plan.",
        ));
    }
    let hash = source_hash_of(&prepare_input_json(prepared), &source, &accounts);
    Ok(Evidence { source, hash })
}

/// TS `decimalToMinor` port at scale 2 with the retained
/// `finance-policy` code mapping (both decimal messages collapse
/// to `INVALID_MONEY` there); messages are static because
/// `BusinessError` cannot carry the dynamic TS text.
fn minor_of(value: &str) -> Result<i64, Error> {
    let units = decimal_to_units(value, 2).map_err(|error| {
        let message = error.to_string();
        if message.contains("decimal") {
            invalid("INVALID_MONEY", "Money must be a decimal string.")
        } else if message.contains("places") {
            invalid("MONEY_SCALE", "Money supports at most 2 decimal places.")
        } else {
            invalid("MONEY_OVERFLOW", "Money amount is too large.")
        }
    })?;
    i64::try_from(units).map_err(|_| invalid("MONEY_OVERFLOW", "Money amount is too large."))
}

/// Retained journal line preparation: per-line money parse and
/// one-positive-side check, transaction-currency balance, safe
/// total, and both-sides presence. Base-currency conversion is
/// the identity here (transaction currency is the chart base
/// currency by construction), so the TS rounding adjustment is
/// identically zero.
fn journal_line_drafts(
    prepared: &PreparedBookAdjustment,
) -> Result<Vec<JournalLineDraft>, Error> {
    let mut drafts = Vec::with_capacity(prepared.lines.len());
    let mut debit_total: i128 = 0;
    let mut credit_total: i128 = 0;
    let mut has_debit = false;
    let mut has_credit = false;
    for line in &prepared.lines {
        let debit = minor_of(&line.debit)?;
        let credit = minor_of(&line.credit)?;
        if debit < 0 || credit < 0 || (debit > 0) == (credit > 0) {
            return Err(invalid(
                "INVALID_JOURNAL_LINE",
                "Each line requires one positive debit or credit.",
            ));
        }
        has_debit |= debit > 0;
        has_credit |= credit > 0;
        debit_total += i128::from(debit);
        credit_total += i128::from(credit);
        drafts.push(JournalLineDraft {
            account_id: line.account_id.clone(),
            description: line.description.clone().unwrap_or_default(),
            debit_minor: debit,
            credit_minor: credit,
            dimensions_json: line
                .dimensions
                .as_ref()
                .map_or_else(|| "{}".to_owned(), dimensions_json),
        });
    }
    if debit_total != credit_total {
        return Err(invalid(
            "UNBALANCED_JOURNAL",
            "Debits and credits must balance in transaction currency.",
        ));
    }
    if debit_total > i128::from(MAX_SAFE) {
        return Err(invalid(
            "MONEY_OVERFLOW",
            "The journal total exceeds supported precision.",
        ));
    }
    if !has_debit || !has_credit {
        return Err(invalid(
            "UNBALANCED_JOURNAL",
            "A journal requires both debit and credit lines.",
        ));
    }
    Ok(drafts)
}

/// Retained journal preparation (TS `prepareJournal` at
/// `sourceType: "book_adjustment"`, `isOpening: false`): active
/// chart, open period incl. closed-period cover, both money
/// scales, line balance, active posting accounts. Returns the
/// key-derived journal id/number and the prepared lines. The
/// period/chart/account guard conditions are rechecked by these
/// identical reads; `closing` counts as closed, exactly like
/// the TS `ensurePeriod` default.
async fn validate_journal(
    c: &mut PgConnection,
    actor: &FinanceBookAdjustmentCommandActor,
    prepared: &PreparedBookAdjustment,
    currency: &str,
    key: &CommandKey,
) -> Result<(String, String, Vec<JournalLineDraft>), Error> {
    let Some(base_currency) = read_chart_base(c, &actor.company_id, &prepared.chart_id).await?
    else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "CHART_NOT_FOUND",
            "Active chart not found.",
        )
        .into());
    };
    let Some(period) = read_period(c, &actor.company_id, &prepared.period_id).await? else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "PERIOD_NOT_FOUND",
            "Accounting period not found.",
        )
        .into());
    };
    if prepared.entry_date.as_str() < period.start_date.as_str()
        || prepared.entry_date.as_str() > period.end_date.as_str()
    {
        return Err(invalid(
            "DATE_OUTSIDE_PERIOD",
            "Entry date is outside the accounting period.",
        ));
    }
    if period.state == "closed" || period.state == "closing" {
        return Err(conflict(
            "PERIOD_CLOSED",
            "The accounting period does not accept postings.",
        ));
    }
    let cover_sql = plan_sql(FINANCE_RD_JOURNAL_CLOSED_PERIOD_COVER, 2).await?;
    if read_exists(c, cover_sql, vec![&actor.company_id, &prepared.entry_date]).await? {
        return Err(conflict(
            "PERIOD_CLOSED",
            "This date is covered by a closed or closing Company period. Use the next open date or independently reopen the period.",
        ));
    }
    require_two_decimal_scale(c, &actor.company_id, currency).await?;
    require_two_decimal_scale(c, &actor.company_id, &base_currency).await?;
    if currency != base_currency {
        // Unreachable by construction (the caller passes the
        // source base currency of the same chart); fail closed
        // rather than inventing an FX conversion.
        return Err(unavailable());
    }
    let drafts = journal_line_drafts(prepared)?;
    let mut account_ids: Vec<String> = Vec::new();
    for line in &drafts {
        if !account_ids.contains(&line.account_id) {
            account_ids.push(line.account_id.clone());
        }
    }
    let accounts_sql = plan_sql(FINANCE_RD_JOURNAL_ACTIVE_ACCOUNT_IDS, 3).await?;
    let valid = sqlx::query(sqlx::AssertSqlSafe(accounts_sql))
        .bind(&actor.company_id)
        .bind(&prepared.chart_id)
        .bind(account_ids.join(","))
        .fetch_all(&mut *c)
        .await?;
    if valid.len() != account_ids.len() {
        return Err(invalid(
            "ACCOUNT_INVALID",
            "Every posting account must be active and belong to this chart.",
        ));
    }
    Ok((
        format!("journal-{}", key.as_str()),
        format!("J-{}", key.as_str()),
        drafts,
    ))
}

/// Validate, then insert one posted adjustment journal with its
/// lines (`finance_journal_create` / `finance_journal_line_create`
/// statement SQL with typed binds; base minors equal transaction
/// minors at the identity rate).
#[allow(clippy::too_many_arguments)]
async fn insert_journal(
    c: &mut PgConnection,
    actor: &FinanceBookAdjustmentCommandActor,
    prepared: &PreparedBookAdjustment,
    currency: &str,
    adjustment_id: &str,
    key: &CommandKey,
    now: i64,
) -> Result<String, Error> {
    let (journal_id, number, lines) =
        validate_journal(c, actor, prepared, currency, key).await?;
    let result = sqlx::query(
        "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,is_opening,status,created_by,posted_by,posted_at,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18)",
    )
    .bind(&journal_id)
    .bind(&actor.company_id)
    .bind(&prepared.chart_id)
    .bind(&prepared.period_id)
    .bind(&number)
    .bind(&prepared.entry_date)
    .bind(currency)
    .bind(1_000_000_i64)
    .bind("book_adjustment")
    .bind(adjustment_id)
    .bind(&prepared.reason)
    .bind(0_i64)
    .bind("posted")
    .bind(&actor.user_id)
    .bind(&actor.user_id)
    .bind(now)
    .bind(now)
    .bind(now)
    .execute(&mut *c)
    .await?;
    if result.rows_affected() != 1 {
        return Err(unavailable());
    }
    for (index, line) in lines.iter().enumerate() {
        let result = sqlx::query(
            "INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
        )
        .bind(format!("{journal_id}-{index}"))
        .bind(&journal_id)
        .bind(&line.account_id)
        .bind(&line.description)
        .bind(line.debit_minor)
        .bind(line.credit_minor)
        .bind(line.debit_minor)
        .bind(line.credit_minor)
        .bind(&line.dimensions_json)
        .bind(i64::try_from(index).map_err(|_| unavailable())?)
        .execute(&mut *c)
        .await?;
        if result.rows_affected() != 1 {
            return Err(unavailable());
        }
    }
    Ok(journal_id)
}

struct InsertAdjustmentParams<'a> {
    c: &'a mut PgConnection,
    actor: &'a FinanceBookAdjustmentCommandActor,
    prepared: &'a PreparedBookAdjustment,
    id: &'a str,
    source_version: i64,
    content_json: &'a str,
    source_hash: &'a str,
    now: i64,
}

/// Insert the drafted adjustment row
/// (`finance_book_adjustment_create` statement) with typed binds;
/// the `content_json` text may exceed the owner-write per-value
/// bound, which is why this write does not ride the values array.
/// Status/version take the column defaults (`draft` / 1), exactly
/// like the TS statement.
async fn insert_adjustment(params: InsertAdjustmentParams<'_>) -> Result<(), Error> {
    let InsertAdjustmentParams {
        c,
        actor,
        prepared,
        id,
        source_version,
        content_json,
        source_hash,
        now,
    } = params;
    let result = sqlx::query(
        "INSERT INTO finance_book_adjustments(id,company_id,chart_id,primary_journal_id,source_version,content_json,source_hash,prepared_by,reason,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    )
    .bind(id)
    .bind(&actor.company_id)
    .bind(&prepared.chart_id)
    .bind(&prepared.primary_journal_id)
    .bind(source_version)
    .bind(content_json)
    .bind(source_hash)
    .bind(&actor.user_id)
    .bind(&prepared.reason)
    .bind(now)
    .bind(now)
    .execute(&mut *c)
    .await?;
    if result.rows_affected() != 1 {
        return Err(unavailable());
    }
    Ok(())
}

/// Apply the reviewed decision to the adjustment row
/// (`finance_book_adjustment_decide` statement), predicated on
/// the retained draft status+version guard; a zero-row outcome
/// is the guard failure and surfaces as the retained
/// `BOOK_ADJUSTMENT_CHANGED` conflict.
async fn apply_decision(
    c: &mut PgConnection,
    status: &str,
    actor: &FinanceBookAdjustmentCommandActor,
    journal_id: Option<&str>,
    now: i64,
    adjustment_id: &str,
    expected_version: i64,
) -> Result<(), Error> {
    let result = sqlx::query(
        "UPDATE finance_book_adjustments SET status=$1,version=$2,reviewed_by=$3,journal_id=$4,updated_at=$5 WHERE id=$6 AND status='draft' AND version=$7",
    )
    .bind(status)
    .bind(expected_version + 1)
    .bind(&actor.user_id)
    .bind(journal_id)
    .bind(now)
    .bind(adjustment_id)
    .bind(expected_version)
    .execute(&mut *c)
    .await?;
    if result.rows_affected() != 1 {
        return Err(conflict(
            "BOOK_ADJUSTMENT_CHANGED",
            "Refresh the draft before deciding.",
        ));
    }
    Ok(())
}

/// Insert the retained decision-evidence row (the TS
/// `wf_native_finance_book_adjustment_effects_4` step planned by
/// the workflow wave-3 owner as a bare
/// `INSERT INTO decision_evidence VALUES(?,?,?,?,?,?,?,?,?)`).
/// The caller runs this after the receipt commit so the
/// `command_id` foreign key observes the ledger row; a failure
/// here still rolls back the whole unit.
#[allow(clippy::too_many_arguments)]
async fn insert_decision_evidence(
    c: &mut PgConnection,
    actor: &FinanceBookAdjustmentCommandActor,
    evidence_id: &str,
    command: &CommandKey,
    adjustment_id: &str,
    operation: &str,
    expected_version: i64,
    input_hash: &str,
    now: i64,
) -> Result<(), Error> {
    let result = sqlx::query(
        "INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(evidence_id)
    .bind(command.as_str())
    .bind(adjustment_id)
    .bind(operation)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind(expected_version)
    .bind(input_hash)
    .bind(now)
    .execute(&mut *c)
    .await?;
    if result.rows_affected() != 1 {
        return Err(unavailable());
    }
    Ok(())
}

/// Prepare a secondary-book adjustment draft on the caller's
/// open serializable transaction (lock the sources first with
/// [`lock_finance_book_adjustment_command_sources`]). Retained
/// order: purchase + write permission, schema validation,
/// replay, source evidence (source, adjustment date, evidence
/// accounts, source hash), journal validation without insertion,
/// then the draft row and receipt writes.
pub async fn prepare_book_adjustment(
    c: &mut PgConnection,
    actor: &FinanceBookAdjustmentCommandActor,
    facts: &FinanceBookAdjustmentCommandFacts,
    command: &CommandKey,
    input: &BookAdjustmentPrepareInput,
    now: i64,
) -> Result<PreparedBookAdjustmentResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    let prepared = validate_book_adjustment_input(input).map_err(Error::from)?;
    let input_json = prepare_input_json(&prepared);
    let id = format!("book-adjustment-{}", command.as_str());
    if let Some(raw) = replay_bound(c, actor, command, PREPARE_OPERATION, &id, &input_json).await?
    {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let found = evidence(c, actor, &prepared).await?;
    validate_journal(c, actor, &prepared, &found.source.base_currency, command).await?;
    insert_adjustment(InsertAdjustmentParams {
        c,
        actor,
        prepared: &prepared,
        id: &id,
        source_version: found.source.version,
        content_json: &input_json,
        source_hash: &found.hash,
        now,
    })
    .await?;
    let result = PreparedBookAdjustmentResult {
        id: id.clone(),
        status: "draft".to_owned(),
        version: 1,
        source_hash: found.hash.clone(),
    };
    let request_hash = fingerprint(actor, PREPARE_OPERATION, &id, &input_json);
    commit_receipt(CommitReceiptParams {
        c,
        actor,
        operation: PREPARE_OPERATION,
        record_id: &id,
        version: 1,
        request_hash: &request_hash,
        command,
        now,
        result: &result,
    })
    .await
}

pub struct DecideBookAdjustmentParams<'a> {
    pub c: &'a mut PgConnection,
    pub actor: &'a FinanceBookAdjustmentCommandActor,
    pub facts: &'a FinanceBookAdjustmentCommandFacts,
    pub command: &'a CommandKey,
    pub adjustment_id: &'a str,
    pub action: &'a str,
    pub input: &'a BookAdjustmentDecisionInput,
    pub now: i64,
}

/// Decide a book-adjustment draft (`post` / `reject`) on the
/// caller's open serializable transaction. Retained order:
/// purchase + approve permission, schema validation, replay,
/// adjustment row, draft/version check, independent approver,
/// stored content parse (both actions), post-only source
/// re-evidence and hash check, posted journal (post only), then
/// the decision, receipt and decision-evidence writes. The
/// retained draft guard condition is rechecked from the row read
/// and predicated UPDATE.
#[allow(clippy::too_many_lines)]
pub async fn decide_book_adjustment(
    params: DecideBookAdjustmentParams<'_>,
) -> Result<DecidedBookAdjustmentResult, Error> {
    let DecideBookAdjustmentParams {
        c,
        actor,
        facts,
        command,
        adjustment_id,
        action,
        input,
        now,
    } = params;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let (status, operation) = match action {
        "post" => ("posted", "finance.book-adjustment.post"),
        "reject" => ("rejected", "finance.book-adjustment.reject"),
        _ => {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Review the book adjustment decision.",
            ))
        }
    };
    authorize_decide(facts)?;
    let decision = validate_book_adjustment_decision_input(input).map_err(Error::from)?;
    let input_json = decision_input_json(&decision);
    if let Some(raw) =
        replay_bound(c, actor, command, operation, adjustment_id, &input_json).await?
    {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let Some(row) = read_adjustment(c, &actor.company_id, adjustment_id).await? else {
        return Err(adjustment_not_found());
    };
    if row.status != "draft" || row.version != decision.expected_version {
        return Err(conflict(
            "BOOK_ADJUSTMENT_CHANGED",
            "Refresh the draft before deciding.",
        ));
    }
    if same_person(actor, &row.prepared_by) {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "Another Finance approver must decide the book adjustment.",
        ));
    }
    // The retained TS parses the stored content for both actions
    // before the post branch; malformed stored content fails
    // closed here with the schema validation surface.
    let stored: BookAdjustmentPrepareInput =
        serde_json::from_str(&row.content_json).map_err(|_| {
            invalid("VALIDATION_FAILED", "Review the book adjustment details.")
        })?;
    let content = validate_book_adjustment_input(&stored).map_err(|_| {
        invalid("VALIDATION_FAILED", "Review the book adjustment details.")
    })?;
    let found = if action == "post" {
        Some(evidence(c, actor, &content).await?)
    } else {
        None
    };
    if let Some(found) = &found
        && found.hash != row.source_hash {
            return Err(conflict(
                "BOOK_ADJUSTMENT_SOURCE_CHANGED",
                "Source or account evidence changed. Reject and prepare a fresh adjustment.",
            ));
        }
    let journal_id = match &found {
        Some(found) => Some(
            insert_journal(
                c,
                actor,
                &content,
                &found.source.base_currency,
                adjustment_id,
                command,
                now,
            )
            .await?,
        ),
        None => None,
    };
    apply_decision(
        c,
        status,
        actor,
        journal_id.as_deref(),
        now,
        adjustment_id,
        decision.expected_version,
    )
    .await?;
    let result = DecidedBookAdjustmentResult {
        id: adjustment_id.to_owned(),
        status: status.to_owned(),
        version: decision.expected_version + 1,
        journal_id,
    };
    let request_hash = fingerprint(actor, operation, adjustment_id, &input_json);
    commit_receipt(CommitReceiptParams {
        c,
        actor,
        operation,
        record_id: adjustment_id,
        version: result.version,
        request_hash: &request_hash,
        command,
        now,
        result: &result,
    })
    .await?;
    let evidence_id = fresh_id(c).await?;
    // Evidence after the receipt: the `command_id` foreign key
    // observes the ledger row, and a failure here still rolls
    // back the whole unit (business writes included).
    insert_decision_evidence(
        c,
        actor,
        &evidence_id,
        command,
        adjustment_id,
        operation,
        decision.expected_version,
        &sha256_hex(&input_json),
        now,
    )
    .await?;
    Ok(result)
}

const REVERSE_OPERATION: &str = "finance.book-adjustment.reverse";

/// Reverse a posted book adjustment through the owned journal
/// reversal on the caller's open serializable transaction.
/// Retained order: purchase + approve permission, schema
/// validation, replay, adjustment row, posted/version check,
/// independent approver, owned-reversal source read, reversal
/// date check, open-period recheck, then the reversal journal
/// (source type `book_adjustment`, exactly like the TS owned
/// port), swapped lines, source reversal, adjustment reversal
/// and receipt writes. No decision-evidence row is written for
/// reversals, exactly like the TS commit.
/// The retained posted guard condition is rechecked from the row
/// read and the predicated UPDATE.
#[allow(clippy::too_many_lines)]
pub async fn reverse_book_adjustment(
    c: &mut PgConnection,
    actor: &FinanceBookAdjustmentCommandActor,
    facts: &FinanceBookAdjustmentCommandFacts,
    command: &CommandKey,
    adjustment_id: &str,
    input: &BookAdjustmentReversalInput,
    now: i64,
) -> Result<ReversedBookAdjustmentResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_decide(facts)?;
    let reversal = validate_book_adjustment_reversal_input(input).map_err(Error::from)?;
    let input_json = reversal_input_json(&reversal);
    if let Some(raw) =
        replay_bound(c, actor, command, REVERSE_OPERATION, adjustment_id, &input_json).await?
    {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let Some(row) = read_adjustment(c, &actor.company_id, adjustment_id).await? else {
        return Err(adjustment_not_found());
    };
    if row.status != "posted" || row.version != reversal.expected_version {
        return Err(conflict(
            "BOOK_ADJUSTMENT_CHANGED",
            "Refresh the posted adjustment before reversing it.",
        ));
    }
    if same_person(actor, &row.prepared_by) {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "Another Finance approver must reverse the book adjustment.",
        ));
    }
    let Some(source_journal_id) = row.journal_id.clone() else {
        return Err(conflict(
            "SOURCE_JOURNAL_CHANGED",
            "The originating journal is unavailable for reversal.",
        ));
    };
    let source_sql = plan_sql(FINANCE_RD_OWNED_REVERSAL_SOURCE_JOURNAL, 4).await?;
    let source = sqlx::query(sqlx::AssertSqlSafe(source_sql))
        .bind(&source_journal_id)
        .bind(&actor.company_id)
        .bind("book_adjustment")
        .bind(adjustment_id)
        .fetch_optional(&mut *c)
        .await?;
    let Some(source) = source else {
        return Err(conflict(
            "SOURCE_JOURNAL_CHANGED",
            "The originating journal is unavailable for reversal.",
        ));
    };
    let _: i64 = source.try_get("version")?;
    let source_entry_date: String = source.try_get("entry_date")?;
    if reversal.entry_date.as_str() < source_entry_date.as_str() {
        return Err(invalid(
            "REVERSAL_BEFORE_SOURCE",
            "Reverse on or after the original accounting date.",
        ));
    }
    // Retained period-open guard rechecked as the identical open
    // period condition; any non-open or missing period surfaces
    // as the closed-period conflict (probe decides the exact TS
    // guard-failure surface).
    let period_open = match read_period(c, &actor.company_id, &reversal.period_id).await? {
        Some(period) => {
            period.state == "open"
                && reversal.entry_date.as_str() >= period.start_date.as_str()
                && reversal.entry_date.as_str() <= period.end_date.as_str()
        }
        None => false,
    };
    if !period_open {
        return Err(conflict(
            "PERIOD_CLOSED",
            "The accounting period does not accept postings.",
        ));
    }
    let reversal_id = format!("owned-reversal-{}", command.as_str());
    let inserted = sqlx::query(
        "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,status,created_by,posted_by,posted_at,created_at,updated_at) SELECT $1,company_id,chart_id,$2,$3,$4,currency,fx_rate_micros,'book_adjustment',id,$5,'posted',$6,$7,$8,$9,$10 FROM finance_journals WHERE id=$11 AND company_id=$12",
    )
    .bind(&reversal_id)
    .bind(&reversal.period_id)
    .bind(format!("REV-{}", command.as_str()))
    .bind(&reversal.entry_date)
    .bind(&reversal.reason)
    .bind(&actor.user_id)
    .bind(&actor.user_id)
    .bind(now)
    .bind(now)
    .bind(now)
    .bind(&source_journal_id)
    .bind(&actor.company_id)
    .execute(&mut *c)
    .await?;
    if inserted.rows_affected() != 1 {
        return Err(unavailable());
    }
    let lines = sqlx::query(
        "INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal) SELECT $1||'-'||ordinal,$2,account_id,description,credit_minor,debit_minor,base_credit_minor,base_debit_minor,dimension_json,ordinal FROM finance_journal_lines WHERE journal_id=$3",
    )
    .bind(&reversal_id)
    .bind(&reversal_id)
    .bind(&source_journal_id)
    .execute(&mut *c)
    .await?;
    if lines.rows_affected() == 0 {
        return Err(unavailable());
    }
    let reversed = sqlx::query(
        "UPDATE finance_journals SET status='reversed',version=version+1,reversed_by=$1,reversed_at=$2,updated_at=$3 WHERE id=$4",
    )
    .bind(&actor.user_id)
    .bind(now)
    .bind(now)
    .bind(&source_journal_id)
    .execute(&mut *c)
    .await?;
    if reversed.rows_affected() != 1 {
        return Err(unavailable());
    }
    let updated = sqlx::query(
        "UPDATE finance_book_adjustments SET status='reversed',version=version+1,reversal_journal_id=$1,reason=$2,updated_at=$3 WHERE id=$4 AND status='posted' AND version=$5",
    )
    .bind(&reversal_id)
    .bind(&reversal.reason)
    .bind(now)
    .bind(adjustment_id)
    .bind(reversal.expected_version)
    .execute(&mut *c)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(conflict(
            "BOOK_ADJUSTMENT_CHANGED",
            "Refresh the posted adjustment before reversing it.",
        ));
    }
    let result = ReversedBookAdjustmentResult {
        id: adjustment_id.to_owned(),
        status: "reversed".to_owned(),
        version: reversal.expected_version + 1,
        reversal_journal_id: reversal_id,
    };
    let request_hash = fingerprint(actor, REVERSE_OPERATION, adjustment_id, &input_json);
    commit_receipt(CommitReceiptParams {
        c,
        actor,
        operation: REVERSE_OPERATION,
        record_id: adjustment_id,
        version: result.version,
        request_hash: &request_hash,
        command,
        now,
        result: &result,
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(error: &Error) -> &str {
        match error {
            Error::Business(error) => &error.code,
            Error::Persistence(error) => error.code,
        }
    }

    fn line(account: &str, debit: &str, credit: &str) -> BookAdjustmentLineInput {
        BookAdjustmentLineInput {
            account_id: account.to_owned(),
            description: None,
            debit: debit.to_owned(),
            credit: credit.to_owned(),
            dimensions: None,
        }
    }

    fn input() -> BookAdjustmentPrepareInput {
        BookAdjustmentPrepareInput {
            chart_id: "secondary".to_owned(),
            period_id: "period-1".to_owned(),
            entry_date: "2026-02-01".to_owned(),
            lines: vec![
                line("cash-s", "125.50", "0.00"),
                line("suspense-s", "0.00", "125.50"),
            ],
            primary_journal_id: "primary-journal-1".to_owned(),
            reason: "  Correct the secondary projection.  ".to_owned(),
        }
    }

    fn actor() -> FinanceBookAdjustmentCommandActor {
        FinanceBookAdjustmentCommandActor {
            user_id: "user-1".to_owned(),
            assignment_id: "assignment-1".to_owned(),
            role: "accountant".to_owned(),
            authority: None,
            iam: None,
            company_id: "company-1".to_owned(),
            branch_id: None,
            department_id: None,
            person_user_ids: vec!["user-1-alias".to_owned()],
        }
    }

    fn facts(write: bool, approve: bool, purchased: bool, disabled: bool) -> FinanceBookAdjustmentCommandFacts {
        FinanceBookAdjustmentCommandFacts {
            has_write_permission: write,
            has_approve_permission: approve,
            purchased,
            enforcement_disabled: disabled,
        }
    }

    #[test]
    fn validate_mirrors_book_adjustment_schema() {
        let ok = validate_book_adjustment_input(&input()).unwrap();
        assert_eq!(ok.reason, "Correct the secondary projection.");
        assert_eq!(ok.lines.len(), 2);
        let mut one_line = input();
        one_line.lines.pop();
        let mut bad_date = input();
        bad_date.entry_date = "2026-02-29".to_owned();
        let mut bad_money = input();
        bad_money.lines[0].debit = "12.3456789".to_owned();
        let mut spaced_money = input();
        spaced_money.lines[0].debit = " 12.00".to_owned();
        let mut empty_source = input();
        empty_source.primary_journal_id.clear();
        let mut negative = input();
        negative.lines[0].debit = "-5.00".to_owned();
        for bad in [one_line, bad_date, bad_money, spaced_money, empty_source] {
            let error = validate_book_adjustment_input(&bad).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
        // Negative money passes the Zod schema; the journal line
        // check rejects it later (prepare-time validation).
        assert!(validate_book_adjustment_input(&negative).is_ok());
        assert_eq!(
            code(&journal_line_drafts(&validate_book_adjustment_input(&negative).unwrap()).unwrap_err()),
            "INVALID_JOURNAL_LINE"
        );
    }

    #[test]
    fn validate_mirrors_decision_and_reversal_schemas() {
        let decision = validate_book_adjustment_decision_input(&BookAdjustmentDecisionInput {
            expected_version: 1,
            reason: "  Reviewed the projection.  ".to_owned(),
        })
        .unwrap();
        assert_eq!(decision.reason, "Reviewed the projection.");
        assert!(validate_book_adjustment_decision_input(&BookAdjustmentDecisionInput {
            expected_version: 0,
            reason: "Reviewed the projection.".to_owned(),
        })
        .is_err());
        let reversal = validate_book_adjustment_reversal_input(&BookAdjustmentReversalInput {
            expected_version: 2,
            reason: "Reverse the posted adjustment.".to_owned(),
            period_id: "period-2".to_owned(),
            entry_date: "2026-03-01".to_owned(),
        })
        .unwrap();
        assert_eq!(reversal.period_id, "period-2");
        assert!(validate_book_adjustment_reversal_input(&BookAdjustmentReversalInput {
            entry_date: "2026-02-29".to_owned(),
            ..BookAdjustmentReversalInput {
                expected_version: 2,
                reason: "Reverse the posted adjustment.".to_owned(),
                period_id: "period-2".to_owned(),
                entry_date: "2026-03-01".to_owned(),
            }
        })
        .is_err());
    }

    #[test]
    fn prepare_input_json_pins_schema_key_order() {
        let prepared = validate_book_adjustment_input(&input()).unwrap();
        assert_eq!(
            prepare_input_json(&prepared),
            r#"{"chartId":"secondary","periodId":"period-1","entryDate":"2026-02-01","lines":[{"accountId":"cash-s","debit":"125.50","credit":"0.00"},{"accountId":"suspense-s","debit":"0.00","credit":"125.50"}],"primaryJournalId":"primary-journal-1","reason":"Correct the secondary projection."}"#
        );
        assert_eq!(
            decision_input_json(&PreparedBookAdjustmentDecision {
                expected_version: 1,
                reason: "Reviewed.".to_owned(),
            }),
            r#"{"expectedVersion":1,"reason":"Reviewed."}"#
        );
        assert_eq!(
            reversal_input_json(&PreparedBookAdjustmentReversal {
                expected_version: 2,
                reason: "Reverse it.".to_owned(),
                period_id: "period-2".to_owned(),
                entry_date: "2026-03-01".to_owned(),
            }),
            r#"{"expectedVersion":2,"reason":"Reverse it.","periodId":"period-2","entryDate":"2026-03-01"}"#
        );
    }

    #[test]
    fn line_drafts_balance_and_minors() {
        let prepared = validate_book_adjustment_input(&input()).unwrap();
        let drafts = journal_line_drafts(&prepared).unwrap();
        assert_eq!(drafts[0].debit_minor, 12_550);
        assert_eq!(drafts[0].credit_minor, 0);
        assert_eq!(drafts[1].credit_minor, 12_550);
        assert_eq!(drafts[0].dimensions_json, "{}");
        let mut unbalanced = input();
        unbalanced.lines[1].credit = "1.00".to_owned();
        let prepared = validate_book_adjustment_input(&unbalanced).unwrap();
        assert_eq!(
            code(&journal_line_drafts(&prepared).unwrap_err()),
            "UNBALANCED_JOURNAL"
        );
    }

    #[test]
    fn authorize_checks_purchase_before_permission() {
        assert_eq!(
            code(&authorize_write(&facts(false, false, false, false)).unwrap_err()),
            "PACKAGE_REQUIRED"
        );
        assert_eq!(
            code(&authorize_write(&facts(false, false, true, false)).unwrap_err()),
            "PERMISSION_REQUIRED"
        );
        assert_eq!(
            code(&authorize_decide(&facts(true, false, true, false)).unwrap_err()),
            "PERMISSION_REQUIRED"
        );
        assert!(authorize_decide(&facts(false, true, true, false)).is_ok());
        assert!(authorize_write(&facts(true, false, false, true)).is_ok());
    }

    #[test]
    fn same_person_covers_linked_person_ids() {
        assert!(same_person(&actor(), "user-1"));
        assert!(same_person(&actor(), "user-1-alias"));
        assert!(!same_person(&actor(), "user-2"));
    }
}

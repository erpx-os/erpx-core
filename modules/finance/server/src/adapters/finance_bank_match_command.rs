//! Native Finance bank-match commands (CSV mapping, mapped CSV import,
//! match-group propose + confirm/reverse/reject decide).
//!
//! Owner successors of the retained TS chain
//! `application/bank-automation.ts` (`createBankCsvMapping` /
//! `importMappedBankCsv` / `proposeBankMatchGroup` /
//! `decideBankMatchGroup`) over `adapters/finance-bank-automation.ts`
//! for `POST .../finance/bank-csv-mappings`,
//! `POST .../finance/bank-csv-imports`,
//! `POST .../finance/bank-match-groups` and
//! `POST .../finance/bank-match-groups/{id}/confirm|reverse|reject`.
//! The reads execute the registered plans
//! `finance_rd_bank_csv_columns`, `finance_rd_account_currency`,
//! `finance_rd_bank_imported_file`, `finance_rd_fin4_bank_txn_row`,
//! `finance_rd_bank_cash_journal_line`,
//! `finance_rd_company_tool_enabled` and the row lock
//! `finance_lock_bank_match_groups_rowu` verbatim on the caller's
//! serializable unit; the writes commit through the admitted
//! owner-write kinds `collab_bank_csv_mapping_insert`,
//! `collab_bank_import_file_insert`, `collab_bank_match_group_propose`
//! and `collab_bank_match_group_decide` with the workflow receipt
//! envelope, exactly like the TS `nativeFinanceCommit` transport.
//! The mapped CSV import delegates to the landed native statement
//! import (`prepare_bank_import` + `persist` in
//! `bank_reconciliation`) on the same unit, then records the import
//! file in the same transaction, mirroring the TS `mappedTransaction`
//! shape. Replay reads `command_receipts` first (stored-record
//! fingerprint for create/import/propose, group-id-bound for decide)
//! so a key replayed across the TS/Rust cutover returns the stored
//! result and a mismatched key fails 409 `IDEMPOTENCY_CONFLICT`.
//! Composition owns the session, permissions, the `finance.banking`
//! purchase decision and the serializable unit (see
//! [`FinanceBankMatchCommandFacts`]); this module rechecks the
//! decided facts and never mints authority.
use super::bank_reconciliation::{BankImportInput, BankImportRow, prepare_bank_import};
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::native_finance_lock_sql::{FINANCE_LOCK_BANK_MATCH_GROUPS_ROWU, lock_statement};
use super::native_finance_read_sql::{
    FINANCE_RD_COMPANY_TOOL_ENABLED, RD_ACCOUNT_CURRENCY, RD_BANK_CASH_JOURNAL_LINE,
    RD_BANK_CSV_COLUMNS, RD_BANK_IMPORTED_FILE, RD_FIN4_BANK_TXN_ROW, read_statement,
};
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use crate::application::journal::FinanceActor;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
    TimestampMillis, UserId,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};

type Error = PgTransactionError<BusinessError>;

const MAPPING_KIND: &str = "collab_bank_csv_mapping_insert";
const IMPORT_FILE_KIND: &str = "collab_bank_import_file_insert";
const PROPOSE_KIND: &str = "collab_bank_match_group_propose";
const DECIDE_KIND: &str = "collab_bank_match_group_decide";
const MAPPING_OPERATION: &str = "finance.bank-mapping.create";
const IMPORT_OPERATION: &str = "finance.bank-csv.import";
const PROPOSE_OPERATION: &str = "finance.bank-group.propose";
const TOOL: &str = "bank_automation";

/// Exact browser request shape of `bankCsvMappingSchema`. Unknown
/// keys are ignored (Zod strips them); `dateFormat` defaults to
/// `YYYY-MM-DD` in the parsed output, exactly like Zod.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BankCsvMappingInput {
    pub name: String,
    pub columns: BankCsvColumnsInput,
    pub date_format: Option<String>,
}

/// Exact browser request shape of the nested `columns` object.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct BankCsvColumnsInput {
    pub external_id: String,
    pub transaction_date: String,
    pub description: Option<String>,
    pub amount: String,
    pub currency: Option<String>,
}

/// Exact browser request shape of `bankCsvImportSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BankCsvImportInput {
    pub mapping_id: String,
    pub bank_account_id: String,
    pub statement_number: String,
    pub statement_date: String,
    pub opening: String,
    pub closing: String,
    pub closing_fx_rate: Option<String>,
    pub csv: String,
}

/// Exact browser request shape of `bankMatchGroupSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BankMatchGroupInput {
    pub bank_transaction_ids: Vec<String>,
    pub journal_line_ids: Vec<String>,
    pub reason: String,
}

/// Exact browser request shape of `financeReviewSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BankMatchDecisionInput {
    pub expected_version: i64,
    pub reason: String,
}

/// Mapping-create result retained by the TS mapping commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct CreatedBankCsvMappingResult {
    pub id: String,
}

/// Mapped-import result: the statement-import result plus `fileHash`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImportedBankCsvResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub rows: i64,
    pub imported: i64,
    pub opening_minor: i64,
    pub closing_minor: i64,
    pub file_hash: String,
}

/// Propose result retained by the TS propose commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ProposedBankMatchResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// Decide result retained by the TS decide commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct DecidedBankMatchResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// The decided Finance actor (organization ids only; no session or
/// permission is minted here). `authority` and `iam` mirror the TS
/// WorkContext facts the retained fingerprint binds;
/// `person_user_ids` mirrors `iam.personUserIds` for the
/// independent-reviewer rule; `holding_id` binds the landed native
/// statement import the mapped CSV import delegates to.
#[derive(Clone, Debug)]
pub struct FinanceBankMatchCommandActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub authority: Option<Value>,
    pub iam: Option<Value>,
    pub company_id: String,
    pub holding_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub person_user_ids: Vec<String>,
}

/// Facts composition already proved: the `finance.write` /
/// `finance.approve` grants and the `finance.banking` purchase
/// decision (`withFinancePurchasedCommand` in TS) for the command
/// purpose. When package enforcement is disabled the purchase fact
/// is ignored, exactly like the TS boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinanceBankMatchCommandFacts {
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// Validated mapping facts: trimmed name, resolved date format.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedBankCsvMapping {
    pub name: String,
    pub columns: BankCsvColumnsInput,
    pub date_format: String,
}

/// Validated mapped-import facts: trimmed statement number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedBankCsvImport {
    pub mapping_id: String,
    pub bank_account_id: String,
    pub statement_number: String,
    pub statement_date: String,
    pub opening: String,
    pub closing: String,
    pub closing_fx_rate: Option<String>,
    pub csv: String,
}

/// Validated match-group facts: trimmed reason, caller id order kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedBankMatchGroup {
    pub bank_transaction_ids: Vec<String>,
    pub journal_line_ids: Vec<String>,
    pub reason: String,
}

/// Validated decision facts: trimmed reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedBankMatchDecision {
    pub expected_version: i64,
    pub reason: String,
}

struct BankRow {
    id: String,
    version: i64,
    currency: String,
    bank_account: String,
    amount_minor: i64,
    transaction_date: String,
    match_status: String,
    external_id: String,
    matched_type: Option<String>,
    matched_id: Option<String>,
}

struct LedgerRow {
    id: String,
    account_id: String,
    debit_minor: i64,
    credit_minor: i64,
    journal_id: String,
    currency: String,
    status: String,
    version: i64,
    entry_date: String,
}

struct GroupRow {
    version: i64,
    status: String,
    source_hash: String,
    explanation_json: String,
    proposed_by: String,
}

struct SourceFacts {
    banks: Vec<BankRow>,
    lines: Vec<LedgerRow>,
    currency: String,
    account: String,
    hash: String,
}

struct Allocation {
    id: String,
    bank_id: String,
    line_id: String,
    amount: i128,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_BANK_MATCH_COMMAND_UNAVAILABLE",
        "The bank match command is unavailable.",
    )
    .into()
}

fn leak(message: String) -> &'static str {
    Box::leak(message.into_boxed_str())
}

fn invalid_mapping() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the bank CSV mapping details.")
}

fn invalid_import() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the bank CSV import details.")
}

fn invalid_group() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the bank match group details.")
}

fn invalid_decide() -> Error {
    BusinessError::invalid("VALIDATION_FAILED", "Review the bank match group decision.").into()
}

fn invalid_csv(message: String) -> Error {
    BusinessError::new(FailureKind::InvalidInput, "INVALID_CSV", leak(message)).into()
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

fn mapping_not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "BANK_MAPPING_NOT_FOUND",
        "Saved CSV mapping not found.",
    )
    .into()
}

fn account_not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "BANK_ACCOUNT_NOT_FOUND",
        "Bank account not found.",
    )
    .into()
}

fn already_imported(statement_number: &str) -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "BANK_CSV_ALREADY_IMPORTED",
        leak(format!(
            "This CSV was already imported as {statement_number}. Review the existing statement before importing another file."
        )),
    )
    .into()
}

fn group_not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "BANK_GROUP_NOT_FOUND",
        "Bank match group not found.",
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

fn stale_version() -> Error {
    conflict("STALE_VERSION", "Reload this match group before review.")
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

/// Snapshot lock for every table the bank-match commands read and
/// write, plus the statement-import delegation prerequisites
/// (`bank_reconciliation` locks the same chart/FX tables). Shared
/// mode matches the sibling owner commands; the serializable unit
/// plus this lock retire the TS guard races.
pub async fn lock_finance_bank_match_command_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_bank_csv_mappings,finance_bank_import_files,finance_bank_match_groups,finance_bank_match_allocations,finance_bank_match_targets,finance_bank_transactions,finance_bank_statements,finance_accounts,finance_charts,company_currency_scales,company_fx_rates,finance_journals,finance_journal_lines,finance_company_tools IN SHARE MODE",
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
    value.len() == 10
        && time::Date::parse(
            value,
            &time::macros::format_description!("[year]-[month]-[day]"),
        )
        .is_ok()
        && value.as_bytes().get(4) == Some(&b'-')
        && value.as_bytes().get(7) == Some(&b'-')
}

fn trimmed_in_range(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    (min..=max)
        .contains(&utf16_len(trimmed))
        .then(|| trimmed.to_owned())
}

fn min_len(value: &str, min: usize) -> bool {
    utf16_len(value) >= min
}

/// Mirror `bankCsvMappingSchema`: trimmed name 1..160, required
/// columns of at least 1 unit (untrimmed), optional columns any
/// length, `dateFormat` enum defaulting to `YYYY-MM-DD`.
pub fn validate_mapping_input(
    input: &BankCsvMappingInput,
) -> Result<PreparedBankCsvMapping, BusinessError> {
    let name = trimmed_in_range(&input.name, 1, 160).ok_or_else(invalid_mapping)?;
    let columns = &input.columns;
    if !min_len(&columns.external_id, 1)
        || !min_len(&columns.transaction_date, 1)
        || !min_len(&columns.amount, 1)
    {
        return Err(invalid_mapping());
    }
    let date_format = match input.date_format.as_deref() {
        None | Some("YYYY-MM-DD") => "YYYY-MM-DD".to_owned(),
        Some("DD/MM/YYYY") => "DD/MM/YYYY".to_owned(),
        Some(_) => return Err(invalid_mapping()),
    };
    Ok(PreparedBankCsvMapping {
        name,
        columns: columns.clone(),
        date_format,
    })
}

/// Mirror `bankCsvImportSchema`: ids of at least 1 unit, trimmed
/// statement number 1..100, a real calendar date, CSV of at most
/// 5,000,000 UTF-16 units.
pub fn validate_import_input(
    input: &BankCsvImportInput,
) -> Result<PreparedBankCsvImport, BusinessError> {
    let statement_number =
        trimmed_in_range(&input.statement_number, 1, 100).ok_or_else(invalid_import)?;
    if !min_len(&input.mapping_id, 1)
        || !min_len(&input.bank_account_id, 1)
        || !valid_date(&input.statement_date)
        || utf16_len(&input.csv) > 5_000_000
    {
        return Err(invalid_import());
    }
    Ok(PreparedBankCsvImport {
        mapping_id: input.mapping_id.clone(),
        bank_account_id: input.bank_account_id.clone(),
        statement_number,
        statement_date: input.statement_date.clone(),
        opening: input.opening.clone(),
        closing: input.closing.clone(),
        closing_fx_rate: input.closing_fx_rate.clone(),
        csv: input.csv.clone(),
    })
}

fn valid_ids(ids: &[String]) -> bool {
    (1..=100).contains(&ids.len())
        && ids.iter().all(|id| min_len(id, 1))
        && ids.iter().collect::<BTreeSet<_>>().len() == ids.len()
}

/// Mirror `bankMatchGroupSchema`: 1..100 unique ids per side and a
/// trimmed reason of 3..2000 UTF-16 units.
pub fn validate_group_input(
    input: &BankMatchGroupInput,
) -> Result<PreparedBankMatchGroup, BusinessError> {
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(invalid_group)?;
    if !valid_ids(&input.bank_transaction_ids) || !valid_ids(&input.journal_line_ids) {
        return Err(invalid_group());
    }
    Ok(PreparedBankMatchGroup {
        bank_transaction_ids: input.bank_transaction_ids.clone(),
        journal_line_ids: input.journal_line_ids.clone(),
        reason,
    })
}

/// Mirror `financeReviewSchema`: positive expected version and a
/// trimmed reason of 3..2000 UTF-16 units.
pub fn validate_decision_input(
    input: &BankMatchDecisionInput,
) -> Result<PreparedBankMatchDecision, BusinessError> {
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(|| {
        BusinessError::invalid("VALIDATION_FAILED", "Review the bank match group decision.")
    })?;
    if input.expected_version < 1 {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the bank match group decision.",
        ));
    }
    Ok(PreparedBankMatchDecision {
        expected_version: input.expected_version,
        reason,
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

fn optional_key(key: &str, value: &Option<String>) -> String {
    value.as_deref().map_or_else(String::new, |text| {
        format!(",\"{key}\":{}", json_string(text))
    })
}

/// Canonical parsed-mapping JSON in TS schema key order. This exact
/// text is the `columns_json` bind and part of the replay input.
fn mapping_json(prepared: &PreparedBankCsvMapping) -> String {
    let columns = &prepared.columns;
    format!(
        "{{\"name\":{},\"columns\":{{\"externalId\":{},\"transactionDate\":{}{},\"amount\":{}{}}},\"dateFormat\":{}}}",
        json_string(&prepared.name),
        json_string(&columns.external_id),
        json_string(&columns.transaction_date),
        optional_key("description", &columns.description),
        json_string(&columns.amount),
        optional_key("currency", &columns.currency),
        json_string(&prepared.date_format),
    )
}

/// Canonical parsed-import JSON in TS schema key order (the byte
/// shape `JSON.stringify` hashes for replay).
fn import_input_json(prepared: &PreparedBankCsvImport) -> String {
    format!(
        "{{\"mappingId\":{},\"bankAccountId\":{},\"statementNumber\":{},\"statementDate\":{},\"opening\":{},\"closing\":{}{},\"csv\":{}}}",
        json_string(&prepared.mapping_id),
        json_string(&prepared.bank_account_id),
        json_string(&prepared.statement_number),
        json_string(&prepared.statement_date),
        json_string(&prepared.opening),
        json_string(&prepared.closing),
        optional_key("closingFxRate", &prepared.closing_fx_rate),
        json_string(&prepared.csv),
    )
}

fn ids_json(ids: &[String]) -> String {
    let items: Vec<String> = ids.iter().map(|id| json_string(id)).collect();
    format!("[{}]", items.join(","))
}

/// Canonical parsed-group JSON in TS schema key order.
fn group_input_json(prepared: &PreparedBankMatchGroup) -> String {
    format!(
        "{{\"bankTransactionIds\":{},\"journalLineIds\":{},\"reason\":{}}}",
        ids_json(&prepared.bank_transaction_ids),
        ids_json(&prepared.journal_line_ids),
        json_string(&prepared.reason),
    )
}

fn decision_input_json(decision: &PreparedBankMatchDecision) -> String {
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

/// Retained workflow fingerprint: SHA-256 of the canonical
/// actor/operation/record/input JSON in TS key order (same shape as
/// the landed collection commands).
fn fingerprint(
    actor: &FinanceBankMatchCommandActor,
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
fn authority_value(actor: &FinanceBankMatchCommandActor) -> Value {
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

fn authorize_purchase(facts: &FinanceBankMatchCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    Ok(())
}

fn authorize_write(facts: &FinanceBankMatchCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    Ok(())
}

/// The TS decide binds `finance.approve` for every sub-action
/// (confirm, reverse and reject alike).
fn authorize_decide(facts: &FinanceBankMatchCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_approve_permission {
        return Err(permission_required());
    }
    Ok(())
}

/// TS `samePerson`: the proposer, or any linked person user id.
fn same_person(actor: &FinanceBankMatchCommandActor, proposed_by: &str) -> bool {
    actor.user_id == proposed_by
        || actor
            .person_user_ids
            .iter()
            .any(|linked| linked == proposed_by)
}

fn actor_coherent(actor: &FinanceBankMatchCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && !actor.holding_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

/// Duplicate-file hash input: strip one leading BOM, then CRLF to LF
/// (the TS `hash` argument normalization, in that order).
fn normalize_csv(csv: &str) -> String {
    csv.strip_prefix('\u{feff}')
        .unwrap_or(csv)
        .replace("\r\n", "\n")
}

/// Faithful port of `financeCsvRows` (finance-ui): quoted fields,
/// escaped quotes, CRLF/LF rows, blank rows dropped, header BOM
/// stripped and trimmed, every cell trimmed. Error strings match.
fn finance_csv_rows(csv: &str) -> Result<Vec<BTreeMap<String, String>>, String> {
    if utf16_len(csv) > 5_000_000 {
        return Err("CSV is too large.".to_owned());
    }
    let chars: Vec<char> = csv.chars().collect();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut ended_quote = false;
    let mut index = 0usize;
    while index < chars.len() {
        let ch = chars[index];
        if quoted {
            if ch == '"' {
                if chars.get(index + 1) == Some(&'"') {
                    cell.push('"');
                    index += 1;
                } else {
                    quoted = false;
                    ended_quote = true;
                }
            } else {
                cell.push(ch);
            }
            index += 1;
            continue;
        }
        match ch {
            '"' => {
                if !cell.is_empty() || ended_quote {
                    return Err("Invalid CSV quote.".to_owned());
                }
                quoted = true;
            }
            ',' => {
                row.push(std::mem::take(&mut cell));
                ended_quote = false;
            }
            '\n' | '\r' => {
                if ch == '\r' && chars.get(index + 1) == Some(&'\n') {
                    index += 1;
                }
                row.push(std::mem::take(&mut cell));
                ended_quote = false;
                if row.iter().any(|value| !value.is_empty()) {
                    rows.push(std::mem::take(&mut row));
                } else {
                    row.clear();
                }
            }
            _ => {
                if ended_quote {
                    return Err("Unexpected text after a quoted field.".to_owned());
                }
                cell.push(ch);
            }
        }
        index += 1;
    }
    if quoted {
        return Err("Unclosed CSV quote.".to_owned());
    }
    if !cell.is_empty() || !row.is_empty() || ended_quote {
        row.push(cell);
        if row.iter().any(|value| !value.is_empty()) {
            rows.push(row);
        }
    }
    if rows.len() < 2 || rows.len() > 10_001 {
        return Err("CSV needs a header and 1\u{2013}10,000 data rows.".to_owned());
    }
    let header: Vec<String> = rows[0]
        .iter()
        .map(|value| {
            value
                .strip_prefix('\u{feff}')
                .unwrap_or(value)
                .trim()
                .to_owned()
        })
        .collect();
    if header.iter().any(|value| value.is_empty())
        || header.iter().collect::<BTreeSet<_>>().len() != header.len()
    {
        return Err("CSV headers must be nonempty and unique.".to_owned());
    }
    let mut records = Vec::with_capacity(rows.len() - 1);
    for (offset, raw) in rows.iter().skip(1).enumerate() {
        if raw.len() != header.len() {
            return Err(format!(
                "CSV row {} has the wrong number of columns.",
                offset + 2
            ));
        }
        records.push(
            header
                .iter()
                .zip(raw.iter())
                .map(|(name, value)| (name.clone(), value.trim().to_owned()))
                .collect(),
        );
    }
    Ok(records)
}

/// Optional mapping column name; an empty/absent column means the TS
/// fallback branch (`""` description, account currency).
fn mapped_column(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|text| !text.is_empty())
}

/// Map parsed CSV records through the saved mapping and the TS row
/// schema (`externalId` 1..160, calendar date, description at most
/// 2000, amount any string, currency exactly 3 UTF-16 units).
fn map_csv_rows(
    records: &[BTreeMap<String, String>],
    mapping: &PreparedBankCsvMapping,
    account_currency: &str,
) -> Result<Vec<BankImportRow>, Error> {
    let mut rows = Vec::with_capacity(records.len());
    for record in records {
        let get = |column: &str| record.get(column);
        let date = get(&mapping.columns.transaction_date);
        let transaction_date = match date {
            Some(value) if mapping.date_format == "DD/MM/YYYY" => {
                let mut parts: Vec<&str> = value.split('/').collect();
                parts.reverse();
                Some(parts.join("-"))
            }
            other => other.cloned(),
        };
        let description = match mapped_column(&mapping.columns.description) {
            Some(column) => get(column).cloned(),
            None => Some(String::new()),
        };
        let currency = match mapped_column(&mapping.columns.currency) {
            Some(column) => get(column).map(|value| value.to_uppercase()),
            None => Some(account_currency.to_owned()),
        };
        let (external_id, amount) = (
            get(&mapping.columns.external_id),
            get(&mapping.columns.amount),
        );
        let valid = matches!(external_id, Some(value) if (1..=160).contains(&utf16_len(value)))
            && matches!(&transaction_date, Some(value) if valid_date(value))
            && matches!(&description, Some(value) if utf16_len(value) <= 2000)
            && amount.is_some()
            && matches!(&currency, Some(value) if utf16_len(value) == 3);
        if !valid {
            return Err(invalid_import().into());
        }
        rows.push(BankImportRow {
            external_id: external_id.unwrap().clone(),
            transaction_date: transaction_date.unwrap(),
            description: Some(description.unwrap()),
            amount: amount.unwrap().clone(),
            currency: currency.unwrap(),
        });
    }
    Ok(rows)
}

/// Inner statement-import command key (`${key}-statement` in TS).
fn statement_import_key(command: &CommandKey) -> String {
    format!("{}-statement", command.as_str())
}

struct FixedClock(TimestampMillis);

impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        self.0
    }
}

fn finance_actor(actor: &FinanceBankMatchCommandActor) -> Result<FinanceActor, Error> {
    Ok(FinanceActor {
        user_id: UserId::new(actor.user_id.clone()).map_err(|_| unavailable())?,
        holding_id: HoldingId::new(actor.holding_id.clone()).map_err(|_| unavailable())?,
        company_id: CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?,
        assignment_id: AssignmentId::new(actor.assignment_id.clone()).map_err(|_| unavailable())?,
    })
}

/// Shaped bank-row JSON for the retained source snapshot. The TS
/// hash binds the full `t.*` driver row; the Rust snapshot binds
/// these named fields (they include every field the workspace UI
/// renders from `source.banks`). See the lane report waiver.
fn bank_row_json(row: &BankRow) -> String {
    format!(
        "{{\"id\":{},\"version\":{},\"currency\":{},\"bank_account\":{},\"amount_minor\":{},\"transaction_date\":{},\"match_status\":{},\"external_id\":{}}}",
        json_string(&row.id),
        row.version,
        json_string(&row.currency),
        json_string(&row.bank_account),
        row.amount_minor,
        json_string(&row.transaction_date),
        json_string(&row.match_status),
        json_string(&row.external_id),
    )
}

/// Shaped journal-line JSON in registered-plan column order.
fn ledger_row_json(row: &LedgerRow) -> String {
    format!(
        "{{\"id\":{},\"account_id\":{},\"debit_minor\":{},\"credit_minor\":{},\"journal_id\":{},\"currency\":{},\"status\":{},\"version\":{},\"entry_date\":{}}}",
        json_string(&row.id),
        json_string(&row.account_id),
        row.debit_minor,
        row.credit_minor,
        json_string(&row.journal_id),
        json_string(&row.currency),
        json_string(&row.status),
        row.version,
        json_string(&row.entry_date),
    )
}

/// Retained source hash over the shaped snapshot
/// (`{banks, lines}` in TS key order).
fn source_hash(banks: &[BankRow], lines: &[LedgerRow]) -> String {
    let banks: Vec<String> = banks.iter().map(bank_row_json).collect();
    let lines: Vec<String> = lines.iter().map(ledger_row_json).collect();
    sha256_hex(&format!(
        "{{\"banks\":[{}],\"lines\":[{}]}}",
        banks.join(","),
        lines.join(",")
    ))
}

/// `explanation_json` bind: `{input, source}` in TS key order, with
/// the parsed group input in caller id order.
fn explanation_json(prepared: &PreparedBankMatchGroup, source: &SourceFacts) -> String {
    let banks: Vec<String> = source.banks.iter().map(bank_row_json).collect();
    let lines: Vec<String> = source.lines.iter().map(ledger_row_json).collect();
    format!(
        "{{\"input\":{},\"source\":{{\"banks\":[{}],\"lines\":[{}],\"currency\":{},\"account\":{},\"hash\":{}}}}}",
        group_input_json(prepared),
        banks.join(","),
        lines.join(","),
        json_string(&source.currency),
        json_string(&source.account),
        json_string(&source.hash),
    )
}

fn sign(value: i64) -> i64 {
    match value.cmp(&0) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

/// TS `sources` scope rule: one account, currency and direction for
/// every bank row, and every line in the same account/currency/
/// direction (line direction is the sign of debit minus credit).
fn scope_matches(banks: &[BankRow], lines: &[LedgerRow]) -> bool {
    let Some(first) = banks.first() else {
        return false;
    };
    let direction = sign(first.amount_minor);
    banks.iter().all(|row| {
        row.currency == first.currency
            && row.bank_account == first.bank_account
            && sign(row.amount_minor) == direction
    }) && lines.iter().all(|line| {
        let diff = i128::from(line.debit_minor) - i128::from(line.credit_minor);
        line.currency == first.currency
            && line.account_id == first.bank_account
            && i128::from(direction) == diff.signum()
    })
}

/// TS `sources` total rule (BigInt equality; i128 cannot overflow
/// for at most 100 i64 minors per side).
fn totals_match(banks: &[BankRow], lines: &[LedgerRow]) -> bool {
    let bank_total: i128 = banks.iter().map(|row| i128::from(row.amount_minor)).sum();
    let ledger_total: i128 = lines
        .iter()
        .map(|line| i128::from(line.debit_minor) - i128::from(line.credit_minor))
        .sum();
    bank_total == ledger_total
}

/// TS allocation sweep: walk bank rows in order, consuming the
/// current journal line's remaining absolute amount before moving
/// to the next line. `mint` supplies each allocation id.
fn allocate(
    banks: &[BankRow],
    lines: &[LedgerRow],
    mint: &mut dyn FnMut() -> String,
) -> Vec<Allocation> {
    let mut allocations = Vec::new();
    let Some(first) = lines.first() else {
        return allocations;
    };
    let mut target_index = 0usize;
    let mut target_remaining =
        (i128::from(first.debit_minor) - i128::from(first.credit_minor)).unsigned_abs();
    for bank in banks {
        let mut remaining = i128::from(bank.amount_minor).unsigned_abs();
        while remaining > 0 {
            let amount = remaining.min(target_remaining);
            allocations.push(Allocation {
                id: mint(),
                bank_id: bank.id.clone(),
                line_id: lines[target_index].id.clone(),
                amount: i128::try_from(amount).unwrap_or(i128::MAX),
            });
            remaining -= amount;
            target_remaining -= amount;
            if target_remaining == 0 && target_index < lines.len() - 1 {
                target_index += 1;
                let line = &lines[target_index];
                target_remaining =
                    (i128::from(line.debit_minor) - i128::from(line.credit_minor)).unsigned_abs();
            }
        }
    }
    allocations
}

fn amount_value(amount: i128) -> Value {
    i64::try_from(amount).map_or_else(|_| json!(amount.to_string()), |value| json!(value))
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

/// Create/import/propose replay (TS `replay` port): a stored
/// receipt is verified with its own record id; a miss returns
/// `None` and the caller mints the fresh record id.
async fn replay_stored(
    c: &mut PgConnection,
    actor: &FinanceBankMatchCommandActor,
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
/// binds the group id the caller is deciding.
async fn replay_decide(
    c: &mut PgConnection,
    actor: &FinanceBankMatchCommandActor,
    command: &CommandKey,
    operation: &str,
    group_id: &str,
    input_json: &str,
) -> Result<Option<String>, Error> {
    let Some(receipt) = read_receipt(c, command).await? else {
        return Ok(None);
    };
    let expected = fingerprint(actor, operation, group_id, input_json);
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

async fn fresh_id(c: &mut PgConnection) -> Result<String, Error> {
    let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
        .fetch_one(&mut *c)
        .await?;
    Ok(id)
}

struct CommitParams<'a, T> {
    c: &'a mut PgConnection,
    actor: &'a FinanceBankMatchCommandActor,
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
/// statement-row count of the kind for this shape.
async fn commit<T>(params: CommitParams<'_, T>) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let CommitParams {
        c,
        actor,
        kind,
        values,
        key,
        now,
        operation,
        record_id,
        request_hash,
        expected_rows,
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
    let outcome = execute_command(kind, values, key.as_str(), now, &mut repository)
        .await
        .map_err(Error::from)?;
    if outcome.rows != expected_rows || outcome.result.as_ref() != Some(&expected) {
        return Err(unavailable());
    }
    Ok(result.clone())
}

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

/// Saved mapping columns (`finance_rd_bank_csv_columns`).
async fn read_mapping_columns(
    c: &mut PgConnection,
    id: &str,
    company: &str,
) -> Result<Option<String>, Error> {
    let sql = plan_sql(RD_BANK_CSV_COLUMNS, 2).await?;
    sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await
        .map_err(Error::from)
}

/// Bank account currency (`finance_rd_account_currency`).
async fn read_account_currency(
    c: &mut PgConnection,
    id: &str,
    company: &str,
) -> Result<Option<String>, Error> {
    let sql = plan_sql(RD_ACCOUNT_CURRENCY, 2).await?;
    sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await
        .map_err(Error::from)
}

/// Duplicate-file probe (`finance_rd_bank_imported_file`); returns
/// the existing statement number on a hit.
async fn read_imported_file(
    c: &mut PgConnection,
    company: &str,
    account: &str,
    file_hash: &str,
) -> Result<Option<String>, Error> {
    let sql = plan_sql(RD_BANK_IMPORTED_FILE, 3).await?;
    sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(account)
        .bind(file_hash)
        .fetch_optional(&mut *c)
        .await
        .map_err(Error::from)
}

/// Bank transaction row (`finance_rd_fin4_bank_txn_row`) scoped to
/// the Company.
async fn read_bank_row(
    c: &mut PgConnection,
    id: &str,
    company: &str,
) -> Result<Option<BankRow>, Error> {
    let sql = plan_sql(RD_FIN4_BANK_TXN_ROW, 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(BankRow {
            id: row.try_get("id")?,
            version: row.try_get("version")?,
            currency: row.try_get("currency")?,
            bank_account: row.try_get("bank_account")?,
            amount_minor: row.try_get("amount_minor")?,
            transaction_date: row.try_get("transaction_date")?,
            match_status: row.try_get("match_status")?,
            external_id: row.try_get("external_id")?,
            matched_type: row.try_get("matched_type")?,
            matched_id: row.try_get("matched_id")?,
        })
    })
    .transpose()
}

/// Posted primary-book cash line (`finance_rd_bank_cash_journal_line`).
async fn read_line_row(
    c: &mut PgConnection,
    id: &str,
    company: &str,
) -> Result<Option<LedgerRow>, Error> {
    let sql = plan_sql(RD_BANK_CASH_JOURNAL_LINE, 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(LedgerRow {
            id: row.try_get("id")?,
            account_id: row.try_get("account_id")?,
            debit_minor: row.try_get("debit_minor")?,
            credit_minor: row.try_get("credit_minor")?,
            journal_id: row.try_get("journal_id")?,
            currency: row.try_get("currency")?,
            status: row.try_get("status")?,
            version: row.try_get("version")?,
            entry_date: row.try_get("entry_date")?,
        })
    })
    .transpose()
}

/// Match-group row under the registered FOR UPDATE lock plan
/// (`finance_lock_bank_match_groups_rowu`), the TS `group` port.
async fn read_group_locked(
    c: &mut PgConnection,
    id: &str,
    company: &str,
) -> Result<Option<GroupRow>, Error> {
    let plan = lock_statement(FINANCE_LOCK_BANK_MATCH_GROUPS_ROWU).ok_or_else(unavailable)?;
    if plan.bind_count != 2 {
        return Err(unavailable());
    }
    let sql = postgres_sql(plan.sql);
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(GroupRow {
            version: row.try_get("version")?,
            status: row.try_get("status")?,
            source_hash: row.try_get("source_hash")?,
            explanation_json: row.try_get("explanation_json")?,
            proposed_by: row.try_get("proposed_by")?,
        })
    })
    .transpose()
}

/// TS `sources`: read both id lists in sorted order, enforce
/// availability, one account/currency/direction, and exact totals.
async fn read_sources(
    c: &mut PgConnection,
    company: &str,
    prepared: &PreparedBankMatchGroup,
) -> Result<SourceFacts, Error> {
    let mut bank_ids = prepared.bank_transaction_ids.clone();
    bank_ids.sort();
    let mut banks = Vec::with_capacity(bank_ids.len());
    for id in &bank_ids {
        let row = read_bank_row(c, id, company).await?;
        match row {
            Some(row)
                if row.match_status != "matched"
                    && row.match_status != "ignored"
                    && row.amount_minor != 0 =>
            {
                banks.push(row);
            }
            _ => {
                return Err(conflict(
                    "BANK_ROW_UNAVAILABLE",
                    "Select unmatched nonzero bank movements.",
                ));
            }
        }
    }
    let mut line_ids = prepared.journal_line_ids.clone();
    line_ids.sort();
    let mut lines = Vec::with_capacity(line_ids.len());
    for id in &line_ids {
        match read_line_row(c, id, company).await? {
            Some(row) => lines.push(row),
            None => {
                return Err(conflict(
                    "BANK_TARGET_UNAVAILABLE",
                    "Select unmatched posted primary-book cash lines.",
                ));
            }
        }
    }
    if !scope_matches(&banks, &lines) {
        return Err(BusinessError::invalid(
            "BANK_MATCH_SCOPE",
            "Match the same bank account, currency and movement direction.",
        )
        .into());
    }
    if !totals_match(&banks, &lines) {
        return Err(BusinessError::invalid(
            "BANK_MATCH_DIFFERENCE",
            "The selected movements and posted cash lines must total exactly the same amount.",
        )
        .into());
    }
    let first = &banks[0];
    let hash = source_hash(&banks, &lines);
    Ok(SourceFacts {
        currency: first.currency.clone(),
        account: first.bank_account.clone(),
        banks,
        lines,
        hash,
    })
}

/// Positional binds of `collab_bank_csv_mapping_insert`, retained order.
fn mapping_values(
    prepared: &PreparedBankCsvMapping,
    mapping_json: &str,
    actor: &FinanceBankMatchCommandActor,
    id: &str,
    now: i64,
) -> Vec<Value> {
    vec![
        json!(id),
        json!(actor.company_id),
        json!(prepared.name),
        json!(mapping_json),
        json!(actor.user_id),
        json!(now),
    ]
}

/// Positional binds of `collab_bank_import_file_insert`, retained order.
fn import_file_values(
    actor: &FinanceBankMatchCommandActor,
    prepared: &PreparedBankCsvImport,
    file_id: &str,
    file_hash: &str,
    statement_id: &str,
    now: i64,
) -> Vec<Value> {
    vec![
        json!(file_id),
        json!(actor.company_id),
        json!(prepared.bank_account_id),
        json!(prepared.mapping_id),
        json!(file_hash),
        json!(statement_id),
        json!(now),
    ]
}

/// Positional binds of `collab_bank_match_group_propose`: the 8
/// group binds, the allocation count, then 6 binds per allocation.
fn propose_values(
    actor: &FinanceBankMatchCommandActor,
    source: &SourceFacts,
    explanation: &str,
    id: &str,
    now: i64,
    allocations: &[Allocation],
) -> Vec<Value> {
    let mut values = vec![
        json!(id),
        json!(actor.company_id),
        json!(source.currency),
        json!(source.hash),
        json!(explanation),
        json!(actor.user_id),
        json!(now),
        json!(now),
        json!(allocations.len()),
    ];
    for allocation in allocations {
        values.extend([
            json!(allocation.id),
            json!(id),
            json!(allocation.bank_id),
            json!(allocation.line_id),
            amount_value(allocation.amount),
            json!(now),
        ]);
    }
    values
}

/// Positional binds of `collab_bank_match_group_decide`: action,
/// bank count + ids, line count + ids, then the 7 decision binds.
fn decide_values(
    action: &str,
    bank_ids: &[String],
    line_ids: &[String],
    status: &str,
    actor: &FinanceBankMatchCommandActor,
    group_id: &str,
    now: i64,
) -> Vec<Value> {
    let mut values = vec![json!(action), json!(bank_ids.len())];
    values.extend(bank_ids.iter().map(|id| json!(id)));
    values.push(json!(line_ids.len()));
    values.extend(line_ids.iter().map(|id| json!(id)));
    values.extend([
        json!(status),
        json!(status),
        json!(actor.user_id),
        json!(status),
        json!(actor.user_id),
        json!(now),
        json!(group_id),
    ]);
    values
}

/// Save a bank CSV mapping on the caller's open serializable
/// transaction (lock the sources first with
/// [`lock_finance_bank_match_command_sources`]). Retained order:
/// purchase + write permission, schema validation, replay, tool
/// enabled, then the mapping commit. Result `{id}`.
pub async fn create_bank_csv_mapping(
    c: &mut PgConnection,
    actor: &FinanceBankMatchCommandActor,
    facts: &FinanceBankMatchCommandFacts,
    command: &CommandKey,
    input: &BankCsvMappingInput,
    now: i64,
) -> Result<CreatedBankCsvMappingResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    let prepared = validate_mapping_input(input).map_err(Error::from)?;
    let canonical = mapping_json(&prepared);
    if let Some(raw) = replay_stored(c, actor, command, MAPPING_OPERATION, &canonical).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    require_tool(c, &actor.company_id).await?;
    let id = fresh_id(c).await?;
    let request_hash = fingerprint(actor, MAPPING_OPERATION, &id, &canonical);
    let result = CreatedBankCsvMappingResult { id: id.clone() };
    commit(CommitParams {
        c,
        actor,
        kind: MAPPING_KIND,
        values: mapping_values(&prepared, &canonical, actor, &id, now),
        key: command,
        now,
        operation: MAPPING_OPERATION,
        record_id: &id,
        request_hash: &request_hash,
        expected_rows: 1,
        result: &result,
    })
    .await
}

/// Import a mapped bank CSV on the caller's open serializable
/// transaction. Retained order: purchase + write permission,
/// schema validation, replay, saved mapping, tool enabled,
/// account, duplicate-file probe, CSV parse + row mapping, the
/// delegated native statement import (`${key}-statement`), then
/// the import-file commit, all in the same unit. Result is the
/// statement result plus `fileHash`.
pub async fn import_mapped_bank_csv(
    c: &mut PgConnection,
    actor: &FinanceBankMatchCommandActor,
    facts: &FinanceBankMatchCommandFacts,
    command: &CommandKey,
    input: &BankCsvImportInput,
    now: i64,
) -> Result<ImportedBankCsvResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    let prepared = validate_import_input(input).map_err(Error::from)?;
    let input_json = import_input_json(&prepared);
    if let Some(raw) = replay_stored(c, actor, command, IMPORT_OPERATION, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let Some(saved) = read_mapping_columns(c, &prepared.mapping_id, &actor.company_id).await?
    else {
        return Err(mapping_not_found());
    };
    require_tool(c, &actor.company_id).await?;
    let saved_input: BankCsvMappingInput =
        serde_json::from_str(&saved).map_err(|_| unavailable())?;
    let mapping = validate_mapping_input(&saved_input).map_err(Error::from)?;
    let Some(currency) =
        read_account_currency(c, &prepared.bank_account_id, &actor.company_id).await?
    else {
        return Err(account_not_found());
    };
    let file_hash = sha256_hex(&normalize_csv(&prepared.csv));
    if let Some(statement_number) =
        read_imported_file(c, &actor.company_id, &prepared.bank_account_id, &file_hash).await?
    {
        return Err(already_imported(&statement_number));
    }
    let records = finance_csv_rows(&prepared.csv).map_err(invalid_csv)?;
    let rows = map_csv_rows(&records, &mapping, &currency)?;
    let bank_input = BankImportInput {
        bank_account: prepared.bank_account_id.clone(),
        statement_number: prepared.statement_number.clone(),
        statement_date: prepared.statement_date.clone(),
        opening: prepared.opening.clone(),
        closing: prepared.closing.clone(),
        closing_fx_rate: prepared.closing_fx_rate.clone(),
        source_hash: file_hash.clone(),
        rows,
    };
    let inner_key = statement_import_key(command);
    let plan = prepare_bank_import(
        c,
        &finance_actor(actor)?,
        &inner_key,
        &bank_input,
        &FixedClock(TimestampMillis::new(now)),
    )
    .await?;
    let statement = plan.persist(c).await?;
    let statement_id = statement
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(unavailable)?
        .to_owned();
    let mut merged = statement.as_object().ok_or_else(unavailable)?.clone();
    merged.insert("fileHash".to_owned(), json!(file_hash));
    let result: ImportedBankCsvResult =
        serde_json::from_value(Value::Object(merged)).map_err(|_| unavailable())?;
    let file_id = fresh_id(c).await?;
    let request_hash = fingerprint(actor, IMPORT_OPERATION, &statement_id, &input_json);
    commit(CommitParams {
        c,
        actor,
        kind: IMPORT_FILE_KIND,
        values: import_file_values(actor, &prepared, &file_id, &file_hash, &statement_id, now),
        key: command,
        now,
        operation: IMPORT_OPERATION,
        record_id: &statement_id,
        request_hash: &request_hash,
        expected_rows: 1,
        result: &result,
    })
    .await
}

/// Propose a bank match group on the caller's open serializable
/// transaction. Retained order: purchase + write permission,
/// schema validation, replay, tool enabled, source reads and
/// scope/total checks, allocation sweep, then the propose commit
/// (group insert + allocation inserts). Result
/// `{id,status:"proposed",version:1}`.
pub async fn propose_bank_match_group(
    c: &mut PgConnection,
    actor: &FinanceBankMatchCommandActor,
    facts: &FinanceBankMatchCommandFacts,
    command: &CommandKey,
    input: &BankMatchGroupInput,
    now: i64,
) -> Result<ProposedBankMatchResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    let prepared = validate_group_input(input).map_err(Error::from)?;
    let input_json = group_input_json(&prepared);
    if let Some(raw) = replay_stored(c, actor, command, PROPOSE_OPERATION, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    require_tool(c, &actor.company_id).await?;
    let source = read_sources(c, &actor.company_id, &prepared).await?;
    let explanation = explanation_json(&prepared, &source);
    let id = fresh_id(c).await?;
    // Allocations mint one fresh id each (TS `ports.id()` in the sweep);
    // at most banks+lines allocations can be produced.
    let mut ids: Vec<String> = Vec::with_capacity(source.banks.len() + source.lines.len());
    for _ in 0..(source.banks.len() + source.lines.len()) {
        ids.push(fresh_id(c).await?);
    }
    let mut id_iter = ids.into_iter();
    let allocations = allocate(&source.banks, &source.lines, &mut || {
        id_iter.next().unwrap_or_default()
    });
    let request_hash = fingerprint(actor, PROPOSE_OPERATION, &id, &input_json);
    let result = ProposedBankMatchResult {
        id: id.clone(),
        status: "proposed".to_owned(),
        version: 1,
    };
    let expected_rows = 1 + allocations.len() as u64;
    commit(CommitParams {
        c,
        actor,
        kind: PROPOSE_KIND,
        values: propose_values(actor, &source, &explanation, &id, now, &allocations),
        key: command,
        now,
        operation: PROPOSE_OPERATION,
        record_id: &id,
        request_hash: &request_hash,
        expected_rows,
        result: &result,
    })
    .await
}

pub struct DecideBankMatchGroupParams<'a> {
    pub c: &'a mut PgConnection,
    pub actor: &'a FinanceBankMatchCommandActor,
    pub facts: &'a FinanceBankMatchCommandFacts,
    pub command: &'a CommandKey,
    pub group_id: &'a str,
    pub action: &'a str,
    pub input: &'a BankMatchDecisionInput,
    pub now: i64,
}

/// Decide a bank match group (`confirm` / `reverse` / `reject`) on
/// the caller's open serializable transaction. Retained order:
/// purchase + approve permission, schema validation, replay,
/// locked group row, expected version + status, independent
/// reviewer (non-reverse), stored-input schema, fresh source
/// evidence (confirm only), guard rechecks as reads, then the
/// decide commit. Result `{id,status,version}`.
pub async fn decide_bank_match_group(
    params: DecideBankMatchGroupParams<'_>,
) -> Result<DecidedBankMatchResult, Error> {
    let DecideBankMatchGroupParams {
        c,
        actor,
        facts,
        command,
        group_id,
        action,
        input,
        now,
    } = params;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let status = match action {
        "confirm" => "matched",
        "reverse" => "reversed",
        "reject" => "rejected",
        _ => return Err(invalid_decide()),
    };
    authorize_decide(facts)?;
    let decision = validate_decision_input(input).map_err(Error::from)?;
    let operation = format!("finance.bank-group.{action}");
    let input_json = decision_input_json(&decision);
    if let Some(raw) = replay_decide(c, actor, command, &operation, group_id, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let Some(group) = read_group_locked(c, group_id, &actor.company_id).await? else {
        return Err(group_not_found());
    };
    let expected_status = if action == "reverse" {
        "matched"
    } else {
        "proposed"
    };
    if group.version != decision.expected_version || group.status != expected_status {
        return Err(stale_version());
    }
    if action != "reverse" && same_person(actor, &group.proposed_by) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "SELF_REVIEW_FORBIDDEN",
            "Another person must review this match group.",
        )
        .into());
    }
    let prepared = parse_prepared_input(&group.explanation_json)?;
    let mut current: Option<SourceFacts> = None;
    if action == "confirm" {
        let source = read_sources(c, &actor.company_id, &prepared).await?;
        if source.hash != group.source_hash {
            return Err(conflict(
                "STALE_BANK_EVIDENCE",
                "Bank or journal evidence changed. Prepare a fresh proposal.",
            ));
        }
        // Guard recheck (`finance_guard_bank_txn_open_version`): the
        // fresh rows are the guard's open statuses; the journal
        // guard is subsumed by the posted-line read plan.
        if source
            .banks
            .iter()
            .any(|bank| !matches!(bank.match_status.as_str(), "unmatched" | "proposed"))
        {
            return Err(conflict(
                "STALE_BANK_EVIDENCE",
                "Bank or journal evidence changed. Prepare a fresh proposal.",
            ));
        }
        current = Some(source);
    } else if action == "reverse" {
        // Guard recheck (`finance_guard_bank_txn_matched_group`) in
        // the stored input's original order, as the TS steps bind.
        for bank_id in &prepared.bank_transaction_ids {
            let row = read_bank_row(c, bank_id, &actor.company_id).await?;
            let matched = matches!(&row, Some(row)
                if row.match_status == "matched"
                    && row.matched_type.as_deref() == Some("group")
                    && row.matched_id.as_deref() == Some(group_id));
            if !matched {
                return Err(stale_version());
            }
        }
    }
    let (bank_ids, line_ids, expected_rows) = match (action, &current) {
        ("confirm", Some(source)) => (
            source
                .banks
                .iter()
                .map(|bank| bank.id.clone())
                .collect::<Vec<_>>(),
            source
                .lines
                .iter()
                .map(|line| line.id.clone())
                .collect::<Vec<_>>(),
            (source.banks.len() + source.lines.len() + 1) as u64,
        ),
        ("reverse", _) => (
            prepared.bank_transaction_ids.clone(),
            Vec::new(),
            (prepared.bank_transaction_ids.len() + prepared.journal_line_ids.len() + 1) as u64,
        ),
        _ => (Vec::new(), Vec::new(), 1),
    };
    let result = DecidedBankMatchResult {
        id: group_id.to_owned(),
        status: status.to_owned(),
        version: group.version + 1,
    };
    let request_hash = fingerprint(actor, &operation, group_id, &input_json);
    commit(CommitParams {
        c,
        actor,
        kind: DECIDE_KIND,
        values: decide_values(action, &bank_ids, &line_ids, status, actor, group_id, now),
        key: command,
        now,
        operation: &operation,
        record_id: group_id,
        request_hash: &request_hash,
        expected_rows,
        result: &result,
    })
    .await
}

/// Stored proposal input (`explanation_json.input`) revalidated
/// against `bankMatchGroupSchema`; any miss is the TS
/// `BANK_GROUP_MIGRATION_REQUIRED` 409.
fn parse_prepared_input(explanation_json: &str) -> Result<PreparedBankMatchGroup, Error> {
    let migration = || {
        conflict(
            "BANK_GROUP_MIGRATION_REQUIRED",
            "This legacy proposal needs a fresh source review before use.",
        )
    };
    let value: Value = serde_json::from_str(explanation_json).map_err(|_| migration())?;
    let input = value.get("input").ok_or_else(migration)?;
    let raw: BankMatchGroupInput =
        serde_json::from_value(input.clone()).map_err(|_| migration())?;
    validate_group_input(&raw).map_err(|_| migration())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> FinanceBankMatchCommandActor {
        FinanceBankMatchCommandActor {
            user_id: "user-1".to_owned(),
            assignment_id: "assignment-1".to_owned(),
            role: "cashier".to_owned(),
            authority: None,
            iam: None,
            company_id: "company-1".to_owned(),
            holding_id: "holding-1".to_owned(),
            branch_id: None,
            department_id: None,
            person_user_ids: Vec::new(),
        }
    }

    fn bank(id: &str, amount: i64) -> BankRow {
        BankRow {
            id: id.to_owned(),
            version: 2,
            currency: "THB".to_owned(),
            bank_account: "acct-1".to_owned(),
            amount_minor: amount,
            transaction_date: "2026-01-15".to_owned(),
            match_status: "unmatched".to_owned(),
            external_id: format!("ext-{id}"),
            matched_type: None,
            matched_id: None,
        }
    }

    fn line(id: &str, debit: i64, credit: i64) -> LedgerRow {
        LedgerRow {
            id: id.to_owned(),
            account_id: "acct-1".to_owned(),
            debit_minor: debit,
            credit_minor: credit,
            journal_id: format!("journal-{id}"),
            currency: "THB".to_owned(),
            status: "posted".to_owned(),
            version: 3,
            entry_date: "2026-01-15".to_owned(),
        }
    }

    fn code(error: &Error) -> (&str, Option<FailureKind>) {
        match error {
            Error::Business(error) => (&error.code, Some(error.kind)),
            Error::Persistence(error) => (error.code, None),
        }
    }

    fn valid_mapping() -> BankCsvMappingInput {
        BankCsvMappingInput {
            name: "  Kasikorn statement  ".to_owned(),
            columns: BankCsvColumnsInput {
                external_id: "Ref".to_owned(),
                transaction_date: "Date".to_owned(),
                description: Some("Memo".to_owned()),
                amount: "Amount".to_owned(),
                currency: None,
            },
            date_format: None,
        }
    }

    fn valid_import() -> BankCsvImportInput {
        BankCsvImportInput {
            mapping_id: "mapping-1".to_owned(),
            bank_account_id: "acct-1".to_owned(),
            statement_number: "  ST-001  ".to_owned(),
            statement_date: "2026-01-31".to_owned(),
            opening: "100.00".to_owned(),
            closing: "160.00".to_owned(),
            closing_fx_rate: None,
            csv: "Ref,Date,Amount,Memo\nM1,2026-01-15,60.00,Fee\n".to_owned(),
        }
    }

    fn valid_group() -> BankMatchGroupInput {
        BankMatchGroupInput {
            bank_transaction_ids: vec!["b2".to_owned(), "b1".to_owned()],
            journal_line_ids: vec!["l1".to_owned()],
            reason: "  Matched the January statement.  ".to_owned(),
        }
    }

    #[test]
    fn mapping_validation_mirrors_the_zod_schema() {
        let prepared = validate_mapping_input(&valid_mapping()).unwrap();
        assert_eq!(prepared.name, "Kasikorn statement");
        assert_eq!(prepared.date_format, "YYYY-MM-DD");
        let reject = |mutate: &dyn Fn(&mut BankCsvMappingInput)| {
            let mut input = valid_mapping();
            mutate(&mut input);
            assert_eq!(
                validate_mapping_input(&input).unwrap_err().code,
                "VALIDATION_FAILED"
            );
        };
        reject(&|input| input.name = "   ".to_owned());
        reject(&|input| input.name = "x".repeat(161));
        reject(&|input| input.columns.external_id = String::new());
        reject(&|input| input.columns.amount = String::new());
        reject(&|input| input.date_format = Some("MM/DD/YYYY".to_owned()));
        // Optional columns may be present-but-empty (Zod string()).
        let mut input = valid_mapping();
        input.columns.description = Some(String::new());
        assert!(validate_mapping_input(&input).is_ok());
        // dateFormat is the only defaulted parsed field.
        let mut input = valid_mapping();
        input.date_format = Some("DD/MM/YYYY".to_owned());
        assert_eq!(
            validate_mapping_input(&input).unwrap().date_format,
            "DD/MM/YYYY"
        );
    }

    #[test]
    fn import_and_group_validation_mirror_the_zod_schemas() {
        let prepared = validate_import_input(&valid_import()).unwrap();
        assert_eq!(prepared.statement_number, "ST-001");
        let reject_import = |mutate: &dyn Fn(&mut BankCsvImportInput)| {
            let mut input = valid_import();
            mutate(&mut input);
            assert_eq!(
                validate_import_input(&input).unwrap_err().code,
                "VALIDATION_FAILED"
            );
        };
        reject_import(&|input| input.mapping_id = String::new());
        reject_import(&|input| input.statement_number = "  ".to_owned());
        reject_import(&|input| input.statement_date = "2026-02-30".to_owned());
        reject_import(&|input| input.csv = "x".repeat(5_000_001));

        let group = validate_group_input(&valid_group()).unwrap();
        assert_eq!(group.reason, "Matched the January statement.");
        let reject_group = |mutate: &dyn Fn(&mut BankMatchGroupInput)| {
            let mut input = valid_group();
            mutate(&mut input);
            assert_eq!(
                validate_group_input(&input).unwrap_err().code,
                "VALIDATION_FAILED"
            );
        };
        reject_group(&|input| input.bank_transaction_ids = Vec::new());
        reject_group(&|input| input.journal_line_ids = vec!["l1".to_owned(); 101]);
        reject_group(&|input| input.bank_transaction_ids = vec!["b1".to_owned(), "b1".to_owned()]);
        reject_group(&|input| input.reason = "no".to_owned());
        reject_group(&|input| input.journal_line_ids[0] = String::new());

        let decision = validate_decision_input(&BankMatchDecisionInput {
            expected_version: 2,
            reason: "  Reviewed the match.  ".to_owned(),
        })
        .unwrap();
        assert_eq!(decision.reason, "Reviewed the match.");
        for bad in [
            BankMatchDecisionInput {
                expected_version: 0,
                reason: "Reviewed the match.".to_owned(),
            },
            BankMatchDecisionInput {
                expected_version: 1,
                reason: "no".to_owned(),
            },
        ] {
            assert_eq!(
                validate_decision_input(&bad).unwrap_err().code,
                "VALIDATION_FAILED"
            );
        }
    }

    #[test]
    fn canonical_json_uses_ts_schema_order() {
        let mapping = validate_mapping_input(&valid_mapping()).unwrap();
        assert_eq!(
            mapping_json(&mapping),
            r#"{"name":"Kasikorn statement","columns":{"externalId":"Ref","transactionDate":"Date","description":"Memo","amount":"Amount"},"dateFormat":"YYYY-MM-DD"}"#
        );
        let mut bare = valid_mapping();
        bare.columns.description = None;
        bare.columns.currency = Some("Ccy".to_owned());
        let bare = validate_mapping_input(&bare).unwrap();
        assert_eq!(
            mapping_json(&bare),
            r#"{"name":"Kasikorn statement","columns":{"externalId":"Ref","transactionDate":"Date","amount":"Amount","currency":"Ccy"},"dateFormat":"YYYY-MM-DD"}"#
        );

        let import = validate_import_input(&valid_import()).unwrap();
        assert_eq!(
            import_input_json(&import),
            r#"{"mappingId":"mapping-1","bankAccountId":"acct-1","statementNumber":"ST-001","statementDate":"2026-01-31","opening":"100.00","closing":"160.00","csv":"Ref,Date,Amount,Memo\nM1,2026-01-15,60.00,Fee\n"}"#
        );
        let group = validate_group_input(&valid_group()).unwrap();
        assert_eq!(
            group_input_json(&group),
            r#"{"bankTransactionIds":["b2","b1"],"journalLineIds":["l1"],"reason":"Matched the January statement."}"#
        );
        assert_eq!(
            decision_input_json(&PreparedBankMatchDecision {
                expected_version: 2,
                reason: "Reviewed the match.".to_owned(),
            }),
            r#"{"expectedVersion":2,"reason":"Reviewed the match."}"#
        );
    }

    #[test]
    fn csv_parser_matches_finance_csv_rows() {
        let records = finance_csv_rows(
            "\u{feff} Ref , Date ,Amount,Memo\r\nM1,2026-01-15,\"1,000.00\",\"say \"\"hi\"\"\"\n\nM2, 2026-01-16 , 20.00 , plain ",
        )
        .unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0]["Amount"], "1,000.00");
        assert_eq!(records[0]["Memo"], "say \"hi\"");
        assert_eq!(records[1]["Date"], "2026-01-16");
        assert_eq!(records[1]["Memo"], "plain");

        assert_eq!(
            finance_csv_rows("A,B\n\"unclosed,2").unwrap_err(),
            "Unclosed CSV quote."
        );
        assert_eq!(
            finance_csv_rows("A,B\nx\"y,2").unwrap_err(),
            "Invalid CSV quote."
        );
        assert_eq!(
            finance_csv_rows("A,B\n\"x\"y,2").unwrap_err(),
            "Unexpected text after a quoted field."
        );
        assert_eq!(
            finance_csv_rows("A,B\n").unwrap_err(),
            "CSV needs a header and 1\u{2013}10,000 data rows."
        );
        assert_eq!(
            finance_csv_rows("A,A\n1,2").unwrap_err(),
            "CSV headers must be nonempty and unique."
        );
        assert_eq!(
            finance_csv_rows("A,B\n1").unwrap_err(),
            "CSV row 2 has the wrong number of columns."
        );
        // Duplicate-file normalization: BOM first, then CRLF to LF.
        assert_eq!(normalize_csv("\u{feff}A\r\nB\rC\n"), "A\nB\rC\n");
    }

    #[test]
    fn csv_row_mapping_applies_mapping_and_fallbacks() {
        let mut mapping_input = valid_mapping();
        mapping_input.date_format = Some("DD/MM/YYYY".to_owned());
        let mapping = validate_mapping_input(&mapping_input).unwrap();
        let records = finance_csv_rows("Ref,Date,Amount,Memo\nM1,15/01/2026,60.00,Fee").unwrap();
        let rows = map_csv_rows(&records, &mapping, "THB").unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].transaction_date, "2026-01-15");
        assert_eq!(rows[0].description.as_deref(), Some("Fee"));
        // No currency column in the mapping: the account currency binds.
        assert_eq!(rows[0].currency, "THB");

        // Absent description column maps to "" (TS fallback).
        let mut bare = valid_mapping();
        bare.columns.description = None;
        let bare = validate_mapping_input(&bare).unwrap();
        let records = finance_csv_rows("Ref,Date,Amount\nM1,2026-01-15,60.00").unwrap();
        let rows = map_csv_rows(&records, &bare, "THB").unwrap();
        assert_eq!(rows[0].description.as_deref(), Some(""));

        // Missing mapped header, overlong external id, bad currency
        // length: the retained row schema rejects the import.
        let records = finance_csv_rows("Ref,Date,Amount\nM1,2026-01-15,60.00").unwrap();
        let missing = map_csv_rows(&records, &mapping, "THB").unwrap_err();
        assert_eq!(code(&missing).0, "VALIDATION_FAILED");
        let long_id = format!("{},2026-01-15,60.00,Fee", "x".repeat(161));
        let records = finance_csv_rows(&format!("Ref,Date,Amount,Memo\n{long_id}")).unwrap();
        assert_eq!(
            code(&map_csv_rows(&records, &mapping, "THB").unwrap_err()).0,
            "VALIDATION_FAILED"
        );
        let mut ccy = valid_mapping();
        ccy.columns.currency = Some("Ccy".to_owned());
        let ccy = validate_mapping_input(&ccy).unwrap();
        let records = finance_csv_rows("Ref,Date,Amount,Ccy\nM1,2026-01-15,60.00,TH").unwrap();
        assert_eq!(
            code(&map_csv_rows(&records, &ccy, "THB").unwrap_err()).0,
            "VALIDATION_FAILED"
        );
        // Row currency is uppercased before the length check/import.
        let records = finance_csv_rows("Ref,Date,Amount,Ccy\nM1,2026-01-15,60.00,thb").unwrap();
        assert_eq!(
            map_csv_rows(&records, &ccy, "THB").unwrap()[0].currency,
            "THB"
        );
    }

    #[test]
    fn source_shaping_scope_totals_and_allocation_sweep_match_ts() {
        let banks = vec![bank("b1", 6000), bank("b2", 4000)];
        let lines = vec![line("l1", 7000, 0), line("l2", 0, 0)];
        let mut lines_ok = vec![line("l1", 7000, 0), line("l2", 3000, 0)];
        assert!(scope_matches(&banks, &lines_ok));
        assert!(totals_match(&banks, &lines_ok));
        lines_ok[1].currency = "USD".to_owned();
        assert!(!scope_matches(&banks, &lines_ok));
        lines_ok[1].currency = "THB".to_owned();
        lines_ok[1].debit_minor = -3000;
        assert!(!scope_matches(&banks, &lines_ok));
        lines_ok[1].debit_minor = 2999;
        assert!(!totals_match(&banks, &lines_ok));

        assert_eq!(
            bank_row_json(&banks[0]),
            r#"{"id":"b1","version":2,"currency":"THB","bank_account":"acct-1","amount_minor":6000,"transaction_date":"2026-01-15","match_status":"unmatched","external_id":"ext-b1"}"#
        );
        assert_eq!(
            ledger_row_json(&line("l1", 7000, 0)),
            r#"{"id":"l1","account_id":"acct-1","debit_minor":7000,"credit_minor":0,"journal_id":"journal-l1","currency":"THB","status":"posted","version":3,"entry_date":"2026-01-15"}"#
        );
        let expected_hash = sha256_hex(
            "{\"banks\":[{\"id\":\"b1\",\"version\":2,\"currency\":\"THB\",\"bank_account\":\"acct-1\",\"amount_minor\":6000,\"transaction_date\":\"2026-01-15\",\"match_status\":\"unmatched\",\"external_id\":\"ext-b1\"},{\"id\":\"b2\",\"version\":2,\"currency\":\"THB\",\"bank_account\":\"acct-1\",\"amount_minor\":4000,\"transaction_date\":\"2026-01-15\",\"match_status\":\"unmatched\",\"external_id\":\"ext-b2\"}],\"lines\":[{\"id\":\"l1\",\"account_id\":\"acct-1\",\"debit_minor\":7000,\"credit_minor\":0,\"journal_id\":\"journal-l1\",\"currency\":\"THB\",\"status\":\"posted\",\"version\":3,\"entry_date\":\"2026-01-15\"},{\"id\":\"l2\",\"account_id\":\"acct-1\",\"debit_minor\":3000,\"credit_minor\":0,\"journal_id\":\"journal-l2\",\"currency\":\"THB\",\"status\":\"posted\",\"version\":3,\"entry_date\":\"2026-01-15\"}]}",
        );
        let lines_ok = vec![line("l1", 7000, 0), line("l2", 3000, 0)];
        assert_eq!(source_hash(&banks, &lines_ok), expected_hash);

        let mut minted = 0usize;
        let allocations = allocate(&banks, &lines_ok, &mut || {
            minted += 1;
            format!("a{minted}")
        });
        let shaped: Vec<(String, String, String, i128)> = allocations
            .iter()
            .map(|a| (a.id.clone(), a.bank_id.clone(), a.line_id.clone(), a.amount))
            .collect();
        assert_eq!(
            shaped,
            vec![
                ("a1".to_owned(), "b1".to_owned(), "l1".to_owned(), 6000),
                ("a2".to_owned(), "b2".to_owned(), "l1".to_owned(), 1000),
                ("a3".to_owned(), "b2".to_owned(), "l2".to_owned(), 3000),
            ]
        );
        let _ = lines;
    }

    #[test]
    fn commit_values_match_the_collab_binds() {
        let mapping = validate_mapping_input(&valid_mapping()).unwrap();
        let mapped = mapping_values(&mapping, &mapping_json(&mapping), &actor(), "map-9", 42);
        assert_eq!(
            mapped,
            vec![
                json!("map-9"),
                json!("company-1"),
                json!("Kasikorn statement"),
                json!(mapping_json(&mapping)),
                json!("user-1"),
                json!(42),
            ]
        );

        let import = validate_import_input(&valid_import()).unwrap();
        assert_eq!(
            import_file_values(&actor(), &import, "file-9", "hash-1", "stmt-9", 43),
            vec![
                json!("file-9"),
                json!("company-1"),
                json!("acct-1"),
                json!("mapping-1"),
                json!("hash-1"),
                json!("stmt-9"),
                json!(43),
            ]
        );

        let source = SourceFacts {
            banks: vec![bank("b1", 6000)],
            lines: vec![line("l1", 6000, 0)],
            currency: "THB".to_owned(),
            account: "acct-1".to_owned(),
            hash: "hash-9".to_owned(),
        };
        let allocations = vec![Allocation {
            id: "a1".to_owned(),
            bank_id: "b1".to_owned(),
            line_id: "l1".to_owned(),
            amount: 6000,
        }];
        let proposed = propose_values(&actor(), &source, "expl", "g1", 44, &allocations);
        assert_eq!(proposed.len(), 15);
        assert_eq!(proposed[7], json!(44));
        assert_eq!(proposed[8], json!(1));
        assert_eq!(proposed[9], json!("a1"));
        assert_eq!(proposed[11], json!("b1"));
        assert_eq!(proposed[13], json!(6000));

        assert_eq!(
            decide_values(
                "confirm",
                &["b1".to_owned()],
                &["l1".to_owned()],
                "matched",
                &actor(),
                "g1",
                45,
            ),
            vec![
                json!("confirm"),
                json!(1),
                json!("b1"),
                json!(1),
                json!("l1"),
                json!("matched"),
                json!("matched"),
                json!("user-1"),
                json!("matched"),
                json!("user-1"),
                json!(45),
                json!("g1"),
            ]
        );
        assert_eq!(
            decide_values("reject", &[], &[], "rejected", &actor(), "g1", 46).len(),
            10
        );
    }

    #[test]
    fn authorize_checks_purchase_then_permissions() {
        let none = FinanceBankMatchCommandFacts::default();
        assert_eq!(
            code(&authorize_write(&none).unwrap_err()).0,
            "PACKAGE_REQUIRED"
        );
        let purchased = FinanceBankMatchCommandFacts {
            purchased: true,
            ..Default::default()
        };
        assert_eq!(
            code(&authorize_write(&purchased).unwrap_err()).0,
            "PERMISSION_REQUIRED"
        );
        assert_eq!(
            code(&authorize_decide(&purchased).unwrap_err()).0,
            "PERMISSION_REQUIRED"
        );
        // TS decide binds finance.approve for every sub-action: a
        // write-only actor fails decide, an approve-only actor
        // passes decide but still fails write actions.
        let write_only = FinanceBankMatchCommandFacts {
            has_write_permission: true,
            purchased: true,
            ..Default::default()
        };
        assert!(authorize_write(&write_only).is_ok());
        assert_eq!(
            code(&authorize_decide(&write_only).unwrap_err()).0,
            "PERMISSION_REQUIRED"
        );
        let approve_only = FinanceBankMatchCommandFacts {
            has_approve_permission: true,
            purchased: true,
            ..Default::default()
        };
        assert!(authorize_decide(&approve_only).is_ok());
        assert_eq!(
            code(&authorize_write(&approve_only).unwrap_err()).0,
            "PERMISSION_REQUIRED"
        );
        let disabled = FinanceBankMatchCommandFacts {
            enforcement_disabled: true,
            has_write_permission: true,
            ..Default::default()
        };
        assert!(authorize_write(&disabled).is_ok());
    }

    #[test]
    fn retained_errors_pin_codes_kinds_and_messages() {
        let cases: Vec<(Error, FailureKind, &str, &str)> = vec![
            (
                mapping_not_found(),
                FailureKind::NotFound,
                "BANK_MAPPING_NOT_FOUND",
                "Saved CSV mapping not found.",
            ),
            (
                account_not_found(),
                FailureKind::NotFound,
                "BANK_ACCOUNT_NOT_FOUND",
                "Bank account not found.",
            ),
            (
                group_not_found(),
                FailureKind::NotFound,
                "BANK_GROUP_NOT_FOUND",
                "Bank match group not found.",
            ),
            (
                stale_version(),
                FailureKind::Conflict,
                "STALE_VERSION",
                "Reload this match group before review.",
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
        let already = already_imported("ST-001");
        assert_eq!(code(&already).0, "BANK_CSV_ALREADY_IMPORTED");
        match &already {
            Error::Business(business) => assert_eq!(
                business.message,
                "This CSV was already imported as ST-001. Review the existing statement before importing another file."
            ),
            Error::Persistence(_) => panic!("must stay a business error"),
        }
        assert_eq!(
            code(&unavailable()).0,
            "FINANCE_BANK_MATCH_COMMAND_UNAVAILABLE"
        );
        assert_eq!(code(&invalid_decide()).0, "VALIDATION_FAILED");
        assert_eq!(
            code(&parse_prepared_input("not json").unwrap_err()).0,
            "BANK_GROUP_MIGRATION_REQUIRED"
        );
        assert_eq!(
            code(
                &parse_prepared_input(r#"{"input":{"bankTransactionIds":[],"journalLineIds":["l1"],"reason":"Matched it well."}}"#)
                    .unwrap_err()
            )
            .0,
            "BANK_GROUP_MIGRATION_REQUIRED"
        );
        let stored = parse_prepared_input(
            r#"{"input":{"bankTransactionIds":["b2","b1"],"journalLineIds":["l1"],"reason":"Matched the January statement."},"source":{}}"#,
        )
        .unwrap();
        assert_eq!(stored.bank_transaction_ids, vec!["b2", "b1"]);
    }

    #[test]
    fn read_plans_resolve_with_registered_bind_counts() {
        for (kind, binds) in [
            (RD_BANK_CSV_COLUMNS, 2),
            (RD_ACCOUNT_CURRENCY, 2),
            (RD_BANK_IMPORTED_FILE, 3),
            (RD_FIN4_BANK_TXN_ROW, 2),
            (RD_BANK_CASH_JOURNAL_LINE, 2),
            (FINANCE_RD_COMPANY_TOOL_ENABLED, 2),
        ] {
            let plan = read_statement(kind).unwrap();
            assert_eq!(plan.bind_count, binds, "{kind}");
            assert_eq!(plan.sql.matches('?').count(), binds, "{kind}");
        }
        let lock = lock_statement(FINANCE_LOCK_BANK_MATCH_GROUPS_ROWU).unwrap();
        assert_eq!(lock.bind_count, 2);
        assert!(lock.sql.contains("FOR UPDATE"));
        for kind in [MAPPING_KIND, IMPORT_FILE_KIND, PROPOSE_KIND, DECIDE_KIND] {
            assert!(
                crate::domain::finance_owner_write::supported(kind),
                "{kind}"
            );
        }
    }

    #[test]
    fn fingerprint_results_and_actor_facts_pin_receipt_shapes() {
        let input_json = r#"{"expectedVersion":1,"reason":"Reviewed it."}"#;
        let expected = sha256_hex(&format!(
            "{{\"actor\":\"user-1\",\"assignment\":\"assignment-1\",\"role\":\"cashier\",\"company\":\"company-1\",\"branch\":null,\"department\":null,\"operation\":\"finance.bank-group.confirm\",\"recordId\":\"g1\",\"input\":{input_json}}}"
        ));
        assert_eq!(
            fingerprint(&actor(), "finance.bank-group.confirm", "g1", input_json),
            expected
        );

        let created: CreatedBankCsvMappingResult =
            serde_json::from_str(r#"{"id":"map-1"}"#).unwrap();
        assert_eq!(created.id, "map-1");
        let imported: ImportedBankCsvResult = serde_json::from_str(
            r#"{"id":"stmt-1","status":"imported","version":1,"rows":2,"imported":2,"openingMinor":10000,"closingMinor":16000,"fileHash":"abc"}"#,
        )
        .unwrap();
        assert_eq!(imported.opening_minor, 10_000);
        assert_eq!(imported.file_hash, "abc");
        let proposed: ProposedBankMatchResult =
            serde_json::from_str(r#"{"id":"g1","status":"proposed","version":1}"#).unwrap();
        assert_eq!(proposed.status, "proposed");
        let decided: DecidedBankMatchResult =
            serde_json::from_str(r#"{"id":"g1","status":"matched","version":2}"#).unwrap();
        assert_eq!(decided.version, 2);

        assert_eq!(authority_value(&actor())["companyId"], json!("company-1"));
        assert!(actor_coherent(&actor()));
        assert!(!actor_coherent(&FinanceBankMatchCommandActor {
            holding_id: String::new(),
            ..actor()
        }));
        let mut linked = actor();
        linked.person_user_ids = vec!["person-9".to_owned()];
        assert!(same_person(&linked, "person-9"));
        assert!(!same_person(&linked, "user-2"));

        // Waiver pin: the delegated native statement import digests
        // the full Rust `BankImportInput` JSON, not the TS digest
        // object `{bankAccount,statementNumber,opening,closing,
        // closingFxRate,rows}` the retired TS import bound. The
        // inner receipt hash therefore differs across the cutover
        // (fail-closed IDEMPOTENCY_CONFLICT on a TS-minted key).
        let key = CommandKey::new("import-key-1").unwrap();
        assert_eq!(statement_import_key(&key), "import-key-1-statement");
        let bank_input = BankImportInput {
            bank_account: "acct-1".to_owned(),
            statement_number: "ST-001".to_owned(),
            statement_date: "2026-01-31".to_owned(),
            opening: "100.00".to_owned(),
            closing: "160.00".to_owned(),
            closing_fx_rate: None,
            source_hash: "file-hash".to_owned(),
            rows: vec![BankImportRow {
                external_id: "M1".to_owned(),
                transaction_date: "2026-01-15".to_owned(),
                description: Some("Fee".to_owned()),
                amount: "60.00".to_owned(),
                currency: "THB".to_owned(),
            }],
        };
        let rust_digest = sha256_hex(&serde_json::to_string(&bank_input).unwrap());
        let ts_shape = r#"{"bankAccount":"acct-1","statementNumber":"ST-001","opening":10000,"closing":16000,"closingFxRate":1000000,"rows":[{"externalId":"M1","transactionDate":"2026-01-15","description":"Fee","amount":"60.00","currency":"THB"}]}"#;
        assert_ne!(rust_digest, sha256_hex(ts_shape));
    }
}

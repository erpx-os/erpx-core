//! Native Finance instrument commands (edition prepare/decide,
//! run prepare/decide, run reverse).
//!
//! Owner successors of the retained TS chain
//! `application/instruments.ts` (`prepareInstrument` /
//! `decideInstrument` / `prepareInstrumentRun` /
//! `decideInstrumentRun` / `reverseInstrumentRun`) over
//! `adapters/finance-instruments.ts` for
//! `POST .../finance/instruments` (201),
//! `POST .../finance/instruments/{id}/approve|reject` (200),
//! `POST .../finance/instruments/{id}/runs` (201),
//! `POST .../finance/instrument-runs/{id}/post|reject` (200) and
//! `POST .../finance/instrument-runs/{id}/reverse` (200). The
//! reads execute the registered plans `finance_rd_instrument_*`,
//! `finance_rd_secondary_chart_rule_approved`,
//! `finance_rd_engine_period`,
//! `finance_rd_journal_closed_period_cover`,
//! `finance_rd_journal_active_account_ids`,
//! `finance_rd_owned_reversal_source_journal` and
//! `finance_rd_company_tool_enabled` (`native_finance_read_sql.rs`)
//! verbatim on the caller's serializable unit. Schedule math
//! reuses the landed domain port
//! (`crate::domain::instruments::instrument_schedule`).
//!
//! Write shape: the TS commits bind `JSON.stringify(schedule)` /
//! `JSON.stringify(result)` as single values of the admitted
//! `collab_instrument_*` kinds; those kinds pass the owner-write
//! validator's 8 KiB per-value bound (`MAX_VALUE_BYTES`), which a
//! schedule beyond roughly fifty rows exceeds, so every write
//! (edition/run inserts, activation and payment journals,
//! supersede and bank-match steps, decisions, the owned reversal)
//! executes here with typed binds on the caller's unit using the
//! exact collaboration statement SQL, and the workflow receipt
//! envelope is committed through the admitted
//! `finance_command_receipt` kind with the retained TS
//! `nativeFinanceCommit` values
//! `[operation, recordId, version, userId, now, command, receipt, key]`.
//! Prepares validate their draft journal (chart, period, scale,
//! accounts) but insert none, exactly like the TS ports, which
//! build and discard the draft journal steps; decides insert the
//! posted journal. Record and journal ids are the TS
//! key-derived ids (`instrument-{key}`, `instrument-run-{key}`,
//! `journal-{key}` / `J-{key}`, `owned-reversal-{key}` /
//! `REV-{key}`). Replay reads `command_receipts` first: prepares
//! recompute the retained fingerprint (SHA-256 of the canonical
//! actor/operation/record/input JSON, in the TS key order) with
//! the stored record id, and decides/reverse bind the target id,
//! so a key replayed across the TS/Rust cutover returns the
//! stored result and a mismatched key fails 409
//! `IDEMPOTENCY_CONFLICT`. Composition owns the session, the
//! `finance.write`/`finance.approve` permissions, the
//! `finance.advanced` purchase decisions (edition prepare
//! new-work, everything else settle-existing) and the
//! serializable unit (see [`FinanceInstrumentCommandFacts`]);
//! this module rechecks the decided facts, the company tool gate
//! and the retained guard conditions through its row reads, and
//! never mints authority.
use super::company_money_read::company_currency_scales;
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::money_snapshot::money_snapshot_scale;
use super::native_finance_read_sql::{
    FINANCE_RD_COMPANY_TOOL_ENABLED, FINANCE_RD_INSTRUMENT_ACCOUNTS,
    FINANCE_RD_INSTRUMENT_LATER_RUNS, FINANCE_RD_INSTRUMENT_PENDING_RUNS,
    FINANCE_RD_JOURNAL_ACTIVE_ACCOUNT_IDS, FINANCE_RD_JOURNAL_CLOSED_PERIOD_COVER,
    FINANCE_RD_OWNED_REVERSAL_SOURCE_JOURNAL, RD_ACTIVE_CHART_BASE_CURRENCY, RD_ENGINE_PERIOD,
    RD_INSTRUMENT_BANK, RD_INSTRUMENT_CHART_POINT, RD_INSTRUMENT_DRAFT_CHILD_EDITION,
    RD_INSTRUMENT_EDITION_ROW, RD_INSTRUMENT_HISTORY, RD_INSTRUMENT_RUN_ROW,
    RD_SECONDARY_CHART_RULE_APPROVED, read_statement,
};
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use crate::domain::instruments::{
    InstrumentInput, InstrumentKind, InstrumentSchedule, InstrumentScheduleRow,
    instrument_schedule,
};
use crate::domain::money::{decimal_to_units, half_away, units_to_decimal};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use num_bigint::BigInt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};

type Error = PgTransactionError<BusinessError>;

const RECEIPT_KIND: &str = "finance_command_receipt";
const TOOL: &str = "instruments";
const PREPARE_OPERATION: &str = "finance.instrument.prepare";
const RUN_PREPARE_OPERATION: &str = "finance.instrument-run.prepare";
const REVERSE_OPERATION: &str = "finance.instrument-run.reverse";
const MAX_SAFE: i64 = 9_007_199_254_740_991;

/// Exact browser request shape of `instrumentEditionSchema`
/// (`instrumentSchema` extended with the activation fields).
/// Unknown keys are ignored (Zod strips them); the service
/// validates ids, dates, money strings and the kind rules.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InstrumentEditionInput {
    pub kind: String,
    pub number: String,
    pub name: String,
    pub chart_id: String,
    pub currency: String,
    pub start_date: String,
    pub first_due_date: Option<String>,
    pub months: u32,
    pub annual_rate_bps: u32,
    pub payment: String,
    pub principal: Option<String>,
    pub bank_account_id: String,
    pub liability_account_id: String,
    pub interest_account_id: String,
    pub right_of_use_account_id: Option<String>,
    pub accumulated_account_id: Option<String>,
    pub depreciation_account_id: Option<String>,
    pub dimensions: BTreeMap<String, String>,
    pub reason: String,
    pub period_id: String,
    pub parent_id: Option<String>,
    pub parent_version: Option<i64>,
    pub bank_transaction_id: Option<String>,
    pub bank_version: Option<i64>,
}

/// Exact browser request shape of `instrumentDecisionSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InstrumentDecisionInput {
    pub expected_version: i64,
    pub reason: String,
}

fn default_run_kind() -> String {
    "payment".to_owned()
}

/// Exact browser request shape of `instrumentRunSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InstrumentRunInput {
    pub expected_version: i64,
    #[serde(default = "default_run_kind")]
    pub kind: String,
    pub period_id: String,
    pub entry_date: String,
    pub bank_transaction_id: String,
    pub bank_version: i64,
    pub reason: String,
}

/// Exact browser request shape of `instrumentReversalSchema`
/// (decision extended with the reversal period and date).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InstrumentReversalInput {
    pub expected_version: i64,
    pub reason: String,
    pub period_id: String,
    pub entry_date: String,
}

/// Validated edition facts: the landed domain input with the TS
/// storage normalizations pinned (trimmed number/name/reason,
/// uppercased currency), plus the activation extension fields.
#[derive(Clone, Debug)]
pub struct PreparedEdition {
    pub domain: InstrumentInput,
    pub period_id: String,
    pub parent_id: Option<String>,
    pub parent_version: Option<i64>,
    pub bank_transaction_id: Option<String>,
    pub bank_version: Option<i64>,
}

/// Validated decision facts: trimmed reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedDecision {
    pub expected_version: i64,
    pub reason: String,
}

/// Validated run facts: trimmed reason, defaulted kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedRun {
    pub expected_version: i64,
    pub kind: String,
    pub period_id: String,
    pub entry_date: String,
    pub bank_transaction_id: String,
    pub bank_version: i64,
    pub reason: String,
}

/// Validated reversal facts: trimmed reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedReversal {
    pub expected_version: i64,
    pub reason: String,
    pub period_id: String,
    pub entry_date: String,
}

/// Prepare result retained by the TS edition commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PreparedInstrumentResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub principal: String,
}

/// Decide result retained by the TS edition/run commits.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct DecidedInstrumentResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "journalId")]
    pub journal_id: Option<String>,
}

/// Run-prepare result retained by the TS run commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct PreparedInstrumentRunResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub result: InstrumentScheduleRow,
}

/// Reverse result retained by the TS reverse commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ReversedInstrumentResult {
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
pub struct FinanceInstrumentCommandActor {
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
pub struct FinanceInstrumentCommandFacts {
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// Stored schedule shape (`schedule_json`): the domain schedule
/// plus the amendment `rightOfUse` the TS service assigns onto
/// the calculation object before storing it.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct StoredSchedule {
    pub policy: String,
    pub principal: String,
    pub rows: Vec<InstrumentScheduleRow>,
    #[serde(rename = "rightOfUse", skip_serializing_if = "Option::is_none")]
    pub right_of_use: Option<String>,
}

fn stored_schedule(schedule: &InstrumentSchedule) -> StoredSchedule {
    StoredSchedule {
        policy: schedule.policy.to_owned(),
        principal: schedule.principal.clone(),
        rows: schedule.rows.clone(),
        right_of_use: None,
    }
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_INSTRUMENT_COMMAND_UNAVAILABLE",
        "The instrument command is unavailable.",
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

fn tool_disabled() -> Error {
    conflict(
        "FINANCE_TOOL_DISABLED",
        "Enable this Company tool in Finance setup before preparing new work.",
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

/// Snapshot lock for the tables the instrument commands read and
/// write. Shared mode matches the sibling owner commands; the
/// serializable unit plus this lock retire the TS guard races.
pub async fn lock_finance_instrument_command_sources(
    c: &mut PgConnection,
) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_instrument_editions,finance_instrument_runs,finance_charts,finance_accounts,finance_periods,finance_journals,finance_journal_lines,finance_bank_transactions,finance_bank_statements,finance_book_rules,finance_company_tools IN SHARE MODE",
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

/// Days from the civil epoch (Howard Hinnant's algorithm), for the
/// TS payoff day count `(Date.parse(b) - Date.parse(a)) / 86400000`.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (i64::from(month) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn date_days(value: &str) -> Option<i64> {
    let year: i64 = value.get(0..4)?.parse().ok()?;
    let month: u32 = value.get(5..7)?.parse().ok()?;
    let day: u32 = value.get(8..10)?.parse().ok()?;
    Some(days_from_civil(year, month, day))
}

fn validation_failed() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the financing details.")
}

/// `positiveMoney` mirror: decimal digits with at most two
/// fraction digits and a positive unit value. The landed domain
/// validator rechecks the same rule inside `instrument_schedule`.
fn positive_money(value: &str) -> bool {
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || value.contains('.') && (fraction.is_empty() || fraction.chars().count() > 2)
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return false;
    }
    decimal_to_units(value, 2)
        .map(|units| units > BigInt::default())
        .unwrap_or(false)
}

fn optional_id(value: &Option<String>) -> Result<Option<String>, BusinessError> {
    match value {
        Some(id) if utf16_len(id) < 1 => Err(validation_failed()),
        other => Ok(other.clone()),
    }
}

/// Mirror `instrumentEditionSchema` plus the landed domain
/// validator: trimmed number/name/reason, uppercased currency,
/// calendar dates, rate/month bounds, positive money, the
/// kind-conditional account and principal rules, and the
/// activation extension fields. Schedule computation itself runs
/// in the evidence step (it needs the stored facts).
pub fn validate_edition_input(
    input: &InstrumentEditionInput,
) -> Result<PreparedEdition, BusinessError> {
    let kind = match input.kind.as_str() {
        "lease" => InstrumentKind::Lease,
        "loan" => InstrumentKind::Loan,
        _ => return Err(validation_failed()),
    };
    let number = trimmed_in_range(&input.number, 1, 100).ok_or_else(validation_failed)?;
    let name = trimmed_in_range(&input.name, 1, 200).ok_or_else(validation_failed)?;
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(validation_failed)?;
    if utf16_len(&input.currency) != 3
        || utf16_len(&input.chart_id) < 1
        || utf16_len(&input.bank_account_id) < 1
        || utf16_len(&input.liability_account_id) < 1
        || utf16_len(&input.interest_account_id) < 1
        || utf16_len(&input.period_id) < 1
        || !valid_date(&input.start_date)
        || !(1..=240).contains(&input.months)
        || input.annual_rate_bps > 100_000
        || !positive_money(&input.payment)
    {
        return Err(validation_failed());
    }
    if let Some(first_due) = &input.first_due_date
        && (!valid_date(first_due) || first_due.as_str() <= input.start_date.as_str()) {
            return Err(validation_failed());
        }
    if let Some(principal) = &input.principal
        && !positive_money(principal) {
            return Err(validation_failed());
        }
    if kind == InstrumentKind::Loan && input.principal.is_none() {
        return Err(validation_failed());
    }
    if kind == InstrumentKind::Lease
        && [
            &input.right_of_use_account_id,
            &input.accumulated_account_id,
            &input.depreciation_account_id,
        ]
        .iter()
        .any(|value| value.is_none())
    {
        return Err(validation_failed());
    }
    let parent_version = input.parent_version;
    if parent_version.is_some_and(|version| version < 1)
        || input.bank_version.is_some_and(|version| version < 1)
    {
        return Err(validation_failed());
    }
    Ok(PreparedEdition {
        domain: InstrumentInput {
            kind,
            number,
            name,
            chart_id: input.chart_id.clone(),
            currency: input.currency.to_uppercase(),
            start_date: input.start_date.clone(),
            first_due_date: input.first_due_date.clone(),
            months: input.months,
            annual_rate_bps: input.annual_rate_bps,
            payment: input.payment.clone(),
            principal: input.principal.clone(),
            bank_account_id: input.bank_account_id.clone(),
            liability_account_id: input.liability_account_id.clone(),
            interest_account_id: input.interest_account_id.clone(),
            right_of_use_account_id: optional_id(&input.right_of_use_account_id)?,
            accumulated_account_id: optional_id(&input.accumulated_account_id)?,
            depreciation_account_id: optional_id(&input.depreciation_account_id)?,
            dimensions: input.dimensions.clone(),
            reason,
        },
        period_id: input.period_id.clone(),
        parent_id: optional_id(&input.parent_id)?,
        parent_version,
        bank_transaction_id: optional_id(&input.bank_transaction_id)?,
        bank_version: input.bank_version,
    })
}

/// Mirror `instrumentDecisionSchema`: a positive expected version
/// and a trimmed reason of 3..=2000 UTF-16 units.
pub fn validate_decision_input(
    input: &InstrumentDecisionInput,
) -> Result<PreparedDecision, BusinessError> {
    let reason = trimmed_in_range(&input.reason, 3, 2000)
        .ok_or_else(|| BusinessError::invalid("VALIDATION_FAILED", "Review the financing decision."))?;
    if input.expected_version < 1 {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the financing decision.",
        ));
    }
    Ok(PreparedDecision {
        expected_version: input.expected_version,
        reason,
    })
}

/// Mirror `instrumentRunSchema`: positive expected version and
/// bank version, kind `payment` (default) or `payoff`, ids of at
/// least one unit, a real calendar entry date, trimmed reason.
pub fn validate_run_input(
    input: &InstrumentRunInput,
) -> Result<PreparedRun, BusinessError> {
    let fail = || BusinessError::invalid("VALIDATION_FAILED", "Review the payment details.");
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(fail)?;
    if input.expected_version < 1
        || input.bank_version < 1
        || !matches!(input.kind.as_str(), "payment" | "payoff")
        || utf16_len(&input.period_id) < 1
        || utf16_len(&input.bank_transaction_id) < 1
        || !valid_date(&input.entry_date)
    {
        return Err(fail());
    }
    Ok(PreparedRun {
        expected_version: input.expected_version,
        kind: input.kind.clone(),
        period_id: input.period_id.clone(),
        entry_date: input.entry_date.clone(),
        bank_transaction_id: input.bank_transaction_id.clone(),
        bank_version: input.bank_version,
        reason,
    })
}

/// Mirror `instrumentReversalSchema`: the decision fields plus a
/// period id and a real calendar entry date.
pub fn validate_reversal_input(
    input: &InstrumentReversalInput,
) -> Result<PreparedReversal, BusinessError> {
    let fail = || BusinessError::invalid("VALIDATION_FAILED", "Review the reversal details.");
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(fail)?;
    if input.expected_version < 1
        || utf16_len(&input.period_id) < 1
        || !valid_date(&input.entry_date)
    {
        return Err(fail());
    }
    Ok(PreparedReversal {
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
    value.as_ref().map_or_else(|| "null".to_owned(), |text| json_string(text))
}

fn dimensions_json(dimensions: &BTreeMap<String, String>) -> String {
    let mut out = String::from("{");
    for (index, (key, value)) in dimensions.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&json_string(key));
        out.push(':');
        out.push_str(&json_string(value));
    }
    out.push('}');
    out
}

/// Canonical stored/fingerprint JSON of the parsed edition input,
/// in Zod schema key order (absent optionals omitted, exactly like
/// `JSON.stringify` over the Zod output).
fn edition_input_json(prepared: &PreparedEdition) -> String {
    let d = &prepared.domain;
    let mut out = String::from("{");
    let push = |out: &mut String, first: &mut bool, key: &str, raw: String| {
        if !*first {
            out.push(',');
        }
        *first = false;
        out.push_str(&json_string(key));
        out.push(':');
        out.push_str(&raw);
    };
    let mut first = true;
    push(&mut out, &mut first, "kind", json_string(match d.kind {
        InstrumentKind::Lease => "lease",
        InstrumentKind::Loan => "loan",
    }));
    push(&mut out, &mut first, "number", json_string(&d.number));
    push(&mut out, &mut first, "name", json_string(&d.name));
    push(&mut out, &mut first, "chartId", json_string(&d.chart_id));
    push(&mut out, &mut first, "currency", json_string(&d.currency));
    push(&mut out, &mut first, "startDate", json_string(&d.start_date));
    if let Some(due) = &d.first_due_date {
        push(&mut out, &mut first, "firstDueDate", json_string(due));
    }
    push(&mut out, &mut first, "months", d.months.to_string());
    push(&mut out, &mut first, "annualRateBps", d.annual_rate_bps.to_string());
    push(&mut out, &mut first, "payment", json_string(&d.payment));
    if let Some(principal) = &d.principal {
        push(&mut out, &mut first, "principal", json_string(principal));
    }
    push(&mut out, &mut first, "bankAccountId", json_string(&d.bank_account_id));
    push(&mut out, &mut first, "liabilityAccountId", json_string(&d.liability_account_id));
    push(&mut out, &mut first, "interestAccountId", json_string(&d.interest_account_id));
    if let Some(value) = &d.right_of_use_account_id {
        push(&mut out, &mut first, "rightOfUseAccountId", json_string(value));
    }
    if let Some(value) = &d.accumulated_account_id {
        push(&mut out, &mut first, "accumulatedAccountId", json_string(value));
    }
    if let Some(value) = &d.depreciation_account_id {
        push(&mut out, &mut first, "depreciationAccountId", json_string(value));
    }
    push(&mut out, &mut first, "dimensions", dimensions_json(&d.dimensions));
    push(&mut out, &mut first, "reason", json_string(&d.reason));
    push(&mut out, &mut first, "periodId", json_string(&prepared.period_id));
    if let Some(value) = &prepared.parent_id {
        push(&mut out, &mut first, "parentId", json_string(value));
    }
    if let Some(value) = prepared.parent_version {
        push(&mut out, &mut first, "parentVersion", value.to_string());
    }
    if let Some(value) = &prepared.bank_transaction_id {
        push(&mut out, &mut first, "bankTransactionId", json_string(value));
    }
    if let Some(value) = prepared.bank_version {
        push(&mut out, &mut first, "bankVersion", value.to_string());
    }
    out.push('}');
    out
}

fn decision_input_json(decision: &PreparedDecision) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{}}}",
        decision.expected_version,
        json_string(&decision.reason)
    )
}

fn run_input_json(run: &PreparedRun) -> String {
    format!(
        "{{\"expectedVersion\":{},\"kind\":{},\"periodId\":{},\"entryDate\":{},\"bankTransactionId\":{},\"bankVersion\":{},\"reason\":{}}}",
        run.expected_version,
        json_string(&run.kind),
        json_string(&run.period_id),
        json_string(&run.entry_date),
        json_string(&run.bank_transaction_id),
        run.bank_version,
        json_string(&run.reason)
    )
}

fn reversal_input_json(reversal: &PreparedReversal) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{},\"periodId\":{},\"entryDate\":{}}}",
        reversal.expected_version,
        json_string(&reversal.reason),
        json_string(&reversal.period_id),
        json_string(&reversal.entry_date)
    )
}

fn schedule_row_json(row: &InstrumentScheduleRow) -> String {
    format!(
        "{{\"ordinal\":{},\"dueDate\":{},\"opening\":{},\"payment\":{},\"interest\":{},\"principal\":{},\"closing\":{},\"depreciation\":{}}}",
        row.ordinal,
        json_string(&row.due_date),
        json_string(&row.opening),
        json_string(&row.payment),
        json_string(&row.interest),
        json_string(&row.principal),
        json_string(&row.closing),
        json_string(&row.depreciation)
    )
}

fn schedule_json(schedule: &StoredSchedule) -> String {
    let mut out = format!(
        "{{\"policy\":{},\"principal\":{},\"rows\":[",
        json_string(&schedule.policy),
        json_string(&schedule.principal)
    );
    for (index, row) in schedule.rows.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&schedule_row_json(row));
    }
    out.push(']');
    if let Some(right_of_use) = &schedule.right_of_use {
        out.push_str(&format!(",\"rightOfUse\":{}", json_string(right_of_use)));
    }
    out.push('}');
    out
}

fn sha256_hex(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn fingerprint(
    actor: &FinanceInstrumentCommandActor,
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
fn authority_value(actor: &FinanceInstrumentCommandActor) -> Value {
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

fn authorize_purchase(facts: &FinanceInstrumentCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    Ok(())
}

fn authorize_write(facts: &FinanceInstrumentCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    Ok(())
}

fn authorize_decide(facts: &FinanceInstrumentCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_approve_permission {
        return Err(permission_required());
    }
    Ok(())
}

/// TS `samePerson`: the preparer, or any linked person user id.
fn same_person(actor: &FinanceInstrumentCommandActor, prepared_by: &str) -> bool {
    actor.user_id == prepared_by
        || actor
            .person_user_ids
            .iter()
            .any(|linked| linked == prepared_by)
}

fn actor_coherent(actor: &FinanceInstrumentCommandActor) -> bool {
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

/// Prepare replay (TS `replayCommand` port): a stored receipt is
/// verified with its own record id; a miss returns `None`.
async fn replay_stored(
    c: &mut PgConnection,
    actor: &FinanceInstrumentCommandActor,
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

/// Decide/reverse replay (TS `reviewReplay` port): the fingerprint
/// always binds the target record id the caller is deciding.
async fn replay_decide(
    c: &mut PgConnection,
    actor: &FinanceInstrumentCommandActor,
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

struct Receipt<'a, T> {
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
/// retained TS `nativeFinanceCommit` values. The business writes
/// already executed on this unit share its transaction, so
/// receipt and effects commit or roll back together.
async fn commit_receipt<T>(
    c: &mut PgConnection,
    actor: &FinanceInstrumentCommandActor,
    receipt: Receipt<'_, T>,
) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let Receipt {
        operation,
        record_id,
        version,
        request_hash,
        command,
        now,
        result,
    } = receipt;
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

/// Existence probe (`SELECT 1` plans): any returned row is a hit.
async fn read_exists(
    c: &mut PgConnection,
    sql: String,
    binds: Vec<&str>,
) -> Result<bool, Error> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        query = query.bind(bind);
    }
    let row = query.fetch_optional(&mut *c).await?;
    Ok(row.is_some())
}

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

async fn require_tool(c: &mut PgConnection, company: &str) -> Result<(), Error> {
    let sql = plan_sql(FINANCE_RD_COMPANY_TOOL_ENABLED, 2).await?;
    let exists = sqlx::query_scalar::<_, Option<i32>>(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(TOOL)
        .fetch_optional(&mut *c)
        .await?;
    if exists.is_none() {
        return Err(tool_disabled());
    }
    Ok(())
}

struct EditionRow {
    id: String,
    company_id: String,
    root_id: String,
    parent_id: Option<String>,
    kind: String,
    number: String,
    name: String,
    chart_id: String,
    edition: i64,
    version: i64,
    status: String,
    content_json: String,
    schedule_json: String,
    source_hash: String,
    prepared_by: String,
    reviewed_by: Option<String>,
    activation_journal_id: Option<String>,
    reason: String,
    created_at: i64,
    updated_at: i64,
}

struct RunRow {
    instrument_id: String,
    ordinal: i64,
    version: i64,
    status: String,
    input_json: String,
    source_hash: String,
    bank_transaction_id: String,
    journal_id: Option<String>,
    prepared_by: String,
}

struct ChartRow {
    id: String,
    base_currency: String,
    status: String,
}

struct AccountRow {
    id: String,
    version: i64,
    currency: Option<String>,
    category: String,
    control_kind: String,
}

struct BankRow {
    id: String,
    version: i64,
    match_status: String,
    matched_type: Option<String>,
    matched_id: Option<String>,
    amount_minor: i64,
    currency: String,
    transaction_date: String,
    bank_account: String,
    source_hash: String,
}

struct HistoryRow {
    id: String,
    ordinal: i64,
    result_json: String,
    source_hash: String,
    journal_status: String,
    entry_date: String,
}

struct PeriodRow {
    state: String,
    start_date: String,
    end_date: String,
}

async fn read_edition(
    c: &mut PgConnection,
    id: &str,
    company: &str,
) -> Result<Option<EditionRow>, Error> {
    let sql = plan_sql(RD_INSTRUMENT_EDITION_ROW, 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(EditionRow {
            id: row.try_get("id")?,
            company_id: row.try_get("company_id")?,
            root_id: row.try_get("root_id")?,
            parent_id: row.try_get("parent_id")?,
            kind: row.try_get("kind")?,
            number: row.try_get("number")?,
            name: row.try_get("name")?,
            chart_id: row.try_get("chart_id")?,
            edition: row.try_get("edition")?,
            version: row.try_get("version")?,
            status: row.try_get("status")?,
            content_json: row.try_get("content_json")?,
            schedule_json: row.try_get("schedule_json")?,
            source_hash: row.try_get("source_hash")?,
            prepared_by: row.try_get("prepared_by")?,
            reviewed_by: row.try_get("reviewed_by")?,
            activation_journal_id: row.try_get("activation_journal_id")?,
            reason: row.try_get("reason")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    })
    .transpose()
}

async fn get_edition(
    c: &mut PgConnection,
    actor: &FinanceInstrumentCommandActor,
    id: &str,
) -> Result<EditionRow, Error> {
    read_edition(c, id, &actor.company_id).await?.ok_or_else(|| {
        BusinessError::new(
            FailureKind::NotFound,
            "INSTRUMENT_NOT_FOUND",
            "Financing agreement not found.",
        )
        .into()
    })
}

async fn read_run(
    c: &mut PgConnection,
    id: &str,
    company: &str,
) -> Result<Option<RunRow>, Error> {
    let sql = plan_sql(RD_INSTRUMENT_RUN_ROW, 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(RunRow {
            instrument_id: row.try_get("instrument_id")?,
            ordinal: row.try_get("ordinal")?,
            version: row.try_get("version")?,
            status: row.try_get("status")?,
            input_json: row.try_get("input_json")?,
            source_hash: row.try_get("source_hash")?,
            bank_transaction_id: row.try_get("bank_transaction_id")?,
            journal_id: row.try_get("journal_id")?,
            prepared_by: row.try_get("prepared_by")?,
        })
    })
    .transpose()
}

async fn get_run(
    c: &mut PgConnection,
    actor: &FinanceInstrumentCommandActor,
    id: &str,
) -> Result<RunRow, Error> {
    read_run(c, id, &actor.company_id).await?.ok_or_else(|| {
        BusinessError::new(
            FailureKind::NotFound,
            "INSTRUMENT_RUN_NOT_FOUND",
            "Financing payment draft not found.",
        )
        .into()
    })
}

async fn read_chart_point(
    c: &mut PgConnection,
    chart_id: &str,
    company: &str,
) -> Result<Option<ChartRow>, Error> {
    let sql = plan_sql(RD_INSTRUMENT_CHART_POINT, 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(chart_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(ChartRow {
            id: row.try_get("id")?,
            base_currency: row.try_get("base_currency")?,
            status: row.try_get("status")?,
        })
    })
    .transpose()
}

async fn read_accounts(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
    ids: &[String],
) -> Result<Vec<AccountRow>, Error> {
    let sql = plan_sql(FINANCE_RD_INSTRUMENT_ACCOUNTS, 3).await?;
    let ids_json = serde_json::to_string(ids).map_err(|_| unavailable())?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(chart_id)
        .bind(ids_json)
        .fetch_all(&mut *c)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(AccountRow {
                id: row.try_get("id")?,
                version: row.try_get("version")?,
                currency: row.try_get("currency")?,
                category: row.try_get("category")?,
                control_kind: row.try_get("control_kind")?,
            })
        })
        .collect()
}

async fn read_bank(
    c: &mut PgConnection,
    bank_id: &str,
    company: &str,
) -> Result<Option<BankRow>, Error> {
    let sql = plan_sql(RD_INSTRUMENT_BANK, 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(bank_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(BankRow {
            id: row.try_get("id")?,
            version: row.try_get("version")?,
            match_status: row.try_get("match_status")?,
            matched_type: row.try_get("matched_type")?,
            matched_id: row.try_get("matched_id")?,
            amount_minor: row.try_get("amount_minor")?,
            currency: row.try_get("currency")?,
            transaction_date: row.try_get("transaction_date")?,
            bank_account: row.try_get("bank_account")?,
            source_hash: row.try_get("source_hash")?,
        })
    })
    .transpose()
}

async fn read_history(
    c: &mut PgConnection,
    instrument_id: &str,
) -> Result<Vec<HistoryRow>, Error> {
    let sql = plan_sql(RD_INSTRUMENT_HISTORY, 1).await?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(instrument_id)
        .fetch_all(&mut *c)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(HistoryRow {
                id: row.try_get("id")?,
                ordinal: row.try_get("ordinal")?,
                result_json: row.try_get("result_json")?,
                source_hash: row.try_get("source_hash")?,
                journal_status: row.try_get("journal_status")?,
                entry_date: row.try_get("entry_date")?,
            })
        })
        .collect()
}

/// Retained history must be the contiguous posted prefix of the
/// schedule, in ordinal order (the plan already filters to posted
/// runs joined to their journals).
async fn checked_history(
    c: &mut PgConnection,
    edition_id: &str,
) -> Result<Vec<HistoryRow>, Error> {
    let rows = read_history(c, edition_id).await?;
    for (index, row) in rows.iter().enumerate() {
        if row.ordinal != i64::try_from(index + 1).map_err(|_| unavailable())?
            || row.journal_status != "posted"
        {
            return Err(conflict(
                "INSTRUMENT_HISTORY_CHANGED",
                "Reconcile the retained financing history before preparing more work.",
            ));
        }
    }
    Ok(rows)
}

async fn read_period(
    c: &mut PgConnection,
    period_id: &str,
    company: &str,
) -> Result<Option<PeriodRow>, Error> {
    let sql = plan_sql(RD_ENGINE_PERIOD, 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(period_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(PeriodRow {
            state: row.try_get("state")?,
            start_date: row.try_get("start_date")?,
            end_date: row.try_get("end_date")?,
        })
    })
    .transpose()
}

fn edition_row_json(row: &EditionRow) -> String {
    format!(
        "{{\"id\":{},\"company_id\":{},\"root_id\":{},\"parent_id\":{},\"kind\":{},\"number\":{},\"name\":{},\"chart_id\":{},\"edition\":{},\"version\":{},\"status\":{},\"content_json\":{},\"schedule_json\":{},\"source_hash\":{},\"prepared_by\":{},\"reviewed_by\":{},\"activation_journal_id\":{},\"reason\":{},\"created_at\":{},\"updated_at\":{}}}",
        json_string(&row.id),
        json_string(&row.company_id),
        json_string(&row.root_id),
        optional_string(&row.parent_id),
        json_string(&row.kind),
        json_string(&row.number),
        json_string(&row.name),
        json_string(&row.chart_id),
        row.edition,
        row.version,
        json_string(&row.status),
        json_string(&row.content_json),
        json_string(&row.schedule_json),
        json_string(&row.source_hash),
        json_string(&row.prepared_by),
        optional_string(&row.reviewed_by),
        optional_string(&row.activation_journal_id),
        json_string(&row.reason),
        row.created_at,
        row.updated_at
    )
}

fn chart_json(chart: &ChartRow) -> String {
    format!(
        "{{\"id\":{},\"base_currency\":{},\"status\":{}}}",
        json_string(&chart.id),
        json_string(&chart.base_currency),
        json_string(&chart.status)
    )
}

fn account_json(account: &AccountRow) -> String {
    format!(
        "{{\"id\":{},\"version\":{},\"currency\":{},\"category\":{},\"control_kind\":{}}}",
        json_string(&account.id),
        account.version,
        optional_string(&account.currency),
        json_string(&account.category),
        json_string(&account.control_kind)
    )
}

fn bank_json(bank: &BankRow) -> String {
    format!(
        "{{\"id\":{},\"version\":{},\"match_status\":{},\"matched_type\":{},\"matched_id\":{},\"amount_minor\":{},\"currency\":{},\"transaction_date\":{},\"bank_account\":{},\"source_hash\":{}}}",
        json_string(&bank.id),
        bank.version,
        json_string(&bank.match_status),
        optional_string(&bank.matched_type),
        optional_string(&bank.matched_id),
        bank.amount_minor,
        json_string(&bank.currency),
        json_string(&bank.transaction_date),
        json_string(&bank.bank_account),
        json_string(&bank.source_hash)
    )
}

fn history_row_json(row: &HistoryRow) -> String {
    format!(
        "{{\"id\":{},\"ordinal\":{},\"result_json\":{},\"source_hash\":{},\"journal_status\":{},\"entry_date\":{}}}",
        json_string(&row.id),
        row.ordinal,
        json_string(&row.result_json),
        json_string(&row.source_hash),
        json_string(&row.journal_status),
        json_string(&row.entry_date)
    )
}

struct ConfigFacts {
    chart: ChartRow,
    accounts: Vec<AccountRow>,
}

impl ConfigFacts {
    fn json(&self) -> String {
        let accounts: Vec<String> = self.accounts.iter().map(account_json).collect();
        format!(
            "{{\"chart\":{},\"accounts\":[{}]}}",
            chart_json(&self.chart),
            accounts.join(",")
        )
    }
}

/// TS `configuration`: money scale, active primary book in the
/// functional currency, distinct same-book accounts with the
/// retained category/control-kind mapping per kind.
async fn configuration(
    c: &mut PgConnection,
    actor: &FinanceInstrumentCommandActor,
    input: &InstrumentInput,
) -> Result<ConfigFacts, Error> {
    require_two_decimal_scale(c, &actor.company_id, &input.currency).await?;
    let chart = read_chart_point(c, &input.chart_id, &actor.company_id).await?;
    let secondary_sql = plan_sql(RD_SECONDARY_CHART_RULE_APPROVED, 2).await?;
    let secondary = read_exists(
        c,
        secondary_sql,
        vec![&actor.company_id, &input.chart_id],
    )
    .await?;
    let primary_error = || {
        invalid(
            "INSTRUMENT_PRIMARY_BOOK_REQUIRED",
            "Use the active primary book and its functional currency.",
        )
    };
    let Some(chart) = chart else {
        return Err(primary_error());
    };
    if chart.base_currency != input.currency || secondary {
        return Err(primary_error());
    }
    let mut ids = vec![
        input.bank_account_id.clone(),
        input.liability_account_id.clone(),
        input.interest_account_id.clone(),
    ];
    if input.kind == InstrumentKind::Lease {
        ids.push(
            input
                .right_of_use_account_id
                .clone()
                .ok_or_else(|| invalid("VALIDATION_FAILED", "Review the financing details."))?,
        );
        ids.push(
            input
                .accumulated_account_id
                .clone()
                .ok_or_else(|| invalid("VALIDATION_FAILED", "Review the financing details."))?,
        );
        ids.push(
            input
                .depreciation_account_id
                .clone()
                .ok_or_else(|| invalid("VALIDATION_FAILED", "Review the financing details."))?,
        );
    }
    let distinct: BTreeSet<&String> = ids.iter().collect();
    if distinct.len() != ids.len() {
        return Err(invalid(
            "INSTRUMENT_ACCOUNTS_REQUIRED",
            "Financing mappings must use distinct accounts.",
        ));
    }
    let accounts = read_accounts(c, &actor.company_id, &input.chart_id, &ids).await?;
    let by_id = |id: &str| accounts.iter().find(|account| account.id == id);
    let mut valid = accounts.len() == ids.len()
        && accounts
            .iter()
            .all(|account| account.currency.as_deref() == Some(input.currency.as_str()));
    let lease_check = |account: Option<&AccountRow>, category: &str| {
        account.is_some_and(|row| row.category == category && row.control_kind == "none")
    };
    valid = valid
        && by_id(&input.bank_account_id).is_some_and(|row| {
            row.category == "asset" && row.control_kind == "bank"
        })
        && lease_check(by_id(&input.liability_account_id), "liability")
        && lease_check(by_id(&input.interest_account_id), "expense");
    if input.kind == InstrumentKind::Lease {
        valid = valid
            && lease_check(
                input.right_of_use_account_id.as_deref().and_then(by_id),
                "asset",
            )
            && lease_check(
                input.accumulated_account_id.as_deref().and_then(by_id),
                "asset",
            )
            && lease_check(
                input.depreciation_account_id.as_deref().and_then(by_id),
                "expense",
            );
    }
    if !valid {
        return Err(invalid(
            "INSTRUMENT_ACCOUNTS_REQUIRED",
            "Map same-book bank, liability and expense accounts, with separate noncontrol right-of-use accounts for a lease.",
        ));
    }
    Ok(ConfigFacts { chart, accounts })
}

/// TS `bankEvidence`: an exact imported, still-unmatched movement
/// for the signed amount on the exact date.
async fn bank_evidence(
    c: &mut PgConnection,
    actor: &FinanceInstrumentCommandActor,
    input: &InstrumentInput,
    bank_id: Option<&str>,
    version: Option<i64>,
    signed: &BigInt,
    date: &str,
) -> Result<BankRow, Error> {
    let (Some(bank_id), Some(version)) = (bank_id, version) else {
        return Err(invalid(
            "INSTRUMENT_BANK_EVIDENCE_REQUIRED",
            "Select an exact imported bank movement and its version.",
        ));
    };
    let bank = read_bank(c, bank_id, &actor.company_id).await?;
    let changed = || {
        conflict(
            "INSTRUMENT_BANK_EVIDENCE_CHANGED",
            "Select an unmatched movement with the exact account, currency, date and cash amount.",
        )
    };
    let Some(bank) = bank else {
        return Err(changed());
    };
    if bank.version != version
        || bank.match_status != "unmatched"
        || bank.bank_account != input.bank_account_id
        || bank.currency != input.currency
        || BigInt::from(bank.amount_minor) != *signed
        || bank.transaction_date != date
    {
        return Err(changed());
    }
    Ok(bank)
}

fn units_of(value: &str) -> Result<BigInt, Error> {
    decimal_to_units(value, 2).map_err(|_| unavailable())
}

/// TS `carrying`: settled liability, right-of-use carrying amount
/// and the last settled date (or commencement) of an edition.
fn carrying(
    schedule: &StoredSchedule,
    history: &[HistoryRow],
    fallback_date: &str,
) -> Result<(BigInt, BigInt, String), Error> {
    let last = history.last();
    let liability = match last {
        Some(row) => {
            let result: InstrumentScheduleRow =
                serde_json::from_str(&row.result_json).map_err(|_| unavailable())?;
            units_of(&result.closing)?
        }
        None => units_of(&schedule.principal)?,
    };
    let mut depreciation_total = BigInt::default();
    for row in history {
        let result: InstrumentScheduleRow =
            serde_json::from_str(&row.result_json).map_err(|_| unavailable())?;
        depreciation_total += units_of(&result.depreciation)?;
    }
    let rou_base = match &schedule.right_of_use {
        Some(value) => units_of(value)?,
        None => units_of(&schedule.principal)?,
    };
    let last_date = match last {
        Some(row) => row.entry_date.clone(),
        None => fallback_date.to_owned(),
    };
    Ok((liability, rou_base - depreciation_total, last_date))
}

/// TS `terms(row)`: parse the stored edition content. The TS
/// schema parse throws on malformed stored content; the draft
/// fails closed with the validation error (probe decides the
/// exact surface).
fn terms(row: &EditionRow) -> Result<PreparedEdition, Error> {
    let input: InstrumentEditionInput =
        serde_json::from_str(&row.content_json).map_err(|_| {
            invalid("VALIDATION_FAILED", "Review the financing terms.")
        })?;
    validate_edition_input(&input).map_err(|_| {
        invalid("VALIDATION_FAILED", "Review the financing terms.")
    })
}

fn stored_schedule_of(row: &EditionRow) -> Result<StoredSchedule, Error> {
    serde_json::from_str(&row.schedule_json).map_err(|_| unavailable())
}

struct EditionEvidence {
    calculation: StoredSchedule,
    parent: Option<EditionRow>,
    adjustment: BigInt,
    bank: Option<BankRow>,
    hash: String,
}

/// TS `editionEvidence`: configuration, schedule, the lease
/// amendment remeasurement against the settled parent boundary,
/// exact loan bank evidence, and the source hash over the
/// retained facts.
async fn edition_evidence(
    c: &mut PgConnection,
    actor: &FinanceInstrumentCommandActor,
    prepared: &PreparedEdition,
) -> Result<EditionEvidence, Error> {
    let input = &prepared.domain;
    let config = configuration(c, actor, input).await?;
    let schedule = instrument_schedule(input).map_err(|_| {
        invalid("VALIDATION_FAILED", "Review the financing terms.")
    })?;
    let mut calculation = stored_schedule(&schedule);
    let parent = match &prepared.parent_id {
        Some(parent_id) => Some(get_edition(c, actor, parent_id).await?),
        None => None,
    };
    let mut prior_rows: Vec<HistoryRow> = Vec::new();
    let mut adjustment = units_of(&calculation.principal)?;
    if let Some(parent_row) = &parent {
        let changed = || {
            conflict(
                "LEASE_AMENDMENT_CHANGED",
                "Amend the current active lease edition using its current version.",
            )
        };
        if input.kind != InstrumentKind::Lease
            || parent_row.kind != "lease"
            || parent_row.status != "active"
            || Some(parent_row.version) != prepared.parent_version
        {
            return Err(changed());
        }
        let old = terms(parent_row)?;
        let old_domain = &old.domain;
        if old_domain.number != input.number
            || old_domain.chart_id != input.chart_id
            || old_domain.currency != input.currency
            || old_domain.bank_account_id != input.bank_account_id
            || old_domain.liability_account_id != input.liability_account_id
            || old_domain.right_of_use_account_id != input.right_of_use_account_id
            || old_domain.accumulated_account_id != input.accumulated_account_id
            || old_domain.depreciation_account_id != input.depreciation_account_id
            || old_domain.interest_account_id != input.interest_account_id
        {
            return Err(invalid(
                "LEASE_AMENDMENT_MAPPING",
                "Retain the original book and accounts when remeasuring a lease.",
            ));
        }
        prior_rows = checked_history(c, &parent_row.id).await?;
        let parent_schedule = stored_schedule_of(parent_row)?;
        let (liability, settled_rou, last_date) =
            carrying(&parent_schedule, &prior_rows, &old_domain.start_date)?;
        if input.start_date != last_date || liability <= BigInt::default() {
            return Err(invalid(
                "LEASE_AMENDMENT_BOUNDARY",
                "Remeasure at the last settled boundary, before preparing its next payment.",
            ));
        }
        let pending_sql = plan_sql(FINANCE_RD_INSTRUMENT_PENDING_RUNS, 1).await?;
        if read_exists(c, pending_sql, vec![&parent_row.id]).await? {
            return Err(conflict(
                "LEASE_PAYMENT_PENDING",
                "Decide existing payment drafts before remeasurement.",
            ));
        }
        adjustment = units_of(&calculation.principal)? - &liability;
        let right_of_use = &settled_rou + &adjustment;
        if right_of_use < BigInt::default() {
            return Err(invalid(
                "LEASE_REMEASUREMENT_NEGATIVE_ASSET",
                "The revised liability cannot reduce the right-of-use carrying amount below zero under this policy.",
            ));
        }
        let months = BigInt::from(input.months);
        let mut previous = BigInt::default();
        for row in &mut calculation.rows {
            let target = &right_of_use * BigInt::from(row.ordinal) / &months;
            row.depreciation =
                units_to_decimal(&(&target - &previous), 2).map_err(|_| unavailable())?;
            previous = target;
        }
        calculation.right_of_use =
            Some(units_to_decimal(&right_of_use, 2).map_err(|_| unavailable())?);
    }
    let bank = if input.kind == InstrumentKind::Loan {
        let principal = units_of(&calculation.principal)?;
        Some(
            bank_evidence(
                c,
                actor,
                input,
                prepared.bank_transaction_id.as_deref(),
                prepared.bank_version,
                &principal,
                &input.start_date,
            )
            .await?,
        )
    } else {
        None
    };
    let prior_json: Vec<String> = prior_rows.iter().map(history_row_json).collect();
    let hash_input = format!(
        "{{\"input\":{},\"config\":{},\"parent\":{},\"priorRows\":[{}],\"bank\":{},\"calculation\":{}}}",
        edition_input_json(prepared),
        config.json(),
        parent.as_ref().map_or_else(|| "null".to_owned(), edition_row_json),
        prior_json.join(","),
        bank.as_ref().map_or_else(|| "null".to_owned(), bank_json),
        schedule_json(&calculation)
    );
    Ok(EditionEvidence {
        calculation,
        parent,
        adjustment,
        bank,
        hash: sha256_hex(&hash_input),
    })
}

/// One prepared journal line in minor units (the TS journal
/// preparation converts the decimal line amounts at scale 2).
struct JournalLineDraft {
    account_id: String,
    debit_minor: i64,
    credit_minor: i64,
    dimensions_json: String,
}

fn minor_of(units: &BigInt) -> Result<i64, Error> {
    i64::try_from(units.clone()).map_err(|_| unavailable())
}

fn journal_line(
    account_id: &str,
    amount: &BigInt,
    debit: bool,
    dimensions_json: &str,
) -> Result<JournalLineDraft, Error> {
    let minor = minor_of(amount)?;
    Ok(JournalLineDraft {
        account_id: account_id.to_owned(),
        debit_minor: if debit { minor } else { 0 },
        credit_minor: if debit { 0 } else { minor },
        dimensions_json: dimensions_json.to_owned(),
    })
}

struct RunEvidence {
    content: PreparedEdition,
    result: InstrumentScheduleRow,
    ordinal: i64,
    hash: String,
    lines: Vec<JournalLineDraft>,
}

/// TS `runEvidence`: current active agreement, contiguous posted
/// history, the next retained schedule row (or the exact
/// day-count payoff), sequence checks, exact bank evidence, the
/// source hash and the payment journal lines.
async fn run_evidence(
    c: &mut PgConnection,
    actor: &FinanceInstrumentCommandActor,
    row: &EditionRow,
    run: &PreparedRun,
) -> Result<RunEvidence, Error> {
    if row.status != "active" || row.version != run.expected_version {
        return Err(conflict(
            "INSTRUMENT_CHANGED",
            "Use the current active agreement version.",
        ));
    }
    let content = terms(row)?;
    let config = configuration(c, actor, &content.domain).await?;
    let rows = checked_history(c, &row.id).await?;
    let schedule = stored_schedule_of(row)?;
    let ordinal = i64::try_from(rows.len() + 1).map_err(|_| unavailable())?;
    if ordinal > i64::try_from(schedule.rows.len()).map_err(|_| unavailable())? {
        return Err(conflict(
            "INSTRUMENT_COMPLETE",
            "The financing schedule is complete.",
        ));
    }
    let mut result = schedule
        .rows
        .get(rows.len())
        .cloned()
        .ok_or_else(unavailable)?;
    if run.kind == "payoff" {
        if content.domain.kind != InstrumentKind::Loan {
            return Err(invalid(
                "LOAN_PAYOFF_REQUIRED",
                "This payoff command is available for loans.",
            ));
        }
        let (liability, _, last_date) =
            carrying(&schedule, &rows, &content.domain.start_date)?;
        if run.entry_date < last_date || run.entry_date > result.due_date {
            return Err(invalid(
                "LOAN_PAYOFF_DATE",
                "Settle past due instalments first; payoff must fall between the last settled date and next due date.",
            ));
        }
        let days = date_days(&run.entry_date)
            .zip(date_days(&last_date))
            .map(|(entry, last)| entry - last)
            .ok_or_else(unavailable)?;
        let interest = half_away(
            &(&liability * BigInt::from(content.domain.annual_rate_bps) * BigInt::from(days)),
            &BigInt::from(3_650_000_u32),
        )
        .map_err(|_| unavailable())?;
        let to_decimal = |units: &BigInt| -> Result<String, Error> {
            units_to_decimal(units, 2).map_err(|_| unavailable())
        };
        result = InstrumentScheduleRow {
            due_date: run.entry_date.clone(),
            opening: to_decimal(&liability)?,
            payment: to_decimal(&(&liability + &interest))?,
            interest: to_decimal(&interest)?,
            principal: to_decimal(&liability)?,
            closing: "0.00".to_owned(),
            depreciation: "0.00".to_owned(),
            ..result
        };
    } else if run.entry_date < result.due_date {
        return Err(invalid(
            "INSTRUMENT_NOT_DUE",
            "Post a scheduled instalment on or after its due date.",
        ));
    }
    if let Some(last) = rows.last()
        && run.entry_date < last.entry_date {
            return Err(invalid(
                "INSTRUMENT_SEQUENCE",
                "Payments must follow their retained accounting dates.",
            ));
        }
    let signed = -units_of(&result.payment)?;
    let bank = bank_evidence(
        c,
        actor,
        &content.domain,
        Some(&run.bank_transaction_id),
        Some(run.bank_version),
        &signed,
        &run.entry_date,
    )
    .await?;
    let rows_json: Vec<String> = rows.iter().map(history_row_json).collect();
    let hash_input = format!(
        "{{\"row\":{},\"config\":{},\"rows\":[{}],\"input\":{},\"result\":{},\"bank\":{}}}",
        edition_row_json(row),
        config.json(),
        rows_json.join(","),
        run_input_json(run),
        schedule_row_json(&result),
        bank_json(&bank)
    );
    let dimensions = dimensions_json(&content.domain.dimensions);
    let mut lines = vec![
        journal_line(
            &content.domain.liability_account_id,
            &units_of(&result.principal)?,
            true,
            &dimensions,
        )?,
        journal_line(
            &content.domain.bank_account_id,
            &units_of(&result.payment)?,
            false,
            &dimensions,
        )?,
    ];
    if units_of(&result.interest)? > BigInt::default() {
        lines.push(journal_line(
            &content.domain.interest_account_id,
            &units_of(&result.interest)?,
            true,
            &dimensions,
        )?);
    }
    if units_of(&result.depreciation)? > BigInt::default() {
        let depreciation_account = content
            .domain
            .depreciation_account_id
            .as_deref()
            .ok_or_else(unavailable)?;
        let accumulated_account = content
            .domain
            .accumulated_account_id
            .as_deref()
            .ok_or_else(unavailable)?;
        lines.push(journal_line(
            depreciation_account,
            &units_of(&result.depreciation)?,
            true,
            &dimensions,
        )?);
        lines.push(journal_line(
            accumulated_account,
            &units_of(&result.depreciation)?,
            false,
            &dimensions,
        )?);
    }
    Ok(RunEvidence {
        content,
        result,
        ordinal,
        hash: sha256_hex(&hash_input),
        lines,
    })
}

struct Journal<'a> {
    chart_id: &'a str,
    period_id: &'a str,
    entry_date: &'a str,
    currency: &'a str,
    lines: &'a [JournalLineDraft],
    key: &'a CommandKey,
}

/// TS journal preparation retained checks (chart, period, money
/// scale, line balance and precision, active posting accounts),
/// specialised to the instrument identity FX: configuration has
/// already pinned the journal currency to the chart base currency,
/// so the functional rate is exactly 1_000_000 micros. Returns
/// the key-derived journal id and number.
async fn validate_journal(
    c: &mut PgConnection,
    actor: &FinanceInstrumentCommandActor,
    check: Journal<'_>,
) -> Result<(String, String), Error> {
    let Journal {
        chart_id,
        period_id,
        entry_date,
        currency,
        lines,
        key,
    } = check;
    let chart_sql = plan_sql(RD_ACTIVE_CHART_BASE_CURRENCY, 2).await?;
    let chart = sqlx::query(sqlx::AssertSqlSafe(chart_sql))
        .bind(chart_id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *c)
        .await?;
    let Some(chart) = chart else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "CHART_NOT_FOUND",
            "Active chart not found.",
        )
        .into());
    };
    let base_currency: String = chart.try_get("base_currency")?;
    let period = read_period(c, period_id, &actor.company_id).await?;
    let Some(period) = period else {
        return Err(invalid("PERIOD_NOT_FOUND", "Accounting period not found."));
    };
    if entry_date < period.start_date.as_str() || entry_date > period.end_date.as_str() {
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
    if read_exists(c, cover_sql, vec![&actor.company_id, entry_date]).await? {
        return Err(conflict(
            "PERIOD_CLOSED",
            "This date is covered by a closed or closing Company period. Use the next open date or independently reopen the period.",
        ));
    }
    require_two_decimal_scale(c, &actor.company_id, currency).await?;
    require_two_decimal_scale(c, &actor.company_id, &base_currency).await?;
    if currency != base_currency {
        return Err(unavailable());
    }
    let mut debit_total: i128 = 0;
    let mut credit_total: i128 = 0;
    let mut has_debit = false;
    let mut has_credit = false;
    for line in lines {
        if (line.debit_minor > 0) == (line.credit_minor > 0)
            || line.debit_minor < 0
            || line.credit_minor < 0
        {
            return Err(invalid(
                "INVALID_JOURNAL_LINE",
                "Each line requires one positive debit or credit.",
            ));
        }
        has_debit |= line.debit_minor > 0;
        has_credit |= line.credit_minor > 0;
        debit_total += i128::from(line.debit_minor);
        credit_total += i128::from(line.credit_minor);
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
    let mut account_ids: Vec<String> = Vec::new();
    for line in lines {
        if !account_ids.contains(&line.account_id) {
            account_ids.push(line.account_id.clone());
        }
    }
    let accounts_sql = plan_sql(FINANCE_RD_JOURNAL_ACTIVE_ACCOUNT_IDS, 3).await?;
    let valid = sqlx::query(sqlx::AssertSqlSafe(accounts_sql))
        .bind(&actor.company_id)
        .bind(chart_id)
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
    ))
}

/// Validate, then insert one posted journal with its lines
/// (`finance_journal_create` / `finance_journal_line_create`
/// statement SQL with typed binds). The period guard condition
/// (`finance_guard_journal_open_period`: state `open` covering
/// the entry date) is rechecked from the period row read inside
/// `validate_journal`'s period check cadence: the state CHECK
/// admits only open/closing/closed, and closed/closing already
/// failed there.
#[allow(clippy::too_many_arguments)]
async fn insert_journal(
    c: &mut PgConnection,
    actor: &FinanceInstrumentCommandActor,
    chart_id: &str,
    period_id: &str,
    entry_date: &str,
    currency: &str,
    source_type: &str,
    source_id: &str,
    memo: &str,
    lines: &[JournalLineDraft],
    key: &CommandKey,
    now: i64,
) -> Result<String, Error> {
    let (journal_id, number) = validate_journal(
        c,
        actor,
        Journal {
            chart_id,
            period_id,
            entry_date,
            currency,
            lines,
            key,
        },
    )
    .await?;
    let result = sqlx::query(
        "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,is_opening,status,created_by,posted_by,posted_at,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18)",
    )
    .bind(&journal_id)
    .bind(&actor.company_id)
    .bind(chart_id)
    .bind(period_id)
    .bind(&number)
    .bind(entry_date)
    .bind(currency)
    .bind(1_000_000_i64)
    .bind(source_type)
    .bind(source_id)
    .bind(memo)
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
        .bind("")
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

/// Activation lines for one edition evidence (TS
/// `activationJournal` lines; the caller decides validation-only
/// at prepare time versus insertion at decide time).
fn activation_lines(
    prepared: &PreparedEdition,
    evidence: &EditionEvidence,
) -> Result<Vec<JournalLineDraft>, Error> {
    if evidence.adjustment == BigInt::default() {
        return Ok(Vec::new());
    }
    let positive = evidence.adjustment > BigInt::default();
    let amount = if positive {
        evidence.adjustment.clone()
    } else {
        -&evidence.adjustment
    };
    let debit_account = if prepared.domain.kind == InstrumentKind::Lease {
        prepared
            .domain
            .right_of_use_account_id
            .as_deref()
            .ok_or_else(unavailable)?
    } else {
        prepared.domain.bank_account_id.as_str()
    };
    let dimensions = dimensions_json(&prepared.domain.dimensions);
    Ok(vec![
        journal_line(debit_account, &amount, positive, &dimensions)?,
        journal_line(
            &prepared.domain.liability_account_id,
            &amount,
            !positive,
            &dimensions,
        )?,
    ])
}

async fn supersede_parent(
    c: &mut PgConnection,
    parent_id: &str,
    now: i64,
) -> Result<(), Error> {
    let result = sqlx::query(
        "UPDATE finance_instrument_editions SET status='superseded',version=version+1,updated_at=$1 WHERE id=$2",
    )
    .bind(now)
    .bind(parent_id)
    .execute(&mut *c)
    .await?;
    if result.rows_affected() != 1 {
        return Err(unavailable());
    }
    Ok(())
}

async fn match_bank(
    c: &mut PgConnection,
    journal_id: &str,
    bank_transaction_id: &str,
) -> Result<(), Error> {
    let result = sqlx::query(
        "UPDATE finance_bank_transactions SET match_status='matched',matched_type='journal',matched_id=$1,version=version+1 WHERE id=$2",
    )
    .bind(journal_id)
    .bind(bank_transaction_id)
    .execute(&mut *c)
    .await?;
    if result.rows_affected() != 1 {
        return Err(unavailable());
    }
    Ok(())
}

async fn agree_edition(
    c: &mut PgConnection,
    status: &str,
    now: i64,
    edition_id: &str,
) -> Result<(), Error> {
    let result = sqlx::query(
        "UPDATE finance_instrument_editions SET status=$1,version=version+1,updated_at=$2 WHERE id=$3",
    )
    .bind(status)
    .bind(now)
    .bind(edition_id)
    .execute(&mut *c)
    .await?;
    if result.rows_affected() != 1 {
        return Err(unavailable());
    }
    Ok(())
}

async fn insert_edition_row(
    c: &mut PgConnection,
    actor: &FinanceInstrumentCommandActor,
    prepared: &PreparedEdition,
    evidence: &EditionEvidence,
    id: &str,
    now: i64,
) -> Result<(), Error> {
    let d = &prepared.domain;
    let (root_id, parent_id, edition) = match &evidence.parent {
        Some(parent) => (
            parent.root_id.clone(),
            Some(parent.id.clone()),
            parent.edition + 1,
        ),
        None => (id.to_owned(), None, 1),
    };
    let result = sqlx::query(
        "INSERT INTO finance_instrument_editions(id,company_id,root_id,parent_id,kind,number,name,chart_id,edition,content_json,schedule_json,source_hash,prepared_by,reason,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16)",
    )
    .bind(id)
    .bind(&actor.company_id)
    .bind(&root_id)
    .bind(parent_id)
    .bind(match d.kind {
        InstrumentKind::Lease => "lease",
        InstrumentKind::Loan => "loan",
    })
    .bind(&d.number)
    .bind(&d.name)
    .bind(&d.chart_id)
    .bind(edition)
    .bind(edition_input_json(prepared))
    .bind(schedule_json(&evidence.calculation))
    .bind(&evidence.hash)
    .bind(&actor.user_id)
    .bind(&d.reason)
    .bind(now)
    .bind(now)
    .execute(&mut *c)
    .await?;
    if result.rows_affected() != 1 {
        return Err(unavailable());
    }
    Ok(())
}

async fn insert_run_row(
    c: &mut PgConnection,
    actor: &FinanceInstrumentCommandActor,
    edition_id: &str,
    run: &PreparedRun,
    evidence: &RunEvidence,
    run_id: &str,
    now: i64,
) -> Result<(), Error> {
    let result = sqlx::query(
        "INSERT INTO finance_instrument_runs(id,company_id,instrument_id,kind,ordinal,input_json,result_json,source_hash,bank_transaction_id,prepared_by,reason,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
    )
    .bind(run_id)
    .bind(&actor.company_id)
    .bind(edition_id)
    .bind(&run.kind)
    .bind(evidence.ordinal)
    .bind(run_input_json(run))
    .bind(schedule_row_json(&evidence.result))
    .bind(&evidence.hash)
    .bind(&run.bank_transaction_id)
    .bind(&actor.user_id)
    .bind(&run.reason)
    .bind(now)
    .bind(now)
    .execute(&mut *c)
    .await?;
    if result.rows_affected() != 1 {
        return Err(unavailable());
    }
    Ok(())
}

pub async fn prepare_instrument(
    c: &mut PgConnection,
    actor: &FinanceInstrumentCommandActor,
    facts: &FinanceInstrumentCommandFacts,
    command: &CommandKey,
    input: &InstrumentEditionInput,
    now: i64,
) -> Result<PreparedInstrumentResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    let prepared = validate_edition_input(input).map_err(Error::from)?;
    let input_json = edition_input_json(&prepared);
    let id = format!("instrument-{}", command.as_str());
    if let Some(raw) = replay_stored(c, actor, command, PREPARE_OPERATION, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    require_tool(c, &actor.company_id).await?;
    let evidence = edition_evidence(c, actor, &prepared).await?;
    let lines = activation_lines(&prepared, &evidence)?;
    if !lines.is_empty() {
        validate_journal(
            c,
            actor,
            Journal {
                chart_id: &prepared.domain.chart_id,
                period_id: &prepared.period_id,
                entry_date: &prepared.domain.start_date,
                currency: &prepared.domain.currency,
                lines: &lines,
                key: command,
            },
        )
        .await?;
    }
    insert_edition_row(c, actor, &prepared, &evidence, &id, now).await?;
    let result = PreparedInstrumentResult {
        id: id.clone(),
        status: "draft".to_owned(),
        version: 1,
        principal: evidence.calculation.principal.clone(),
    };
    let hash = fingerprint(actor, PREPARE_OPERATION, &id, &input_json);
    commit_receipt(
        c,
        actor,
        Receipt {
            operation: PREPARE_OPERATION,
            record_id: &id,
            version: 1,
            request_hash: &hash,
            command,
            now,
            result: &result,
        },
    )
    .await
}

pub struct Decision<'a> {
    pub command: &'a CommandKey,
    pub id: &'a str,
    pub action: &'a str,
    pub input: &'a InstrumentDecisionInput,
    pub now: i64,
}

pub async fn decide_instrument(
    c: &mut PgConnection,
    actor: &FinanceInstrumentCommandActor,
    facts: &FinanceInstrumentCommandFacts,
    args: Decision<'_>,
) -> Result<DecidedInstrumentResult, Error> {
    let Decision {
        command,
        id: edition_id,
        action,
        input,
        now,
    } = args;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let (status, operation) = match action {
        "approve" => ("active", "finance.instrument.approve"),
        "reject" => ("rejected", "finance.instrument.reject"),
        _ => {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Review the financing decision.",
            ))
        }
    };
    authorize_decide(facts)?;
    let decision = validate_decision_input(input).map_err(Error::from)?;
    let input_json = decision_input_json(&decision);
    if let Some(raw) =
        replay_decide(c, actor, command, operation, edition_id, &input_json).await?
    {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let row = get_edition(c, actor, edition_id).await?;
    if row.status != "draft" || row.version != decision.expected_version {
        return Err(conflict(
            "INSTRUMENT_CHANGED",
            "Refresh the financing draft before deciding.",
        ));
    }
    if same_person(actor, &row.prepared_by) {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "Another Finance approver must review the financing terms.",
        ));
    }
    let content = terms(&row)?;
    let evidence = if action == "approve" {
        Some(edition_evidence(c, actor, &content).await?)
    } else {
        None
    };
    if let Some(evidence) = &evidence
        && evidence.hash != row.source_hash {
            return Err(conflict(
                "INSTRUMENT_SOURCE_CHANGED",
                "Financing terms, bank evidence or mappings changed. Reject and prepare again.",
            ));
        }
    let mut journal_id: Option<String> = None;
    if let Some(evidence) = &evidence {
        if let Some(parent) = &evidence.parent {
            supersede_parent(c, &parent.id, now).await?;
        }
        let lines = activation_lines(&content, evidence)?;
        if !lines.is_empty() {
            journal_id = Some(
                insert_journal(
                    c,
                    actor,
                    &content.domain.chart_id,
                    &content.period_id,
                    &content.domain.start_date,
                    &content.domain.currency,
                    "instrument_activation",
                    edition_id,
                    &content.domain.reason,
                    &lines,
                    command,
                    now,
                )
                .await?,
            );
        }
        if let (Some(bank), Some(journal)) = (&evidence.bank, &journal_id) {
            match_bank(c, journal, &bank.id).await?;
        }
    }
    // Retained draft guard condition, rechecked from the row read
    // above on this unit: status draft at the expected version.
    let result = sqlx::query(
        "UPDATE finance_instrument_editions SET status=$1,reviewed_by=$2,activation_journal_id=$3,version=version+1,updated_at=$4 WHERE id=$5 AND status='draft' AND version=$6",
    )
    .bind(status)
    .bind(&actor.user_id)
    .bind(journal_id.as_deref())
    .bind(now)
    .bind(edition_id)
    .bind(decision.expected_version)
    .execute(&mut *c)
    .await?;
    if result.rows_affected() != 1 {
        return Err(conflict(
            "INSTRUMENT_CHANGED",
            "Refresh the financing draft before deciding.",
        ));
    }
    let result = DecidedInstrumentResult {
        id: edition_id.to_owned(),
        status: status.to_owned(),
        version: decision.expected_version + 1,
        journal_id,
    };
    let hash = fingerprint(actor, operation, edition_id, &input_json);
    commit_receipt(
        c,
        actor,
        Receipt {
            operation,
            record_id: edition_id,
            version: decision.expected_version + 1,
            request_hash: &hash,
            command,
            now,
            result: &result,
        },
    )
    .await
}

pub async fn prepare_instrument_run(
    c: &mut PgConnection,
    actor: &FinanceInstrumentCommandActor,
    facts: &FinanceInstrumentCommandFacts,
    command: &CommandKey,
    edition_id: &str,
    input: &InstrumentRunInput,
    now: i64,
) -> Result<PreparedInstrumentRunResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    let run = validate_run_input(input).map_err(Error::from)?;
    let run_id = format!("instrument-run-{}", command.as_str());
    let wrapper_json = format!(
        "{{\"id\":{},\"input\":{}}}",
        json_string(edition_id),
        run_input_json(&run)
    );
    if let Some(raw) =
        replay_stored(c, actor, command, RUN_PREPARE_OPERATION, &wrapper_json).await?
    {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    require_tool(c, &actor.company_id).await?;
    let row = get_edition(c, actor, edition_id).await?;
    let evidence = run_evidence(c, actor, &row, &run).await?;
    validate_journal(
        c,
        actor,
        Journal {
            chart_id: &evidence.content.domain.chart_id,
            period_id: &run.period_id,
            entry_date: &run.entry_date,
            currency: &evidence.content.domain.currency,
            lines: &evidence.lines,
            key: command,
        },
    )
    .await?;
    insert_run_row(c, actor, edition_id, &run, &evidence, &run_id, now).await?;
    let result = PreparedInstrumentRunResult {
        id: run_id.clone(),
        status: "draft".to_owned(),
        version: 1,
        result: evidence.result.clone(),
    };
    let hash = fingerprint(actor, RUN_PREPARE_OPERATION, &run_id, &wrapper_json);
    commit_receipt(
        c,
        actor,
        Receipt {
            operation: RUN_PREPARE_OPERATION,
            record_id: &run_id,
            version: 1,
            request_hash: &hash,
            command,
            now,
            result: &result,
        },
    )
    .await
}

pub async fn decide_instrument_run(
    c: &mut PgConnection,
    actor: &FinanceInstrumentCommandActor,
    facts: &FinanceInstrumentCommandFacts,
    args: Decision<'_>,
) -> Result<DecidedInstrumentResult, Error> {
    let Decision {
        command,
        id: run_id,
        action,
        input,
        now,
    } = args;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let (status, operation) = match action {
        "post" => ("posted", "finance.instrument-run.post"),
        "reject" => ("rejected", "finance.instrument-run.reject"),
        _ => {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Review the financing decision.",
            ))
        }
    };
    authorize_decide(facts)?;
    let decision = validate_decision_input(input).map_err(Error::from)?;
    let input_json = decision_input_json(&decision);
    if let Some(raw) = replay_decide(c, actor, command, operation, run_id, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let run_row = get_run(c, actor, run_id).await?;
    if run_row.status != "draft" || run_row.version != decision.expected_version {
        return Err(conflict(
            "INSTRUMENT_RUN_CHANGED",
            "Refresh the payment draft before deciding.",
        ));
    }
    if same_person(actor, &run_row.prepared_by) {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "Another Finance approver must review the bank evidence and repayment.",
        ));
    }
    let row = get_edition(c, actor, &run_row.instrument_id).await?;
    let definition_input: InstrumentRunInput =
        serde_json::from_str(&run_row.input_json).map_err(|_| {
            invalid("VALIDATION_FAILED", "Review the payment details.")
        })?;
    let definition = validate_run_input(&definition_input).map_err(|_| {
        invalid("VALIDATION_FAILED", "Review the payment details.")
    })?;
    let evidence = if action == "post" {
        Some(run_evidence(c, actor, &row, &definition).await?)
    } else {
        None
    };
    if let Some(evidence) = &evidence
        && evidence.hash != run_row.source_hash {
            return Err(conflict(
                "INSTRUMENT_RUN_SOURCE_CHANGED",
                "Schedule, mappings or bank evidence changed. Reject and prepare a fresh draft.",
            ));
        }
    let mut journal_id: Option<String> = None;
    if let Some(evidence) = &evidence {
        journal_id = Some(
            insert_journal(
                c,
                actor,
                &evidence.content.domain.chart_id,
                &definition.period_id,
                &definition.entry_date,
                &evidence.content.domain.currency,
                "instrument_payment",
                run_id,
                &decision.reason,
                &evidence.lines,
                command,
                now,
            )
            .await?,
        );
        if let Some(journal) = &journal_id {
            match_bank(c, journal, &run_row.bank_transaction_id).await?;
        }
        let agreement_status = if evidence.result.closing == "0.00" {
            "closed"
        } else {
            "active"
        };
        agree_edition(c, agreement_status, now, &row.id).await?;
    }
    let result = sqlx::query(
        "UPDATE finance_instrument_runs SET status=$1,reviewed_by=$2,journal_id=$3,version=version+1,updated_at=$4 WHERE id=$5 AND status='draft' AND version=$6",
    )
    .bind(status)
    .bind(&actor.user_id)
    .bind(journal_id.as_deref())
    .bind(now)
    .bind(run_id)
    .bind(decision.expected_version)
    .execute(&mut *c)
    .await?;
    if result.rows_affected() != 1 {
        return Err(conflict(
            "INSTRUMENT_RUN_CHANGED",
            "Refresh the payment draft before deciding.",
        ));
    }
    let result = DecidedInstrumentResult {
        id: run_id.to_owned(),
        status: status.to_owned(),
        version: decision.expected_version + 1,
        journal_id,
    };
    let hash = fingerprint(actor, operation, run_id, &input_json);
    commit_receipt(
        c,
        actor,
        Receipt {
            operation,
            record_id: run_id,
            version: decision.expected_version + 1,
            request_hash: &hash,
            command,
            now,
            result: &result,
        },
    )
    .await
}

pub async fn reverse_instrument_run(
    c: &mut PgConnection,
    actor: &FinanceInstrumentCommandActor,
    facts: &FinanceInstrumentCommandFacts,
    command: &CommandKey,
    run_id: &str,
    input: &InstrumentReversalInput,
    now: i64,
) -> Result<ReversedInstrumentResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_decide(facts)?;
    let reversal = validate_reversal_input(input).map_err(Error::from)?;
    let input_json = reversal_input_json(&reversal);
    if let Some(raw) =
        replay_decide(c, actor, command, REVERSE_OPERATION, run_id, &input_json).await?
    {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let run_row = get_run(c, actor, run_id).await?;
    let row = get_edition(c, actor, &run_row.instrument_id).await?;
    if run_row.status != "posted"
        || run_row.version != reversal.expected_version
        || !matches!(row.status.as_str(), "active" | "closed")
    {
        return Err(conflict(
            "INSTRUMENT_RUN_CHANGED",
            "Reverse only the latest posted payment in the current agreement edition.",
        ));
    }
    if same_person(actor, &run_row.prepared_by) {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "An independent Finance approver must reverse the payment.",
        ));
    }
    let ordinal_text = run_row.ordinal.to_string();
    let later_sql = plan_sql(FINANCE_RD_INSTRUMENT_LATER_RUNS, 2).await?;
    let later_runs = read_exists(c, later_sql, vec![&row.id, &ordinal_text]).await?;
    let child_sql = plan_sql(RD_INSTRUMENT_DRAFT_CHILD_EDITION, 1).await?;
    let later_edition = read_exists(c, child_sql, vec![&row.id]).await?;
    if later_runs || later_edition {
        return Err(conflict(
            "INSTRUMENT_LATER_WORK",
            "Decide later work and reverse later payments first.",
        ));
    }
    let source_journal_id = run_row.journal_id.clone().ok_or_else(|| {
        conflict(
            "SOURCE_JOURNAL_CHANGED",
            "The originating journal is unavailable for reversal.",
        )
    })?;
    let source_sql = plan_sql(FINANCE_RD_OWNED_REVERSAL_SOURCE_JOURNAL, 4).await?;
    let source = sqlx::query(sqlx::AssertSqlSafe(source_sql))
        .bind(&source_journal_id)
        .bind(&actor.company_id)
        .bind("instrument_payment")
        .bind(run_id)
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
    let period = read_period(c, &reversal.period_id, &actor.company_id).await?;
    let period_open = period.as_ref().is_some_and(|period| {
        period.state == "open"
            && reversal.entry_date.as_str() >= period.start_date.as_str()
            && reversal.entry_date.as_str() <= period.end_date.as_str()
    });
    if !period_open {
        return Err(conflict(
            "PERIOD_CLOSED",
            "The accounting period does not accept postings.",
        ));
    }
    let reversal_id = format!("owned-reversal-{}", command.as_str());
    let inserted = sqlx::query(
        "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,status,created_by,posted_by,posted_at,created_at,updated_at) SELECT $1,company_id,chart_id,$2,$3,$4,currency,fx_rate_micros,'reversal',id,$5,'posted',$6,$7,$8,$9,$10 FROM finance_journals WHERE id=$11 AND company_id=$12",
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
    let bank = read_bank(c, &run_row.bank_transaction_id, &actor.company_id).await?;
    let bank_matched = bank.as_ref().is_some_and(|bank| {
        bank.match_status == "matched"
            && bank.matched_type.as_deref() == Some("journal")
            && bank.matched_id.as_deref() == Some(source_journal_id.as_str())
    });
    if !bank_matched {
        return Err(conflict(
            "INSTRUMENT_BANK_EVIDENCE_CHANGED",
            "Select an unmatched movement with the exact account, currency, date and cash amount.",
        ));
    }
    let unmatched = sqlx::query(
        "UPDATE finance_bank_transactions SET match_status='unmatched',matched_type=NULL,matched_id=NULL,version=version+1 WHERE id=$1",
    )
    .bind(&run_row.bank_transaction_id)
    .execute(&mut *c)
    .await?;
    if unmatched.rows_affected() != 1 {
        return Err(unavailable());
    }
    let reversed_run = sqlx::query(
        "UPDATE finance_instrument_runs SET status='reversed',reversal_journal_id=$1,version=version+1,updated_at=$2 WHERE id=$3",
    )
    .bind(&reversal_id)
    .bind(now)
    .bind(run_id)
    .execute(&mut *c)
    .await?;
    if reversed_run.rows_affected() != 1 {
        return Err(unavailable());
    }
    let activated = sqlx::query(
        "UPDATE finance_instrument_editions SET status='active',version=version+1,updated_at=$1 WHERE id=$2",
    )
    .bind(now)
    .bind(&row.id)
    .execute(&mut *c)
    .await?;
    if activated.rows_affected() != 1 {
        return Err(unavailable());
    }
    let result = ReversedInstrumentResult {
        id: run_id.to_owned(),
        status: "reversed".to_owned(),
        version: reversal.expected_version + 1,
        reversal_journal_id: reversal_id,
    };
    let hash = fingerprint(actor, REVERSE_OPERATION, run_id, &input_json);
    commit_receipt(
        c,
        actor,
        Receipt {
            operation: REVERSE_OPERATION,
            record_id: run_id,
            version: reversal.expected_version + 1,
            request_hash: &hash,
            command,
            now,
            result: &result,
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> FinanceInstrumentCommandActor {
        FinanceInstrumentCommandActor {
            user_id: "user-1".to_owned(),
            assignment_id: "assignment-1".to_owned(),
            role: "holding_owner".to_owned(),
            authority: None,
            iam: None,
            company_id: "company-1".to_owned(),
            branch_id: None,
            department_id: None,
            person_user_ids: vec!["user-1-alias".to_owned()],
        }
    }

    fn facts(
        has_write_permission: bool,
        has_approve_permission: bool,
        purchased: bool,
        enforcement_disabled: bool,
    ) -> FinanceInstrumentCommandFacts {
        FinanceInstrumentCommandFacts {
            has_write_permission,
            has_approve_permission,
            purchased,
            enforcement_disabled,
        }
    }

    fn lease_input() -> InstrumentEditionInput {
        InstrumentEditionInput {
            kind: "lease".to_owned(),
            number: " Lease-001 ".to_owned(),
            name: "Original lease".to_owned(),
            chart_id: "chart".to_owned(),
            currency: "thb".to_owned(),
            start_date: "2026-08-31".to_owned(),
            first_due_date: None,
            months: 3,
            annual_rate_bps: 1200,
            payment: "100.00".to_owned(),
            principal: None,
            bank_account_id: "bank".to_owned(),
            liability_account_id: "liability".to_owned(),
            interest_account_id: "interest".to_owned(),
            right_of_use_account_id: Some("rou".to_owned()),
            accumulated_account_id: Some("accumulated".to_owned()),
            depreciation_account_id: Some("depreciation".to_owned()),
            dimensions: BTreeMap::new(),
            reason: " Reviewed original financing terms ".to_owned(),
            period_id: "period".to_owned(),
            parent_id: None,
            parent_version: None,
            bank_transaction_id: None,
            bank_version: None,
        }
    }

    #[test]
    fn validate_mirrors_edition_schema() {
        let ok = validate_edition_input(&lease_input()).unwrap();
        assert_eq!(ok.domain.number, "Lease-001");
        assert_eq!(ok.domain.currency, "THB");
        assert_eq!(ok.domain.reason, "Reviewed original financing terms");
        let mut missing_accounts = lease_input();
        missing_accounts.right_of_use_account_id = None;
        assert_eq!(
            validate_edition_input(&missing_accounts).unwrap_err().code,
            "VALIDATION_FAILED"
        );
        let mut loan_without_principal = lease_input();
        loan_without_principal.kind = "loan".to_owned();
        assert_eq!(
            validate_edition_input(&loan_without_principal).unwrap_err().code,
            "VALIDATION_FAILED"
        );
        let mut same_day_first_due = lease_input();
        same_day_first_due.first_due_date = Some("2026-08-31".to_owned());
        assert!(validate_edition_input(&same_day_first_due).is_err());
    }

    #[test]
    fn validate_mirrors_decision_run_and_reversal_schemas() {
        let decision = InstrumentDecisionInput {
            expected_version: 1,
            reason: " Independent financing review ".to_owned(),
        };
        assert_eq!(
            validate_decision_input(&decision).unwrap().reason,
            "Independent financing review"
        );
        assert!(validate_decision_input(&InstrumentDecisionInput {
            expected_version: 0,
            reason: "Independent financing review".to_owned(),
        })
        .is_err());
        let run = InstrumentRunInput {
            expected_version: 2,
            kind: "payment".to_owned(),
            period_id: "period".to_owned(),
            entry_date: "2026-09-30".to_owned(),
            bank_transaction_id: "movement".to_owned(),
            bank_version: 1,
            reason: "Exact retained imported installment".to_owned(),
        };
        assert_eq!(validate_run_input(&run).unwrap().kind, "payment");
        let reversal = InstrumentReversalInput {
            expected_version: 1,
            reason: "Reverse the posted payment.".to_owned(),
            period_id: "period".to_owned(),
            entry_date: "2026-10-01".to_owned(),
        };
        assert!(validate_reversal_input(&reversal).is_ok());
        assert!(validate_reversal_input(&InstrumentReversalInput {
            entry_date: "2026-02-29".to_owned(),
            ..reversal
        })
        .is_err());
    }

    #[test]
    fn edition_input_json_pins_schema_key_order() {
        let prepared = validate_edition_input(&lease_input()).unwrap();
        assert_eq!(
            edition_input_json(&prepared),
            "{\"kind\":\"lease\",\"number\":\"Lease-001\",\"name\":\"Original lease\",\"chartId\":\"chart\",\"currency\":\"THB\",\"startDate\":\"2026-08-31\",\"months\":3,\"annualRateBps\":1200,\"payment\":\"100.00\",\"bankAccountId\":\"bank\",\"liabilityAccountId\":\"liability\",\"interestAccountId\":\"interest\",\"rightOfUseAccountId\":\"rou\",\"accumulatedAccountId\":\"accumulated\",\"depreciationAccountId\":\"depreciation\",\"dimensions\":{},\"reason\":\"Reviewed original financing terms\",\"periodId\":\"period\"}"
        );
    }

    fn code(error: &Error) -> &str {
        match error {
            Error::Business(error) => &error.code,
            Error::Persistence(error) => error.code,
        }
    }

    #[test]
    fn authorize_checks_purchase_before_permission() {
        assert_eq!(
            code(&authorize_write(&facts(false, false, false, false)).unwrap_err()),
            "PACKAGE_REQUIRED"
        );
        assert_eq!(
            code(&authorize_decide(&facts(false, false, false, false)).unwrap_err()),
            "PACKAGE_REQUIRED"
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

    #[test]
    fn payoff_interest_uses_retained_day_count() {
        // TS vector: liability 300.00 at 1200 bps from 2026-08-31
        // to 2026-09-10 accrues 0.99 (10 days over a 365-day year).
        let days = date_days("2026-09-10").unwrap() - date_days("2026-08-31").unwrap();
        assert_eq!(days, 10);
        let interest = half_away(
            &(BigInt::from(30_000) * BigInt::from(1200_u32) * BigInt::from(days)),
            &BigInt::from(3_650_000_u32),
        )
        .unwrap();
        assert_eq!(units_to_decimal(&interest, 2).unwrap(), "0.99");
    }

    #[test]
    fn schedule_row_json_pins_retained_shape() {
        let row = InstrumentScheduleRow {
            ordinal: 1,
            due_date: "2026-09-30".to_owned(),
            opening: "294.10".to_owned(),
            payment: "100.00".to_owned(),
            interest: "2.94".to_owned(),
            principal: "97.06".to_owned(),
            closing: "197.04".to_owned(),
            depreciation: "98.03".to_owned(),
        };
        assert_eq!(
            schedule_row_json(&row),
            "{\"ordinal\":1,\"dueDate\":\"2026-09-30\",\"opening\":\"294.10\",\"payment\":\"100.00\",\"interest\":\"2.94\",\"principal\":\"97.06\",\"closing\":\"197.04\",\"depreciation\":\"98.03\"}"
        );
    }
}

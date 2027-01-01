//! Native Finance year-closing commands.
//!
//! Owner successors of the retained TS chain
//! `application/reporting.ts` (`prepareYearClosing` :163-189,
//! `decideYearClosing` :190-221) over
//! `adapters/finance-reporting.ts:37-38,67-86` for
//! `POST .../finance/year-closings` (201) and
//! `POST .../finance/year-closings/{id}/post|reject|cancel` (200).
//! The reads execute the registered plans
//! `finance_rd_report_chart`, `finance_rd_report_profile`,
//! `finance_rd_report_revision`, `finance_rd_report_totals`,
//! `finance_rd_reporting_source_lines`,
//! `finance_rd_report_existing_closing`,
//! `finance_rd_report_period`, `finance_rd_report_equity_account`
//! and `finance_rd_report_year_closing` verbatim on the caller's
//! serializable unit (landed statement-package owner shape). The
//! retained commit guard sets (`finance_guard_reporting_revision`,
//! `finance_guard_reporting_profile`,
//! `finance_guard_earlier_periods_closed`,
//! `finance_guard_year_draft_journals`,
//! `finance_guard_year_closing_draft_version`,
//! `finance_guard_period_open_end_date`, plus the
//! `finance_lock_reporting_revisions_rowu` row lock in
//! `sourceGuards`) are rechecked through `guard_statement` before
//! the writes. Writes use typed binds on the caller's unit plus
//! the admitted `finance_command_receipt` receipt kind (landed
//! C5c shape). Two retained TS behaviours are deliberately NOT
//! copied (REPORT findings):
//! - the admitted `collab_year_closing` /
//!   `collab_year_closing_decision` owner-write kinds route their
//!   event statements into `finance_statement_events`
//!   (`package_id` FK to `finance_statement_packages`), which a
//!   closing id cannot satisfy; this owner writes
//!   `finance_year_closing_events` directly (FIND-1 / W-YC-EVENT).
//! - the TS `prepareMoney` step on post discards the returned
//!   sequencing statement after `snapshotMoney` has already
//!   executed the snapshot insert through System; this owner
//!   persists the same snapshot row on its own unit through the
//!   shared money-snapshot producer. After flushing deferred
//!   effects and verifying the saved receipt, it rechecks the
//!   quote and snapshot so the journal, event and money roll back
//!   together (FIND-2 / W-YC-MONEY).
//! The post journal reuses the landed C5c posted-journal insert
//! (`insert_posted_journal` in
//! `finance_billing_correction_command`), inserted BEFORE the
//! closing flip so the `finance_fiscal_posting_guard` trigger
//! still sees the closing as `draft`, exactly like the TS step
//! order. Source fingerprint/snapshot JSON use typed rows like
//! the landed statement-package owner (waiver CB-1 class,
//! W-YC-HASH): byte parity with TS `JSON.stringify` over raw
//! driver rows is probed, not claimed. Composition owns the
//! session, the `finance.write` / `finance.approve` permissions,
//! the explicit `finance.close` purchase decisions
//! (settle-existing for both operations) and the serializable
//! unit; this module rechecks the decided facts, the Company
//! (no branch/department) scope and the independent-approver
//! rule.
use super::finance_billing_correction_command::{
    insert_posted_journal, sha256_hex, JournalLineDraft,
};
use super::finance_deferred_effects::flush_finance_deferred_effects;
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::money_snapshot::{
    MoneySnapshotInput, RetainedMoneySnapshot, lock_money_snapshot_sources,
    prepare_money_snapshot,
};
use super::native_finance_lock_sql::{lock_statement, FINANCE_LOCK_REPORTING_REVISIONS_ROWU};
use super::native_finance_read_sql::{
    guard_statement, read_statement, FINANCE_RD_REPORTING_SOURCE_LINES, FINANCE_RD_REPORT_TOTALS,
    RD_REPORT_CHART, RD_REPORT_EQUITY_ACCOUNT, RD_REPORT_EXISTING_CLOSING, RD_REPORT_PERIOD,
    RD_REPORT_PROFILE, RD_REPORT_REVISION, RD_REPORT_YEAR_CLOSING,
};
use crate::application::finance_owner_write::{execute_command, OwnerWriteRepository};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, TimestampMillis,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{Connection, PgConnection, Row};

pub(crate) type Error = PgTransactionError<BusinessError>;

const RECEIPT_KIND: &str = "finance_command_receipt";
const MAX_SAFE: i128 = 9_007_199_254_740_991;
const PREPARE_OPERATION: &str = "finance.year-close.prepare";

struct FixedClock(TimestampMillis);

impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        self.0
    }
}

fn decide_operation(action: &str) -> String {
    format!("finance.year-close.{action}")
}

/// Organization-id actor for the owner fingerprint and the
/// independent-approver rule. Carries no session proof; the TS
/// `authority`/`iam` facts stay unset (landed C1-C5c shape) while
/// linked person ids are wired.
#[derive(Clone, Debug)]
pub struct FinanceYearClosingCommandActor {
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
/// `finance.approve` grants and the `finance.close` purchase
/// decision (explicit capability in the TS wrappers,
/// settle-existing for both operations). When package
/// enforcement is disabled the purchase fact is ignored,
/// exactly like the TS boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinanceYearClosingCommandFacts {
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// Prepare wire input (`yearClosingSchema`, `.strict()`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct YearClosingInput {
    pub chart_id: String,
    pub start_date: String,
    pub end_date: String,
    pub period_id: String,
    pub retained_earnings_account_id: String,
    pub reason: String,
}

/// Decide wire input (`reportingDecisionSchema`, `.strict()`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReportingDecisionInput {
    pub expected_version: i64,
    pub reason: String,
}

/// Validated prepare facts (trimmed reason, dates verbatim).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedYearClosing {
    pub chart_id: String,
    pub start_date: String,
    pub end_date: String,
    pub period_id: String,
    pub retained_earnings_account_id: String,
    pub reason: String,
}

/// Validated decision facts (positive version, trimmed reason).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedReportingDecision {
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedYearClosingResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub profit_minor: i64,
    pub source_fingerprint: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecidedYearClosingResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub profit_minor: i64,
    pub journal_id: Option<String>,
}

/// Chart row (`finance_rd_report_chart`): snake-case keys are
/// the retained snapshot shape.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ChartRow {
    pub id: String,
    pub name: String,
    pub base_currency: String,
    pub status: String,
    pub company_name: String,
}

/// Accounting-profile row (`finance_rd_report_profile`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ProfileRow {
    pub id: String,
    pub version: i64,
    pub statutory_chart_id: String,
    pub fiscal_start_month: i64,
    pub effective_date: String,
    pub policy_evidence: String,
    pub eligibility_evidence: String,
    pub inventory_policy: String,
    pub depreciation_policy: String,
    pub tax_basis: String,
}

/// Account totals row (`finance_rd_report_totals` aliases).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AccountRow {
    pub id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    pub status: String,
    pub balance_minor: i64,
    pub opening_minor: i64,
    pub income_minor: i64,
    pub owner_movements_minor: i64,
    pub closing_transfer_minor: i64,
}

/// Source-evidence line (`finance_rd_reporting_source_lines`
/// aliases, in SELECT order; part of the fingerprint input).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SourceLineRow {
    pub id: String,
    pub version: i64,
    pub entry_date: String,
    pub source_type: String,
    pub source_id: Option<String>,
    pub currency: String,
    pub fx_rate_micros: i64,
    pub line_id: String,
    pub account_id: String,
    pub base_debit_minor: i64,
    pub base_credit_minor: i64,
    pub ordinal: i64,
}

/// Retained snapshot (`snapshot_json`): TS literal key order
/// `{chart, profile, accounts (income only), profitMinor,
/// sourceFingerprint}`.
#[derive(Clone, Debug, Serialize)]
pub struct YearClosingSnapshot {
    pub chart: ChartRow,
    pub profile: ProfileRow,
    pub accounts: Vec<AccountRow>,
    #[serde(rename = "profitMinor")]
    pub profit_minor: i64,
    #[serde(rename = "sourceFingerprint")]
    pub source_fingerprint: String,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_YEAR_CLOSING_COMMAND_UNAVAILABLE",
        "The year closing command is unavailable.",
    )
    .into()
}

fn invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::invalid(code, message).into()
}

fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

fn not_found(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::NotFound, code, message).into()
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

/// Dynamic-message leak (landed statement-domain precedent):
/// `BusinessError.message` is `&'static str`, so TS messages
/// carrying a currency code are leaked once per failure.
fn leak(message: String) -> &'static str {
    Box::leak(message.into_boxed_str())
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

/// Snapshot lock for every table the year-closing commands
/// read and write (landed statement-package shape).
pub async fn lock_finance_year_closing_command_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_year_closings,finance_year_closing_events,finance_charts,finance_accounts,finance_accounting_profiles,finance_reporting_revisions,finance_periods,finance_journals,finance_journal_lines IN SHARE MODE",
    )
    .execute(&mut *c)
    .await?;
    lock_money_snapshot_sources(c).await?;
    Ok(())
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn optional_string(value: &Option<String>) -> String {
    value
        .as_deref()
        .map_or_else(|| "null".to_owned(), json_string)
}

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

/// The shared TS `reason`: trimmed, 10..4000 UTF-16 units.
fn trimmed_reason(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (10..=4000)
        .contains(&utf16_len(trimmed))
        .then(|| trimmed.to_owned())
}

/// Mirror `yearClosingSchema`: min-1 ids (untrimmed), ISO
/// dates, trimmed reason 10..4000.
pub fn validate_year_closing_input(input: &YearClosingInput) -> Result<PreparedYearClosing, Error> {
    let bad = || invalid("VALIDATION_FAILED", "Review the fiscal closing details.");
    if input.chart_id.is_empty()
        || input.period_id.is_empty()
        || input.retained_earnings_account_id.is_empty()
        || !valid_date(&input.start_date)
        || !valid_date(&input.end_date)
    {
        return Err(bad());
    }
    Ok(PreparedYearClosing {
        chart_id: input.chart_id.clone(),
        start_date: input.start_date.clone(),
        end_date: input.end_date.clone(),
        period_id: input.period_id.clone(),
        retained_earnings_account_id: input.retained_earnings_account_id.clone(),
        reason: trimmed_reason(&input.reason).ok_or_else(bad)?,
    })
}

/// Mirror `reportingDecisionSchema`: positive expected
/// version, trimmed reason 10..4000.
pub fn validate_reporting_decision(
    input: &ReportingDecisionInput,
) -> Result<PreparedReportingDecision, Error> {
    let bad = || invalid("VALIDATION_FAILED", "Review the year closing decision.");
    if input.expected_version < 1 {
        return Err(bad());
    }
    Ok(PreparedReportingDecision {
        expected_version: input.expected_version,
        reason: trimmed_reason(&input.reason).ok_or_else(bad)?,
    })
}

fn is_income_category(category: &str) -> bool {
    matches!(
        category,
        "revenue" | "other_income" | "expense" | "other_expense"
    )
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// TS `fiscalDates(start, fiscalStartMonth)`: expected start
/// is the 1st of the fiscal start month in the start year;
/// end is the last day before that month in the next year
/// (`Date.UTC(year + 1, fsm - 1, 0)`). Returns `None` when
/// the profile month is outside 1..12 (fail-closed; the
/// profile CHECK constrains it to 1..12).
fn fiscal_dates(start: &str, fiscal_start_month: i64) -> Option<(String, String)> {
    let year: i64 = start.get(0..4)?.parse().ok()?;
    if !(1..=12).contains(&fiscal_start_month) {
        return None;
    }
    let expected_start = format!("{year:04}-{fiscal_start_month:02}-01");
    let (end_year, end_month) = if fiscal_start_month == 1 {
        (year, 12)
    } else {
        (year + 1, fiscal_start_month - 1)
    };
    let last = days_in_month(end_year, end_month);
    if last == 0 {
        return None;
    }
    Some((
        expected_start,
        format!("{end_year:04}-{end_month:02}-{last:02}"),
    ))
}

/// Canonical parsed-input JSON in TS schema key order.
fn year_closing_input_json(prepared: &PreparedYearClosing) -> String {
    format!(
        "{{\"chartId\":{},\"startDate\":{},\"endDate\":{},\"periodId\":{},\"retainedEarningsAccountId\":{},\"reason\":{}}}",
        json_string(&prepared.chart_id),
        json_string(&prepared.start_date),
        json_string(&prepared.end_date),
        json_string(&prepared.period_id),
        json_string(&prepared.retained_earnings_account_id),
        json_string(&prepared.reason),
    )
}

/// Canonical parsed-decision JSON in TS schema key order.
fn decision_input_json(decision: &PreparedReportingDecision) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{}}}",
        decision.expected_version,
        json_string(&decision.reason),
    )
}

fn authorize_purchase(facts: &FinanceYearClosingCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    Ok(())
}

/// Prepare binds `finance.write`.
fn authorize_write(facts: &FinanceYearClosingCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    Ok(())
}

/// Decide precheck, before the closing row is read:
/// `post`/`reject` bind `finance.approve`; `cancel` binds
/// `finance.write`. The cancel-by-non-preparer approve recheck
/// runs after the row read in [`authorize_cancel_recheck`].
fn authorize_decide_precheck(
    facts: &FinanceYearClosingCommandFacts,
    action: &str,
) -> Result<(), Error> {
    authorize_purchase(facts)?;
    let granted = match action {
        "post" | "reject" => facts.has_approve_permission,
        "cancel" => facts.has_write_permission,
        _ => {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Review the year closing decision.",
            ));
        }
    };
    if !granted {
        return Err(permission_required());
    }
    Ok(())
}

/// TS: `if (action === "cancel" && !samePerson(actor, row.prepared_by))
/// ports.permission(actor, "finance.approve")`.
fn authorize_cancel_recheck(
    facts: &FinanceYearClosingCommandFacts,
    action: &str,
    preparer_is_actor: bool,
) -> Result<(), Error> {
    if action == "cancel" && !preparer_is_actor && !facts.has_approve_permission {
        return Err(permission_required());
    }
    Ok(())
}

fn company_scope(actor: &FinanceYearClosingCommandActor) -> Result<(), Error> {
    let scoped = actor
        .branch_id
        .as_deref()
        .is_some_and(|value| !value.is_empty())
        || actor
            .department_id
            .as_deref()
            .is_some_and(|value| !value.is_empty());
    if scoped {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "COMPANY_FINANCE_REQUIRED",
            "Use a Company Finance assignment for statements and fiscal closing.",
        )
        .into());
    }
    Ok(())
}

fn same_person(actor: &FinanceYearClosingCommandActor, user_id: &str) -> bool {
    actor.user_id == user_id || actor.person_user_ids.iter().any(|linked| linked == user_id)
}

fn actor_coherent(actor: &FinanceYearClosingCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

/// Retained workflow fingerprint (landed statement-package
/// shape): SHA-256 of actor/operation/record/input JSON in TS
/// key order. `authority`/`iam` stay unset at the composition
/// sites (cross-cutover replay fails closed 409; REPORT D2).
fn fingerprint(
    actor: &FinanceYearClosingCommandActor,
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

fn authority_value(actor: &FinanceYearClosingCommandActor) -> Value {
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

/// Replay port (TS `replayCommand`): verified against the
/// fingerprint bound to `record_id`; a miss returns `None`.
async fn replay(
    c: &mut PgConnection,
    actor: &FinanceYearClosingCommandActor,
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
    actor: &'a FinanceYearClosingCommandActor,
    operation: &'a str,
    record_id: &'a str,
    version: i64,
    request_hash: &'a str,
    command: &'a CommandKey,
    now: i64,
    result: &'a T,
}

/// Commit the workflow receipt envelope through the admitted
/// `finance_command_receipt` kind (landed C5c shape; the
/// closing/event writes above use typed binds).
async fn commit_receipt<T>(c: &mut PgConnection, p: &ReceiptCommit<'_, T>) -> Result<T, Error>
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
    } = *p;
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let expected = serde_json::to_value(result).map_err(|_| unavailable())?;
    let authority = authority_value(actor);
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
        envelope.authority = Some(authority.clone());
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
        .map_err(|error| {
            if error.code == "FINANCE_OWNER_WRITE_UNAVAILABLE" {
                unavailable()
            } else {
                Error::from(error)
            }
        })?;
    if outcome.result.as_ref() != Some(&expected) {
        return Err(unavailable());
    }

    // Execute book projections before the remaining deferred triggers.
    // The owner result echoes the envelope. Check the actual locked row
    // before the caller rechecks the retained quote and snapshot.
    flush_finance_deferred_effects(c).await?;
    let saved = sqlx::query(
        "SELECT 1 FROM public.command_receipts \
         WHERE command_id=$1 AND operation=$2 AND actor_id=$3 AND request_hash=$4 \
         AND record_id=$5 AND result_json::jsonb=$6::jsonb AND created_at=$7 \
         AND authority_json::jsonb=$8::jsonb FOR UPDATE",
    )
    .bind(command.as_str())
    .bind(operation)
    .bind(&actor.user_id)
    .bind(request_hash)
    .bind(record_id)
    .bind(&expected)
    .bind(now)
    .bind(&authority)
    .fetch_optional(&mut *c)
    .await?;
    if saved.is_none() {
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
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds {
        return Err(unavailable());
    }
    Ok(postgres_sql(plan.sql))
}

/// Recheck one retained guard condition on this unit
/// (landed D3 shape). A false condition fails closed 503.
#[derive(Clone, Debug, PartialEq, Eq)]
enum GuardBind {
    Text(String),
    I64(i64),
}

impl From<&str> for GuardBind {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<String> for GuardBind {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<i64> for GuardBind {
    fn from(value: i64) -> Self {
        Self::I64(value)
    }
}

async fn guard_ok(c: &mut PgConnection, kind: &str, binds: Vec<GuardBind>) -> Result<bool, Error> {
    let guard = guard_statement(kind).ok_or_else(unavailable)?;
    if guard.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = format!("SELECT ({})", postgres_sql(guard.condition));
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        query = match bind {
            GuardBind::Text(value) => query.bind(value),
            GuardBind::I64(value) => query.bind(value),
        };
    }
    let holds: bool = query.fetch_one(&mut *c).await?.try_get(0)?;
    Ok(holds)
}

async fn read_exists(c: &mut PgConnection, sql: String, binds: Vec<&str>) -> Result<bool, Error> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        query = query.bind(bind);
    }
    let row = query.fetch_optional(&mut *c).await?;
    Ok(row.is_some())
}

/// The retained `finance_lock_reporting_revisions_rowu` row
/// lock (`sourceGuards` lock effect), once the chart is known.
async fn lock_revision_row(c: &mut PgConnection, chart_id: &str) -> Result<(), Error> {
    let lock = lock_statement(FINANCE_LOCK_REPORTING_REVISIONS_ROWU).ok_or_else(unavailable)?;
    if lock.bind_count != 1 {
        return Err(unavailable());
    }
    sqlx::query(sqlx::AssertSqlSafe(postgres_sql(lock.sql)))
        .bind(chart_id)
        .execute(&mut *c)
        .await?;
    Ok(())
}

/// Persist the post money snapshot (FIND-2): preparation
/// rejects a preexisting source row, `persist` rechecks
/// absence before inserting, and the caller retains the row
/// and rechecks it current after the receipt. The currency
/// detail of `MANUAL_RATE_REQUIRED` is preserved.
async fn persist_year_closing_money(
    c: &mut PgConnection,
    company: &str,
    currency: &str,
    end_date: &str,
    closing_id: &str,
    profit_minor: i64,
    now: i64,
) -> Result<RetainedMoneySnapshot, Error> {
    let company = CompanyId::new(company.to_owned()).map_err(|_| unavailable())?;
    let clock = FixedClock(TimestampMillis::new(now));
    let prepared = prepare_money_snapshot(
        c,
        &company,
        MoneySnapshotInput {
            source_type: "finance_year_closing".to_owned(),
            source_id: closing_id.to_owned(),
            amount_kind: "profit_transfer".to_owned(),
            transaction_date: end_date.to_owned(),
            currency: currency.to_owned(),
            currency_scale: Some(2),
            amount_units: profit_minor,
        },
        &clock,
    )
    .await
    .map_err(|error| match error {
        PgTransactionError::Business(business)
            if business.code == "MANUAL_RATE_REQUIRED" =>
        {
            invalid(
                "MANUAL_RATE_REQUIRED",
                leak(format!(
                    "A confirmed manual {currency}/USD rate is required."
                )),
            )
        }
        other => other,
    })?;
    prepared.persist(c).await
}

async fn read_chart(
    c: &mut PgConnection,
    chart_id: &str,
    company: &str,
) -> Result<Option<ChartRow>, Error> {
    let sql = plan_sql(RD_REPORT_CHART, 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(chart_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(ChartRow {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            base_currency: row.try_get("base_currency")?,
            status: row.try_get("status")?,
            company_name: row.try_get("company_name")?,
        })
    })
    .transpose()
}

/// First approved NPAES profile for the chart effective at
/// `start` (binds `[companyId, chartId, startDate]`; the
/// retained port returns the first row, no ORDER BY).
async fn read_profile(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
    start_date: &str,
) -> Result<Option<ProfileRow>, Error> {
    let sql = plan_sql(RD_REPORT_PROFILE, 3).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(chart_id)
        .bind(start_date)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(ProfileRow {
            id: row.try_get("id")?,
            version: row.try_get("version")?,
            statutory_chart_id: row.try_get("statutory_chart_id")?,
            fiscal_start_month: row.try_get("fiscal_start_month")?,
            effective_date: row.try_get("effective_date")?,
            policy_evidence: row.try_get("policy_evidence")?,
            eligibility_evidence: row.try_get("eligibility_evidence")?,
            inventory_policy: row.try_get("inventory_policy")?,
            depreciation_policy: row.try_get("depreciation_policy")?,
            tax_basis: row.try_get("tax_basis")?,
        })
    })
    .transpose()
}

async fn read_revision(c: &mut PgConnection, chart_id: &str) -> Result<i64, Error> {
    let sql = plan_sql(RD_REPORT_REVISION, 1).await?;
    let revision = sqlx::query_scalar::<_, Option<i64>>(sqlx::AssertSqlSafe(sql))
        .bind(chart_id)
        .fetch_optional(&mut *c)
        .await?;
    Ok(revision.flatten().unwrap_or(0))
}

async fn read_totals(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
    start: &str,
    end: &str,
) -> Result<Vec<AccountRow>, Error> {
    let sql = plan_sql(FINANCE_RD_REPORT_TOTALS, 4).await?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(start)
        .bind(end)
        .bind(company)
        .bind(chart_id)
        .fetch_all(&mut *c)
        .await?;
    rows.iter()
        .map(|row| -> Result<_, Error> {
            Ok(AccountRow {
                id: row.try_get("id")?,
                code: row.try_get("code")?,
                name: row.try_get("name")?,
                category: row.try_get("category")?,
                currency: row.try_get("currency")?,
                status: row.try_get("status")?,
                balance_minor: row.try_get("balance_minor")?,
                opening_minor: row.try_get("opening_minor")?,
                income_minor: row.try_get("income_minor")?,
                owner_movements_minor: row.try_get("owner_movements_minor")?,
                closing_transfer_minor: row.try_get("closing_transfer_minor")?,
            })
        })
        .collect::<Result<Vec<_>, _>>()}

async fn read_evidence(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
    end_date: &str,
) -> Result<Vec<SourceLineRow>, Error> {
    let sql = plan_sql(FINANCE_RD_REPORTING_SOURCE_LINES, 3).await?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(chart_id)
        .bind(end_date)
        .fetch_all(&mut *c)
        .await?;
    rows.iter()
        .map(|row| -> Result<_, Error> {
            Ok(SourceLineRow {
                id: row.try_get("id")?,
                version: row.try_get("version")?,
                entry_date: row.try_get("entry_date")?,
                source_type: row.try_get("source_type")?,
                source_id: row.try_get("source_id")?,
                currency: row.try_get("currency")?,
                fx_rate_micros: row.try_get("fx_rate_micros")?,
                line_id: row.try_get("line_id")?,
                account_id: row.try_get("account_id")?,
                base_debit_minor: row.try_get("base_debit_minor")?,
                base_credit_minor: row.try_get("base_credit_minor")?,
                ordinal: row.try_get("ordinal")?,
            })
        })
        .collect::<Result<Vec<_>, _>>()}

async fn read_existing_closing(
    c: &mut PgConnection,
    prepared: &PreparedYearClosing,
    company: &str,
) -> Result<bool, Error> {
    let sql = plan_sql(RD_REPORT_EXISTING_CLOSING, 4).await?;
    read_exists(
        c,
        sql,
        vec![
            company,
            &prepared.chart_id,
            &prepared.start_date,
            &prepared.end_date,
        ],
    )
    .await
}

struct PeriodRow {
    start_date: String,
    end_date: String,
    state: String,
}

async fn read_period(
    c: &mut PgConnection,
    period_id: &str,
    company: &str,
) -> Result<Option<PeriodRow>, Error> {
    let sql = plan_sql(RD_REPORT_PERIOD, 2).await?;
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

async fn read_equity_account(
    c: &mut PgConnection,
    prepared: &PreparedYearClosing,
    company: &str,
    currency: &str,
) -> Result<bool, Error> {
    let sql = plan_sql(RD_REPORT_EQUITY_ACCOUNT, 4).await?;
    read_exists(
        c,
        sql,
        vec![
            &prepared.retained_earnings_account_id,
            company,
            &prepared.chart_id,
            currency,
        ],
    )
    .await
}

struct ClosingRow {
    chart_id: String,
    profile_id: String,
    profile_version: i64,
    period_id: String,
    retained_earnings_account_id: String,
    start_date: String,
    end_date: String,
    source_revision: i64,
    snapshot_json: String,
    profit_minor: i64,
    status: String,
    prepared_by: String,
    version: i64,
}

async fn read_closing(
    c: &mut PgConnection,
    id: &str,
    company: &str,
) -> Result<Option<ClosingRow>, Error> {
    let sql = plan_sql(RD_REPORT_YEAR_CLOSING, 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(ClosingRow {
            chart_id: row.try_get("chart_id")?,
            profile_id: row.try_get("profile_id")?,
            profile_version: row.try_get("profile_version")?,
            period_id: row.try_get("period_id")?,
            retained_earnings_account_id: row.try_get("retained_earnings_account_id")?,
            start_date: row.try_get("start_date")?,
            end_date: row.try_get("end_date")?,
            source_revision: row.try_get("source_revision")?,
            snapshot_json: row.try_get("snapshot_json")?,
            profit_minor: row.try_get("profit_minor")?,
            status: row.try_get("status")?,
            prepared_by: row.try_get("prepared_by")?,
            version: row.try_get("version")?,
        })
    })
    .transpose()
}

/// Snapshot integer fields may be JSON numbers (Rust-prepared)
/// or strings (TS driver int8 rows); accept both (W-YC-HASH
/// probe cell). Anything else fails closed 503.
fn flex_i64(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
}

fn flex_string(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

/// Source fingerprint over the digest input in TS key order
/// (`{chart, profile, accounts, evidence}`). Waiver CB-1
/// class (landed statement-package precedent): typed rows,
/// not TS driver-row bytes.
fn source_fingerprint(
    chart: &ChartRow,
    profile: &ProfileRow,
    accounts: &[AccountRow],
    evidence: &[SourceLineRow],
) -> String {
    let canonical = format!(
        "{{\"chart\":{},\"profile\":{},\"accounts\":{},\"evidence\":{}}}",
        serde_json::to_string(chart).unwrap_or_default(),
        serde_json::to_string(profile).unwrap_or_default(),
        serde_json::to_string(accounts).unwrap_or_default(),
        serde_json::to_string(evidence).unwrap_or_default(),
    );
    sha256_hex(&canonical)
}

/// Prepare a fiscal year closing on the caller's open
/// serializable transaction (lock the sources first with
/// [`lock_finance_year_closing_command_sources`]). Retained
/// order: purchase + write permission, Company scope, schema
/// validation, replay, chart + profile, fiscal dates,
/// existing closing, period readiness, retained-earnings
/// account, revision snapshot + revision-row lock, totals
/// (previous-result-open check), evidence, fingerprint +
/// profit, revision recheck, commit guards, closing insert,
/// `prepared` event (into `finance_year_closing_events`,
/// FIND-1), receipt. Result `{id,status:"draft",version:1,
/// profitMinor,sourceFingerprint}`; `id` is the retained
/// deterministic `year-closing-{key}`.
pub async fn prepare_year_closing(
    c: &mut PgConnection,
    actor: &FinanceYearClosingCommandActor,
    facts: &FinanceYearClosingCommandFacts,
    command: &CommandKey,
    input: &YearClosingInput,
    now: i64,
) -> Result<PreparedYearClosingResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    company_scope(actor)?;
    let prepared = validate_year_closing_input(input)?;
    let id = format!("year-closing-{}", command.as_str());
    let input_json = year_closing_input_json(&prepared);
    if let Some(raw) = replay(c, actor, command, PREPARE_OPERATION, &id, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let Some(chart) = read_chart(c, &prepared.chart_id, &actor.company_id).await? else {
        return Err(not_found(
            "CHART_NOT_FOUND",
            "Company reporting ledger not found.",
        ));
    };
    let Some(profile) = read_profile(
        c,
        &actor.company_id,
        &prepared.chart_id,
        &prepared.start_date,
    )
    .await?
    else {
        return Err(conflict(
            "NPAES_PROFILE_REQUIRED",
            "Review the Company's statutory ledger and accounting policies before preparing NPAEs statements.",
        ));
    };
    let dates_ok = fiscal_dates(&prepared.start_date, profile.fiscal_start_month)
        .is_some_and(|(start, end)| start == prepared.start_date && end == prepared.end_date);
    if !dates_ok {
        return Err(invalid(
            "FISCAL_DATES_INVALID",
            "Close one full fiscal year using the approved Company fiscal start month.",
        ));
    }
    if read_existing_closing(c, &prepared, &actor.company_id).await? {
        return Err(conflict(
            "FISCAL_CLOSING_EXISTS",
            "Review the current fiscal closing. A posted year retains its original transfer and subsequent adjustments use an open period.",
        ));
    }
    let period_ok = read_period(c, &prepared.period_id, &actor.company_id)
        .await?
        .is_some_and(|period| {
            period.state == "open"
                && period.start_date <= prepared.end_date
                && period.end_date == prepared.end_date
        });
    if !period_ok {
        return Err(conflict(
            "FISCAL_PERIOD_NOT_READY",
            "Use the open final accounting period ending on the fiscal year-end date.",
        ));
    }
    if !read_equity_account(c, &prepared, &actor.company_id, &chart.base_currency).await? {
        return Err(invalid(
            "RETAINED_EARNINGS_ACCOUNT_REQUIRED",
            "Select an active retained earnings account in this ledger's functional currency.",
        ));
    }
    let source_revision = read_revision(c, &prepared.chart_id).await?;
    lock_revision_row(c, &prepared.chart_id).await?;
    let accounts = read_totals(
        c,
        &actor.company_id,
        &prepared.chart_id,
        &prepared.start_date,
        &prepared.end_date,
    )
    .await?;
    let income: Vec<AccountRow> = accounts
        .iter()
        .filter(|account| is_income_category(&account.category))
        .cloned()
        .collect();
    if income.iter().any(|account| account.opening_minor != 0) {
        return Err(conflict(
            "PREVIOUS_FISCAL_RESULT_OPEN",
            "Close or reconcile the preceding fiscal result before transferring the current year.",
        ));
    }
    let evidence =
        read_evidence(c, &actor.company_id, &prepared.chart_id, &prepared.end_date).await?;
    let source_fingerprint = source_fingerprint(&chart, &profile, &accounts, &evidence);
    let mut profit_total: i128 = 0;
    for account in &income {
        profit_total -= i128::from(account.balance_minor);
    }
    if profit_total.abs() > MAX_SAFE {
        return Err(invalid(
            "MONEY_OVERFLOW",
            "A financial statement exceeds supported integer precision.",
        ));
    }
    let profit = i64::try_from(profit_total).map_err(|_| {
        invalid(
            "MONEY_OVERFLOW",
            "A financial statement exceeds supported integer precision.",
        )
    })?;
    if read_revision(c, &prepared.chart_id).await? != source_revision {
        return Err(conflict(
            "REPORTING_SOURCE_CHANGED",
            "Ledger data changed while preparing fiscal closing.",
        ));
    }
    let snapshot = YearClosingSnapshot {
        chart: chart.clone(),
        profile: profile.clone(),
        accounts: income,
        profit_minor: profit,
        source_fingerprint: source_fingerprint.clone(),
    };
    let snapshot_json = serde_json::to_string(&snapshot).map_err(|_| unavailable())?;
    let guards: Vec<(&str, Vec<GuardBind>)> = vec![
        (
            "finance_guard_reporting_revision",
            vec![prepared.chart_id.as_str().into(), source_revision.into()],
        ),
        (
            "finance_guard_reporting_profile",
            vec![
                profile.id.as_str().into(),
                actor.company_id.as_str().into(),
                prepared.chart_id.as_str().into(),
                profile.version.into(),
            ],
        ),
        (
            "finance_guard_earlier_periods_closed",
            vec![
                actor.company_id.as_str().into(),
                prepared.period_id.as_str().into(),
                prepared.end_date.as_str().into(),
                prepared.start_date.as_str().into(),
            ],
        ),
        (
            "finance_guard_year_draft_journals",
            vec![
                actor.company_id.as_str().into(),
                prepared.chart_id.as_str().into(),
                prepared.start_date.as_str().into(),
                prepared.end_date.as_str().into(),
            ],
        ),
    ];
    for (kind, binds) in guards {
        if !guard_ok(c, kind, binds).await? {
            return Err(unavailable());
        }
    }
    let inserted = sqlx::query(
        "INSERT INTO finance_year_closings(id,company_id,chart_id,profile_id,profile_version,start_date,end_date,period_id,retained_earnings_account_id,source_revision,source_fingerprint,snapshot_json,profit_minor,reason,prepared_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17)",
    )
    .bind(&id)
    .bind(&actor.company_id)
    .bind(&prepared.chart_id)
    .bind(&profile.id)
    .bind(profile.version)
    .bind(&prepared.start_date)
    .bind(&prepared.end_date)
    .bind(&prepared.period_id)
    .bind(&prepared.retained_earnings_account_id)
    .bind(source_revision)
    .bind(&source_fingerprint)
    .bind(snapshot_json)
    .bind(profit)
    .bind(&prepared.reason)
    .bind(&actor.user_id)
    .bind(now)
    .bind(now)
    .execute(&mut *c)
    .await?;
    if inserted.rows_affected() != 1 {
        return Err(unavailable());
    }
    let event = sqlx::query(
        "INSERT INTO finance_year_closing_events(id,closing_id,company_id,action,actor_id,closing_version,reason,command_id,created_at) VALUES($1,$2,$3,'prepared',$4,1,$5,$6,$7)",
    )
    .bind(format!("year-closing-event-{}", command.as_str()))
    .bind(&id)
    .bind(&actor.company_id)
    .bind(&actor.user_id)
    .bind(&prepared.reason)
    .bind(command.as_str())
    .bind(now)
    .execute(&mut *c)
    .await?;
    if event.rows_affected() != 1 {
        return Err(unavailable());
    }
    let result = PreparedYearClosingResult {
        id: id.clone(),
        status: "draft".to_owned(),
        version: 1,
        profit_minor: profit,
        source_fingerprint,
    };
    let request_hash = fingerprint(actor, PREPARE_OPERATION, &id, &input_json);
    commit_receipt(
        c,
        &ReceiptCommit {
            actor,
            operation: PREPARE_OPERATION,
            record_id: &id,
            version: 1,
            request_hash: &request_hash,
            command,
            now,
            result: &result,
        },
    )
    .await
}

pub struct DecideYearClosing<'a> {
    pub actor: &'a FinanceYearClosingCommandActor,
    pub facts: &'a FinanceYearClosingCommandFacts,
    pub command: &'a CommandKey,
    pub closing_id: &'a str,
    pub action: &'a str,
    pub input: &'a ReportingDecisionInput,
    pub now: i64,
}

/// Post-only commit guards (legacy `sourceGuards` plus the
/// closing-period and earlier-periods guards): the final
/// period must still be open ending on the fiscal year-end
/// and no other overlapping period may remain unclosed.
/// Legacy `reject`/`cancel` carry none of these; only the
/// draft-version guard applies to them. Rechecked before
/// the post journal insert, whose own rows would otherwise
/// bump the reporting revision past `source_revision`.
fn post_commit_guards(
    action: &str,
    row: &ClosingRow,
    company: &str,
) -> Vec<(&'static str, Vec<GuardBind>)> {
    if action != "post" {
        return Vec::new();
    }
    vec![
        (
            "finance_guard_reporting_revision",
            vec![row.chart_id.clone().into(), row.source_revision.into()],
        ),
        (
            "finance_guard_reporting_profile",
            vec![
                row.profile_id.clone().into(),
                company.into(),
                row.chart_id.clone().into(),
                row.profile_version.into(),
            ],
        ),
        (
            "finance_guard_period_open_end_date",
            vec![row.period_id.clone().into(), company.into(), row.end_date.clone().into()],
        ),
        (
            "finance_guard_earlier_periods_closed",
            vec![
                company.into(),
                row.period_id.clone().into(),
                row.end_date.clone().into(),
                row.start_date.clone().into(),
            ],
        ),
    ]
}

/// Decide a fiscal year closing (`post` / `reject` / `cancel`)
/// on the caller's open serializable transaction. Retained
/// order: purchase + permission precheck, Company scope,
/// schema validation, replay, closing row, draft +
/// expected-version, independent approver (post/reject),
/// cancel approve recheck, post-only revision recheck,
/// snapshot parse + transfer lines, commit guards, post
/// journal (before the flip, FIND-3) + money snapshot
/// retained through deferred effects and receipt verification
/// (FIND-2), predicated update, decision
/// event (into `finance_year_closing_events`, FIND-1),
/// receipt. Result
/// `{id,status,version:next,profitMinor,journalId}` with
/// `profitMinor` from the closing row (TS
/// `Number(row.profit_minor)`).
pub async fn decide_year_closing(
    c: &mut PgConnection,
    p: &DecideYearClosing<'_>,
) -> Result<DecidedYearClosingResult, Error> {
    let DecideYearClosing {
        actor,
        facts,
        command,
        closing_id,
        action,
        input,
        now,
    } = *p;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let status = match action {
        "post" => "posted",
        "reject" => "rejected",
        "cancel" => "cancelled",
        _ => {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Review the year closing decision.",
            ));
        }
    };
    authorize_decide_precheck(facts, action)?;
    company_scope(actor)?;
    let decision = validate_reporting_decision(input)?;
    let operation = decide_operation(action);
    let input_json = decision_input_json(&decision);
    if let Some(raw) = replay(c, actor, command, &operation, closing_id, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let Some(row) = read_closing(c, closing_id, &actor.company_id).await? else {
        return Err(not_found(
            "YEAR_CLOSING_NOT_FOUND",
            "Fiscal closing not found.",
        ));
    };
    if row.status != "draft" || row.version != decision.expected_version {
        return Err(conflict(
            "VERSION_CONFLICT",
            "Refresh the fiscal closing before review.",
        ));
    }
    let preparer_is_actor = same_person(actor, &row.prepared_by);
    if action != "cancel" && preparer_is_actor {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "INDEPENDENT_APPROVER_REQUIRED",
            "A different Finance approver must post fiscal closing.",
        )
        .into());
    }
    authorize_cancel_recheck(facts, action, preparer_is_actor)?;
    if action == "post" && read_revision(c, &row.chart_id).await? != row.source_revision {
        return Err(conflict(
            "REPORTING_SOURCE_CHANGED",
            "Ledger data changed after fiscal closing preparation.",
        ));
    }
    let snapshot: Value = serde_json::from_str(&row.snapshot_json).map_err(|_| unavailable())?;
    let base_currency = snapshot
        .get("chart")
        .and_then(|chart| chart.get("base_currency"))
        .and_then(flex_string)
        .ok_or_else(unavailable)?;
    let snapshot_profit = snapshot
        .get("profitMinor")
        .and_then(flex_i64)
        .ok_or_else(unavailable)?;
    let snapshot_accounts = snapshot
        .get("accounts")
        .and_then(Value::as_array)
        .ok_or_else(unavailable)?;
    let mut lines: Vec<JournalLineDraft> = Vec::new();
    for account in snapshot_accounts {
        let balance = account
            .get("balance_minor")
            .and_then(flex_i64)
            .ok_or_else(unavailable)?;
        if balance == 0 {
            continue;
        }
        let account_id = account
            .get("id")
            .and_then(flex_string)
            .ok_or_else(unavailable)?;
        let magnitude = balance.checked_neg().ok_or_else(unavailable)?.abs();
        let (debit, credit) = if balance < 0 {
            (magnitude, 0)
        } else {
            (0, magnitude)
        };
        lines.push(JournalLineDraft {
            account_id,
            description: "Transfer fiscal result to retained earnings".to_owned(),
            debit_minor: debit,
            credit_minor: credit,
            dimensions_json: "{}".to_owned(),
        });
    }
    if snapshot_profit != 0 {
        let magnitude = snapshot_profit.checked_neg().ok_or_else(unavailable)?.abs();
        let (debit, credit) = if snapshot_profit < 0 {
            (magnitude, 0)
        } else {
            (0, magnitude)
        };
        lines.push(JournalLineDraft {
            account_id: row.retained_earnings_account_id.clone(),
            description: String::new(),
            debit_minor: debit,
            credit_minor: credit,
            dimensions_json: "{}".to_owned(),
        });
    }
    if !guard_ok(
        c,
        "finance_guard_year_closing_draft_version",
        vec![
            closing_id.into(),
            actor.company_id.as_str().into(),
            decision.expected_version.into(),
        ],
    )
    .await?
    {
        return Err(unavailable());
    }
    if action == "post" {
        lock_revision_row(c, &row.chart_id).await?;
    }
    for (kind, binds) in post_commit_guards(action, &row, &actor.company_id) {
        if !guard_ok(c, kind, binds).await? {
            return Err(unavailable());
        }
    }
    let mut retained_money: Option<RetainedMoneySnapshot> = None;
    let journal_id = if action == "post" && !lines.is_empty() {
        let memo = format!("Fiscal closing {} to {}", row.start_date, row.end_date);
        let inserted = insert_posted_journal(
            c,
            &actor.company_id,
            &actor.user_id,
            &row.chart_id,
            &row.period_id,
            &row.end_date,
            &base_currency,
            "fiscal_close",
            closing_id,
            &memo,
            &lines,
            command.as_str(),
            now,
        )
        .await?;
        retained_money = Some(
            persist_year_closing_money(
                c,
                &actor.company_id,
                &base_currency,
                &row.end_date,
                closing_id,
                snapshot_profit,
                now,
            )
            .await?,
        );
        Some(inserted)
    } else {
        None
    };
    let next = decision.expected_version + 1;
    let updated = sqlx::query(
        "UPDATE finance_year_closings SET status=$1,journal_id=$2,reviewed_by=$3,review_reason=$4,reviewed_at=$5,version=version+1,updated_at=$6 WHERE id=$7 AND company_id=$8 AND status='draft' AND version=$9",
    )
    .bind(status)
    .bind(&journal_id)
    .bind(&actor.user_id)
    .bind(&decision.reason)
    .bind(now)
    .bind(now)
    .bind(closing_id)
    .bind(&actor.company_id)
    .bind(decision.expected_version)
    .execute(&mut *c)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(unavailable());
    }
    let event = sqlx::query(
        "INSERT INTO finance_year_closing_events(id,closing_id,company_id,action,actor_id,closing_version,reason,command_id,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(format!("year-closing-event-{}", command.as_str()))
    .bind(closing_id)
    .bind(&actor.company_id)
    .bind(status)
    .bind(&actor.user_id)
    .bind(next)
    .bind(&decision.reason)
    .bind(command.as_str())
    .bind(now)
    .execute(&mut *c)
    .await?;
    if event.rows_affected() != 1 {
        return Err(unavailable());
    }
    let result = DecidedYearClosingResult {
        id: closing_id.to_owned(),
        status: status.to_owned(),
        version: next,
        profit_minor: row.profit_minor,
        journal_id,
    };
    let request_hash = fingerprint(actor, &operation, closing_id, &input_json);
    let result = commit_receipt(
        c,
        &ReceiptCommit {
            actor,
            operation: &operation,
            record_id: closing_id,
            version: next,
            request_hash: &request_hash,
            command,
            now,
            result: &result,
        },
    )
    .await?;
    if let Some(retained) = retained_money {
        retained.require_current(c).await?;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn year_input(start: &str, end: &str, reason: &str) -> YearClosingInput {
        YearClosingInput {
            chart_id: "chart-1".to_owned(),
            start_date: start.to_owned(),
            end_date: end.to_owned(),
            period_id: "period-1".to_owned(),
            retained_earnings_account_id: "account-1".to_owned(),
            reason: reason.to_owned(),
        }
    }

    #[test]
    fn fiscal_dates_match_ts_policy() {
        assert_eq!(
            fiscal_dates("2026-04-01", 4),
            Some(("2026-04-01".to_owned(), "2027-03-31".to_owned()))
        );
        assert_eq!(
            fiscal_dates("2026-01-01", 1),
            Some(("2026-01-01".to_owned(), "2026-12-31".to_owned()))
        );
        assert_eq!(
            fiscal_dates("2025-03-01", 3),
            Some(("2025-03-01".to_owned(), "2026-02-28".to_owned()))
        );
        assert_eq!(
            fiscal_dates("2023-03-01", 3),
            Some(("2023-03-01".to_owned(), "2024-02-29".to_owned()))
        );
        assert_eq!(fiscal_dates("2026-04-01", 13), None);
    }

    #[test]
    fn validate_mirrors_schemas() {
        let ok = validate_year_closing_input(&year_input(
            "2026-04-01",
            "2027-03-31",
            "  Close the fiscal year now  ",
        ))
        .unwrap();
        assert_eq!(ok.reason, "Close the fiscal year now");
        assert!(
            validate_year_closing_input(&year_input("2026-04-01", "2027-03-31", "short")).is_err()
        );
        assert!(validate_year_closing_input(&year_input(
            "2026-02-30",
            "2027-03-31",
            "Close the fiscal year now"
        ))
        .is_err());
        let mut empty_chart = year_input("2026-04-01", "2027-03-31", "Close the fiscal year now");
        empty_chart.chart_id = String::new();
        assert!(validate_year_closing_input(&empty_chart).is_err());
        let decision = validate_reporting_decision(&ReportingDecisionInput {
            expected_version: 1,
            reason: "Independent review complete".to_owned(),
        })
        .unwrap();
        assert_eq!(decision.expected_version, 1);
        assert!(validate_reporting_decision(&ReportingDecisionInput {
            expected_version: 0,
            reason: "Independent review complete".to_owned(),
        })
        .is_err());
    }

    #[test]
    fn input_json_key_order_is_ts_schema_order() {
        let prepared = validate_year_closing_input(&year_input(
            "2026-04-01",
            "2027-03-31",
            "Close the fiscal year now",
        ))
        .unwrap();
        assert_eq!(
            year_closing_input_json(&prepared),
            "{\"chartId\":\"chart-1\",\"startDate\":\"2026-04-01\",\"endDate\":\"2027-03-31\",\"periodId\":\"period-1\",\"retainedEarningsAccountId\":\"account-1\",\"reason\":\"Close the fiscal year now\"}"
        );
        let decision = validate_reporting_decision(&ReportingDecisionInput {
            expected_version: 2,
            reason: "Independent review complete".to_owned(),
        })
        .unwrap();
        assert_eq!(
            decision_input_json(&decision),
            "{\"expectedVersion\":2,\"reason\":\"Independent review complete\"}"
        );
    }

    #[test]
    fn authorize_branches_match_ts() {
        let facts = FinanceYearClosingCommandFacts {
            has_write_permission: true,
            has_approve_permission: false,
            purchased: true,
            enforcement_disabled: false,
        };
        assert!(authorize_write(&facts).is_ok());
        assert!(authorize_decide_precheck(&facts, "post").is_err());
        assert!(authorize_decide_precheck(&facts, "cancel").is_ok());
        assert!(authorize_cancel_recheck(&facts, "cancel", true).is_ok());
        assert!(authorize_cancel_recheck(&facts, "cancel", false).is_err());
        let unpurchased = FinanceYearClosingCommandFacts {
            purchased: false,
            ..facts
        };
        assert!(authorize_write(&unpurchased).is_err());
        let disabled = FinanceYearClosingCommandFacts {
            enforcement_disabled: true,
            ..unpurchased
        };
        assert!(authorize_write(&disabled).is_ok());
    }

    #[test]
    fn flex_snapshot_numbers_accept_numbers_and_strings() {
        assert_eq!(flex_i64(&json!(42)), Some(42));
        assert_eq!(flex_i64(&json!("-7")), Some(-7));
        assert_eq!(flex_i64(&json!(1.5)), None);
        assert_eq!(flex_string(&json!("THB")), Some("THB".to_owned()));
    }

    #[test]
    fn post_guards_cover_final_open_period_reject_cancel_have_none() {
        let row = ClosingRow {
            chart_id: "chart-1".to_owned(),
            profile_id: "profile-1".to_owned(),
            profile_version: 2,
            period_id: "period-1".to_owned(),
            retained_earnings_account_id: "account-1".to_owned(),
            start_date: "2026-01-01".to_owned(),
            end_date: "2026-12-31".to_owned(),
            source_revision: 3,
            snapshot_json: "{}".to_owned(),
            profit_minor: 0,
            status: "draft".to_owned(),
            prepared_by: "preparer".to_owned(),
            version: 1,
        };
        let guards = post_commit_guards("post", &row, "company-1");
        let kinds: Vec<&str> = guards.iter().map(|(kind, _)| *kind).collect();
        assert_eq!(
            kinds,
            vec![
                "finance_guard_reporting_revision",
                "finance_guard_reporting_profile",
                "finance_guard_period_open_end_date",
                "finance_guard_earlier_periods_closed",
            ]
        );
        assert_eq!(
            guards[2].1,
            vec![
                GuardBind::Text("period-1".to_owned()),
                GuardBind::Text("company-1".to_owned()),
                GuardBind::Text("2026-12-31".to_owned())
            ]
        );
        assert_eq!(guards[0].1[1], GuardBind::I64(3));
        assert_eq!(guards[1].1[3], GuardBind::I64(2));
        assert!(post_commit_guards("reject", &row, "company-1").is_empty());
        assert!(post_commit_guards("cancel", &row, "company-1").is_empty());
    }
}

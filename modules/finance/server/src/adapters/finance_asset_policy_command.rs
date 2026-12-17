//! Native Finance asset-policy commands (policy prepare/decide,
//! run prepare/decide, run reverse).
//!
//! Owner successors of the retained TS chain
//! `application/asset-policies.ts` (`prepareAssetPolicy` /
//! `decideAssetPolicy` / `prepareAssetPolicyRun` /
//! `decideAssetPolicyRun` / `reverseAssetPolicyRun`) over
//! `adapters/finance-asset-policies.ts` for
//! `POST .../finance/asset-policies` (201),
//! `POST .../finance/asset-policies/{id}/approve|reject` (200),
//! `POST .../finance/asset-policies/{id}/runs` (201),
//! `POST .../finance/asset-policy-runs/{id}/post|reject` (200) and
//! `POST .../finance/asset-policy-runs/{id}/reverse` (200). The
//! reads execute the registered plans `finance_rd_asset_policy_*`,
//! `finance_rd_asset_carrying_*`, `finance_rd_asset_opening_balance`,
//! `finance_rd_asset_depreciations`,
//! `finance_rd_owned_reversal_source_journal` and
//! `finance_rd_company_tool_enabled` (`native_finance_read_sql.rs`)
//! verbatim on the caller's serializable unit. Depreciation math
//! and month anchoring reuse the landed domain port
//! (`crate::domain::instruments::{depreciation_amount, monthly_date}`),
//! and the reviewed carrying basis port mirrors
//! `application/asset-carrying.ts` on the registered carrying
//! plans.
//!
//! Write shape: the TS commit steps ride the admitted
//! `prepare_policy_edition` / `supersede_policy_edition` /
//! `decide_policy_edition` / `prepare_policy_run` /
//! `update_asset_carrying` / `bump_policy_edition` /
//! `asset_depreciation_event` / `decide_policy_run` /
//! `reverse_asset_carrying` / `reverse_policy_version` /
//! `reverse_policy_run` kinds (`finance_owner_write.rs` allow-list,
//! `finance_owner_write.rs` adapter statement SQL). Every value in
//! those kinds is a short scalar except `content_json` /
//! `input_json` / `result_json` / `basis_json`; a policy with the
//! maximum twenty books can exceed the owner-write validator's
//! 8 KiB per-value bound (`MAX_VALUE_BYTES`), so every write
//! executes here with typed binds on the caller's unit using the
//! exact owner statement SQL, and the workflow receipt envelope
//! is committed through the admitted `finance_command_receipt`
//! kind with the retained TS `nativeFinanceCommit` values
//! `[operation, recordId, version, userId, now, command, receipt, key]`.
//! Run prepares validate their draft journals (chart, period,
//! scale, accounts) but insert none, exactly like the TS port,
//! which builds and discards the draft journal steps; run posts
//! insert the posted journals. Record and journal ids are the TS
//! key-derived ids (`asset-policy-{key}`, `asset-policy-run-{key}`,
//! `journal-{key}:{n}` / `J-{key}:{n}`, `owned-reversal-{key}:{n}` /
//! `REV-{key}:{n}`). Replay reads `command_receipts` first:
//! prepares recompute the retained fingerprint (SHA-256 of the
//! canonical actor/operation/record/input JSON, in the TS key
//! order) with the stored record id (run prepare binds the
//! `{id, input}` wrapper), and decides/reverse bind the target
//! id, so a key replayed across the TS/Rust cutover returns the
//! stored result and a mismatched key fails 409
//! `IDEMPOTENCY_CONFLICT`. Composition owns the session, the
//! `finance.write`/`finance.approve` permissions, the
//! `finance.accounting` purchase decisions (policy prepare
//! new-work, everything else settle-existing) and the
//! serializable unit (see [`FinanceAssetPolicyCommandFacts`]);
//! this module rechecks the decided facts, the company tool gate
//! and the retained guard conditions through its row reads, and
//! never mints authority.
use super::company_money_read::company_currency_scales;
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::money_snapshot::money_snapshot_scale;
use super::native_finance_read_sql::{
    read_statement, FINANCE_RD_ASSET_CARRYING_ADJUSTMENTS, FINANCE_RD_ASSET_CARRYING_JOURNAL_LINES,
    FINANCE_RD_ASSET_CARRYING_MAPPED_OPENING, FINANCE_RD_ASSET_CARRYING_OPENING_RULE,
    FINANCE_RD_ASSET_CARRYING_POSTINGS, FINANCE_RD_ASSET_CARRYING_RUNS,
    FINANCE_RD_ASSET_POLICY_ACCOUNTS, FINANCE_RD_COMPANY_TOOL_ENABLED,
    FINANCE_RD_JOURNAL_ACTIVE_ACCOUNT_IDS, FINANCE_RD_JOURNAL_CLOSED_PERIOD_COVER,
    FINANCE_RD_OWNED_REVERSAL_SOURCE_JOURNAL, RD_ACTIVE_CHART_BASE_CURRENCY,
    RD_ASSET_DEPRECIATIONS, RD_ASSET_OPENING_BALANCE, RD_ASSET_POLICY_ASSET,
    RD_ASSET_POLICY_DISPOSAL_PENDING, RD_ASSET_POLICY_EDITION_PENDING, RD_ASSET_POLICY_EDITION_ROW,
    RD_ASSET_POLICY_LEGACY, RD_ASSET_POLICY_LEGACY_COUNT, RD_ASSET_POLICY_MAPPINGS,
    RD_ASSET_POLICY_OPEN_PERIOD, RD_ASSET_POLICY_POSTED_RUNS, RD_ASSET_POLICY_RULE,
    RD_ASSET_POLICY_RUN_PENDING, RD_ASSET_POLICY_RUN_ROW, RD_ENGINE_PERIOD,
};
use crate::application::finance_owner_write::{execute_command, OwnerWriteRepository};
use crate::domain::instruments::{
    depreciation_amount, monthly_date, DepreciationInput, DepreciationPolicy,
};
use crate::domain::money::{decimal_to_units, units_to_decimal};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use num_bigint::BigInt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};

type Error = PgTransactionError<BusinessError>;

const RECEIPT_KIND: &str = "finance_command_receipt";
const TOOL: &str = "asset_policies";
const PREPARE_OPERATION: &str = "finance.asset-policy.prepare";
const RUN_PREPARE_OPERATION: &str = "finance.asset-policy-run.prepare";
const REVERSE_OPERATION: &str = "finance.asset-policy-run.reverse";
const MAX_SAFE: i64 = 9_007_199_254_740_991;

/// One book of `assetPolicySchema.books`: a chart id and its
/// reviewed depreciation policy. Unknown keys are ignored (Zod
/// strips them); the service rechecks the chart set against the
/// enabled books.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetPolicyBookInput {
    pub chart_id: String,
    pub policy: DepreciationPolicy,
}

/// Exact browser request shape of `assetPolicySchema`
/// (`domain/asset-policies.ts`). Unknown keys are ignored (Zod
/// strips them); the service validates ids, the effective date,
/// the book bounds and the trimmed reason.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AssetPolicyInput {
    pub asset_id: String,
    pub expected_version: i64,
    pub parent_id: Option<String>,
    pub parent_version: Option<i64>,
    pub effective_date: Option<String>,
    pub adopt_legacy: Option<bool>,
    pub books: Vec<AssetPolicyBookInput>,
    pub dimensions: BTreeMap<String, String>,
    pub reason: String,
}

/// Exact browser request shape of `assetPolicyDecisionSchema`
/// (the shared instrument decision schema).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AssetPolicyDecisionInput {
    pub expected_version: i64,
    pub reason: String,
}

/// Exact browser request shape of `assetPolicyRunSchema`
/// (`domain/due-inputs.ts`): `units` defaults to 0 in the schema.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AssetPolicyRunInput {
    pub expected_version: i64,
    pub period_id: String,
    pub entry_date: String,
    pub depreciation_month: Option<String>,
    pub units: i64,
    pub usage_evidence: Option<String>,
    pub reason: String,
}

/// Exact browser request shape of `assetPolicyReversalSchema`
/// (decision extended with the reversal period and date).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AssetPolicyReversalInput {
    pub expected_version: i64,
    pub reason: String,
    pub period_id: String,
    pub entry_date: String,
}

/// Validated policy facts: trimmed reason, schema-bounded books.
#[derive(Clone, Debug)]
pub struct PreparedPolicy {
    pub asset_id: String,
    pub expected_version: i64,
    pub parent_id: Option<String>,
    pub parent_version: Option<i64>,
    pub effective_date: Option<String>,
    pub adopt_legacy: Option<bool>,
    pub books: Vec<AssetPolicyBookInput>,
    pub dimensions: BTreeMap<String, String>,
    pub reason: String,
}

/// Validated decision facts: trimmed reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedDecision {
    pub expected_version: i64,
    pub reason: String,
}

/// Validated run facts: trimmed reason and usage evidence,
/// schema-defaulted units.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedRun {
    pub expected_version: i64,
    pub period_id: String,
    pub entry_date: String,
    pub depreciation_month: Option<String>,
    pub units: i64,
    pub usage_evidence: Option<String>,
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

/// One book line of a retained run `result_json`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AssetPolicyRunBookResult {
    #[serde(rename = "chartId")]
    pub chart_id: String,
    pub amount: String,
    pub accumulated: String,
    pub units: i64,
}

/// Run result retained by the TS preview/post commits
/// (`Result` in `domain/asset-policies.ts`).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AssetPolicyRunResult {
    pub ordinal: i64,
    pub units: i64,
    pub books: Vec<AssetPolicyRunBookResult>,
}

/// Prepare result retained by the TS policy commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PreparedAssetPolicyResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// Decide result retained by the TS policy commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct DecidedAssetPolicyResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// Run-prepare result retained by the TS run commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct PreparedAssetPolicyRunResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub result: AssetPolicyRunResult,
}

/// Run-decide result retained by the TS run commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct DecidedAssetPolicyRunResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "journalIds")]
    pub journal_ids: Vec<String>,
}

/// Reverse result retained by the TS reverse commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ReversedAssetPolicyRunResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "reversalJournalIds")]
    pub reversal_journal_ids: Vec<String>,
}

/// The decided Finance actor (organization ids only; no session or
/// permission is minted here). `authority` and `iam` mirror the TS
/// WorkContext facts the retained fingerprint binds;
/// `person_user_ids` mirrors `iam.personUserIds` for the
/// independent-approver rule.
#[derive(Clone, Debug)]
pub struct FinanceAssetPolicyCommandActor {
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
/// `finance.approve` grants and the `finance.accounting` purchase
/// decision (`withFinancePurchasedCommand` in TS) for the command
/// purpose. When package enforcement is disabled the purchase fact
/// is ignored, exactly like the TS boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinanceAssetPolicyCommandFacts {
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_ASSET_POLICY_COMMAND_UNAVAILABLE",
        "The asset policy command is unavailable.",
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

/// Snapshot lock for the tables the asset-policy commands read
/// and write. Shared mode matches the sibling owner commands; the
/// serializable unit plus this lock retire the TS guard races.
pub async fn lock_finance_asset_policy_command_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_asset_policy_editions,finance_asset_policy_runs,finance_assets,finance_asset_depreciations,finance_asset_disposals,finance_asset_events,finance_accounts,finance_charts,finance_book_rules,finance_book_account_mappings,finance_book_postings,finance_book_adjustments,finance_journals,finance_journal_lines,finance_periods,finance_company_tools IN SHARE MODE",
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

/// TS `month(d)`: `Number(d.slice(0,4)) * 12 + Number(d.slice(5,7))`.
fn month_index(value: &str) -> Option<i64> {
    let year: i64 = value.get(0..4)?.parse().ok()?;
    let month: i64 = value.get(5..7)?.parse().ok()?;
    Some(year * 12 + month)
}

fn validation_failed() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the depreciation policy.")
}

fn policy_bounds_valid(policy: &DepreciationPolicy) -> bool {
    match policy {
        DepreciationPolicy::StraightLine => true,
        DepreciationPolicy::DecliningBalance { annual_rate_bps } => {
            *annual_rate_bps >= 1 && *annual_rate_bps <= 10_000
        }
        DepreciationPolicy::UnitsOfProduction { total_units } => {
            *total_units >= 1 && *total_units <= 1_000_000_000
        }
    }
}

fn optional_id(value: &Option<String>) -> Result<Option<String>, BusinessError> {
    match value {
        Some(id) if utf16_len(id) < 1 => Err(validation_failed()),
        other => Ok(other.clone()),
    }
}

fn optional_date(value: &Option<String>) -> Result<Option<String>, BusinessError> {
    match value {
        Some(date) if !valid_date(date) => Err(validation_failed()),
        other => Ok(other.clone()),
    }
}

/// Mirror `assetPolicySchema`: a positive expected version, ids
/// of at least one unit, a real effective date when present, one
/// to twenty books with schema-bounded policies, and a trimmed
/// reason of 3..=2000 UTF-16 units. The parent/version pairing
/// and the enabled-book set are evidence checks, not schema.
pub fn validate_policy_input(input: &AssetPolicyInput) -> Result<PreparedPolicy, BusinessError> {
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(validation_failed)?;
    if utf16_len(&input.asset_id) < 1
        || input.expected_version < 1
        || input.parent_version.is_some_and(|version| version < 1)
        || !(1..=20).contains(&input.books.len())
        || input
            .books
            .iter()
            .any(|book| utf16_len(&book.chart_id) < 1 || !policy_bounds_valid(&book.policy))
    {
        return Err(validation_failed());
    }
    Ok(PreparedPolicy {
        asset_id: input.asset_id.clone(),
        expected_version: input.expected_version,
        parent_id: optional_id(&input.parent_id)?,
        parent_version: input.parent_version,
        effective_date: optional_date(&input.effective_date)?,
        adopt_legacy: input.adopt_legacy,
        books: input.books.clone(),
        dimensions: input.dimensions.clone(),
        reason,
    })
}

/// Mirror `assetPolicyDecisionSchema`: a positive expected version
/// and a trimmed reason of 3..=2000 UTF-16 units.
pub fn validate_decision_input(
    input: &AssetPolicyDecisionInput,
) -> Result<PreparedDecision, BusinessError> {
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(|| {
        BusinessError::invalid("VALIDATION_FAILED", "Review the depreciation decision.")
    })?;
    if input.expected_version < 1 {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the depreciation decision.",
        ));
    }
    Ok(PreparedDecision {
        expected_version: input.expected_version,
        reason,
    })
}

fn valid_depreciation_month(value: &str) -> bool {
    // Zod regex ^\d{4}-(0[1-9]|1[0-2])$
    let bytes = value.as_bytes();
    bytes.len() == 7
        && bytes[4] == b'-'
        && value[..4].bytes().all(|b| b.is_ascii_digit())
        && matches!(
            value.get(5..7),
            Some("01" | "02" | "03" | "04" | "05" | "06" | "07" | "08" | "09" | "10" | "11" | "12")
        )
}

/// Mirror `assetPolicyRunSchema`: a positive expected version,
/// ids of at least one unit, a real calendar entry date, an
/// optional `YYYY-MM` depreciation month, units within the
/// schema bound (defaulted by serde when absent), an optional
/// trimmed usage evidence of 3..=2000 units, and a trimmed reason.
pub fn validate_run_input(input: &AssetPolicyRunInput) -> Result<PreparedRun, BusinessError> {
    let fail = || BusinessError::invalid("VALIDATION_FAILED", "Review the depreciation run.");
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(fail)?;
    if input.expected_version < 1
        || utf16_len(&input.period_id) < 1
        || !valid_date(&input.entry_date)
        || !(0..=1_000_000_000).contains(&input.units)
    {
        return Err(fail());
    }
    if let Some(month) = &input.depreciation_month
        && !valid_depreciation_month(month) {
            return Err(fail());
        }
    let usage_evidence = match &input.usage_evidence {
        Some(text) => Some(trimmed_in_range(text, 3, 2000).ok_or_else(fail)?),
        None => None,
    };
    Ok(PreparedRun {
        expected_version: input.expected_version,
        period_id: input.period_id.clone(),
        entry_date: input.entry_date.clone(),
        depreciation_month: input.depreciation_month.clone(),
        units: input.units,
        usage_evidence,
        reason,
    })
}

/// Mirror `assetPolicyReversalSchema`: the decision fields plus a
/// period id and a real calendar entry date.
pub fn validate_reversal_input(
    input: &AssetPolicyReversalInput,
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
    value
        .as_ref()
        .map_or_else(|| "null".to_owned(), |text| json_string(text))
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

fn policy_json(policy: &DepreciationPolicy) -> String {
    serde_json::to_string(policy).unwrap_or_else(|_| "{}".to_owned())
}

/// Canonical stored/fingerprint JSON of the parsed policy input,
/// in Zod schema key order (absent optionals omitted, exactly like
/// `JSON.stringify` over the Zod output; `dimensions` always
/// present through its schema default, books in client order).
fn policy_input_json(prepared: &PreparedPolicy) -> String {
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
    push(
        &mut out,
        &mut first,
        "assetId",
        json_string(&prepared.asset_id),
    );
    push(
        &mut out,
        &mut first,
        "expectedVersion",
        prepared.expected_version.to_string(),
    );
    if let Some(value) = &prepared.parent_id {
        push(&mut out, &mut first, "parentId", json_string(value));
    }
    if let Some(value) = prepared.parent_version {
        push(&mut out, &mut first, "parentVersion", value.to_string());
    }
    if let Some(value) = &prepared.effective_date {
        push(&mut out, &mut first, "effectiveDate", json_string(value));
    }
    if let Some(value) = prepared.adopt_legacy {
        push(&mut out, &mut first, "adoptLegacy", value.to_string());
    }
    let books: Vec<String> = prepared
        .books
        .iter()
        .map(|book| {
            format!(
                "{{\"chartId\":{},\"policy\":{}}}",
                json_string(&book.chart_id),
                policy_json(&book.policy)
            )
        })
        .collect();
    push(
        &mut out,
        &mut first,
        "books",
        format!("[{}]", books.join(",")),
    );
    push(
        &mut out,
        &mut first,
        "dimensions",
        dimensions_json(&prepared.dimensions),
    );
    push(
        &mut out,
        &mut first,
        "reason",
        json_string(&prepared.reason),
    );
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
    let mut out = format!(
        "{{\"expectedVersion\":{},\"periodId\":{},\"entryDate\":{}",
        run.expected_version,
        json_string(&run.period_id),
        json_string(&run.entry_date)
    );
    if let Some(month) = &run.depreciation_month {
        out.push_str(&format!(",\"depreciationMonth\":{}", json_string(month)));
    }
    out.push_str(&format!(",\"units\":{}", run.units));
    if let Some(evidence) = &run.usage_evidence {
        out.push_str(&format!(",\"usageEvidence\":{}", json_string(evidence)));
    }
    out.push_str(&format!(",\"reason\":{}}}", json_string(&run.reason)));
    out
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

fn run_book_json(book: &AssetPolicyRunBookResult) -> String {
    format!(
        "{{\"chartId\":{},\"amount\":{},\"accumulated\":{},\"units\":{}}}",
        json_string(&book.chart_id),
        json_string(&book.amount),
        json_string(&book.accumulated),
        book.units
    )
}

fn run_result_json(result: &AssetPolicyRunResult) -> String {
    let books: Vec<String> = result.books.iter().map(run_book_json).collect();
    format!(
        "{{\"ordinal\":{},\"units\":{},\"books\":[{}]}}",
        result.ordinal,
        result.units,
        books.join(",")
    )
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
    actor: &FinanceAssetPolicyCommandActor,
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
fn authority_value(actor: &FinanceAssetPolicyCommandActor) -> Value {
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

fn authorize_purchase(facts: &FinanceAssetPolicyCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    Ok(())
}

fn authorize_write(facts: &FinanceAssetPolicyCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    Ok(())
}

fn authorize_decide(facts: &FinanceAssetPolicyCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_approve_permission {
        return Err(permission_required());
    }
    Ok(())
}

/// TS `samePerson`: the preparer, or any linked person user id.
fn same_person(actor: &FinanceAssetPolicyCommandActor, prepared_by: &str) -> bool {
    actor.user_id == prepared_by
        || actor
            .person_user_ids
            .iter()
            .any(|linked| linked == prepared_by)
}

fn actor_coherent(actor: &FinanceAssetPolicyCommandActor) -> bool {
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
    actor: &FinanceAssetPolicyCommandActor,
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
    actor: &FinanceAssetPolicyCommandActor,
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
    actor: &'a FinanceAssetPolicyCommandActor,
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

/// Existence probe (`SELECT 1` plans): any returned row is a hit.
async fn read_exists(c: &mut PgConnection, sql: String, binds: Vec<&str>) -> Result<bool, Error> {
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
    let scale = money_snapshot_scale(currency, configured).map_err(|_| {
        invalid(
            "CURRENCY_SCALE_REQUIRED",
            "Use a configured ISO currency scale.",
        )
    })?;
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

fn units_of(value: &str) -> Result<BigInt, Error> {
    decimal_to_units(value, 2).map_err(|_| unavailable())
}

fn decimal_of(units: &BigInt) -> Result<String, Error> {
    units_to_decimal(units, 2).map_err(|_| unavailable())
}

fn minor_of(units: &BigInt) -> Result<i64, Error> {
    i64::try_from(units.clone()).map_err(|_| unavailable())
}

struct AssetRow {
    id: String,
    company_id: String,
    version: i64,
    status: String,
    activation_journal_id: Option<String>,
    depreciation_account_id: Option<String>,
    depreciation_expense_account_id: Option<String>,
    account_id: String,
    chart_id: String,
    currency: String,
    in_service_date: String,
    cost_minor: i64,
    residual_minor: i64,
    useful_life_months: i64,
    accumulated_depreciation_minor: i64,
}

struct EditionRow {
    id: String,
    company_id: String,
    asset_id: String,
    parent_id: Option<String>,
    version: i64,
    status: String,
    content_json: String,
    source_hash: String,
    prepared_by: String,
    basis_json: Option<String>,
}

struct RunRow {
    asset_id: String,
    policy_id: String,
    ordinal: i64,
    version: i64,
    status: String,
    input_json: String,
    result_json: String,
    source_hash: String,
    journal_ids_json: String,
    prepared_by: String,
}

struct RuleRow {
    id: String,
    secondary_chart_id: String,
    effective_date: String,
}

struct MappingRow {
    primary_account_id: String,
    secondary_account_id: String,
}

struct BookAccountRow {
    id: String,
    category: String,
    control_kind: String,
    currency: Option<String>,
    chart_status: String,
    base_currency: String,
}

struct PostedRunRow {
    id: String,
    ordinal: i64,
    entry_date: String,
    result_json: String,
    journal_ids_json: String,
}

struct PeriodRow {
    state: String,
    start_date: String,
    end_date: String,
}

async fn read_asset(
    c: &mut PgConnection,
    id: &str,
    company: &str,
) -> Result<Option<AssetRow>, Error> {
    let sql = plan_sql(RD_ASSET_POLICY_ASSET, 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(AssetRow {
            id: row.try_get("id")?,
            company_id: row.try_get("company_id")?,
            version: row.try_get("version")?,
            status: row.try_get("status")?,
            activation_journal_id: row.try_get("activation_journal_id")?,
            depreciation_account_id: row.try_get("depreciation_account_id")?,
            depreciation_expense_account_id: row.try_get("depreciation_expense_account_id")?,
            account_id: row.try_get("account_id")?,
            chart_id: row.try_get("chart_id")?,
            currency: row.try_get("currency")?,
            in_service_date: row.try_get("in_service_date")?,
            cost_minor: row.try_get("cost_minor")?,
            residual_minor: row.try_get("residual_minor")?,
            useful_life_months: row.try_get("useful_life_months")?,
            accumulated_depreciation_minor: row.try_get("accumulated_depreciation_minor")?,
        })
    })
    .transpose()
}

/// TS `asset(actor, id)`: the recognized-asset gate shared by the
/// policy and run evidence paths.
async fn get_asset(
    c: &mut PgConnection,
    actor: &FinanceAssetPolicyCommandActor,
    id: &str,
) -> Result<AssetRow, Error> {
    let row = read_asset(c, id, &actor.company_id).await?;
    let Some(asset) = row else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "ASSET_NOT_FOUND",
            "Asset not found.",
        )
        .into());
    };
    if asset.status != "in_service"
        || asset.activation_journal_id.is_none()
        || asset.depreciation_account_id.is_none()
        || asset.depreciation_expense_account_id.is_none()
    {
        return Err(conflict(
            "ASSET_NOT_RECOGNIZED",
            "Recognize the asset with complete depreciation mappings first.",
        ));
    }
    let pending_sql = plan_sql(RD_ASSET_POLICY_DISPOSAL_PENDING, 1).await?;
    if read_exists(c, pending_sql, vec![id]).await? {
        return Err(conflict(
            "ASSET_DISPOSAL_PENDING",
            "Decide the asset disposal before preparing more depreciation.",
        ));
    }
    Ok(asset)
}

async fn read_edition(
    c: &mut PgConnection,
    id: &str,
    company: &str,
) -> Result<Option<EditionRow>, Error> {
    let sql = plan_sql(RD_ASSET_POLICY_EDITION_ROW, 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(EditionRow {
            id: row.try_get("id")?,
            company_id: row.try_get("company_id")?,
            asset_id: row.try_get("asset_id")?,
            parent_id: row.try_get("parent_id")?,
            version: row.try_get("version")?,
            status: row.try_get("status")?,
            content_json: row.try_get("content_json")?,
            source_hash: row.try_get("source_hash")?,
            prepared_by: row.try_get("prepared_by")?,
            basis_json: row.try_get("basis_json")?,
        })
    })
    .transpose()
}

async fn get_edition(
    c: &mut PgConnection,
    actor: &FinanceAssetPolicyCommandActor,
    id: &str,
) -> Result<EditionRow, Error> {
    read_edition(c, id, &actor.company_id)
        .await?
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::NotFound,
                "ASSET_POLICY_NOT_FOUND",
                "Asset depreciation policy not found.",
            )
            .into()
        })
}

async fn read_run(c: &mut PgConnection, id: &str, company: &str) -> Result<Option<RunRow>, Error> {
    let sql = plan_sql(RD_ASSET_POLICY_RUN_ROW, 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(RunRow {
            asset_id: row.try_get("asset_id")?,
            policy_id: row.try_get("policy_id")?,
            ordinal: row.try_get("ordinal")?,
            version: row.try_get("version")?,
            status: row.try_get("status")?,
            input_json: row.try_get("input_json")?,
            result_json: row.try_get("result_json")?,
            source_hash: row.try_get("source_hash")?,
            journal_ids_json: row.try_get("journal_ids_json")?,
            prepared_by: row.try_get("prepared_by")?,
        })
    })
    .transpose()
}

async fn get_run(
    c: &mut PgConnection,
    actor: &FinanceAssetPolicyCommandActor,
    id: &str,
) -> Result<RunRow, Error> {
    read_run(c, id, &actor.company_id).await?.ok_or_else(|| {
        BusinessError::new(
            FailureKind::NotFound,
            "ASSET_POLICY_RUN_NOT_FOUND",
            "Depreciation draft not found.",
        )
        .into()
    })
}

async fn read_book_rules(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
    date: &str,
) -> Result<Vec<RuleRow>, Error> {
    let sql = plan_sql(RD_ASSET_POLICY_RULE, 3).await?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(chart_id)
        .bind(date)
        .fetch_all(&mut *c)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(RuleRow {
                id: row.try_get("id")?,
                secondary_chart_id: row.try_get("secondary_chart_id")?,
                effective_date: row.try_get("effective_date")?,
            })
        })
        .collect()
}

async fn read_book_mappings(
    c: &mut PgConnection,
    rule_id: &str,
    account_id: &str,
    accumulated_id: &str,
    expense_id: &str,
) -> Result<Vec<MappingRow>, Error> {
    let sql = plan_sql(RD_ASSET_POLICY_MAPPINGS, 4).await?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(rule_id)
        .bind(account_id)
        .bind(accumulated_id)
        .bind(expense_id)
        .fetch_all(&mut *c)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(MappingRow {
                primary_account_id: row.try_get("primary_account_id")?,
                secondary_account_id: row.try_get("secondary_account_id")?,
            })
        })
        .collect()
}

async fn read_book_accounts(
    c: &mut PgConnection,
    company: &str,
    account_ids: &[String],
) -> Result<Vec<BookAccountRow>, Error> {
    let sql = plan_sql(FINANCE_RD_ASSET_POLICY_ACCOUNTS, 2).await?;
    let ids_json = serde_json::to_string(account_ids).map_err(|_| unavailable())?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(ids_json)
        .fetch_all(&mut *c)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(BookAccountRow {
                id: row.try_get("id")?,
                category: row.try_get("category")?,
                control_kind: row.try_get("control_kind")?,
                currency: row.try_get("currency")?,
                chart_status: row.try_get("chart_status")?,
                base_currency: row.try_get("base_currency")?,
            })
        })
        .collect()
}

async fn read_legacy_count(c: &mut PgConnection, asset_id: &str) -> Result<i64, Error> {
    let sql = plan_sql(RD_ASSET_POLICY_LEGACY_COUNT, 1).await?;
    let count: Option<i64> = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql))
        .bind(asset_id)
        .fetch_optional(&mut *c)
        .await?;
    Ok(count.unwrap_or(0))
}

async fn read_posted_runs(
    c: &mut PgConnection,
    asset_id: &str,
) -> Result<Vec<PostedRunRow>, Error> {
    let sql = plan_sql(RD_ASSET_POLICY_POSTED_RUNS, 1).await?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(asset_id)
        .fetch_all(&mut *c)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(PostedRunRow {
                id: row.try_get("id")?,
                ordinal: row.try_get("ordinal")?,
                entry_date: row.try_get("entry_date")?,
                result_json: row.try_get("result_json")?,
                journal_ids_json: row.try_get("journal_ids_json")?,
            })
        })
        .collect()
}

/// TS `postedHistory`: contiguous posted ordinals continuing the
/// legacy depreciation sequence.
async fn posted_history(
    c: &mut PgConnection,
    asset: &AssetRow,
) -> Result<Vec<PostedRunRow>, Error> {
    let legacy = read_legacy_count(c, &asset.id).await?;
    let rows = read_posted_runs(c, &asset.id).await?;
    for (index, row) in rows.iter().enumerate() {
        if row.ordinal != legacy + index as i64 + 1 {
            return Err(conflict(
                "ASSET_POLICY_HISTORY_CHANGED",
                "Reconcile the posted depreciation sequence first.",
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

/// TS `terms()`/`assetPolicySchema.parse(content)` ports: parse
/// the stored policy/run definitions. The TS parse throws on
/// malformed stored content; the draft fails closed with the
/// validation error (probe decides the exact surface).
fn policy_terms(row: &EditionRow) -> Result<PreparedPolicy, Error> {
    let input: AssetPolicyInput = serde_json::from_str(&row.content_json)
        .map_err(|_| invalid("VALIDATION_FAILED", "Review the depreciation policy."))?;
    validate_policy_input(&input)
        .map_err(|_| invalid("VALIDATION_FAILED", "Review the depreciation policy."))
}

fn run_terms(input_json: &str) -> Result<PreparedRun, Error> {
    let input: AssetPolicyRunInput = serde_json::from_str(input_json)
        .map_err(|_| invalid("VALIDATION_FAILED", "Review the depreciation run."))?;
    validate_run_input(&input)
        .map_err(|_| invalid("VALIDATION_FAILED", "Review the depreciation run."))
}

fn run_result_terms(result_json: &str) -> Result<AssetPolicyRunResult, Error> {
    serde_json::from_str(result_json).map_err(|_| unavailable())
}

/// Draft-defined source-hash projections (see REPORT D8): stable
/// typed projections in plan column order, never the PG driver
/// row objects the TS hashes cover.
fn asset_json(asset: &AssetRow) -> String {
    format!(
        "{{\"id\":{},\"company_id\":{},\"version\":{},\"status\":{},\"activation_journal_id\":{},\"depreciation_account_id\":{},\"depreciation_expense_account_id\":{},\"account_id\":{},\"chart_id\":{},\"currency\":{},\"in_service_date\":{},\"cost_minor\":{},\"residual_minor\":{},\"useful_life_months\":{},\"accumulated_depreciation_minor\":{}}}",
        json_string(&asset.id),
        json_string(&asset.company_id),
        asset.version,
        json_string(&asset.status),
        optional_string(&asset.activation_journal_id),
        optional_string(&asset.depreciation_account_id),
        optional_string(&asset.depreciation_expense_account_id),
        json_string(&asset.account_id),
        json_string(&asset.chart_id),
        json_string(&asset.currency),
        json_string(&asset.in_service_date),
        asset.cost_minor,
        asset.residual_minor,
        asset.useful_life_months,
        asset.accumulated_depreciation_minor,
    )
}

fn edition_json(row: &EditionRow) -> String {
    format!(
        "{{\"id\":{},\"company_id\":{},\"asset_id\":{},\"parent_id\":{},\"version\":{},\"status\":{},\"content_json\":{},\"source_hash\":{},\"prepared_by\":{},\"basis_json\":{}}}",
        json_string(&row.id),
        json_string(&row.company_id),
        json_string(&row.asset_id),
        optional_string(&row.parent_id),
        row.version,
        json_string(&row.status),
        json_string(&row.content_json),
        json_string(&row.source_hash),
        json_string(&row.prepared_by),
        optional_string(&row.basis_json),
    )
}

fn posted_run_json(row: &PostedRunRow) -> String {
    format!(
        "{{\"id\":{},\"ordinal\":{},\"entry_date\":{},\"result_json\":{},\"journal_ids_json\":{}}}",
        json_string(&row.id),
        row.ordinal,
        json_string(&row.entry_date),
        json_string(&row.result_json),
        json_string(&row.journal_ids_json),
    )
}

fn month_date(anchor: &str, offset: i64) -> Result<String, Error> {
    let offset = i32::try_from(offset).map_err(|_| unavailable())?;
    monthly_date(anchor, offset).map_err(|_| unavailable())
}

/// One book resolved by `bookEvidence` (primary first, then the
/// approved secondary rules in rule order).
struct BookFact {
    chart_id: String,
    cost_account: String,
    accumulated_account: String,
    expense_account: String,
    rule_id: Option<String>,
}

struct BookEvidence {
    books: Vec<BookFact>,
    rules: Vec<RuleRow>,
    accounts: Vec<BookAccountRow>,
}

fn book_evidence_json(evidence: &BookEvidence) -> String {
    let books: Vec<String> = evidence
        .books
        .iter()
        .map(|book| {
            format!(
                "{{\"chartId\":{},\"costAccount\":{},\"accumulatedAccount\":{},\"expenseAccount\":{},\"ruleId\":{}}}",
                json_string(&book.chart_id),
                json_string(&book.cost_account),
                json_string(&book.accumulated_account),
                json_string(&book.expense_account),
                optional_string(&book.rule_id),
            )
        })
        .collect();
    let rules: Vec<String> = evidence
        .rules
        .iter()
        .map(|rule| {
            format!(
                "{{\"id\":{},\"secondary_chart_id\":{},\"effective_date\":{}}}",
                json_string(&rule.id),
                json_string(&rule.secondary_chart_id),
                json_string(&rule.effective_date),
            )
        })
        .collect();
    let accounts: Vec<String> = evidence
        .accounts
        .iter()
        .map(|account| {
            format!(
                "{{\"id\":{},\"category\":{},\"control_kind\":{},\"currency\":{},\"chart_status\":{},\"base_currency\":{}}}",
                json_string(&account.id),
                json_string(&account.category),
                json_string(&account.control_kind),
                optional_string(&account.currency),
                json_string(&account.chart_status),
                json_string(&account.base_currency),
            )
        })
        .collect();
    format!(
        "{{\"books\":[{}],\"rules\":[{}],\"accounts\":[{}]}}",
        books.join(","),
        rules.join(","),
        accounts.join(",")
    )
}

/// TS `bookEvidence`: one reviewed policy per enabled book, three
/// mapped accounts per secondary book, active same-currency
/// noncontrol asset/expense accounts in every book.
async fn book_evidence(
    c: &mut PgConnection,
    actor: &FinanceAssetPolicyCommandActor,
    asset: &AssetRow,
    definition: &PreparedPolicy,
    date: &str,
) -> Result<BookEvidence, Error> {
    let rules = read_book_rules(c, &actor.company_id, &asset.chart_id, date).await?;
    let mut ids = vec![asset.chart_id.clone()];
    ids.extend(rules.iter().map(|rule| rule.secondary_chart_id.clone()));
    let distinct: BTreeSet<&str> = definition
        .books
        .iter()
        .map(|book| book.chart_id.as_str())
        .collect();
    if definition.books.len() != ids.len()
        || distinct.len() != ids.len()
        || ids
            .iter()
            .any(|id| !definition.books.iter().any(|book| &book.chart_id == id))
    {
        return Err(conflict(
            "ASSET_ALL_BOOK_POLICIES_REQUIRED",
            "Review a depreciation policy for the primary book and every enabled secondary book.",
        ));
    }
    let mut books = vec![BookFact {
        chart_id: asset.chart_id.clone(),
        cost_account: asset.account_id.clone(),
        accumulated_account: asset
            .depreciation_account_id
            .clone()
            .ok_or_else(unavailable)?,
        expense_account: asset
            .depreciation_expense_account_id
            .clone()
            .ok_or_else(unavailable)?,
        rule_id: None,
    }];
    for rule in &rules {
        let mappings = read_book_mappings(
            c,
            &rule.id,
            &asset.account_id,
            &books[0].accumulated_account.clone(),
            &books[0].expense_account.clone(),
        )
        .await?;
        if mappings.len() != 3 {
            return Err(conflict(
                "ASSET_BOOK_MAPPING_REQUIRED",
                "Complete every book's asset mappings.",
            ));
        }
        let secondary = |primary: &str| -> Result<String, Error> {
            mappings
                .iter()
                .find(|mapping| mapping.primary_account_id == primary)
                .map(|mapping| mapping.secondary_account_id.clone())
                .ok_or_else(|| {
                    conflict(
                        "ASSET_BOOK_MAPPING_REQUIRED",
                        "Complete every book's asset mappings.",
                    )
                })
        };
        books.push(BookFact {
            chart_id: rule.secondary_chart_id.clone(),
            cost_account: secondary(&asset.account_id.clone())?,
            accumulated_account: secondary(&books[0].accumulated_account.clone())?,
            expense_account: secondary(&books[0].expense_account.clone())?,
            rule_id: Some(rule.id.clone()),
        });
    }
    let mut account_ids: Vec<String> = Vec::new();
    for book in &books {
        account_ids.push(book.cost_account.clone());
        account_ids.push(book.accumulated_account.clone());
        account_ids.push(book.expense_account.clone());
    }
    let accounts = read_book_accounts(c, &actor.company_id, &account_ids).await?;
    let by_id = |id: &str| accounts.iter().find(|account| account.id == id);
    let valid = accounts.len() == account_ids.len()
        && accounts.iter().all(|account| {
            account.currency.as_deref() == Some(asset.currency.as_str())
                && account.base_currency == asset.currency
                && account.chart_status == "active"
                && account.control_kind == "none"
        })
        && books.iter().all(|book| {
            by_id(&book.cost_account).is_some_and(|row| row.category == "asset")
                && by_id(&book.accumulated_account).is_some_and(|row| row.category == "asset")
                && by_id(&book.expense_account).is_some_and(|row| row.category == "expense")
        });
    if !valid {
        return Err(conflict(
            "ASSET_BOOK_ACCOUNT_CHANGED",
            "Use active same-currency noncontrol asset and expense accounts in every book.",
        ));
    }
    Ok(BookEvidence {
        books,
        rules,
        accounts,
    })
}

struct LegacyRow {
    company_id: String,
    ordinal: i64,
    entry_date: String,
    depreciation_month: String,
    amount_minor: i64,
    journal_id: String,
}

struct CarryingRunRow {
    ordinal: i64,
    status: String,
    result_json: String,
    journal_ids_json: String,
    reversal_ids_json: String,
    entry_date: String,
    reversal_entry_date: Option<String>,
}

struct CarryingLineRow {
    journal_id: String,
    chart_id: String,
    company_id: String,
    entry_date: String,
    status: String,
    source_type: String,
    source_id: Option<String>,
    account_id: String,
    base_debit_minor: i64,
    base_credit_minor: i64,
}

struct OpeningRuleRow {
    id: String,
    effective_date: String,
    opening_hash: String,
}

#[derive(PartialEq, Eq)]
struct OpeningRow {
    account_id: String,
    dimensions: String,
    minor: i64,
}

struct PostingRow {
    primary_journal_id: String,
    secondary_journal_id: String,
}

struct AdjustmentRow {
    id: String,
    journal_id: Option<String>,
    reversal_journal_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct StoredBasisBook {
    #[serde(rename = "chartId")]
    pub chart_id: String,
    pub accumulated: String,
    pub units: i64,
}

/// Stored `basis_json` (`AssetCarryBasis` in
/// `domain/asset-carrying.ts`).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct StoredBasis {
    pub ordinal: i64,
    #[serde(rename = "throughDate")]
    pub through_date: String,
    pub books: Vec<StoredBasisBook>,
}

fn basis_json(basis: &StoredBasis) -> String {
    let books: Vec<String> = basis
        .books
        .iter()
        .map(|book| {
            format!(
                "{{\"chartId\":{},\"accumulated\":{},\"units\":{}}}",
                json_string(&book.chart_id),
                json_string(&book.accumulated),
                book.units
            )
        })
        .collect();
    format!(
        "{{\"ordinal\":{},\"throughDate\":{},\"books\":[{}]}}",
        basis.ordinal,
        json_string(&basis.through_date),
        books.join(",")
    )
}

struct CarryingEvidence {
    latest_accounting_date: String,
    basis: StoredBasis,
    proof_json: String,
}

fn carrying_fail(message: &'static str) -> Error {
    conflict("ASSET_HISTORY_RECONCILIATION_REQUIRED", message)
}

fn line_balance<'a>(rows: impl Iterator<Item = &'a CarryingLineRow>, account: &str) -> BigInt {
    rows.filter(|line| line.account_id == account)
        .fold(BigInt::default(), |sum, line| {
            sum + BigInt::from(line.base_debit_minor) - BigInt::from(line.base_credit_minor)
        })
}

fn check_owned(rows: &[CarryingLineRow], company: &str, chart: Option<&str>) -> Result<(), Error> {
    if rows.iter().any(|row| {
        row.company_id != company
            || chart.is_some_and(|chart| row.chart_id != chart)
            || !matches!(row.status.as_str(), "posted" | "reversed")
    }) {
        return Err(carrying_fail(
            "Asset source journals must remain posted in their original Company and book.",
        ));
    }
    Ok(())
}

async fn read_carrying_lines(
    c: &mut PgConnection,
    journal_ids: &[String],
) -> Result<Vec<CarryingLineRow>, Error> {
    if journal_ids.is_empty() {
        return Ok(Vec::new());
    }
    let sql = plan_sql(FINANCE_RD_ASSET_CARRYING_JOURNAL_LINES, 1).await?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(journal_ids.join(","))
        .fetch_all(&mut *c)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(CarryingLineRow {
                journal_id: row.try_get("journal_id")?,
                chart_id: row.try_get("chart_id")?,
                company_id: row.try_get("company_id")?,
                entry_date: row.try_get("entry_date")?,
                status: row.try_get("status")?,
                source_type: row.try_get("source_type")?,
                source_id: row.try_get("source_id")?,
                account_id: row.try_get("account_id")?,
                base_debit_minor: row.try_get("base_debit_minor")?,
                base_credit_minor: row.try_get("base_credit_minor")?,
            })
        })
        .collect()
}

fn journal_refs(json_text: &str) -> Result<Vec<Value>, Error> {
    let value: Value = serde_json::from_str(json_text).map_err(|_| unavailable())?;
    value.as_array().cloned().ok_or_else(unavailable)
}

fn opening_json(row: &OpeningRow) -> String {
    // Draft projection of the TS opening rows: minor as a decimal
    // string (bigint wire shape); probe P-carrying decides byte
    // parity with the reviewed `opening_hash`.
    format!(
        "{{\"accountId\":{},\"dimensions\":{},\"minor\":{}}}",
        json_string(&row.account_id),
        json_string(&row.dimensions),
        json_string(&row.minor.to_string()),
    )
}

/// Port of `application/asset-carrying.ts`
/// (`createAssetCarryingEvidence`): reconcile the asset's owned
/// acquisition, legacy and policy-run journals in the primary
/// book, then attribute each secondary book's opening, automatic
/// postings and adjustments to the same reviewed history. Every
/// failure fails on the retained reconciliation code with the
/// retained message, in TS order.
async fn carrying_evidence(
    c: &mut PgConnection,
    asset: &AssetRow,
    books: &[BookFact],
) -> Result<CarryingEvidence, Error> {
    let legacy_sql = plan_sql(RD_ASSET_DEPRECIATIONS, 1).await?;
    let legacy_rows = sqlx::query(sqlx::AssertSqlSafe(legacy_sql))
        .bind(&asset.id)
        .fetch_all(&mut *c)
        .await?;
    let mut legacy: Vec<LegacyRow> = Vec::new();
    for row in legacy_rows {
        legacy.push(LegacyRow {
            company_id: row.try_get("company_id")?,
            ordinal: row.try_get("ordinal")?,
            entry_date: row.try_get("entry_date")?,
            depreciation_month: row.try_get("depreciation_month")?,
            amount_minor: row.try_get("amount_minor")?,
            journal_id: row.try_get("journal_id")?,
        });
    }
    for (index, row) in legacy.iter().enumerate() {
        let expected_month = month_index(&asset.in_service_date)
            .zip(month_index(&row.entry_date))
            .is_some_and(|(service, entry)| entry == service + index as i64);
        if row.company_id != asset.company_id || row.ordinal != index as i64 + 1 || !expected_month
        {
            return Err(carrying_fail(
                "Reconcile the original monthly asset sequence before adopting it.",
            ));
        }
    }
    let runs_sql = plan_sql(FINANCE_RD_ASSET_CARRYING_RUNS, 1).await?;
    let run_rows = sqlx::query(sqlx::AssertSqlSafe(runs_sql))
        .bind(&asset.id)
        .fetch_all(&mut *c)
        .await?;
    let mut runs: Vec<CarryingRunRow> = Vec::new();
    for row in run_rows {
        runs.push(CarryingRunRow {
            ordinal: row.try_get("ordinal")?,
            status: row.try_get("status")?,
            result_json: row.try_get("result_json")?,
            journal_ids_json: row.try_get("journal_ids_json")?,
            reversal_ids_json: row.try_get("reversal_ids_json")?,
            entry_date: row.try_get("entry_date")?,
            reversal_entry_date: row.try_get("reversal_entry_date")?,
        });
    }
    let mut ids: Vec<String> = Vec::new();
    let push_id = |ids: &mut Vec<String>, value: &str| {
        if !ids.iter().any(|existing| existing == value) {
            ids.push(value.to_owned());
        }
    };
    if let Some(activation) = &asset.activation_journal_id {
        push_id(&mut ids, activation);
    }
    for row in &legacy {
        push_id(&mut ids, &row.journal_id.clone());
    }
    for run in &runs {
        for reference in journal_refs(&run.journal_ids_json)? {
            let id = reference
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?;
            push_id(&mut ids, id);
        }
        for reference in journal_refs(&run.reversal_ids_json)? {
            let id = reference.as_str().ok_or_else(unavailable)?;
            push_id(&mut ids, id);
        }
    }
    let source_lines = read_carrying_lines(c, &ids).await?;
    check_owned(&source_lines, &asset.company_id, None)?;
    if ids
        .iter()
        .any(|id| !source_lines.iter().any(|line| &line.journal_id == id))
    {
        return Err(carrying_fail(
            "Retain every asset acquisition, depreciation and reversal journal.",
        ));
    }
    let primary: Vec<&CarryingLineRow> = source_lines
        .iter()
        .filter(|line| line.chart_id == asset.chart_id)
        .collect();
    let mut primary_ids: Vec<String> = Vec::new();
    for line in &primary {
        push_id(&mut primary_ids, &line.journal_id.clone());
    }
    let acquisition_id = asset
        .activation_journal_id
        .clone()
        .ok_or_else(unavailable)?;
    let acquisition: Vec<&CarryingLineRow> = primary
        .iter()
        .copied()
        .filter(|line| line.journal_id == acquisition_id)
        .collect();
    if acquisition.iter().any(|line| {
        line.source_type != "asset_acquisition"
            || line.source_id.as_deref() != Some(asset.id.as_str())
    }) || line_balance(acquisition.into_iter(), &asset.account_id)
        != BigInt::from(asset.cost_minor)
    {
        return Err(carrying_fail(
            "Asset cost differs from its original acquisition journal.",
        ));
    }
    for row in &legacy {
        let posting: Vec<&CarryingLineRow> = primary
            .iter()
            .copied()
            .filter(|line| line.journal_id == row.journal_id)
            .collect();
        let source_id = format!("{}:{}", asset.id, row.depreciation_month);
        if posting.is_empty()
            || posting.iter().any(|line| {
                line.source_type != "asset_depreciation"
                    || line.source_id.as_deref() != Some(source_id.as_str())
                    || line.entry_date != row.entry_date
            })
        {
            return Err(carrying_fail(
                "Original asset depreciation differs from its immutable monthly journal.",
            ));
        }
        let accumulated_account = asset
            .depreciation_account_id
            .clone()
            .ok_or_else(unavailable)?;
        let expense_account = asset
            .depreciation_expense_account_id
            .clone()
            .ok_or_else(unavailable)?;
        if line_balance(posting.iter().copied(), &accumulated_account)
            != -BigInt::from(row.amount_minor)
            || line_balance(posting.iter().copied(), &expense_account)
                != BigInt::from(row.amount_minor)
        {
            return Err(carrying_fail(
                "Original asset depreciation differs from its immutable monthly journal.",
            ));
        }
    }
    let accumulated_account = asset
        .depreciation_account_id
        .clone()
        .ok_or_else(unavailable)?;
    if line_balance(primary.iter().copied(), &asset.account_id) != BigInt::from(asset.cost_minor)
        || line_balance(primary.iter().copied(), &accumulated_account)
            != -BigInt::from(asset.accumulated_depreciation_minor)
    {
        return Err(carrying_fail(
            "Asset carrying value differs from its owned primary-book journals.",
        ));
    }
    let active_runs: Vec<&CarryingRunRow> =
        runs.iter().filter(|run| run.status == "posted").collect();
    let ordinal = legacy.len() as i64 + active_runs.len() as i64;
    for (index, run) in active_runs.iter().enumerate() {
        if run.ordinal != legacy.len() as i64 + index as i64 + 1 {
            return Err(carrying_fail(
                "Reconcile the reviewed depreciation sequence before changing its basis.",
            ));
        }
    }
    let latest = active_runs.last();
    let last_result = match latest {
        Some(run) => Some(run_result_terms(&run.result_json)?),
        None => None,
    };
    let through_date = match latest {
        Some(run) => run.entry_date.clone(),
        None => match legacy.last() {
            Some(row) => row.entry_date.clone(),
            None => asset.in_service_date.clone(),
        },
    };
    let mut calculated: Vec<StoredBasisBook> = Vec::new();
    let mut proof_entries: Vec<String> = Vec::new();
    for book in books {
        let accumulated = match &book.rule_id {
            None => BigInt::from(asset.accumulated_depreciation_minor),
            Some(rule_id) => {
                let rule_sql = plan_sql(FINANCE_RD_ASSET_CARRYING_OPENING_RULE, 3).await?;
                let start_row = sqlx::query(sqlx::AssertSqlSafe(rule_sql))
                    .bind(&asset.company_id)
                    .bind(&asset.chart_id)
                    .bind(&book.chart_id)
                    .fetch_optional(&mut *c)
                    .await?;
                let Some(start_row) = start_row else {
                    return Err(carrying_fail(
                        "Review the secondary book opening before adopting asset carrying values.",
                    ));
                };
                let start = OpeningRuleRow {
                    id: start_row.try_get("id")?,
                    effective_date: start_row.try_get("effective_date")?,
                    opening_hash: start_row.try_get("opening_hash")?,
                };
                let opening_sql = plan_sql(RD_ASSET_OPENING_BALANCE, 3).await?;
                let opening_rows = sqlx::query(sqlx::AssertSqlSafe(opening_sql))
                    .bind(&asset.company_id)
                    .bind(&asset.chart_id)
                    .bind(&start.effective_date)
                    .fetch_all(&mut *c)
                    .await?;
                let mut opening: Vec<OpeningRow> = Vec::new();
                for row in opening_rows {
                    opening.push(OpeningRow {
                        account_id: row.try_get("accountId")?,
                        dimensions: row.try_get("dimensions")?,
                        minor: row.try_get("minor")?,
                    });
                }
                let opening_body = format!(
                    "[{}]",
                    opening
                        .iter()
                        .map(opening_json)
                        .collect::<Vec<_>>()
                        .join(",")
                );
                if sha256_hex(&opening_body) != start.opening_hash {
                    return Err(carrying_fail(
                        "The primary history no longer agrees with the reviewed book opening.",
                    ));
                }
                let mapped_sql = plan_sql(FINANCE_RD_ASSET_CARRYING_MAPPED_OPENING, 3).await?;
                let mapped_rows = sqlx::query(sqlx::AssertSqlSafe(mapped_sql))
                    .bind(rule_id)
                    .bind(format!("book-opening-{rule_id}"))
                    .bind(&asset.company_id)
                    .fetch_all(&mut *c)
                    .await?;
                let mut restored: Vec<OpeningRow> = Vec::new();
                for row in mapped_rows {
                    restored.push(OpeningRow {
                        account_id: row.try_get("primary_account_id")?,
                        dimensions: row.try_get("dimension_json")?,
                        minor: row.try_get("minor")?,
                    });
                }
                if restored != opening {
                    return Err(carrying_fail(
                        "The retained secondary opening differs from its independently reviewed amounts.",
                    ));
                }
                let after_ids: Vec<String> = primary_ids
                    .iter()
                    .filter(|id| {
                        primary.iter().any(|line| {
                            &line.journal_id == *id
                                && line.entry_date.as_str() >= start.effective_date.as_str()
                        })
                    })
                    .cloned()
                    .collect();
                let mut projections: Vec<PostingRow> = Vec::new();
                if !after_ids.is_empty() {
                    let postings_sql = plan_sql(FINANCE_RD_ASSET_CARRYING_POSTINGS, 2).await?;
                    let posting_rows = sqlx::query(sqlx::AssertSqlSafe(postings_sql))
                        .bind(after_ids.join(","))
                        .bind(&book.chart_id)
                        .fetch_all(&mut *c)
                        .await?;
                    for row in posting_rows {
                        projections.push(PostingRow {
                            primary_journal_id: row.try_get("primary_journal_id")?,
                            secondary_journal_id: row.try_get("secondary_journal_id")?,
                        });
                    }
                }
                if projections.len() != after_ids.len() {
                    return Err(carrying_fail(
                        "Retain the asset's automatic posting in every enabled book.",
                    ));
                }
                let projected_ids: Vec<String> = projections
                    .iter()
                    .map(|posting| posting.secondary_journal_id.clone())
                    .collect();
                let projected = read_carrying_lines(c, &projected_ids).await?;
                check_owned(&projected, &asset.company_id, Some(&book.chart_id))?;
                let own_secondary: Vec<&CarryingLineRow> = source_lines
                    .iter()
                    .filter(|line| line.chart_id == book.chart_id)
                    .collect();
                let mut adjustments: Vec<AdjustmentRow> = Vec::new();
                if !primary_ids.is_empty() {
                    let adj_sql = plan_sql(FINANCE_RD_ASSET_CARRYING_ADJUSTMENTS, 3).await?;
                    let adj_rows = sqlx::query(sqlx::AssertSqlSafe(adj_sql))
                        .bind(&asset.company_id)
                        .bind(&book.chart_id)
                        .bind(primary_ids.join(","))
                        .fetch_all(&mut *c)
                        .await?;
                    for row in adj_rows {
                        adjustments.push(AdjustmentRow {
                            id: row.try_get("id")?,
                            journal_id: row.try_get("journal_id")?,
                            reversal_journal_id: row.try_get("reversal_journal_id")?,
                        });
                    }
                }
                let mut adjustment_ids: Vec<String> = Vec::new();
                for adjustment in &adjustments {
                    for candidate in [&adjustment.journal_id, &adjustment.reversal_journal_id] {
                        if let Some(id) = candidate
                            && !ids.contains(id) {
                                push_id(&mut adjustment_ids, id);
                            }
                    }
                }
                let adjustment_lines = read_carrying_lines(c, &adjustment_ids).await?;
                check_owned(&adjustment_lines, &asset.company_id, Some(&book.chart_id))?;
                let proof_projections: Vec<String> = projections
                    .iter()
                    .map(|posting| {
                        format!(
                            "{{\"primary_journal_id\":{},\"secondary_journal_id\":{}}}",
                            json_string(&posting.primary_journal_id),
                            json_string(&posting.secondary_journal_id.clone()),
                        )
                    })
                    .collect();
                let proof_adjustments: Vec<String> = adjustments
                    .iter()
                    .map(|adjustment| {
                        format!(
                            "{{\"id\":{},\"journal_id\":{},\"reversal_journal_id\":{}}}",
                            json_string(&adjustment.id),
                            optional_string(&adjustment.journal_id),
                            optional_string(&adjustment.reversal_journal_id),
                        )
                    })
                    .collect();
                let restored_json = format!(
                    "[{}]",
                    restored.iter().map(opening_json).collect::<Vec<_>>().join(",")
                );
                proof_entries.push(format!(
                    "{{\"start\":{{\"id\":{},\"effective_date\":{},\"opening_hash\":{}}},\"opening\":{},\"mappedOpening\":{},\"projections\":[{}],\"adjustments\":[{}]}}",
                    json_string(&start.id),
                    json_string(&start.effective_date),
                    json_string(&start.opening_hash),
                    opening_body,
                    restored_json,
                    proof_projections.join(","),
                    proof_adjustments.join(","),
                ));
                let before: Vec<&CarryingLineRow> = primary
                    .iter()
                    .copied()
                    .filter(|line| line.entry_date.as_str() < start.effective_date.as_str())
                    .collect();
                let secondary_cost = line_balance(before.iter().copied(), &asset.account_id)
                    + line_balance(
                        projected
                            .iter()
                            .chain(own_secondary.iter().copied())
                            .chain(adjustment_lines.iter()),
                        &book.cost_account,
                    );
                if secondary_cost != BigInt::from(asset.cost_minor) {
                    return Err(carrying_fail(
                        "Adopting a cost revaluation requires its asset owner; depreciation policy cannot silently replace acquisition cost.",
                    ));
                }
                let accumulated_value =
                    -(line_balance(before.iter().copied(), &accumulated_account)
                        + line_balance(
                            projected
                                .iter()
                                .chain(own_secondary.iter().copied())
                                .chain(adjustment_lines.iter()),
                            &book.accumulated_account,
                        ));
                if accumulated_value < BigInt::default()
                    || accumulated_value
                        > BigInt::from(asset.cost_minor) - BigInt::from(asset.residual_minor)
                {
                    return Err(carrying_fail(
                        "Secondary asset depreciation exceeds the reviewed cost and residual value.",
                    ));
                }
                accumulated_value
            }
        };
        let units = last_result
            .as_ref()
            .and_then(|result| {
                result
                    .books
                    .iter()
                    .find(|book_result| book_result.chart_id == book.chart_id)
                    .or_else(|| {
                        result
                            .books
                            .iter()
                            .find(|book_result| book_result.chart_id == asset.chart_id)
                    })
                    .map(|book_result| book_result.units)
            })
            .unwrap_or(0);
        calculated.push(StoredBasisBook {
            chart_id: book.chart_id.clone(),
            accumulated: decimal_of(&accumulated)?,
            units,
        });
    }
    let mut latest_accounting_date = asset.in_service_date.clone();
    for line in &source_lines {
        if line.entry_date > latest_accounting_date {
            latest_accounting_date = line.entry_date.clone();
        }
    }
    for run in &runs {
        if run.entry_date > latest_accounting_date {
            latest_accounting_date = run.entry_date.clone();
        }
        if let Some(reversal_date) = &run.reversal_entry_date
            && reversal_date.as_str() > latest_accounting_date.as_str() {
                latest_accounting_date = reversal_date.clone();
            }
    }
    Ok(CarryingEvidence {
        latest_accounting_date,
        basis: StoredBasis {
            ordinal,
            through_date,
            books: calculated,
        },
        proof_json: format!("[{}]", proof_entries.join(",")),
    })
}

fn carrying_json(evidence: &CarryingEvidence) -> String {
    format!(
        "{{\"latestAccountingDate\":{},\"basis\":{},\"proof\":{}}}",
        json_string(&evidence.latest_accounting_date),
        basis_json(&evidence.basis),
        evidence.proof_json,
    )
}

struct PolicyEvidence {
    parent: Option<EditionRow>,
    basis: StoredBasis,
    hash: String,
}

/// TS `policyEvidence`: recognized asset at the expected version,
/// contiguous history, every enabled book, the active parent (or
/// the legacy-adoption opening), no pending run, the next
/// unposted service month, and the reviewed carrying basis.
async fn policy_evidence(
    c: &mut PgConnection,
    actor: &FinanceAssetPolicyCommandActor,
    input: &PreparedPolicy,
) -> Result<PolicyEvidence, Error> {
    let asset = get_asset(c, actor, &input.asset_id).await?;
    if asset.version != input.expected_version {
        return Err(conflict(
            "ASSET_CHANGED",
            "Refresh the asset before preparing its policies.",
        ));
    }
    let history = posted_history(c, &asset).await?;
    let legacy = read_legacy_count(c, &asset.id).await?;
    let ordinal = legacy + history.len() as i64;
    let date = match &input.effective_date {
        Some(date) => date.clone(),
        None => month_date(&asset.in_service_date, ordinal)?,
    };
    let book = book_evidence(c, actor, &asset, input, &date).await?;
    let parent = match &input.parent_id {
        Some(parent_id) => Some(get_edition(c, actor, parent_id).await?),
        None => None,
    };
    if let Some(parent) = &parent
        && (parent.status != "active"
            || Some(parent.version) != input.parent_version
            || parent.asset_id != asset.id)
        {
            return Err(conflict(
                "ASSET_POLICY_CHANGED",
                "Amend the active policy using its current version.",
            ));
        }
    if parent.is_none()
        && (!history.is_empty()
            || ((legacy > 0 || asset.accumulated_depreciation_minor != 0)
                && input.adopt_legacy != Some(true)))
    {
        return Err(conflict(
            "ASSET_POLICY_OPENING_REQUIRED",
            "Choose adoption of retained asset history and review its carrying basis before changing depreciation.",
        ));
    }
    let pending_sql = plan_sql(RD_ASSET_POLICY_RUN_PENDING, 1).await?;
    if read_exists(c, pending_sql, vec![&asset.id]).await? {
        return Err(conflict(
            "ASSET_POLICY_RUN_PENDING",
            "Decide current depreciation drafts before revising policy.",
        ));
    }
    let next_month = month_date(&asset.in_service_date, ordinal)?;
    if date[..7] != next_month[..7] || date.as_str() < asset.in_service_date.as_str() {
        return Err(invalid(
            "ASSET_POLICY_EFFECTIVE_DATE",
            "Apply the policy in the next unposted in-service month.",
        ));
    }
    let carrying = carrying_evidence(c, &asset, &book.books).await?;
    if ordinal > 0 && date.as_str() < carrying.basis.through_date.as_str() {
        return Err(invalid(
            "ASSET_POLICY_EFFECTIVE_DATE",
            "Apply the revised policy after the retained depreciation history.",
        ));
    }
    for definition_book in &input.books {
        if let DepreciationPolicy::UnitsOfProduction { total_units } = definition_book.policy {
            let retained = carrying
                .basis
                .books
                .iter()
                .find(|book| book.chart_id == definition_book.chart_id)
                .map(|book| book.units)
                .unwrap_or(0);
            if total_units <= retained {
                return Err(invalid(
                    "ASSET_POLICY_USAGE_BASIS",
                    "Reviewed lifetime units must include remaining usage beyond retained readings.",
                ));
            }
        }
    }
    let history_json: Vec<String> = history.iter().map(posted_run_json).collect();
    let hash_input = format!(
        "{{\"input\":{},\"asset\":{},\"book\":{},\"history\":[{}],\"parent\":{},\"carrying\":{}}}",
        policy_input_json(input),
        asset_json(&asset),
        book_evidence_json(&book),
        history_json.join(","),
        parent
            .as_ref()
            .map_or_else(|| "null".to_owned(), edition_json),
        carrying_json(&carrying),
    );
    Ok(PolicyEvidence {
        basis: carrying.basis,
        hash: sha256_hex(&hash_input),
        parent,
    })
}

struct RunEvidence {
    asset: AssetRow,
    definition: PreparedPolicy,
    book: BookEvidence,
    result: AssetPolicyRunResult,
    primary_amount: String,
    hash: String,
}

/// TS `runEvidence`: open period first, current active policy,
/// sequential service month against the reviewed carrying
/// basis, usage evidence for units-of-production books, per-book
/// depreciation amounts and the source hash.
async fn run_evidence(
    c: &mut PgConnection,
    actor: &FinanceAssetPolicyCommandActor,
    policy: &EditionRow,
    input: &PreparedRun,
) -> Result<RunEvidence, Error> {
    let open_sql = plan_sql(RD_ASSET_POLICY_OPEN_PERIOD, 4).await?;
    let period_open = read_exists(
        c,
        open_sql,
        vec![
            &input.period_id,
            &actor.company_id,
            &input.entry_date,
            &input.entry_date,
        ],
    )
    .await?;
    if !period_open {
        return Err(conflict(
            "PERIOD_NOT_OPEN",
            "Use an open period covering the accounting date, including a zero-usage run.",
        ));
    }
    if policy.status != "active" || policy.version != input.expected_version {
        return Err(conflict(
            "ASSET_POLICY_CHANGED",
            "Use the current active policy version.",
        ));
    }
    let definition = policy_terms(policy)?;
    let asset = get_asset(c, actor, &policy.asset_id).await?;
    let history = posted_history(c, &asset).await?;
    let book = book_evidence(c, actor, &asset, &definition, &input.entry_date).await?;
    let basis: StoredBasis = match &policy.basis_json {
        Some(text) => serde_json::from_str(text).map_err(|_| unavailable())?,
        None => StoredBasis {
            ordinal: 0,
            through_date: asset.in_service_date.clone(),
            books: definition
                .books
                .iter()
                .map(|definition_book| StoredBasisBook {
                    chart_id: definition_book.chart_id.clone(),
                    accumulated: "0.00".to_owned(),
                    units: 0,
                })
                .collect(),
        },
    };
    let legacy = read_legacy_count(c, &asset.id).await?;
    let ordinal = legacy + history.len() as i64 + 1;
    let carrying = carrying_evidence(c, &asset, &book.books).await?;
    let sequence_month = match &input.depreciation_month {
        Some(month) => format!("{month}-01"),
        None => input.entry_date.clone(),
    };
    let allowed_month = month_index(&asset.in_service_date)
        .map(|service| service + ordinal - 1)
        .ok_or_else(unavailable)?;
    let effective_floor = match &definition.effective_date {
        Some(date) => date.clone(),
        None => month_date(&asset.in_service_date, basis.ordinal)?,
    };
    if input.entry_date.as_str() < asset.in_service_date.as_str()
        || month_index(&sequence_month) != Some(allowed_month)
        || input
            .depreciation_month
            .as_ref()
            .is_some_and(|month| input.entry_date[..7] < month[..])
        || input.entry_date.as_str() < effective_floor.as_str()
        || input.entry_date.as_str() < carrying.latest_accounting_date.as_str()
    {
        return Err(invalid(
            "ASSET_DEPRECIATION_SEQUENCE",
            "Review each asset service month in order, using a current open posting date after retained source and reversal dates.",
        ));
    }
    if definition
        .books
        .iter()
        .any(|book| matches!(book.policy, DepreciationPolicy::UnitsOfProduction { .. }))
        && input.usage_evidence.is_none()
    {
        return Err(invalid(
            "ASSET_USAGE_EVIDENCE_REQUIRED",
            "Retain reviewed readings for units-of-production depreciation, including zero usage.",
        ));
    }
    let mut result_books: Vec<AssetPolicyRunBookResult> = Vec::new();
    for definition_book in &definition.books {
        let previous_from_history = match history.last() {
            Some(last) if last.ordinal > basis.ordinal => {
                let last_result = run_result_terms(&last.result_json)?;
                last_result
                    .books
                    .into_iter()
                    .find(|book| book.chart_id == definition_book.chart_id)
            }
            _ => None,
        };
        let previous = previous_from_history.or_else(|| {
            basis
                .books
                .iter()
                .find(|book| book.chart_id == definition_book.chart_id)
                .map(|book| AssetPolicyRunBookResult {
                    chart_id: book.chart_id.clone(),
                    amount: "0.00".to_owned(),
                    accumulated: book.accumulated.clone(),
                    units: book.units,
                })
        });
        if !history.is_empty() && previous.is_none() {
            return Err(conflict(
                "ASSET_BOOK_CARRYING_REQUIRED",
                "A new secondary book needs a reviewed asset carrying opening.",
            ));
        }
        let accumulated = match &previous {
            Some(book) => units_of(&book.accumulated)?,
            None => BigInt::default(),
        };
        let prior_units = previous.as_ref().map(|book| book.units).unwrap_or(0);
        let baseline = basis
            .books
            .iter()
            .find(|book| book.chart_id == definition_book.chart_id);
        let carrying_accumulated = carrying
            .basis
            .books
            .iter()
            .find(|book| book.chart_id == definition_book.chart_id)
            .map(|book| book.accumulated.clone());
        if carrying_accumulated.as_deref() != Some(decimal_of(&accumulated)?.as_str()) {
            return Err(conflict(
                "ASSET_BOOK_CARRYING_CHANGED",
                "Book adjustments changed the asset carrying value. Review a new policy basis before depreciation.",
            ));
        }
        let baseline_accumulated = match baseline {
            Some(book) => units_of(&book.accumulated)?,
            None => BigInt::default(),
        };
        let amount = depreciation_amount(&DepreciationInput {
            cost: BigInt::from(asset.cost_minor),
            residual: BigInt::from(asset.residual_minor),
            life: asset.useful_life_months,
            ordinal,
            accumulated: accumulated.clone(),
            policy: definition_book.policy,
            prior_units,
            units: input.units,
            basis_ordinal: basis.ordinal,
            basis_accumulated: baseline_accumulated,
            basis_units: baseline.map(|book| book.units).unwrap_or(0),
        })
        .map_err(|_| invalid("VALIDATION_FAILED", "Review the depreciation calculation."))?;
        result_books.push(AssetPolicyRunBookResult {
            chart_id: definition_book.chart_id.clone(),
            amount: decimal_of(&amount)?,
            accumulated: decimal_of(&(&accumulated + &amount))?,
            units: prior_units + input.units,
        });
    }
    let previous_primary = match history.last() {
        Some(last) if last.ordinal > basis.ordinal => {
            let last_result = run_result_terms(&last.result_json)?;
            last_result
                .books
                .into_iter()
                .find(|book| book.chart_id == asset.chart_id)
                .ok_or_else(unavailable)?
                .accumulated
        }
        _ => basis
            .books
            .iter()
            .find(|book| book.chart_id == asset.chart_id)
            .map(|book| book.accumulated.clone())
            .unwrap_or_else(|| "0.00".to_owned()),
    };
    if BigInt::from(asset.accumulated_depreciation_minor) != units_of(&previous_primary)? {
        return Err(conflict(
            "ASSET_HISTORY_RECONCILIATION_REQUIRED",
            "The asset carrying value differs from its retained policy history.",
        ));
    }
    let primary_amount = result_books
        .iter()
        .find(|book| book.chart_id == asset.chart_id)
        .map(|book| book.amount.clone())
        .ok_or_else(unavailable)?;
    let result = AssetPolicyRunResult {
        ordinal,
        units: input.units,
        books: result_books,
    };
    let history_json: Vec<String> = history.iter().map(posted_run_json).collect();
    let hash_input = format!(
        "{{\"policy\":{},\"input\":{},\"asset\":{},\"history\":[{}],\"book\":{},\"result\":{},\"carrying\":{}}}",
        edition_json(policy),
        run_input_json(input),
        asset_json(&asset),
        history_json.join(","),
        book_evidence_json(&book),
        run_result_json(&result),
        carrying_json(&carrying),
    );
    Ok(RunEvidence {
        asset,
        definition,
        book,
        result,
        primary_amount,
        hash: sha256_hex(&hash_input),
    })
}

struct JournalLineDraft {
    account_id: String,
    debit_minor: i64,
    credit_minor: i64,
    dimensions_json: String,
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

struct PreparedJournal {
    source_type: String,
    chart_id: String,
    lines: Vec<JournalLineDraft>,
}

/// TS `journals(...)`: one expense/accumulated journal per book
/// whose delta against the primary amount is nonzero (secondary
/// books journal only the delta). Keyed `journal-{key}:{n}` in
/// book order, skipping zero-delta books.
fn build_journals(evidence: &RunEvidence) -> Result<Vec<PreparedJournal>, Error> {
    let dimensions = dimensions_json(&evidence.definition.dimensions);
    let primary_amount = units_of(&evidence.primary_amount)?;
    let mut output: Vec<PreparedJournal> = Vec::new();
    for book in &evidence.book.books {
        let amount_text = evidence
            .result
            .books
            .iter()
            .find(|result_book| result_book.chart_id == book.chart_id)
            .map(|result_book| result_book.amount.clone())
            .ok_or_else(unavailable)?;
        let amount = units_of(&amount_text)?;
        let delta = if book.rule_id.is_some() {
            &amount - &primary_amount
        } else {
            amount.clone()
        };
        if delta == BigInt::default() {
            continue;
        }
        let positive = delta > BigInt::default();
        let absolute = if positive { delta.clone() } else { -&delta };
        let source_type = if book.rule_id.is_some() {
            "book_adjustment"
        } else {
            "asset_policy_depreciation"
        };
        let lines = vec![
            journal_line(&book.expense_account, &absolute, positive, &dimensions)?,
            journal_line(&book.accumulated_account, &absolute, !positive, &dimensions)?,
        ];
        output.push(PreparedJournal {
            source_type: source_type.to_owned(),
            chart_id: book.chart_id.clone(),
            lines,
        });
    }
    Ok(output)
}

struct ValidateJournalParams<'a> {
    c: &'a mut PgConnection,
    actor: &'a FinanceAssetPolicyCommandActor,
    chart_id: &'a str,
    period_id: &'a str,
    entry_date: &'a str,
    currency: &'a str,
    lines: &'a [JournalLineDraft],
    subkey: &'a str,
}

/// TS journal preparation retained checks (chart, period, money
/// scale, line balance, active posting accounts), specialised to
/// the identity FX: book evidence has already pinned every
/// journal currency to its chart base currency, so the
/// functional rate is exactly 1_000_000 micros. Returns the
/// key-derived journal id and number for `subkey`.
async fn validate_journal(params: ValidateJournalParams<'_>) -> Result<(String, String), Error> {
    let ValidateJournalParams {
        c,
        actor,
        chart_id,
        period_id,
        entry_date,
        currency,
        lines,
        subkey,
    } = params;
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
    Ok((format!("journal-{subkey}"), format!("J-{subkey}")))
}

/// Validate, then insert one posted journal with its lines
/// (`finance_journal_create` / `finance_journal_line_create`
/// statement SQL with typed binds).
#[allow(clippy::too_many_arguments)]
async fn insert_journal(
    c: &mut PgConnection,
    actor: &FinanceAssetPolicyCommandActor,
    prepared: &PreparedJournal,
    period_id: &str,
    entry_date: &str,
    currency: &str,
    source_id: &str,
    memo: &str,
    subkey: &str,
    now: i64,
) -> Result<String, Error> {
    let (journal_id, number) = validate_journal(ValidateJournalParams {
        c,
        actor,
        chart_id: &prepared.chart_id,
        period_id,
        entry_date,
        currency,
        lines: &prepared.lines,
        subkey,
    })
    .await?;
    let result = sqlx::query(
        "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,is_opening,status,created_by,posted_by,posted_at,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18)",
    )
    .bind(&journal_id)
    .bind(&actor.company_id)
    .bind(&prepared.chart_id)
    .bind(period_id)
    .bind(&number)
    .bind(entry_date)
    .bind(currency)
    .bind(1_000_000_i64)
    .bind(&prepared.source_type)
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
    for (index, line) in prepared.lines.iter().enumerate() {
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

async fn expect_one(result: sqlx::postgres::PgQueryResult) -> Result<(), Error> {
    if result.rows_affected() != 1 {
        return Err(unavailable());
    }
    Ok(())
}

/// `prepare_policy_edition` statement SQL with typed binds.
async fn insert_edition_row(
    c: &mut PgConnection,
    actor: &FinanceAssetPolicyCommandActor,
    input: &PreparedPolicy,
    evidence: &PolicyEvidence,
    id: &str,
    now: i64,
) -> Result<(), Error> {
    let result = sqlx::query(
        "INSERT INTO finance_asset_policy_editions(id,company_id,asset_id,parent_id,content_json,source_hash,prepared_by,reason,created_at,updated_at,basis_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    )
    .bind(id)
    .bind(&actor.company_id)
    .bind(&input.asset_id)
    .bind(evidence.parent.as_ref().map(|parent| parent.id.as_str()))
    .bind(policy_input_json(input))
    .bind(&evidence.hash)
    .bind(&actor.user_id)
    .bind(&input.reason)
    .bind(now)
    .bind(now)
    .bind(basis_json(&evidence.basis))
    .execute(&mut *c)
    .await?;
    expect_one(result).await
}

/// `supersede_policy_edition` statement SQL with typed binds.
async fn supersede_policy(c: &mut PgConnection, parent_id: &str, now: i64) -> Result<(), Error> {
    let result = sqlx::query(
        "UPDATE finance_asset_policy_editions SET status='superseded',version=version+1,updated_at=$1 WHERE id=$2",
    )
    .bind(now)
    .bind(parent_id)
    .execute(&mut *c)
    .await?;
    expect_one(result).await
}

/// `decide_policy_edition` statement SQL, additionaly predicated
/// on the retained draft guard (`finance_guard_asset_policy_edition_version`:
/// status `draft` at the expected version, rechecked on this unit).
async fn decide_policy_row(
    c: &mut PgConnection,
    actor: &FinanceAssetPolicyCommandActor,
    status: &str,
    expected_version: i64,
    edition_id: &str,
    now: i64,
) -> Result<(), Error> {
    let result = sqlx::query(
        "UPDATE finance_asset_policy_editions SET status=$1,reviewed_by=$2,version=version+1,updated_at=$3 WHERE id=$4 AND status='draft' AND version=$5",
    )
    .bind(status)
    .bind(&actor.user_id)
    .bind(now)
    .bind(edition_id)
    .bind(expected_version)
    .execute(&mut *c)
    .await?;
    if result.rows_affected() != 1 {
        return Err(conflict(
            "ASSET_POLICY_CHANGED",
            "Refresh the policy draft before deciding.",
        ));
    }
    Ok(())
}

/// `prepare_policy_run` statement SQL with typed binds.
#[allow(clippy::too_many_arguments)]
async fn insert_run_row(
    c: &mut PgConnection,
    actor: &FinanceAssetPolicyCommandActor,
    run_id: &str,
    asset_id: &str,
    policy_id: &str,
    run: &PreparedRun,
    evidence: &RunEvidence,
    now: i64,
) -> Result<(), Error> {
    let result = sqlx::query(
        "INSERT INTO finance_asset_policy_runs(id,company_id,asset_id,policy_id,ordinal,entry_date,input_json,result_json,source_hash,prepared_by,reason,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
    )
    .bind(run_id)
    .bind(&actor.company_id)
    .bind(asset_id)
    .bind(policy_id)
    .bind(evidence.result.ordinal)
    .bind(&run.entry_date)
    .bind(run_input_json(run))
    .bind(run_result_json(&evidence.result))
    .bind(&evidence.hash)
    .bind(&actor.user_id)
    .bind(&run.reason)
    .bind(now)
    .bind(now)
    .execute(&mut *c)
    .await?;
    expect_one(result).await
}

/// `update_asset_carrying` statement SQL with typed binds.
async fn update_asset_carrying(
    c: &mut PgConnection,
    accumulated_minor: i64,
    asset_id: &str,
    now: i64,
) -> Result<(), Error> {
    let result = sqlx::query(
        "UPDATE finance_assets SET accumulated_depreciation_minor=$1,version=version+1,updated_at=$2 WHERE id=$3",
    )
    .bind(accumulated_minor)
    .bind(now)
    .bind(asset_id)
    .execute(&mut *c)
    .await?;
    expect_one(result).await
}

/// `bump_policy_edition` / `reverse_policy_version` statement SQL.
async fn bump_policy(c: &mut PgConnection, edition_id: &str, now: i64) -> Result<(), Error> {
    let result = sqlx::query(
        "UPDATE finance_asset_policy_editions SET version=version+1,updated_at=$1 WHERE id=$2",
    )
    .bind(now)
    .bind(edition_id)
    .execute(&mut *c)
    .await?;
    expect_one(result).await
}

/// `asset_depreciation_event` statement SQL with typed binds.
#[allow(clippy::too_many_arguments)]
async fn insert_asset_event(
    c: &mut PgConnection,
    actor: &FinanceAssetPolicyCommandActor,
    event_id: &str,
    asset_id: &str,
    asset_version: i64,
    command: &CommandKey,
    payload_json: &str,
    now: i64,
) -> Result<(), Error> {
    let result = sqlx::query(
        "INSERT INTO finance_asset_events(id,asset_id,company_id,event_type,asset_version,command_id,payload_json,actor_id,created_at) VALUES($1,$2,$3,'depreciated',$4,$5,$6,$7,$8)",
    )
    .bind(event_id)
    .bind(asset_id)
    .bind(&actor.company_id)
    .bind(asset_version)
    .bind(command.as_str())
    .bind(payload_json)
    .bind(&actor.user_id)
    .bind(now)
    .execute(&mut *c)
    .await?;
    expect_one(result).await
}

/// `decide_policy_run` statement SQL, additionally predicated on
/// the retained draft guard
/// (`finance_guard_asset_policy_run_version`).
async fn decide_run_row(
    c: &mut PgConnection,
    actor: &FinanceAssetPolicyCommandActor,
    status: &str,
    expected_version: i64,
    journal_ids_json: &str,
    run_id: &str,
    now: i64,
) -> Result<(), Error> {
    let result = sqlx::query(
        "UPDATE finance_asset_policy_runs SET status=$1,reviewed_by=$2,journal_ids_json=$3,version=version+1,updated_at=$4 WHERE id=$5 AND status='draft' AND version=$6",
    )
    .bind(status)
    .bind(&actor.user_id)
    .bind(journal_ids_json)
    .bind(now)
    .bind(run_id)
    .bind(expected_version)
    .execute(&mut *c)
    .await?;
    if result.rows_affected() != 1 {
        return Err(conflict(
            "ASSET_POLICY_RUN_CHANGED",
            "Refresh the depreciation draft before deciding.",
        ));
    }
    Ok(())
}

/// One owned-reversal step set (TS `prepareOwnedJournalReversal`
/// port): source read, reversal-before-source check, open-period
/// recheck, reversal journal + swapped lines, source reversal.
/// Returns the reversal journal id (`owned-reversal-{subkey}`).
#[allow(clippy::too_many_arguments)]
async fn reverse_one_journal(
    c: &mut PgConnection,
    actor: &FinanceAssetPolicyCommandActor,
    journal_id: &str,
    source_type: &str,
    run_id: &str,
    reversal: &PreparedReversal,
    subkey: &str,
    now: i64,
) -> Result<String, Error> {
    let source_sql = plan_sql(FINANCE_RD_OWNED_REVERSAL_SOURCE_JOURNAL, 4).await?;
    let source = sqlx::query(sqlx::AssertSqlSafe(source_sql))
        .bind(journal_id)
        .bind(&actor.company_id)
        .bind(source_type)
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
    // TS `journalSourceType`: book adjustments keep their source
    // type on the reversal journal; everything else is `reversal`.
    let reversal_source_type = if source_type == "book_adjustment" {
        "book_adjustment"
    } else {
        "reversal"
    };
    let reversal_id = format!("owned-reversal-{subkey}");
    let inserted = sqlx::query(
        "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,status,created_by,posted_by,posted_at,created_at,updated_at) SELECT $1,company_id,chart_id,$2,$3,$4,currency,fx_rate_micros,$5,id,$6,'posted',$7,$8,$9,$10,$11 FROM finance_journals WHERE id=$12 AND company_id=$13",
    )
    .bind(&reversal_id)
    .bind(&reversal.period_id)
    .bind(format!("REV-{subkey}"))
    .bind(&reversal.entry_date)
    .bind(reversal_source_type)
    .bind(&reversal.reason)
    .bind(&actor.user_id)
    .bind(&actor.user_id)
    .bind(now)
    .bind(now)
    .bind(now)
    .bind(journal_id)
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
    .bind(journal_id)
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
    .bind(journal_id)
    .execute(&mut *c)
    .await?;
    if reversed.rows_affected() != 1 {
        return Err(unavailable());
    }
    Ok(reversal_id)
}

pub async fn prepare_asset_policy(
    c: &mut PgConnection,
    actor: &FinanceAssetPolicyCommandActor,
    facts: &FinanceAssetPolicyCommandFacts,
    command: &CommandKey,
    input: &AssetPolicyInput,
    now: i64,
) -> Result<PreparedAssetPolicyResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    let prepared = validate_policy_input(input).map_err(Error::from)?;
    let input_json = policy_input_json(&prepared);
    let id = format!("asset-policy-{}", command.as_str());
    if let Some(raw) = replay_stored(c, actor, command, PREPARE_OPERATION, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    require_tool(c, &actor.company_id).await?;
    let evidence = policy_evidence(c, actor, &prepared).await?;
    insert_edition_row(c, actor, &prepared, &evidence, &id, now).await?;
    let result = PreparedAssetPolicyResult {
        id: id.clone(),
        status: "draft".to_owned(),
        version: 1,
    };
    let hash = fingerprint(actor, PREPARE_OPERATION, &id, &input_json);
    commit_receipt(CommitReceiptParams {
        c,
        actor,
        operation: PREPARE_OPERATION,
        record_id: &id,
        version: 1,
        request_hash: &hash,
        command,
        now,
        result: &result,
    })
    .await
}

pub struct DecideAssetPolicyParams<'a> {
    pub c: &'a mut PgConnection,
    pub actor: &'a FinanceAssetPolicyCommandActor,
    pub facts: &'a FinanceAssetPolicyCommandFacts,
    pub command: &'a CommandKey,
    pub edition_id: &'a str,
    pub action: &'a str,
    pub input: &'a AssetPolicyDecisionInput,
    pub now: i64,
}

pub async fn decide_asset_policy(
    params: DecideAssetPolicyParams<'_>,
) -> Result<DecidedAssetPolicyResult, Error> {
    let DecideAssetPolicyParams {
        c,
        actor,
        facts,
        command,
        edition_id,
        action,
        input,
        now,
    } = params;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let (status, operation) = match action {
        "approve" => ("active", "finance.asset-policy.approve"),
        "reject" => ("rejected", "finance.asset-policy.reject"),
        _ => {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Review the depreciation decision.",
            ))
        }
    };
    authorize_decide(facts)?;
    let decision = validate_decision_input(input).map_err(Error::from)?;
    let input_json = decision_input_json(&decision);
    if let Some(raw) = replay_decide(c, actor, command, operation, edition_id, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let row = get_edition(c, actor, edition_id).await?;
    if row.status != "draft" || row.version != decision.expected_version {
        return Err(conflict(
            "ASSET_POLICY_CHANGED",
            "Refresh the policy draft before deciding.",
        ));
    }
    if same_person(actor, &row.prepared_by) {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "Another Finance approver must review depreciation policy.",
        ));
    }
    let evidence = if action == "approve" {
        let content = policy_terms(&row)?;
        Some(policy_evidence(c, actor, &content).await?)
    } else {
        None
    };
    if let Some(evidence) = &evidence {
        if evidence.hash != row.source_hash {
            return Err(conflict(
                "ASSET_POLICY_SOURCE_CHANGED",
                "Asset or book evidence changed. Reject and prepare again.",
            ));
        }
        if let Some(parent) = &evidence.parent {
            supersede_policy(c, &parent.id.clone(), now).await?;
        }
    }
    decide_policy_row(c, actor, status, decision.expected_version, edition_id, now).await?;
    let result = DecidedAssetPolicyResult {
        id: edition_id.to_owned(),
        status: status.to_owned(),
        version: decision.expected_version + 1,
    };
    let hash = fingerprint(actor, operation, edition_id, &input_json);
    commit_receipt(CommitReceiptParams {
        c,
        actor,
        operation,
        record_id: edition_id,
        version: decision.expected_version + 1,
        request_hash: &hash,
        command,
        now,
        result: &result,
    })
    .await
}

pub async fn prepare_asset_policy_run(
    c: &mut PgConnection,
    actor: &FinanceAssetPolicyCommandActor,
    facts: &FinanceAssetPolicyCommandFacts,
    command: &CommandKey,
    edition_id: &str,
    input: &AssetPolicyRunInput,
    now: i64,
) -> Result<PreparedAssetPolicyRunResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    let run = validate_run_input(input).map_err(Error::from)?;
    let run_id = format!("asset-policy-run-{}", command.as_str());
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
    let policy = get_edition(c, actor, edition_id).await?;
    let evidence = run_evidence(c, actor, &policy, &run).await?;
    // Draft journals are validated and discarded, exactly like
    // the TS ports (see module docs).
    let journals = build_journals(&evidence)?;
    for (index, prepared) in journals.iter().enumerate() {
        validate_journal(ValidateJournalParams {
            c,
            actor,
            chart_id: &prepared.chart_id,
            period_id: &run.period_id,
            entry_date: &run.entry_date,
            currency: &evidence.asset.currency,
            lines: &prepared.lines,
            subkey: &format!("{}:{index}", command.as_str()),
        })
        .await?;
    }
    insert_run_row(
        c,
        actor,
        &run_id,
        &evidence.asset.id.clone(),
        edition_id,
        &run,
        &evidence,
        now,
    )
    .await?;
    let result = PreparedAssetPolicyRunResult {
        id: run_id.clone(),
        status: "draft".to_owned(),
        version: 1,
        result: evidence.result.clone(),
    };
    let hash = fingerprint(actor, RUN_PREPARE_OPERATION, &run_id, &wrapper_json);
    commit_receipt(CommitReceiptParams {
        c,
        actor,
        operation: RUN_PREPARE_OPERATION,
        record_id: &run_id,
        version: 1,
        request_hash: &hash,
        command,
        now,
        result: &result,
    })
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn decide_asset_policy_run(
    c: &mut PgConnection,
    actor: &FinanceAssetPolicyCommandActor,
    facts: &FinanceAssetPolicyCommandFacts,
    command: &CommandKey,
    run_id: &str,
    action: &str,
    input: &AssetPolicyDecisionInput,
    now: i64,
) -> Result<DecidedAssetPolicyRunResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let (status, operation) = match action {
        "post" => ("posted", "finance.asset-policy-run.post"),
        "reject" => ("rejected", "finance.asset-policy-run.reject"),
        _ => {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Review the depreciation decision.",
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
            "ASSET_POLICY_RUN_CHANGED",
            "Refresh the depreciation draft before deciding.",
        ));
    }
    if same_person(actor, &run_row.prepared_by) {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "Another Finance approver must review depreciation.",
        ));
    }
    let policy = get_edition(c, actor, &run_row.policy_id).await?;
    let definition = run_terms(&run_row.input_json)?;
    let evidence = if action == "post" {
        Some(run_evidence(c, actor, &policy, &definition).await?)
    } else {
        None
    };
    let mut journal_ids: Vec<String> = Vec::new();
    if let Some(evidence) = &evidence {
        if evidence.hash != run_row.source_hash {
            return Err(conflict(
                "ASSET_POLICY_RUN_SOURCE_CHANGED",
                "Asset, policy or book evidence changed. Reject and prepare again.",
            ));
        }
        let journals = build_journals(evidence)?;
        let mut stored_refs: Vec<String> = Vec::new();
        for (index, prepared) in journals.iter().enumerate() {
            let journal_id = insert_journal(
                c,
                actor,
                prepared,
                &definition.period_id,
                &definition.entry_date,
                &evidence.asset.currency,
                run_id,
                &definition.reason,
                &format!("{}:{index}", command.as_str()),
                now,
            )
            .await?;
            stored_refs.push(format!(
                "{{\"id\":{},\"sourceType\":{}}}",
                json_string(&journal_id),
                json_string(&prepared.source_type),
            ));
            journal_ids.push(journal_id);
        }
        let primary_accumulated = evidence
            .result
            .books
            .iter()
            .find(|book| book.chart_id == evidence.asset.chart_id)
            .map(|book| book.accumulated.clone())
            .ok_or_else(unavailable)?;
        update_asset_carrying(
            c,
            minor_of(&units_of(&primary_accumulated)?)?,
            &evidence.asset.id.clone(),
            now,
        )
        .await?;
        bump_policy(c, &policy.id.clone(), now).await?;
        let payload_books = format!(
            "[{}]",
            evidence
                .result
                .books
                .iter()
                .map(run_book_json)
                .collect::<Vec<_>>()
                .join(",")
        );
        let journal_ids_json = format!(
            "[{}]",
            journal_ids
                .iter()
                .map(|id| json_string(id))
                .collect::<Vec<_>>()
                .join(",")
        );
        let payload = format!(
            "{{\"policyId\":{},\"runId\":{},\"ordinal\":{},\"units\":{},\"books\":{},\"journalIds\":{}}}",
            json_string(&policy.id),
            json_string(run_id),
            evidence.result.ordinal,
            evidence.result.units,
            payload_books,
            journal_ids_json,
        );
        insert_asset_event(
            c,
            actor,
            &format!("asset-event-{}", command.as_str()),
            &evidence.asset.id.clone(),
            evidence.asset.version + 1,
            command,
            &payload,
            now,
        )
        .await?;
        let stored_journals_json = format!("[{}]", stored_refs.join(","));
        decide_run_row(
            c,
            actor,
            status,
            decision.expected_version,
            &stored_journals_json,
            run_id,
            now,
        )
        .await?;
    } else {
        decide_run_row(
            c,
            actor,
            status,
            decision.expected_version,
            "[]",
            run_id,
            now,
        )
        .await?;
    }
    let result = DecidedAssetPolicyRunResult {
        id: run_id.to_owned(),
        status: status.to_owned(),
        version: decision.expected_version + 1,
        journal_ids,
    };
    let hash = fingerprint(actor, operation, run_id, &input_json);
    commit_receipt(CommitReceiptParams {
        c,
        actor,
        operation,
        record_id: run_id,
        version: decision.expected_version + 1,
        request_hash: &hash,
        command,
        now,
        result: &result,
    })
    .await
}

#[derive(Clone, Debug, Deserialize)]
struct OwnedJournalRef {
    id: String,
    #[serde(rename = "sourceType")]
    source_type: String,
}

pub async fn reverse_asset_policy_run(
    c: &mut PgConnection,
    actor: &FinanceAssetPolicyCommandActor,
    facts: &FinanceAssetPolicyCommandFacts,
    command: &CommandKey,
    run_id: &str,
    input: &AssetPolicyReversalInput,
    now: i64,
) -> Result<ReversedAssetPolicyRunResult, Error> {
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
    let policy = get_edition(c, actor, &run_row.policy_id).await?;
    let asset = get_asset(c, actor, &run_row.asset_id).await?;
    if run_row.status != "posted"
        || run_row.version != reversal.expected_version
        || policy.status != "active"
    {
        return Err(conflict(
            "ASSET_POLICY_RUN_CHANGED",
            "Reverse the latest depreciation in the current policy edition.",
        ));
    }
    if same_person(actor, &run_row.prepared_by) {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "An independent Finance approver must reverse depreciation.",
        ));
    }
    let later_sql = plan_sql(RD_ASSET_POLICY_LEGACY, 2).await?;
    let later = sqlx::query(sqlx::AssertSqlSafe(later_sql))
        .bind(&asset.id)
        .bind(run_row.ordinal)
        .fetch_optional(&mut *c)
        .await?;
    let pending_sql = plan_sql(RD_ASSET_POLICY_EDITION_PENDING, 1).await?;
    let pending_policy = read_exists(c, pending_sql, vec![&asset.id]).await?;
    if later.is_some() || pending_policy {
        return Err(conflict(
            "ASSET_POLICY_LATER_WORK",
            "Decide policy drafts and reverse later depreciation first.",
        ));
    }
    let owned: Vec<OwnedJournalRef> =
        serde_json::from_str(&run_row.journal_ids_json).map_err(|_| unavailable())?;
    let mut reversal_ids: Vec<String> = Vec::new();
    for (index, reference) in owned.iter().enumerate() {
        let reversal_id = reverse_one_journal(
            c,
            actor,
            &reference.id,
            &reference.source_type,
            run_id,
            &reversal,
            &format!("{}:{index}", command.as_str()),
            now,
        )
        .await?;
        reversal_ids.push(reversal_id);
    }
    let result = run_result_terms(&run_row.result_json)?;
    let primary = result
        .books
        .iter()
        .find(|book| book.chart_id == asset.chart_id)
        .ok_or_else(unavailable)?;
    let shrink = sqlx::query(
        "UPDATE finance_assets SET accumulated_depreciation_minor=accumulated_depreciation_minor-$1,version=version+1,updated_at=$2 WHERE id=$3",
    )
    .bind(minor_of(&units_of(&primary.amount)?)?)
    .bind(now)
    .bind(&asset.id)
    .execute(&mut *c)
    .await?;
    expect_one(shrink).await?;
    bump_policy(c, &policy.id.clone(), now).await?;
    let reversal_ids_json = format!(
        "[{}]",
        reversal_ids
            .iter()
            .map(|id| json_string(id))
            .collect::<Vec<_>>()
            .join(",")
    );
    let reversed_run = sqlx::query(
        "UPDATE finance_asset_policy_runs SET status='reversed',reversal_ids_json=$1,reversal_entry_date=$2,version=version+1,updated_at=$3 WHERE id=$4",
    )
    .bind(&reversal_ids_json)
    .bind(&reversal.entry_date)
    .bind(now)
    .bind(run_id)
    .execute(&mut *c)
    .await?;
    expect_one(reversed_run).await?;
    let result = ReversedAssetPolicyRunResult {
        id: run_id.to_owned(),
        status: "reversed".to_owned(),
        version: reversal.expected_version + 1,
        reversal_journal_ids: reversal_ids,
    };
    let hash = fingerprint(actor, REVERSE_OPERATION, run_id, &input_json);
    commit_receipt(CommitReceiptParams {
        c,
        actor,
        operation: REVERSE_OPERATION,
        record_id: run_id,
        version: reversal.expected_version + 1,
        request_hash: &hash,
        command,
        now,
        result: &result,
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> FinanceAssetPolicyCommandActor {
        FinanceAssetPolicyCommandActor {
            user_id: "reviewer".to_owned(),
            assignment_id: "assignment".to_owned(),
            role: "finance_approver".to_owned(),
            authority: None,
            iam: None,
            company_id: "company".to_owned(),
            branch_id: None,
            department_id: None,
            person_user_ids: vec!["preparer-linked".to_owned()],
        }
    }

    fn facts(
        has_write_permission: bool,
        has_approve_permission: bool,
    ) -> FinanceAssetPolicyCommandFacts {
        FinanceAssetPolicyCommandFacts {
            has_write_permission,
            has_approve_permission,
            purchased: true,
            enforcement_disabled: false,
        }
    }

    fn policy_input() -> AssetPolicyInput {
        serde_json::from_str(
            r#"{"assetId":"asset","expectedVersion":2,"books":[{"chartId":"primary","policy":{"method":"straight_line"}}],"reason":"Reviewed depreciation for the recognized asset"}"#,
        )
        .unwrap()
    }

    #[test]
    fn validate_mirrors_policy_schema() {
        let prepared = validate_policy_input(&policy_input()).unwrap();
        assert_eq!(prepared.asset_id, "asset");
        assert_eq!(prepared.books.len(), 1);
        let mut bad = policy_input();
        bad.books = Vec::new();
        assert!(validate_policy_input(&bad).is_err());
        let mut bad = policy_input();
        bad.books[0].policy = DepreciationPolicy::DecliningBalance { annual_rate_bps: 0 };
        assert!(validate_policy_input(&bad).is_err());
        let mut bad = policy_input();
        bad.books[0].policy = DepreciationPolicy::UnitsOfProduction { total_units: 0 };
        assert!(validate_policy_input(&bad).is_err());
        let mut bad = policy_input();
        bad.reason = "no".to_owned();
        assert!(validate_policy_input(&bad).is_err());
        let mut bad = policy_input();
        bad.effective_date = Some("2026-02-29".to_owned());
        assert!(validate_policy_input(&bad).is_err());
        let mut bad = policy_input();
        bad.expected_version = 0;
        assert!(validate_policy_input(&bad).is_err());
    }

    #[test]
    fn validate_mirrors_decision_run_and_reversal_schemas() {
        let decision = AssetPolicyDecisionInput {
            expected_version: 1,
            reason: "  Independent depreciation review  ".to_owned(),
        };
        assert_eq!(
            validate_decision_input(&decision).unwrap().reason,
            "Independent depreciation review"
        );
        // `units` absent defaults to 0, exactly like the schema.
        let run: AssetPolicyRunInput = serde_json::from_str(
            r#"{"expectedVersion":2,"periodId":"period","entryDate":"2026-09-30","reason":"Review retained monthly depreciation evidence"}"#,
        )
        .unwrap();
        assert_eq!(validate_run_input(&run).unwrap().units, 0);
        let mut bad_month = run.clone();
        bad_month.depreciation_month = Some("2026-13".to_owned());
        assert!(validate_run_input(&bad_month).is_err());
        let mut negative = run.clone();
        negative.units = -1;
        assert!(validate_run_input(&negative).is_err());
        let reversal = AssetPolicyReversalInput {
            expected_version: 1,
            reason: "Reverse the posted depreciation.".to_owned(),
            period_id: "period".to_owned(),
            entry_date: "2026-09-30".to_owned(),
        };
        assert!(validate_reversal_input(&reversal).is_ok());
        let mut bad_reversal = reversal.clone();
        bad_reversal.entry_date = "2026-9-30".to_owned();
        assert!(validate_reversal_input(&bad_reversal).is_err());
    }

    #[test]
    fn policy_input_json_pins_schema_key_order() {
        let prepared = validate_policy_input(&policy_input()).unwrap();
        assert_eq!(
            policy_input_json(&prepared),
            r#"{"assetId":"asset","expectedVersion":2,"books":[{"chartId":"primary","policy":{"method":"straight_line"}}],"dimensions":{},"reason":"Reviewed depreciation for the recognized asset"}"#
        );
    }

    #[test]
    fn run_result_json_pins_retained_shape() {
        // TS unit vector: cost 1200.01 over 3 months, straight
        // line first run of 400.00 (integer minor truncation).
        let result = AssetPolicyRunResult {
            ordinal: 1,
            units: 0,
            books: vec![AssetPolicyRunBookResult {
                chart_id: "primary".to_owned(),
                amount: "400.00".to_owned(),
                accumulated: "400.00".to_owned(),
                units: 0,
            }],
        };
        assert_eq!(
            run_result_json(&result),
            r#"{"ordinal":1,"units":0,"books":[{"chartId":"primary","amount":"400.00","accumulated":"400.00","units":0}]}"#
        );
        assert_eq!(month_date("2026-01-31", 1).unwrap(), "2026-02-28");
        assert_eq!(month_index("2026-09-30"), Some(2026 * 12 + 9));
    }

    #[test]
    fn authorize_checks_purchase_before_permission() {
        let denied = FinanceAssetPolicyCommandFacts {
            has_write_permission: false,
            has_approve_permission: false,
            purchased: false,
            enforcement_disabled: false,
        };
        match authorize_write(&denied) {
            Err(PgTransactionError::Business(error)) => {
                assert_eq!(error.code, "PACKAGE_REQUIRED");
            }
            _ => panic!("unexpected outcome"),
        }
        match authorize_write(&facts(false, false)) {
            Err(PgTransactionError::Business(error)) => {
                assert_eq!(error.code, "PERMISSION_REQUIRED");
            }
            _ => panic!("unexpected outcome"),
        }
        assert!(authorize_decide(&facts(false, true)).is_ok());
    }

    #[test]
    fn same_person_covers_linked_person_ids() {
        assert!(same_person(&actor(), "reviewer"));
        assert!(same_person(&actor(), "preparer-linked"));
        assert!(!same_person(&actor(), "preparer"));
    }
}

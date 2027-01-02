//! Native Finance business-contract commands (contract
//! prepare/decide, billing prepare).
//!
//! Owner successors of the retained TS chain
//! `application/business-contracts.ts` (`prepareBusinessContract` /
//! `decideBusinessContract` / `prepareBusinessBilling` over
//! `adapters/finance-business-contracts.ts`) for
//! `POST .../finance/business-contracts` (201),
//! `POST .../finance/business-contracts/{id}/approve|reject|cancel`
//! (200) and `POST .../finance/business-contracts/{id}/bill` (201).
//! The reads execute the registered plans
//! `finance_rd_contract_point`, `finance_rd_contract_chart_point`,
//! `finance_rd_contract_secondary_rule`,
//! `finance_rd_contract_configuration_accounts`,
//! `finance_rd_contract_customer`, `finance_rd_contract_dimensions`,
//! `finance_rd_contract_dimension_value`,
//! `finance_rd_contract_tax_code`, `finance_rd_contract_billed_window`,
//! `finance_rd_contract_billing_exists`,
//! `finance_rd_invoice_accounts_ids`,
//! `finance_rd_invoice_line_accounts`,
//! `finance_rd_invoice_line_party` and
//! `finance_rd_company_tool_enabled` (`native_finance_read_sql.rs`)
//! verbatim on the caller's serializable unit. Billing math is a
//! faithful port of `contractBillingCalculation`
//! (`domain/finance-contract-policy.ts`) over the landed money
//! helpers (`crate::domain::money`).
//!
//! Write shape: the TS commits bind `JSON.stringify(input)` /
//! `JSON.stringify(result)` as single values of the admitted
//! `prepare_contract` / `prepare_bill` kinds; those values pass
//! the owner-write validator's 8 KiB per-value bound
//! (`MAX_VALUE_BYTES`), which a large contract or recognition
//! result exceeds, so every write (contract insert, supersede,
//! decision, the billing invoice draft with its line version and
//! money snapshot, the billing-run insert) executes here with
//! typed binds on the caller's unit using the exact admitted
//! statement SQL (`prepare_contract`, `supersede_contract`,
//! `decide_contract`, `prepare_bill`, `finance_stmt_17`,
//! `finance_stmt_18`), and each workflow receipt envelope is
//! committed through the admitted `finance_command_receipt` kind
//! with the retained TS `nativeFinanceCommit` values
//! `[operation, recordId, version, userId, now, command, receipt, key]`.
//! The billing invoice is the TS `createFinanceInvoice` draft
//! subset the billing port calls (`finance.invoice.create`,
//! whole-document line revision, no AI draft, no edit): invoice
//! row, line-mode update, one whole-document line version and
//! the `draft:v1` money snapshot, committed before the billing
//! run on the same unit, exactly like the TS ports. Record and
//! invoice ids are the TS key-derived ids
//! (`business-contract-{key}`, `business-bill-{key}`,
//! `invoice-{key}-invoice`). Replay reads `command_receipts`
//! first: the contract prepare recomputes the retained
//! fingerprint (SHA-256 of the canonical actor/operation/record/
//! input JSON, in the TS key order) with the stored record id,
//! the decide and the billing prepare bind the target input, so
//! a key replayed across the TS/Rust cutover returns the stored
//! result and a mismatched key fails 409
//! `IDEMPOTENCY_CONFLICT`. Composition owns the session, the
//! `finance.write`/`finance.approve` permissions, the
//! `finance.advanced` purchase decisions (contract prepare
//! new-work, decide and billing settle-existing) and the
//! serializable unit (see
//! [`FinanceBusinessContractCommandFacts`]); this module
//! rechecks the decided facts, the company tool gate and the
//! retained guard conditions through its row reads, and never
//! mints authority. The revision (`BusinessBillRevision`),
//! correction and recognition arms of the same TS application
//! stay TS-owned (Batch C5c and later); this module ports only
//! the three C5b operations above.
use super::company_money_read::company_currency_scales;
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::money_snapshot::money_snapshot_scale;
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use crate::domain::money::{decimal_to_units, js_trim, units_to_decimal};
use erpx_platform_runtime_server::public::postgres::{
    PersistenceError, PgTransactionError,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use num_bigint::BigInt;
use num_traits::{Signed, ToPrimitive, Zero};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};

type Error = PgTransactionError<BusinessError>;

const RECEIPT_KIND: &str = "finance_command_receipt";
const MAX_SAFE: i64 = 9_007_199_254_740_991;

/// Organization-id actor for the owner fingerprint and the
/// independent-approver rule. Carries no session proof.
#[derive(Clone, Debug)]
pub struct FinanceBusinessContractCommandActor {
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
/// decision (`withFinancePurchasedCommand` in TS) for the
/// command purpose. When package enforcement is disabled the
/// purchase fact is ignored, exactly like the TS boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinanceBusinessContractCommandFacts {
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// Contract prepare wire input (`businessContractSchema`). The
/// tier `upTo` key is present-but-nullable in TS; a missing key
/// also reads as `None` here (transport leniency, probed).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BusinessContractInput {
    pub chart_id: String,
    pub party_id: String,
    pub number: String,
    pub name: String,
    pub currency: String,
    pub start_date: String,
    pub end_date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_optional_safe_u64"
    )]
    pub expected_version: Option<u64>,
    pub reason: String,
    pub cycle: String,
    pub pricing: BusinessPricingInput,
    pub receivable_account_id: String,
    pub deferred_account_id: String,
    #[serde(default, deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_i64")]
    pub tax_bps: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tax_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tax_account_id: Option<String>,
    #[serde(default)]
    pub dimensions: BTreeMap<String, String>,
    pub obligations: Vec<BusinessObligationInput>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BusinessPricingInput {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tiers: Option<Vec<BusinessTierInput>>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BusinessTierInput {
    #[serde(default, deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_optional_safe_u64")]
    pub up_to: Option<u64>,
    pub unit_price: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BusinessObligationInput {
    pub key: String,
    pub name: String,
    pub standalone_price: String,
    pub revenue_account_id: String,
    pub mode: String,
    #[serde(default)]
    pub milestones: Vec<BusinessMilestoneInput>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BusinessMilestoneInput {
    pub date: String,
    #[serde(deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_u64")]
    pub weight: u64,
}

/// Decision wire input (`businessDecisionSchema`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BusinessContractDecisionInput {
    #[serde(deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_u64")]
    pub expected_version: u64,
    pub reason: String,
}

/// Billing wire input (`businessBillingSchema`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BusinessBillingInput {
    #[serde(deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_u64")]
    pub expected_version: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month: Option<String>,
    pub invoice_date: String,
    pub due_date: String,
    #[serde(default, deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_u64")]
    pub usage_units: u64,
    #[serde(default)]
    pub usage_evidence: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreparedBusinessContract {
    pub chart_id: String,
    pub party_id: String,
    pub number: String,
    pub name: String,
    pub currency: String,
    pub start_date: String,
    pub end_date: String,
    pub parent_id: Option<String>,
    pub expected_version: Option<i64>,
    pub reason: String,
    pub cycle: String,
    pub pricing_kind: String,
    pub flat_amount: Option<String>,
    pub tiers: Vec<PreparedBusinessTier>,
    pub receivable_account_id: String,
    pub deferred_account_id: String,
    pub tax_bps: i64,
    pub tax_code: Option<String>,
    pub tax_account_id: Option<String>,
    pub dimensions: BTreeMap<String, String>,
    pub obligations: Vec<PreparedBusinessObligation>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreparedBusinessTier {
    pub up_to: Option<i64>,
    pub unit_price: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreparedBusinessObligation {
    pub key: String,
    pub name: String,
    pub standalone_price: String,
    pub revenue_account_id: String,
    pub mode: String,
    pub milestones: Vec<PreparedBusinessMilestone>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreparedBusinessMilestone {
    pub date: String,
    pub weight: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedBusinessDecision {
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreparedBusinessBilling {
    pub expected_version: i64,
    pub month: Option<String>,
    pub invoice_date: String,
    pub due_date: String,
    pub usage_units: i64,
    pub usage_evidence: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedBusinessContractResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub edition: i64,
    pub source_hash: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecidedBusinessContractResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedBusinessBillingResult {
    pub id: String,
    pub invoice_id: Option<String>,
    pub source_hash: String,
    pub result: BillingCalculationResult,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BillingCalculationResult {
    pub service_from: String,
    pub service_to: String,
    pub billing_key: String,
    pub subtotal: String,
    pub tax: String,
    pub total: String,
    pub allocations: Vec<BillingAllocationResult>,
    pub items: Vec<RecognitionItemResult>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BillingAllocationResult {
    pub key: String,
    pub amount: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecognitionItemResult {
    pub key: String,
    pub obligation_key: String,
    pub name: String,
    pub date: String,
    pub account_id: String,
    pub amount: String,
}

struct ContractRow {
    id: String,
    root_id: String,
    parent_id: Option<String>,
    number: String,
    party_id: String,
    chart_id: String,
    edition: i64,
    version: i64,
    status: String,
    content_json: String,
    source_hash: String,
    prepared_by: String,
}

struct ConfigurationEvidence {
    chart_id: String,
    chart_base_currency: String,
    chart_status: String,
    accounts: Vec<ConfigurationAccount>,
    party_version: i64,
    tax_code: Option<ConfigurationTaxCode>,
    dimensions: BTreeMap<String, String>,
}

struct ConfigurationAccount {
    id: String,
    category: String,
    control_kind: String,
    currency: Option<String>,
}

struct ConfigurationTaxCode {
    id: String,
    code: String,
    rate_micros: i64,
    effective_from: String,
    effective_to: Option<String>,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_BUSINESS_CONTRACT_COMMAND_UNAVAILABLE",
        "The business contract command is unavailable.",
    )
    .into()
}

fn invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::invalid(code, message).into()
}

fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

fn rule(status: u16, code: &'static str, message: &'static str) -> Error {
    let kind = match status {
        404 => FailureKind::NotFound,
        409 => FailureKind::Conflict,
        422 => FailureKind::InvalidInput,
        _ => FailureKind::Unavailable,
    };
    BusinessError::new(kind, code, message).into()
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

fn tool_disabled() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "FINANCE_TOOL_DISABLED",
        "Enable this Company tool in Finance setup before preparing new work.",
    )
    .into()
}

fn idempotency_conflict() -> Error {
    conflict(
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

fn contract_not_found() -> Error {
    rule(404, "CONTRACT_NOT_FOUND", "Business contract not found.")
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

/// Snapshot lock for the tables the three commands read and
/// write, mirroring the workspace lock plus the command-only
/// sources (dimensions, tax codes, invoice lines, snapshots,
/// decision evidence). Shared mode matches the sibling owner
/// commands; the serializable unit retires the TS guard races.
pub async fn lock_finance_business_contract_command_sources(
    c: &mut PgConnection,
) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_business_contracts,finance_business_billing_runs,finance_invoices,finance_invoice_line_versions,money_transaction_snapshots,finance_accounts,finance_parties,finance_charts,finance_book_rules,finance_dimension_definitions,finance_dimension_values,finance_tax_codes,finance_company_tools,decision_evidence IN SHARE MODE",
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

/// Days from the civil epoch (Howard Hinnant's algorithm), for
/// the TS day counts `(Date.parse(b) - Date.parse(a)) / 86400000`.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (i64::from(month) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(day_number: i64) -> (i64, u32, u32) {
    let shifted = day_number + 719_468;
    let era = if shifted >= 0 { shifted } else { shifted - 146_096 } / 146_097;
    let doe = shifted - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

fn date_days(value: &str) -> Option<i64> {
    let year: i64 = value.get(0..4)?.parse().ok()?;
    let month: u32 = value.get(5..7)?.parse().ok()?;
    let day: u32 = value.get(8..10)?.parse().ok()?;
    Some(days_from_civil(year, month, day))
}

fn iso(day_number: i64) -> String {
    let (year, month, day) = civil_from_days(day_number);
    format!("{year:04}-{month:02}-{day:02}")
}

fn validation_failed() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Review the business contract details.",
    )
}

fn trimmed_in_range(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = js_trim(value);
    (min..=max)
        .contains(&utf16_len(trimmed))
        .then(|| trimmed.to_owned())
}

/// TS `money` schema: digits with at most two fraction digits.
fn money_units(value: &str) -> Option<BigInt> {
    let trimmed = js_trim(value);
    let (whole, fraction) = trimmed.split_once('.').unwrap_or((trimmed, ""));
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || trimmed.contains('.') && (fraction.is_empty() || fraction.chars().count() > 2)
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    decimal_to_units(trimmed, 2).ok()
}

/// Mirror `businessContractSchema` plus its `superRefine`:
/// trimmed number/name/reason, length-3 currency verbatim (no
/// uppercase transform at this layer), calendar dates, term
/// order, amendment-version and VAT-mapping requirements,
/// unique positive obligations, pricing rules and milestone
/// rules. Ids are length-checked verbatim (Zod `min(1)` does
/// not trim them).
pub fn validate_contract_input(
    input: &BusinessContractInput,
) -> Result<PreparedBusinessContract, BusinessError> {
    let fail = validation_failed;
    if utf16_len(&input.chart_id) < 1
        || utf16_len(&input.party_id) < 1
        || utf16_len(&input.currency) != 3
        || !valid_date(&input.start_date)
        || !valid_date(&input.end_date)
        || input.end_date.as_str() < input.start_date.as_str()
        || utf16_len(&input.receivable_account_id) < 1
        || utf16_len(&input.deferred_account_id) < 1
        || !matches!(input.cycle.as_str(), "once" | "monthly" | "usage")
        || !(input.tax_bps == 0 || input.tax_bps == 700)
    {
        return Err(fail());
    }
    let number = trimmed_in_range(&input.number, 1, 80).ok_or_else(fail)?;
    let name = trimmed_in_range(&input.name, 1, 160).ok_or_else(fail)?;
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(fail)?;
    if let Some(parent_id) = &input.parent_id
        && (utf16_len(parent_id) < 1 || input.expected_version.is_none()) {
            return Err(fail());
        }
    let expected_version = match input.expected_version {
        Some(0) => return Err(fail()),
        Some(version) => Some(i64::try_from(version).map_err(|_| fail())?),
        None => None,
    };
    if input.tax_bps != 0
        && (input.tax_account_id.is_none() || input.tax_code.is_none())
    {
        return Err(fail());
    }
    if let Some(tax_code) = &input.tax_code
        && utf16_len(tax_code) > 64 {
            return Err(fail());
        }
    if let Some(tax_account_id) = &input.tax_account_id
        && utf16_len(tax_account_id) < 1 {
            return Err(fail());
        }
    for (key, value) in &input.dimensions {
        if utf16_len(key) > 80 || utf16_len(value) > 160 {
            return Err(fail());
        }
    }
    let (pricing_kind, flat_amount, tiers) = match input.pricing.kind.as_str() {
        "flat" => {
            let amount = input.pricing.amount.as_deref().ok_or_else(fail)?;
            match money_units(amount) {
                Some(units) if units > BigInt::default() => {
                    ("flat".to_owned(), Some(amount.to_owned()), Vec::new())
                }
                _ => return Err(fail()),
            }
        }
        "tier" => {
            let tiers = input.pricing.tiers.as_ref().ok_or_else(fail)?;
            if tiers.is_empty() || tiers.len() > 50 {
                return Err(fail());
            }
            let mut prepared = Vec::with_capacity(tiers.len());
            for tier in tiers {
                if money_units(&tier.unit_price).is_none()
                    || matches!(tier.up_to, Some(0))
                {
                    return Err(fail());
                }
                prepared.push(PreparedBusinessTier {
                    up_to: tier
                        .up_to
                        .map(|value| i64::try_from(value).map_err(|_| fail()))
                        .transpose()?,
                    unit_price: tier.unit_price.clone(),
                });
            }
            if prepared.last().and_then(|tier| tier.up_to).is_some()
                || prepared.iter().enumerate().any(|(index, tier)| {
                    index + 1 < prepared.len()
                        && (tier.up_to.is_none()
                            || (index > 0
                                && tier.up_to.unwrap_or(0)
                                    <= prepared[index - 1].up_to.unwrap_or(0)))
                })
                || input.cycle != "usage"
            {
                return Err(fail());
            }
            ("tier".to_owned(), None, prepared)
        }
        _ => return Err(fail()),
    };
    if input.obligations.is_empty() || input.obligations.len() > 50 {
        return Err(fail());
    }
    let mut keys = BTreeSet::new();
    let mut obligations = Vec::with_capacity(input.obligations.len());
    for obligation in &input.obligations {
        let key_ok = !obligation.key.is_empty()
            && obligation.key.chars().count() <= 40
            && obligation
                .key
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
        let name = trimmed_in_range(&obligation.name, 1, 160).ok_or_else(fail)?;
        if !key_ok
            || !keys.insert(obligation.key.clone())
            || utf16_len(&obligation.revenue_account_id) < 1
            || !matches!(obligation.mode.as_str(), "point" | "monthly" | "milestone")
            || obligation.milestones.len() > 120
        {
            return Err(fail());
        }
        match money_units(&obligation.standalone_price) {
            Some(units) if units > BigInt::default() => {}
            _ => return Err(fail()),
        }
        let mut milestones = Vec::with_capacity(obligation.milestones.len());
        let mut milestone_dates = BTreeSet::new();
        for milestone in &obligation.milestones {
            if !valid_date(&milestone.date)
                || !(1..=1_000_000).contains(&milestone.weight)
                || !milestone_dates.insert(milestone.date.clone())
            {
                return Err(fail());
            }
            milestones.push(PreparedBusinessMilestone {
                date: milestone.date.clone(),
                weight: i64::try_from(milestone.weight).map_err(|_| fail())?,
            });
        }
        if obligation.mode == "milestone" {
            if milestones.is_empty()
                || milestones.iter().any(|milestone| {
                    milestone.date.as_str() < input.start_date.as_str()
                        || milestone.date.as_str() > input.end_date.as_str()
                })
            {
                return Err(fail());
            }
        } else if !milestones.is_empty() {
            return Err(fail());
        }
        obligations.push(PreparedBusinessObligation {
            key: obligation.key.clone(),
            name,
            standalone_price: obligation.standalone_price.clone(),
            revenue_account_id: obligation.revenue_account_id.clone(),
            mode: obligation.mode.clone(),
            milestones,
        });
    }
    Ok(PreparedBusinessContract {
        chart_id: input.chart_id.clone(),
        party_id: input.party_id.clone(),
        number,
        name,
        currency: input.currency.clone(),
        start_date: input.start_date.clone(),
        end_date: input.end_date.clone(),
        parent_id: input.parent_id.clone(),
        expected_version,
        reason,
        cycle: input.cycle.clone(),
        pricing_kind,
        flat_amount,
        tiers,
        receivable_account_id: input.receivable_account_id.clone(),
        deferred_account_id: input.deferred_account_id.clone(),
        tax_bps: input.tax_bps,
        tax_code: input.tax_code.clone(),
        tax_account_id: input.tax_account_id.clone(),
        dimensions: input.dimensions.clone(),
        obligations,
    })
}

/// Mirror `businessDecisionSchema`.
pub fn validate_decision_input(
    input: &BusinessContractDecisionInput,
) -> Result<PreparedBusinessDecision, BusinessError> {
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(|| {
        BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the business contract decision.",
        )
    })?;
    let expected_version = i64::try_from(input.expected_version)
        .ok()
        .filter(|version| *version >= 1)
        .ok_or_else(|| {
            BusinessError::invalid(
                "VALIDATION_FAILED",
                "Review the business contract decision.",
            )
        })?;
    Ok(PreparedBusinessDecision {
        expected_version,
        reason,
    })
}

fn valid_month(value: &str) -> bool {
    value.chars().count() == 7
        && value.as_bytes().get(4) == Some(&b'-')
        && value.get(0..4).is_some_and(|year| {
            year.bytes().all(|byte| byte.is_ascii_digit())
        })
        && matches!(value.get(5..7), Some("01"|"02"|"03"|"04"|"05"|"06"|"07"|"08"|"09"|"10"|"11"|"12"))
}

/// Mirror `businessBillingSchema`. `usageEvidence` is trimmed
/// by the schema (max 2000 after trim via `trim().max(2000)` is
/// impossible in Zod chain order `trim().max(2000)`, so the
/// trimmed value is measured).
pub fn validate_billing_input(
    input: &BusinessBillingInput,
) -> Result<PreparedBusinessBilling, BusinessError> {
    let fail = || {
        BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the billing details.",
        )
    };
    if let Some(month) = &input.month
        && !valid_month(month) {
            return Err(fail());
        }
    if !valid_date(&input.invoice_date)
        || !valid_date(&input.due_date)
        || input.usage_units > 1_000_000_000
    {
        return Err(fail());
    }
    let usage_evidence = js_trim(&input.usage_evidence).to_owned();
    if utf16_len(&usage_evidence) > 2000 {
        return Err(fail());
    }
    Ok(PreparedBusinessBilling {
        expected_version: i64::try_from(input.expected_version)
            .ok()
            .filter(|version| *version >= 1)
            .ok_or_else(fail)?,
        month: input.month.clone(),
        invoice_date: input.invoice_date.clone(),
        due_date: input.due_date.clone(),
        usage_units: i64::try_from(input.usage_units).map_err(|_| fail())?,
        usage_evidence,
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
        out.push_str(&format!("{}:{}", json_string(key), json_string(value)));
    }
    out.push('}');
    out
}

fn contract_input_json(contract: &PreparedBusinessContract) -> String {
    let pricing = if contract.pricing_kind == "flat" {
        format!(
            "{{\"kind\":\"flat\",\"amount\":{}}}",
            json_string(contract.flat_amount.as_deref().unwrap_or_default())
        )
    } else {
        let mut tiers = String::from("[");
        for (index, tier) in contract.tiers.iter().enumerate() {
            if index > 0 {
                tiers.push(',');
            }
            let up_to = tier
                .up_to
                .map_or_else(|| "null".to_owned(), |value| value.to_string());
            tiers.push_str(&format!(
                "{{\"upTo\":{},\"unitPrice\":{}}}",
                up_to,
                json_string(&tier.unit_price)
            ));
        }
        tiers.push(']');
        format!("{{\"kind\":\"tier\",\"tiers\":{tiers}}}")
    };
    let parent = contract
        .parent_id
        .as_ref()
        .map_or_else(String::new, |value| {
            format!(",\"parentId\":{}", json_string(value))
        });
    let expected = contract.expected_version.map_or_else(String::new, |value| {
        format!(",\"expectedVersion\":{value}")
    });
    let tax_code = contract
        .tax_code
        .as_ref()
        .map_or_else(String::new, |value| {
            format!(",\"taxCode\":{}", json_string(value))
        });
    let tax_account = contract
        .tax_account_id
        .as_ref()
        .map_or_else(String::new, |value| {
            format!(",\"taxAccountId\":{}", json_string(value))
        });
    let mut obligations = String::from("[");
    for (index, obligation) in contract.obligations.iter().enumerate() {
        if index > 0 {
            obligations.push(',');
        }
        let mut milestones = String::from("[");
        for (milestone_index, milestone) in obligation.milestones.iter().enumerate() {
            if milestone_index > 0 {
                milestones.push(',');
            }
            milestones.push_str(&format!(
                "{{\"date\":{},\"weight\":{}}}",
                json_string(&milestone.date),
                milestone.weight
            ));
        }
        milestones.push(']');
        obligations.push_str(&format!(
            "{{\"key\":{},\"name\":{},\"standalonePrice\":{},\"revenueAccountId\":{},\"mode\":{},\"milestones\":{}}}",
            json_string(&obligation.key),
            json_string(&obligation.name),
            json_string(&obligation.standalone_price),
            json_string(&obligation.revenue_account_id),
            json_string(&obligation.mode),
            milestones,
        ));
    }
    obligations.push(']');
    format!(
        "{{\"chartId\":{},\"partyId\":{},\"number\":{},\"name\":{},\"currency\":{},\"startDate\":{},\"endDate\":{}{}{},\"reason\":{},\"cycle\":{},\"pricing\":{},\"receivableAccountId\":{},\"deferredAccountId\":{},\"taxBps\":{}{}{},\"dimensions\":{},\"obligations\":{}}}",
        json_string(&contract.chart_id),
        json_string(&contract.party_id),
        json_string(&contract.number),
        json_string(&contract.name),
        json_string(&contract.currency),
        json_string(&contract.start_date),
        json_string(&contract.end_date),
        parent,
        expected,
        json_string(&contract.reason),
        json_string(&contract.cycle),
        pricing,
        json_string(&contract.receivable_account_id),
        json_string(&contract.deferred_account_id),
        contract.tax_bps,
        tax_code,
        tax_account,
        dimensions_json(&contract.dimensions),
        obligations,
    )
}

fn decision_input_json(decision: &PreparedBusinessDecision) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{}}}",
        decision.expected_version,
        json_string(&decision.reason)
    )
}

fn billing_input_json(billing: &PreparedBusinessBilling) -> String {
    let month = billing
        .month
        .as_ref()
        .map_or_else(String::new, |value| {
            format!(",\"month\":{}", json_string(value))
        });
    format!(
        "{{\"expectedVersion\":{}{},\"invoiceDate\":{},\"dueDate\":{},\"usageUnits\":{},\"usageEvidence\":{}}}",
        billing.expected_version,
        month,
        json_string(&billing.invoice_date),
        json_string(&billing.due_date),
        billing.usage_units,
        json_string(&billing.usage_evidence),
    )
}

fn billing_request_json(contract_id: &str, billing: &PreparedBusinessBilling) -> String {
    format!(
        "{{\"contractId\":{},\"expectedVersion\":{}",
        json_string(contract_id),
        billing.expected_version,
    ) + &billing_input_json(billing)[billing_input_json(billing).find(',').unwrap_or(0)..]
}

fn billing_calculation_json(result: &BillingCalculationResult) -> String {
    let mut allocations = String::from("[");
    for (index, allocation) in result.allocations.iter().enumerate() {
        if index > 0 {
            allocations.push(',');
        }
        allocations.push_str(&format!(
            "{{\"key\":{},\"amount\":{}}}",
            json_string(&allocation.key),
            json_string(&allocation.amount)
        ));
    }
    allocations.push(']');
    let mut items = String::from("[");
    for (index, item) in result.items.iter().enumerate() {
        if index > 0 {
            items.push(',');
        }
        items.push_str(&format!(
            "{{\"key\":{},\"obligationKey\":{},\"name\":{},\"date\":{},\"accountId\":{},\"amount\":{}}}",
            json_string(&item.key),
            json_string(&item.obligation_key),
            json_string(&item.name),
            json_string(&item.date),
            json_string(&item.account_id),
            json_string(&item.amount),
        ));
    }
    items.push(']');
    format!(
        "{{\"serviceFrom\":{},\"serviceTo\":{},\"billingKey\":{},\"subtotal\":{},\"tax\":{},\"total\":{},\"allocations\":{},\"items\":{}}}",
        json_string(&result.service_from),
        json_string(&result.service_to),
        json_string(&result.billing_key),
        json_string(&result.subtotal),
        json_string(&result.tax),
        json_string(&result.total),
        allocations,
        items,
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
    actor: &FinanceBusinessContractCommandActor,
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
fn authority_value(actor: &FinanceBusinessContractCommandActor) -> Value {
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

fn authorize_purchase(facts: &FinanceBusinessContractCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    Ok(())
}

fn authorize_write(facts: &FinanceBusinessContractCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    Ok(())
}

fn authorize_decide(facts: &FinanceBusinessContractCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_approve_permission {
        return Err(permission_required());
    }
    Ok(())
}

/// TS `samePerson`: the preparer, or any linked person user id.
fn same_person(actor: &FinanceBusinessContractCommandActor, prepared_by: &str) -> bool {
    actor.user_id == prepared_by
        || actor
            .person_user_ids
            .iter()
            .any(|linked| linked == prepared_by)
}

fn actor_coherent(actor: &FinanceBusinessContractCommandActor) -> bool {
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
    actor: &FinanceBusinessContractCommandActor,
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

/// Decide/billing replay (TS `reviewReplay` port): the
/// fingerprint always binds the target record id.
async fn replay_decide(
    c: &mut PgConnection,
    actor: &FinanceBusinessContractCommandActor,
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

/// Commit the workflow receipt envelope on the caller's unit
/// through the admitted `finance_command_receipt` kind, with the
/// retained TS `nativeFinanceCommit` values. The business writes
/// already executed on this unit share its transaction, so
/// receipt and effects commit or roll back together.
struct CommitReceiptRequest<'a, T> {
    actor: &'a FinanceBusinessContractCommandActor,
    operation: &'a str,
    record_id: &'a str,
    version: i64,
    request_hash: &'a str,
    command: &'a CommandKey,
    now: i64,
    result: &'a T,
}

async fn commit_receipt<T>(
    c: &mut PgConnection,
    request: CommitReceiptRequest<'_, T>,
) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let CommitReceiptRequest {
        actor,
        operation,
        record_id,
        version,
        request_hash,
        command,
        now,
        result,
    } = request;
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
    let plan = super::native_finance_read_sql::read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds {
        return Err(unavailable());
    }
    Ok(postgres_sql(plan.sql))
}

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
    let sql = plan_sql("finance_rd_company_tool_enabled", 2).await?;
    let enabled = read_exists(c, sql, vec![company, "business_contracts"]).await?;
    if !enabled {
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

async fn get_contract(
    c: &mut PgConnection,
    actor: &FinanceBusinessContractCommandActor,
    id: &str,
) -> Result<ContractRow, Error> {
    let sql = plan_sql("finance_rd_contract_point", 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or_else(contract_not_found)?;
    Ok(ContractRow {
        id: row.try_get("id")?,
        root_id: row.try_get("root_id")?,
        parent_id: row.try_get("parent_id")?,
        number: row.try_get("number")?,
        party_id: row.try_get("party_id")?,
        chart_id: row.try_get("chart_id")?,
        edition: row.try_get("edition")?,
        version: row.try_get("version")?,
        status: row.try_get("status")?,
        content_json: row.try_get("content_json")?,
        source_hash: row.try_get("source_hash")?,
        prepared_by: row.try_get("prepared_by")?,
    })
}

fn stored_contract(content_json: &str) -> Result<PreparedBusinessContract, Error> {
    let input: BusinessContractInput =
        serde_json::from_str(content_json).map_err(|_| unavailable())?;
    validate_contract_input(&input).map_err(|_| unavailable())
}

/// TS `businessContractConfiguration`: scale gate first, then
/// the active primary-book chart, the secondary-rule probe,
/// the distinct mapped accounts, the active customer, the
/// registered dimensions and the ordinary VAT code.
async fn configuration_evidence(
    c: &mut PgConnection,
    actor: &FinanceBusinessContractCommandActor,
    contract: &PreparedBusinessContract,
) -> Result<ConfigurationEvidence, Error> {
    require_two_decimal_scale(c, &actor.company_id, &contract.currency).await?;
    let chart_sql = plan_sql("finance_rd_contract_chart_point", 2).await?;
    let chart = sqlx::query(sqlx::AssertSqlSafe(chart_sql))
        .bind(&contract.chart_id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *c)
        .await?;
    let chart_status: Option<String> = chart.as_ref().and_then(|row| row.try_get("status").ok());
    let chart_base: Option<String> =
        chart.as_ref().and_then(|row| row.try_get("base_currency").ok());
    if chart.is_none()
        || chart_status.as_deref() != Some("active")
        || chart_base.as_deref() != Some(contract.currency.as_str())
    {
        return Err(rule(
            422,
            "CONTRACT_BOOK_INVALID",
            "Use an active primary book and its functional currency for business billing.",
        ));
    }
    let secondary_sql = plan_sql("finance_rd_contract_secondary_rule", 2).await?;
    if read_exists(
        c,
        secondary_sql,
        vec![&actor.company_id, &contract.chart_id],
    )
    .await?
    {
        return Err(rule(
            422,
            "CONTRACT_PRIMARY_BOOK_REQUIRED",
            "Business invoices belong to the primary book.",
        ));
    }
    let mut ids: Vec<String> = Vec::new();
    let push_id = |id: &str, ids: &mut Vec<String>| {
        if !ids.iter().any(|existing| existing == id) {
            ids.push(id.to_owned());
        }
    };
    push_id(&contract.receivable_account_id, &mut ids);
    push_id(&contract.deferred_account_id, &mut ids);
    for obligation in &contract.obligations {
        push_id(&obligation.revenue_account_id, &mut ids);
    }
    if contract.tax_bps != 0
        && let Some(tax_account) = &contract.tax_account_id {
            push_id(tax_account, &mut ids);
        }
    let accounts_sql = plan_sql("finance_rd_contract_configuration_accounts", 3).await?;
    let account_rows = sqlx::query(sqlx::AssertSqlSafe(accounts_sql))
        .bind(&actor.company_id)
        .bind(&contract.chart_id)
        .bind(ids.join(","))
        .fetch_all(&mut *c)
        .await?;
    let mut accounts = Vec::with_capacity(account_rows.len());
    for row in &account_rows {
        accounts.push(ConfigurationAccount {
            id: row.try_get("id")?,
            category: row.try_get("category")?,
            control_kind: row.try_get("control_kind")?,
            currency: row.try_get("currency")?,
        });
    }
    let by_id = |id: &str| accounts.iter().find(|account| account.id == id);
    let mapping_ok = accounts.len() == ids.len()
        && accounts
            .iter()
            .all(|account| account.currency.as_deref() == Some(contract.currency.as_str()))
        && by_id(&contract.receivable_account_id).is_some_and(|account| {
            account.control_kind == "receivable" && account.category == "asset"
        })
        && by_id(&contract.deferred_account_id)
            .is_some_and(|account| account.category == "liability")
        && contract.obligations.iter().all(|obligation| {
            by_id(&obligation.revenue_account_id)
                .is_some_and(|account| account.category == "revenue")
        })
        && contract.receivable_account_id != contract.deferred_account_id
        && contract.obligations.iter().all(|obligation| {
            obligation.revenue_account_id != contract.receivable_account_id
                && obligation.revenue_account_id != contract.deferred_account_id
        })
        && (contract.tax_bps == 0
            || contract.tax_account_id.as_ref().is_none_or(|tax_account| {
                tax_account != &contract.receivable_account_id
                    && tax_account != &contract.deferred_account_id
                    && contract
                        .obligations
                        .iter()
                        .all(|obligation| &obligation.revenue_account_id != tax_account)
            }));
    if !mapping_ok {
        return Err(rule(
            422,
            "CONTRACT_ACCOUNT_MAPPING_REQUIRED",
            "Map distinct receivable, deferred revenue, income and VAT accounts in this book.",
        ));
    }
    let customer_sql = plan_sql("finance_rd_contract_customer", 3).await?;
    let party = sqlx::query(sqlx::AssertSqlSafe(customer_sql))
        .bind(&contract.party_id)
        .bind(&actor.company_id)
        .bind(&contract.currency)
        .fetch_optional(&mut *c)
        .await?;
    let Some(party) = party else {
        return Err(rule(
            422,
            "CONTRACT_CUSTOMER_REQUIRED",
            "Choose an active customer with this invoice currency.",
        ));
    };
    let party_version: i64 = party.try_get("version")?;
    let dimensions_sql = plan_sql("finance_rd_contract_dimensions", 1).await?;
    let dimension_rows = sqlx::query(sqlx::AssertSqlSafe(dimensions_sql))
        .bind(&actor.company_id)
        .fetch_all(&mut *c)
        .await?;
    let mut definitions = Vec::with_capacity(dimension_rows.len());
    for row in &dimension_rows {
        definitions.push((
            row.try_get::<String, _>("id")?,
            row.try_get::<String, _>("code")?,
            row.try_get::<i64, _>("required").map(|value| value != 0).unwrap_or_else(|_| row.try_get::<bool, _>("required").unwrap_or(false)),
        ));
    }
    if contract
        .dimensions
        .keys()
        .any(|key| !definitions.iter().any(|(_, code, _)| code == key))
    {
        return Err(rule(
            422,
            "DIMENSION_VALUE_REQUIRED",
            "Use registered active reporting dimensions for the contract.",
        ));
    }
    let value_sql = plan_sql("finance_rd_contract_dimension_value", 3).await?;
    for (dimension_id, code, required) in &definitions {
        let value = contract.dimensions.get(code);
        if (*required && value.is_none()) || value.is_some() {
            if let Some(value) = value {
                if !read_exists(
                    c,
                    value_sql.clone(),
                    vec![&actor.company_id, dimension_id, value],
                )
                .await?
                {
                    return Err(rule(
                        422,
                        "DIMENSION_VALUE_REQUIRED",
                        "Complete the Company's active reporting dimensions.",
                    ));
                }
            } else {
                return Err(rule(
                    422,
                    "DIMENSION_VALUE_REQUIRED",
                    "Complete the Company's active reporting dimensions.",
                ));
            }
        }
    }
    let mut tax_code = None;
    if contract.tax_bps != 0 {
        let tax_sql = plan_sql("finance_rd_contract_tax_code", 5).await?;
        let code = contract.tax_code.as_deref().unwrap_or_default();
        let row = sqlx::query(sqlx::AssertSqlSafe(tax_sql))
            .bind(&actor.company_id)
            .bind(code)
            .bind(code)
            .bind(&contract.start_date)
            .bind(&contract.start_date)
            .fetch_optional(&mut *c)
            .await?;
        let Some(row) = row else {
            return Err(rule(
                422,
                "CONTRACT_TAX_CODE_REQUIRED",
                "Choose the active ordinary 7% Thai VAT code effective at contract commencement.",
            ));
        };
        tax_code = Some(ConfigurationTaxCode {
            id: row.try_get("id")?,
            code: row.try_get("code")?,
            rate_micros: row.try_get("rate_micros")?,
            effective_from: row.try_get("effective_from")?,
            effective_to: row.try_get("effective_to")?,
        });
    }
    Ok(ConfigurationEvidence {
        chart_id: contract.chart_id.clone(),
        chart_base_currency: chart_base.unwrap_or_default(),
        chart_status: chart_status.unwrap_or_default(),
        accounts,
        party_version,
        tax_code,
        dimensions: contract.dimensions.clone(),
    })
}

/// Source projection hashed at prepare and decide (TS
/// `hash(JSON.stringify({input, source}))` over the retained
/// configuration rows; see the draft REPORT D8 for the
/// cross-cutover parity probe).
fn source_hash(contract: &PreparedBusinessContract, evidence: &ConfigurationEvidence) -> String {
    let mut accounts = String::from("[");
    for (index, account) in evidence.accounts.iter().enumerate() {
        if index > 0 {
            accounts.push(',');
        }
        accounts.push_str(&format!(
            "{{\"id\":{},\"category\":{},\"control_kind\":{},\"currency\":{},\"version\":null}}",
            json_string(&account.id),
            json_string(&account.category),
            json_string(&account.control_kind),
            optional_string(&account.currency),
        ));
    }
    accounts.push(']');
    let tax_code = evidence.tax_code.as_ref().map_or_else(
        || "null".to_owned(),
        |code| {
            format!(
                "{{\"id\":{},\"code\":{},\"rate_micros\":{},\"effective_from\":{},\"effective_to\":{}}}",
                json_string(&code.id),
                json_string(&code.code),
                code.rate_micros,
                json_string(&code.effective_from),
                optional_string(&code.effective_to),
            )
        },
    );
    let source = format!(
        "{{\"chart\":{{\"id\":{},\"base_currency\":{},\"status\":{}}},\"accounts\":{},\"party\":{{\"id\":{},\"version\":{}}},\"taxCode\":{},\"dimensions\":{}}}",
        json_string(&evidence.chart_id),
        json_string(&evidence.chart_base_currency),
        json_string(&evidence.chart_status),
        accounts,
        json_string(&contract.party_id),
        evidence.party_version,
        tax_code,
        dimensions_json(&evidence.dimensions),
    );
    sha256_hex(&format!(
        "{{\"input\":{},\"source\":{}}}",
        contract_input_json(contract),
        source,
    ))
}

/// TS `allocateUnits` (largest remainder, remainder ties by
/// ascending key, rows returned in input order).
fn allocate_units(
    total: &BigInt,
    weights: &[(String, BigInt)],
) -> Result<Vec<(String, BigInt)>, &'static str> {
    if weights.is_empty() || weights.iter().any(|(_, weight)| weight.is_negative()) {
        return Err("Allocation requires nonnegative weights.");
    }
    let denominator: BigInt = weights.iter().map(|(_, weight)| weight.clone()).sum();
    if denominator <= BigInt::default() {
        return Err("Allocation weights must total more than zero.");
    }
    let sign = if total.is_negative() {
        BigInt::from(-1)
    } else {
        BigInt::from(1)
    };
    let absolute = total.abs();
    let mut rows: Vec<(String, BigInt, BigInt)> = weights
        .iter()
        .map(|(key, weight)| {
            let product = &absolute * weight;
            (
                key.clone(),
                &product / &denominator,
                &product % &denominator,
            )
        })
        .collect();
    let allocated: BigInt = rows.iter().map(|(_, units, _)| units.clone()).sum();
    let mut remaining = &absolute - &allocated;
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|&left, &right| {
        rows[right]
            .2
            .cmp(&rows[left].2)
            .then_with(|| rows[left].0.cmp(&rows[right].0))
    });
    for index in order {
        if remaining.is_zero() {
            break;
        }
        rows[index].1 += BigInt::from(1);
        remaining -= BigInt::from(1);
    }
    Ok(rows
        .into_iter()
        .map(|(key, units, _)| (key, units * &sign))
        .collect())
}

/// TS `multiplyBps`: half-away-from-zero by basis points.
fn multiply_bps(units: &BigInt, bps: i64) -> BigInt {
    let product = units * BigInt::from(bps);
    let sign = if product.is_negative() {
        BigInt::from(-1)
    } else {
        BigInt::from(1)
    };
    sign * &((product.abs() + BigInt::from(5_000)) / BigInt::from(10_000))
}

fn safe_units(units: &BigInt) -> Result<(), &'static str> {
    if *units > BigInt::from(MAX_SAFE) || units.is_negative() {
        return Err("Contract money exceeds supported precision.");
    }
    Ok(())
}

fn minor_decimal(units: &BigInt) -> String {
    units_to_decimal(units, 2).unwrap_or_default()
}

/// Faithful port of `contractBillingCalculation`. Plain-Error
/// messages in TS become `BILLING_INPUT_INVALID` 422s at the
/// port boundary (the TS application wraps the throw).
pub fn contract_billing_calculation(
    contract: &PreparedBusinessContract,
    billing: &PreparedBusinessBilling,
) -> Result<BillingCalculationResult, Error> {
    // `BusinessError` messages are `&'static str`; the one
    // dynamic TS message (the obligation name) uses static text
    // here and is probed (see the draft REPORT).
    let fail = |message: &'static str| -> Error {
        BusinessError::new(FailureKind::InvalidInput, "BILLING_INPUT_INVALID", message).into()
    };
    if billing.due_date.as_str() < billing.invoice_date.as_str() {
        return Err(fail("Due date cannot precede invoice date."));
    }
    if contract.cycle != "usage" && billing.usage_units != 0 {
        return Err(fail("Record usage only for usage contracts."));
    }
    if contract.cycle == "usage" && billing.usage_evidence.is_empty() {
        return Err(fail(
            "Reviewed usage evidence is required, including zero usage.",
        ));
    }
    let mut start = contract.start_date.clone();
    let mut end = contract.end_date.clone();
    let mut month_days: i64 = 0;
    if contract.cycle != "once" {
        let Some(month) = &billing.month else {
            return Err(fail("Select the billing month."));
        };
        let year: i64 = month.get(0..4).and_then(|value| value.parse().ok()).ok_or_else(|| fail("Select the billing month."))?;
        let month_number: u32 = month.get(5..7).and_then(|value| value.parse().ok()).ok_or_else(|| fail("Select the billing month."))?;
        let from = format!("{month}-01");
        let next_year = if month_number == 12 { year + 1 } else { year };
        let next_month = if month_number == 12 { 1 } else { month_number + 1 };
        let to = iso(days_from_civil(next_year, next_month, 1) - 1);
        month_days = date_days(&to).unwrap_or(0) - date_days(&from).unwrap_or(0) + 1;
        if start.as_str() < from.as_str() {
            start = from;
        }
        if end.as_str() > to.as_str() {
            end = to;
        }
        if end.as_str() < start.as_str() {
            return Err(fail("Billing month is outside this contract term."));
        }
    }
    let mut subtotal = BigInt::default();
    if contract.pricing_kind == "flat" {
        subtotal = decimal_to_units(
            contract.flat_amount.as_deref().unwrap_or_default(),
            2,
        )
        .map_err(|_error| fail("Contract money is invalid."))?;
        if contract.cycle == "usage" {
            subtotal *= BigInt::from(billing.usage_units);
        }
        if contract.cycle == "monthly" {
            let days = (date_days(&end).unwrap_or(0) - date_days(&start).unwrap_or(0) + 1)
                .max(0) as u64;
            subtotal = (&subtotal * BigInt::from(days)
                + BigInt::from(month_days as u64 / 2))
                / BigInt::from(month_days as u64);
        }
    } else {
        let mut previous: i64 = 0;
        let mut remaining = billing.usage_units;
        for tier in &contract.tiers {
            let bound = tier.up_to.unwrap_or(billing.usage_units);
            let units = remaining.min((bound - previous).max(0));
            subtotal += BigInt::from(units)
                * decimal_to_units(&tier.unit_price, 2).map_err(|_error| fail("Contract money is invalid."))?;
            remaining -= units;
            previous = bound;
            if remaining == 0 {
                break;
            }
        }
    }
    safe_units(&subtotal).map_err(fail)?;
    let tax = multiply_bps(&subtotal, contract.tax_bps);
    let weights: Vec<(String, BigInt)> = contract
        .obligations
        .iter()
        .map(|obligation| {
            decimal_to_units(&obligation.standalone_price, 2)
                .map(|units| (obligation.key.clone(), units))
                .map_err(|_| fail("Contract money is invalid."))
        })
        .collect::<Result<_, _>>()?;
    let allocations = allocate_units(&subtotal, &weights).map_err(fail)?;
    let mut items = Vec::new();
    for obligation in &contract.obligations {
        let total = allocations
            .iter()
            .find(|(key, _)| key == &obligation.key)
            .map(|(_, units)| units.clone())
            .ok_or_else(unavailable)?;
        let mut dates: Vec<(String, BigInt)> = Vec::new();
        if obligation.mode == "point" {
            dates.push((end.clone(), BigInt::from(1)));
        }
        if obligation.mode == "monthly" {
            let mut cursor = start.clone();
            loop {
                let year: i64 = cursor.get(0..4).and_then(|value| value.parse().ok()).unwrap_or(0);
                let month_number: u32 = cursor.get(5..7).and_then(|value| value.parse().ok()).unwrap_or(1);
                let next_year = if month_number == 12 { year + 1 } else { year };
                let next_month = if month_number == 12 { 1 } else { month_number + 1 };
                let last = iso(days_from_civil(next_year, next_month, 1) - 1);
                let through = if last.as_str() < end.as_str() { last } else { end.clone() };
                let weight = date_days(&through).unwrap_or(0)
                    - date_days(&cursor).unwrap_or(0)
                    + 1;
                dates.push((through.clone(), BigInt::from(weight.max(0))));
                if dates.len() > 240 {
                    return Err(fail("Recognition is limited to 240 months."));
                }
                if through.as_str() >= end.as_str() {
                    break;
                }
                cursor = iso(date_days(&through).unwrap_or(0) + 1);
            }
        }
        if obligation.mode == "milestone" {
            for milestone in obligation
                .milestones
                .iter()
                .filter(|milestone| {
                    milestone.date.as_str() >= start.as_str()
                        && milestone.date.as_str() <= end.as_str()
                })
            {
                dates.push((milestone.date.clone(), BigInt::from(milestone.weight)));
            }
        }
        if dates.is_empty() {
            return Err(fail(
                "No recognition date for obligation in the service window.",
            ));
        }
        for (date, units) in allocate_units(&total, &dates).map_err(fail)? {
            items.push(RecognitionItemResult {
                key: format!("{}:{date}", obligation.key),
                obligation_key: obligation.key.clone(),
                name: obligation.name.clone(),
                date,
                account_id: obligation.revenue_account_id.clone(),
                amount: minor_decimal(&units),
            });
        }
    }
    let total = &subtotal + &tax;
    safe_units(&total).map_err(fail)?;
    Ok(BillingCalculationResult {
        service_from: start,
        service_to: end,
        billing_key: if contract.cycle == "once" {
            "once".to_owned()
        } else {
            billing.month.clone().unwrap_or_default()
        },
        subtotal: minor_decimal(&subtotal),
        tax: minor_decimal(&tax),
        total: minor_decimal(&total),
        allocations: allocations
            .into_iter()
            .map(|(key, units)| BillingAllocationResult {
                key,
                amount: minor_decimal(&units),
            })
            .collect(),
        items,
    })
}

struct InvoiceDraftFacts {
    id: String,
    version: i64,
}

#[derive(Clone)]
struct LineAccountRow {
    id: String,
    chart_id: String,
    code: String,
    name: String,
    category: String,
    currency: String,
    version: i64,
    status: String,
}

struct LinePartyRow {
    id: String,
    code: String,
    name: String,
    kind: String,
    currency: String,
    tax_registration: Option<String>,
    version: i64,
    status: String,
}

fn line_account_json(account: &LineAccountRow) -> String {
    format!(
        "{{\"id\":{},\"chart_id\":{},\"code\":{},\"name\":{},\"category\":{},\"currency\":{},\"version\":{},\"status\":{}}}",
        json_string(&account.id),
        json_string(&account.chart_id),
        json_string(&account.code),
        json_string(&account.name),
        json_string(&account.category),
        json_string(&account.currency),
        account.version,
        json_string(&account.status),
    )
}

fn line_party_json(party: &LinePartyRow) -> String {
    format!(
        "{{\"id\":{},\"code\":{},\"name\":{},\"kind\":{},\"currency\":{},\"tax_registration\":{},\"version\":{},\"status\":{}}}",
        json_string(&party.id),
        json_string(&party.code),
        json_string(&party.name),
        json_string(&party.kind),
        json_string(&party.currency),
        optional_string(&party.tax_registration),
        party.version,
        json_string(&party.status),
    )
}

struct FxQuote {
    usd_units: i128,
    rate_id: Option<String>,
    used_latest_fallback: bool,
}

fn fx_usd_units(amount_minor: i64, rate: &str) -> Result<i128, Error> {
    crate::domain::money::fx_usd_units(amount_minor, rate).map_err(|error| match error {
        crate::domain::money::FxUsdError::RateRequired => invalid(
            "MANUAL_RATE_REQUIRED",
            "A confirmed manual currency rate is required.",
        ),
        crate::domain::money::FxUsdError::Overflow => invalid(
            "MONEY_OVERFLOW",
            "Money conversion exceeds its exact bounds.",
        ),
    })
}

/// Manual-rate FX quote for the draft money snapshot, mirroring
/// the landed sales-invoice port (`company_fx_rates`, dated
/// rate preferred, latest confirmed as fallback).
async fn fx_quote(
    c: &mut PgConnection,
    company: &str,
    currency: &str,
    date: &str,
    amount_minor: i64,
) -> Result<FxQuote, Error> {
    if currency == "USD" {
        return Ok(FxQuote {
            usd_units: i128::from(amount_minor),
            rate_id: None,
            used_latest_fallback: false,
        });
    }
    let rows = sqlx::query(
        "SELECT id,effective_date::text effective_date,currency_per_usd::text rate,confirmed_at \
         FROM company_fx_rates WHERE company_id=$1 AND currency=$2 \
         ORDER BY effective_date DESC,confirmed_at DESC,id DESC",
    )
    .bind(company)
    .bind(currency)
    .fetch_all(&mut *c)
    .await?;
    let mut dated = None;
    let mut latest: Option<(String, String, i64)> = None;
    for row in rows {
        let id: String = row.try_get("id")?;
        let effective: String = row.try_get("effective_date")?;
        let rate: String = row.try_get("rate")?;
        let confirmed: i64 = row.try_get("confirmed_at")?;
        if effective.as_str() <= date && dated.is_none() {
            dated = Some((id.clone(), rate.clone(), confirmed));
        }
        if latest
            .as_ref()
            .is_none_or(|(_, _, current)| confirmed > *current)
        {
            latest = Some((id, rate, confirmed));
        }
    }
    let (rate_id, rate, fallback) = match dated {
        Some((id, rate, _)) => (id, rate, false),
        None => latest.map(|(id, rate, _)| (id, rate, true)).ok_or_else(|| {
            invalid(
                "MANUAL_RATE_REQUIRED",
                "A confirmed manual currency rate is required.",
            )
        })?,
    };
    let usd = fx_usd_units(amount_minor, &rate)?;
    Ok(FxQuote {
        usd_units: usd,
        rate_id: Some(rate_id),
        used_latest_fallback: fallback,
    })
}

/// The TS `createInvoice` draft-create subset the billing port
/// calls (whole-document revision): amount/date/tax/account
/// gates, one-chart invoice accounts, the line-revision account
/// and party gates, then the invoice receipt, invoice row
/// (`finance_stmt_17`), line-mode update (`finance_stmt_18`),
/// the whole-document line version and the `draft:v1` money
/// snapshot, all typed binds on this unit. Guard conditions
/// (active account/party versions, active party) are rechecked
/// through the rows read here; the invoice insert itself is
/// the predicated write.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct InvoiceCreateResult {
    id: String,
    total: String,
    outstanding: String,
    status: String,
    version: i64,
}

#[allow(clippy::too_many_arguments)]
async fn create_billing_invoice(
    c: &mut PgConnection,
    actor: &FinanceBusinessContractCommandActor,
    command: &CommandKey,
    party_id: &str,
    invoice_number: &str,
    invoice_date: &str,
    due_date: &str,
    currency: &str,
    subtotal_text: &str,
    tax_text: &str,
    tax_code: Option<&str>,
    tax_account_id: Option<&str>,
    debit_account_id: &str,
    credit_account_id: &str,
    now: i64,
) -> Result<InvoiceDraftFacts, Error> {
    let invoice_id = format!("invoice-{}-invoice", command.as_str());
    let inner_key =
        CommandKey::new(format!("{}-invoice", command.as_str())).map_err(|_| unavailable())?;
    let tax_code_json = tax_code.map_or_else(String::new, |value| {
        format!(",\"taxCode\":{}", json_string(value))
    });
    let tax_account_json = tax_account_id.map_or_else(String::new, |value| {
        format!(",\"taxAccountId\":{}", json_string(value))
    });
    let input_json = format!(
        "{{\"partyId\":{},\"kind\":\"receivable\",\"invoiceNumber\":{},\"invoiceDate\":{},\"dueDate\":{},\"currency\":{},\"subtotal\":{},\"tax\":{}{}{},\"debitAccountId\":{},\"creditAccountId\":{}}}",
        json_string(party_id),
        json_string(invoice_number),
        json_string(invoice_date),
        json_string(due_date),
        json_string(currency),
        json_string(subtotal_text),
        json_string(tax_text),
        tax_code_json,
        tax_account_json,
        json_string(debit_account_id),
        json_string(credit_account_id),
    );
    if let Some(raw) =
        replay_stored(c, actor, &inner_key, "finance.invoice.create", &input_json).await?
    {
        let stored: InvoiceCreateResult =
            serde_json::from_str(&raw).map_err(|_| unavailable())?;
        let _total_minor = decimal_to_units(&stored.total, 2)
            .map_err(|_| unavailable())?
            .to_i64()
            .ok_or_else(unavailable)?;
        return Ok(InvoiceDraftFacts {
            id: stored.id,
            version: stored.version,
        });
    }
    require_two_decimal_scale(c, &actor.company_id, currency).await?;
    let subtotal = decimal_to_units(subtotal_text, 2).map_err(|_| unavailable())?;
    let tax = decimal_to_units(tax_text, 2).map_err(|_| unavailable())?;
    let total = &subtotal + &tax;
    let (subtotal_minor, tax_minor, total_minor) = match (
        subtotal.to_i64(),
        tax.to_i64(),
        total.to_i64(),
    ) {
        (Some(sub), Some(tax_value), Some(total_value)) => (sub, tax_value, total_value),
        _ => {
            return Err(rule(
                422,
                "INVALID_INVOICE_AMOUNT",
                "Provide a positive subtotal and nonnegative tax within supported precision.",
            ))
        }
    };
    if subtotal_minor <= 0 || tax_minor < 0 || total_minor.unsigned_abs() > MAX_SAFE as u64 {
        return Err(rule(
            422,
            "INVALID_INVOICE_AMOUNT",
            "Provide a positive subtotal and nonnegative tax within supported precision.",
        ));
    }
    if due_date < invoice_date {
        return Err(rule(
            422,
            "INVALID_DUE_DATE",
            "Due date cannot precede the invoice date.",
        ));
    }
    if tax_minor > 0 && tax_account_id.is_none() {
        return Err(rule(
            422,
            "TAX_ACCOUNT_REQUIRED",
            "Map a separate input or output tax account before recording tax.",
        ));
    }
    let mut account_ids = vec![
        debit_account_id.to_owned(),
        credit_account_id.to_owned(),
    ];
    if tax_minor > 0 {
        account_ids.push(tax_account_id.unwrap_or_default().to_owned());
    }
    if BTreeSet::from_iter(account_ids.iter()).len() != account_ids.len() {
        return Err(rule(
            422,
            "ACCOUNT_INVALID",
            "Use distinct principal and tax posting accounts.",
        ));
    }
    let accounts_sql = plan_sql(
        "finance_rd_invoice_accounts_ids",
        3,
    )
    .await?;
    let account_rows = sqlx::query(sqlx::AssertSqlSafe(accounts_sql))
        .bind(&actor.company_id)
        .bind(currency)
        .bind(account_ids.join(","))
        .fetch_all(&mut *c)
        .await?;
    let charts: BTreeSet<String> = account_rows
        .iter()
        .map(|row| row.try_get::<String, _>("chart_id"))
        .collect::<Result<_, _>>()?;
    if account_rows.len() != account_ids.len() || charts.len() != 1 {
        return Err(rule(
            422,
            "ACCOUNT_INVALID",
            "Invoice accounts must use one active chart and currency.",
        ));
    }
    let line_sql = plan_sql("finance_rd_invoice_line_accounts", 2).await?;
    let line_rows = sqlx::query(sqlx::AssertSqlSafe(line_sql))
        .bind(&actor.company_id)
        .bind(account_ids.join(","))
        .fetch_all(&mut *c)
        .await?;
    let mut line_accounts = Vec::with_capacity(line_rows.len());
    for row in &line_rows {
        line_accounts.push(LineAccountRow {
            id: row.try_get("id")?,
            chart_id: row.try_get("chart_id")?,
            code: row.try_get("code")?,
            name: row.try_get("name")?,
            category: row.try_get("category")?,
            currency: row.try_get("currency")?,
            version: row.try_get("version")?,
            status: row.try_get("status")?,
        });
    }
    let line_charts: BTreeSet<String> =
        line_accounts.iter().map(|account| account.chart_id.clone()).collect();
    if line_accounts.len() != account_ids.len()
        || line_accounts
            .iter()
            .any(|account| account.status != "active" || account.currency != currency)
        || line_charts.len() != 1
    {
        return Err(rule(
            422,
            "ACCOUNT_INVALID",
            "Every invoice line must use the same active Company chart and currency.",
        ));
    }
    if tax_minor > 0 {
        let tax_account = tax_account_id.unwrap_or_default();
        if tax_account == debit_account_id || tax_account == credit_account_id {
            return Err(rule(
                422,
                "ACCOUNT_INVALID",
                "Invoice net, control and tax accounts must be distinct.",
            ));
        }
    }
    let party_sql = plan_sql("finance_rd_invoice_line_party", 2).await?;
    let party = sqlx::query(sqlx::AssertSqlSafe(party_sql))
        .bind(party_id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *c)
        .await?;
    let Some(party) = party else {
        return Err(rule(
            422,
            "PARTY_INVALID",
            "The invoice party is unavailable.",
        ));
    };
    let party_row = LinePartyRow {
        id: party.try_get("id")?,
        code: party.try_get("code")?,
        name: party.try_get("name")?,
        kind: party.try_get("kind")?,
        currency: party.try_get("currency")?,
        tax_registration: party.try_get("tax_registration")?,
        version: party.try_get("version")?,
        status: party.try_get("status")?,
    };
    let by_id = |id: &str| {
        line_accounts
            .iter()
            .find(|account| account.id == id)
            .ok_or_else(unavailable)
    };
    let control = by_id(debit_account_id)?.clone();
    let net = by_id(credit_account_id)?.clone();
    let tax_row = match tax_account_id {
        Some(tax_account) if tax_minor > 0 => Some(by_id(tax_account)?.clone()),
        _ => None,
    };
    let snapshot = format!(
        "{{\"schema\":\"finance.invoice.line.v1\",\"companyId\":{},\"invoiceDate\":{},\"invoiceNumber\":{},\"kind\":\"receivable\",\"taxCode\":{},\"party\":{},\"netAccount\":{},\"taxAccount\":{},\"controlAccount\":{}}}",
        json_string(&actor.company_id),
        json_string(invoice_date),
        json_string(invoice_number),
        optional_string(&tax_code.map(str::to_owned)),
        line_party_json(&party_row),
        line_account_json(&net),
        tax_row.as_ref().map_or_else(|| "null".to_owned(), line_account_json),
        line_account_json(&control),
    );
    let money = fx_quote(c, &actor.company_id, currency, invoice_date, total_minor).await?;
    sqlx::query(
        "INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,tax_code,debit_account_id,credit_account_id,tax_account_id,source_type,source_id,created_by,created_at,updated_at) VALUES($1,$2,$3,'receivable',$4,$5,$6,$7,$8,$9,$10,$10,$11,$12,$13,$14,'standalone',NULL,$15,$16,$16)",
    )
    .bind(&invoice_id)
    .bind(&actor.company_id)
    .bind(party_id)
    .bind(invoice_number)
    .bind(invoice_date)
    .bind(due_date)
    .bind(currency)
    .bind(subtotal_minor)
    .bind(tax_minor)
    .bind(total_minor)
    .bind(tax_code)
    .bind(debit_account_id)
    .bind(credit_account_id)
    .bind(tax_account_id)
    .bind(&actor.user_id)
    .bind(now)
    .execute(&mut *c)
    .await?;
    let updated = sqlx::query(
        "UPDATE finance_invoices SET line_mode='whole_document',line_revision=1 WHERE id=$1 AND company_id=$2",
    )
    .bind(&invoice_id)
    .bind(&actor.company_id)
    .execute(&mut *c)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(unavailable());
    }
    sqlx::query(
        "INSERT INTO finance_invoice_line_versions(id,company_id,invoice_id,source_version,ordinal,description,quantity_millis,unit_price_minor,tax_bps,subtotal_minor,tax_minor,total_minor,currency,account_id,tax_account_id,source_snapshot_json,origin_kind,created_by,created_at) VALUES($1,$2,$3,1,0,$4,NULL,NULL,NULL,$5,$6,$7,$8,$9,$10,$11,'whole_document',$12,$13)",
    )
    .bind(format!("{invoice_id}:v1:0"))
    .bind(&actor.company_id)
    .bind(&invoice_id)
    .bind(format!("Whole document {invoice_number}"))
    .bind(subtotal_minor)
    .bind(tax_minor)
    .bind(total_minor)
    .bind(currency)
    .bind(credit_account_id)
    .bind(tax_account_id)
    .bind(snapshot)
    .bind(&actor.user_id)
    .bind(now)
    .execute(&mut *c)
    .await?;
    sqlx::query(
        "INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at) VALUES($1,'finance_invoice',$2,'draft:v1',$3::date,$4,2,$5::numeric,$6::numeric,$7,$8,$9)",
    )
    .bind(&actor.company_id)
    .bind(&invoice_id)
    .bind(invoice_date)
    .bind(currency)
    .bind(total_minor.to_string())
    .bind(money.usd_units.to_string())
    .bind(money.rate_id.as_deref())
    .bind(money.used_latest_fallback)
    .bind(now)
    .execute(&mut *c)
    .await?;
    let result = InvoiceCreateResult {
        id: invoice_id.clone(),
        total: minor_decimal(&total),
        outstanding: minor_decimal(&total),
        status: "draft".to_owned(),
        version: 1,
    };
    let hash = fingerprint(actor, "finance.invoice.create", &invoice_id, &input_json);
    let _ = commit_receipt(
        c,
        CommitReceiptRequest {
            actor,
            operation: "finance.invoice.create",
            record_id: &invoice_id,
            version: 1,
            request_hash: &hash,
            command: &inner_key,
            now,
            result: &result,
        },
    )
    .await?;
    Ok(InvoiceDraftFacts {
        id: invoice_id,
        version: 1,
    })
}
pub async fn prepare_business_contract(
    c: &mut PgConnection,
    actor: &FinanceBusinessContractCommandActor,
    facts: &FinanceBusinessContractCommandFacts,
    command: &CommandKey,
    input: &BusinessContractInput,
    now: i64,
) -> Result<PreparedBusinessContractResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    let contract = validate_contract_input(input).map_err(Error::from)?;
    let operation = "finance.business-contract.prepare";
    let id = format!("business-contract-{}", command.as_str());
    let input_json = contract_input_json(&contract);
    if let Some(raw) = replay_stored(c, actor, command, operation, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    require_tool(c, &actor.company_id).await?;
    let mut parent: Option<ContractRow> = None;
    if let Some(parent_id) = &contract.parent_id {
        let row = get_contract(c, actor, parent_id).await?;
        if row.status != "active"
            || Some(row.version) != contract.expected_version
            || row.number != contract.number
            || row.party_id != contract.party_id
            || row.chart_id != contract.chart_id
        {
            return Err(conflict(
                "CONTRACT_AMENDMENT_CHANGED",
                "Amend the current active edition while retaining its customer, number and primary book.",
            ));
        }
        parent = Some(row);
    }
    if let Some(parent) = &parent {
        let sql = plan_sql("finance_rd_contract_billed_window", 2).await?;
        if read_exists(c, sql, vec![&parent.root_id, &contract.start_date]).await? {
            return Err(conflict(
                "CONTRACT_BILLED_WINDOW",
                "An amendment or renewal must begin after retained billed service windows. Correct existing invoices separately.",
            ));
        }
    }
    let evidence = configuration_evidence(c, actor, &contract).await?;
    let hash = source_hash(&contract, &evidence);
    let (root_id, parent_id, edition) = match &parent {
        Some(parent) => (parent.root_id.clone(), Some(parent.id.clone()), parent.edition + 1),
        None => (id.clone(), None, 1),
    };
    // Retained draft guard condition, rechecked from the parent
    // row read above on this unit: active at the expected version.
    sqlx::query(
        "INSERT INTO finance_business_contracts(id,company_id,root_id,parent_id,number,name,chart_id,party_id,start_date,end_date,edition,content_json,source_hash,prepared_by,reason,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$16)",
    )
    .bind(&id)
    .bind(&actor.company_id)
    .bind(&root_id)
    .bind(parent_id.as_deref())
    .bind(&contract.number)
    .bind(&contract.name)
    .bind(&contract.chart_id)
    .bind(&contract.party_id)
    .bind(&contract.start_date)
    .bind(&contract.end_date)
    .bind(edition)
    .bind(&input_json)
    .bind(&hash)
    .bind(&actor.user_id)
    .bind(&contract.reason)
    .bind(now)
    .execute(&mut *c)
    .await?;
    let result = PreparedBusinessContractResult {
        id: id.clone(),
        status: "draft".to_owned(),
        version: 1,
        edition,
        source_hash: hash.clone(),
    };
    let request_hash = fingerprint(actor, operation, &id, &input_json);
    commit_receipt(
        c,
        CommitReceiptRequest {
            actor,
            operation,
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

pub struct DecideBusinessContractRequest<'a> {
    pub actor: &'a FinanceBusinessContractCommandActor,
    pub facts: &'a FinanceBusinessContractCommandFacts,
    pub command: &'a CommandKey,
    pub contract_id: &'a str,
    pub action: &'a str,
    pub input: &'a BusinessContractDecisionInput,
    pub now: i64,
}

pub async fn decide_business_contract(
    c: &mut PgConnection,
    request: DecideBusinessContractRequest<'_>,
) -> Result<DecidedBusinessContractResult, Error> {
    let DecideBusinessContractRequest {
        actor,
        facts,
        command,
        contract_id,
        action,
        input,
        now,
    } = request;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let (status, operation) = match action {
        "approve" => ("active", "finance.business-contract.approve"),
        "reject" => ("rejected", "finance.business-contract.reject"),
        "cancel" => ("cancelled", "finance.business-contract.cancel"),
        _ => {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Review the business contract decision.",
            ))
        }
    };
    authorize_decide(facts)?;
    let decision = validate_decision_input(input).map_err(Error::from)?;
    let input_json = decision_input_json(&decision);
    if let Some(raw) = replay_decide(c, actor, command, operation, contract_id, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let row = get_contract(c, actor, contract_id).await?;
    let required_status = if action == "cancel" { "active" } else { "draft" };
    if row.version != decision.expected_version || row.status != required_status {
        return Err(conflict(
            "CONTRACT_CHANGED",
            "Refresh the contract edition before deciding.",
        ));
    }
    if same_person(actor, &row.prepared_by) {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "Another Finance approver must decide this contract.",
        ));
    }
    let content = stored_contract(&row.content_json)?;
    if action == "approve" {
        let evidence = configuration_evidence(c, actor, &content).await?;
        if source_hash(&content, &evidence) != row.source_hash {
            return Err(conflict(
                "CONTRACT_SOURCE_CHANGED",
                "Contract accounts or customer evidence changed. Reject this draft and prepare a fresh edition.",
            ));
        }
        if let Some(parent_id) = &row.parent_id {
            let parent = get_contract(c, actor, parent_id).await?;
            let billed_sql = plan_sql("finance_rd_contract_billed_window", 2).await?;
            let billed = read_exists(c, billed_sql, vec![&parent.root_id, &content.start_date]).await?;
            if parent.status != "active"
                || Some(parent.version) != content.expected_version
                || billed
            {
                return Err(conflict(
                    "CONTRACT_AMENDMENT_CHANGED",
                    "The previous edition or its billed windows changed.",
                ));
            }
        }
    }
    if action == "approve"
        && let Some(parent_id) = &row.parent_id {
            let updated = sqlx::query(
                "UPDATE finance_business_contracts SET status='superseded',version=version+1,updated_at=$1 WHERE id=$2",
            )
            .bind(now)
            .bind(parent_id)
            .execute(&mut *c)
            .await?;
            if updated.rows_affected() != 1 {
                return Err(unavailable());
            }
        }
    // Retained draft guard condition, rechecked from the row
    // read above on this unit: required status at the expected
    // version, predicated on the decision update itself.
    let updated = sqlx::query(
        "UPDATE finance_business_contracts SET status=$1,reviewed_by=$2,version=$3,updated_at=$4 WHERE id=$5 AND status=$6 AND version=$7",
    )
    .bind(status)
    .bind(&actor.user_id)
    .bind(decision.expected_version + 1)
    .bind(now)
    .bind(contract_id)
    .bind(required_status)
    .bind(decision.expected_version)
    .execute(&mut *c)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(conflict(
            "CONTRACT_CHANGED",
            "Refresh the contract edition before deciding.",
        ));
    }
    let result = DecidedBusinessContractResult {
        id: contract_id.to_owned(),
        status: status.to_owned(),
        version: decision.expected_version + 1,
    };
    let hash = fingerprint(actor, operation, contract_id, &input_json);
    commit_receipt(
        c,
        CommitReceiptRequest {
            actor,
            operation,
            record_id: contract_id,
            version: decision.expected_version + 1,
            request_hash: &hash,
            command,
            now,
            result: &result,
        },
    )
    .await?;
    let evidence_id = fresh_id(c).await?;
    sqlx::query(
        "INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(&evidence_id)
    .bind(command.as_str())
    .bind(contract_id)
    .bind(operation)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind(decision.expected_version)
    .bind(sha256_hex(&input_json))
    .bind(now)
    .execute(&mut *c)
    .await?;
    Ok(result)
}

pub async fn prepare_business_billing(
    c: &mut PgConnection,
    actor: &FinanceBusinessContractCommandActor,
    facts: &FinanceBusinessContractCommandFacts,
    command: &CommandKey,
    contract_id: &str,
    input: &BusinessBillingInput,
    now: i64,
) -> Result<PreparedBusinessBillingResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    let billing = validate_billing_input(input).map_err(Error::from)?;
    let operation = "finance.business-billing.prepare";
    let id = format!("business-bill-{}", command.as_str());
    let request_json = billing_request_json(contract_id, &billing);
    if let Some(raw) = replay_decide(c, actor, command, operation, &id, &request_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    require_tool(c, &actor.company_id).await?;
    let row = get_contract(c, actor, contract_id).await?;
    if row.status != "active" || row.version != billing.expected_version {
        return Err(conflict(
            "CONTRACT_CHANGED",
            "Billing requires the current independently approved contract edition.",
        ));
    }
    let content = stored_contract(&row.content_json)?;
    configuration_evidence(c, actor, &content).await?;
    let calculation = contract_billing_calculation(&content, &billing)?;
    let no_charge = decimal_to_units(&calculation.subtotal, 2)
        .map(|units| units.is_zero())
        .unwrap_or(false);
    let exists_sql = plan_sql("finance_rd_contract_billing_exists", 2).await?;
    if read_exists(c, exists_sql, vec![&row.root_id, &calculation.billing_key]).await? {
        return Err(conflict(
            "BILLING_ALREADY_PREPARED",
            "This service window already has a retained billing run.",
        ));
    }
    let invoice_number = format!(
        "{}-{}-e{}",
        content.number, calculation.billing_key, row.edition
    );
    let invoice = if no_charge {
        None
    } else {
        Some(
            create_billing_invoice(
                c,
                actor,
                command,
                &content.party_id,
                &invoice_number,
                &billing.invoice_date,
                &billing.due_date,
                &content.currency,
                &calculation.subtotal,
                &calculation.tax,
                content.tax_code.as_deref(),
                content.tax_account_id.as_deref(),
                &content.receivable_account_id,
                &content.deferred_account_id,
                now,
            )
            .await?,
        )
    };
    let hash = sha256_hex(&format!(
        "{{\"contractId\":{},\"contractVersion\":{},\"contractHash\":{},\"input\":{},\"result\":{}}}",
        json_string(&row.id),
        row.version,
        json_string(&row.source_hash),
        billing_input_json(&billing),
        billing_calculation_json(&calculation),
    ));
    // Retained active-version guard condition, rechecked from
    // the contract row read above on this unit.
    sqlx::query(
        "INSERT INTO finance_business_billing_runs(id,company_id,contract_id,root_id,contract_version,billing_key,service_from,service_to,input_json,result_json,source_hash,invoice_id,invoice_version,created_by,created_at,no_charge_status,parent_run_id,parent_version,bill_edition,contract_content_json,revision_reason) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,NULL,NULL,1,NULL,NULL)",
    )
    .bind(&id)
    .bind(&actor.company_id)
    .bind(contract_id)
    .bind(&row.root_id)
    .bind(row.version)
    .bind(&calculation.billing_key)
    .bind(&calculation.service_from)
    .bind(&calculation.service_to)
    .bind(billing_input_json(&billing))
    .bind(billing_calculation_json(&calculation))
    .bind(&hash)
    .bind(invoice.as_ref().map(|invoice| invoice.id.as_str()))
    .bind(invoice.as_ref().map(|invoice| invoice.version))
    .bind(&actor.user_id)
    .bind(now)
    .bind(if no_charge { Some("draft") } else { None })
    .execute(&mut *c)
    .await?;
    let result = PreparedBusinessBillingResult {
        id: id.clone(),
        invoice_id: invoice.as_ref().map(|invoice| invoice.id.clone()),
        source_hash: hash.clone(),
        result: calculation,
        status: if no_charge {
            "no_charge_draft".to_owned()
        } else {
            "draft".to_owned()
        },
    };
    let request_hash = fingerprint(actor, operation, &id, &request_json);
    commit_receipt(
        c,
        CommitReceiptRequest {
            actor,
            operation,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn error_code(error: &Error) -> &str {
        match error {
            PgTransactionError::Business(error) => error.code,
            PgTransactionError::Persistence(_) => "PERSISTENCE",
        }
    }

    fn terms() -> BusinessContractInput {
        serde_json::from_value(json!({
            "chartId": "chart",
            "partyId": "customer",
            "number": "SERVICE-1",
            "name": "Signed monthly service",
            "currency": "THB",
            "startDate": "2026-09-16",
            "endDate": "2026-10-31",
            "reason": "Signed independent service evidence",
            "cycle": "monthly",
            "pricing": { "kind": "flat", "amount": "100.01" },
            "receivableAccountId": "ar",
            "deferredAccountId": "def",
            "obligations": [
                { "key": "support", "name": "Support", "standalonePrice": "3.00", "revenueAccountId": "rev", "mode": "monthly" },
                { "key": "delivery", "name": "Delivery", "standalonePrice": "1.00", "revenueAccountId": "rev", "mode": "point" }
            ]
        }))
        .expect("wire terms parse")
    }

    fn billing() -> BusinessBillingInput {
        serde_json::from_value(json!({
            "expectedVersion": 2,
            "month": "2026-09",
            "invoiceDate": "2026-09-16",
            "dueDate": "2026-09-30"
        }))
        .expect("wire billing parses")
    }

    fn facts() -> FinanceBusinessContractCommandFacts {
        FinanceBusinessContractCommandFacts {
            has_write_permission: true,
            has_approve_permission: true,
            purchased: true,
            enforcement_disabled: false,
        }
    }

    fn actor() -> FinanceBusinessContractCommandActor {
        FinanceBusinessContractCommandActor {
            user_id: "reviewer".to_owned(),
            assignment_id: "assignment".to_owned(),
            role: "finance_approver".to_owned(),
            authority: None,
            iam: None,
            company_id: "company".to_owned(),
            branch_id: None,
            department_id: None,
            person_user_ids: Vec::new(),
        }
    }

    #[test]
    fn validate_mirrors_contract_schema() {
        let prepared = validate_contract_input(&terms()).expect("terms validate");
        assert_eq!(prepared.tax_bps, 0);
        assert!(prepared.dimensions.is_empty());
        assert_eq!(prepared.obligations[0].milestones.len(), 0);
        let mut bad = terms();
        bad.end_date = "2026-09-01".to_owned();
        assert_eq!(
            validate_contract_input(&bad).unwrap_err().code,
            "VALIDATION_FAILED"
        );
        let mut amendment = terms();
        amendment.parent_id = Some("contract".to_owned());
        assert_eq!(
            validate_contract_input(&amendment).unwrap_err().code,
            "VALIDATION_FAILED"
        );
        let mut vat = terms();
        vat.tax_bps = 700;
        assert_eq!(
            validate_contract_input(&vat).unwrap_err().code,
            "VALIDATION_FAILED"
        );
    }

    #[test]
    fn billing_calculation_matches_ts_prorate_vector() {
        let contract = validate_contract_input(&terms()).expect("terms validate");
        let billing = validate_billing_input(&billing()).expect("billing validates");
        let result = contract_billing_calculation(&contract, &billing)
            .expect("calculation succeeds");
        assert_eq!(result.subtotal, "50.01");
        assert_eq!(result.tax, "0.00");
        assert_eq!(result.total, "50.01");
        assert_eq!(result.allocations[0].amount, "37.51");
        assert_eq!(result.allocations[1].amount, "12.50");
        assert_eq!(result.service_from, "2026-09-16");
        assert_eq!(result.service_to, "2026-09-30");
        assert_eq!(result.billing_key, "2026-09");
    }

    #[test]
    fn authorize_checks_purchase_before_permission() {
        let denied = FinanceBusinessContractCommandFacts {
            has_write_permission: false,
            has_approve_permission: false,
            purchased: false,
            enforcement_disabled: false,
        };
        assert_eq!(error_code(&authorize_write(&denied).unwrap_err()), "PACKAGE_REQUIRED");
        let shadow = FinanceBusinessContractCommandFacts {
            enforcement_disabled: true,
            ..denied
        };
        assert_eq!(
            error_code(&authorize_write(&shadow).unwrap_err()),
            "PERMISSION_REQUIRED"
        );
        assert!(authorize_write(&facts()).is_ok());
    }

    #[test]
    fn same_person_covers_linked_person_ids() {
        let mut linked = actor();
        linked.person_user_ids = vec!["preparer".to_owned()];
        assert!(same_person(&linked, "preparer"));
        assert!(same_person(&actor(), "reviewer"));
        assert!(!same_person(&actor(), "someone-else"));
    }

    #[test]
    fn allocate_units_is_largest_remainder() {
        let weights = vec![
            ("support".to_owned(), BigInt::from(300)),
            ("delivery".to_owned(), BigInt::from(100)),
        ];
        let rows = allocate_units(&BigInt::from(5001), &weights).expect("allocates");
        assert_eq!(rows[0].1, BigInt::from(3751));
        assert_eq!(rows[1].1, BigInt::from(1250));
    }

    #[test]
    fn quote_matches_canonical_conversion_values() {
        assert_eq!(fx_usd_units(10_000, "36").ok(), Some(278));
        assert_eq!(fx_usd_units(12_345, "35.5").ok(), Some(348));
        assert_eq!(fx_usd_units(1, "2").ok(), Some(1));
        assert_eq!(fx_usd_units(-1, "2").ok(), Some(-1));
        assert_eq!(fx_usd_units(1, "6").ok(), Some(0));
        assert_eq!(fx_usd_units(100, "0.01").ok(), Some(10_000));
        assert_eq!(
            fx_usd_units(10_000, "36.123456789012345678").ok(),
            Some(277)
        );
        assert_eq!(
            fx_usd_units(1, "0.000000000000000001").ok(),
            Some(1_000_000_000_000_000_000)
        );
        assert_eq!(
            fx_usd_units(9_007_199_254_740_991, "0.000000000000000001").ok(),
            Some(9_007_199_254_740_991_i128 * 1_000_000_000_000_000_000_i128)
        );
        assert_eq!(fx_usd_units(10_000, "2000000000000000000").ok(), Some(0));
        assert_eq!(
            fx_usd_units(2_000_000_000_000_000_000, "2").ok(),
            Some(1_000_000_000_000_000_000)
        );
    }

    #[test]
    fn quote_rejects_zero_negative_invalid_and_imprecise_rates() {
        for rate in [
            "0",
            "0.000000000000000000",
            "-35.5",
            "abc",
            "",
            "1.2.3",
            ".5",
            "5.",
            "0.0000000000000000001",
            "35.5000000000000000001",
        ] {
            assert_eq!(
                error_code(&fx_usd_units(1, rate).err().expect("rate must be rejected")),
                "MANUAL_RATE_REQUIRED",
                "should reject rate {rate:?}"
            );
        }
    }
}

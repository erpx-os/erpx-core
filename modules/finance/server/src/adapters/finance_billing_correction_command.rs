//! Native Finance billing-correction and billing-revision
//! commands.
//!
//! Owner successors of the retained TS chains
//! `application/billing-corrections.ts` (`prepareBillingCorrection`
//! / `decideBillingCorrection` over
//! `adapters/finance-billing-corrections.ts`) and the revision
//! branch of `prepareBusinessBilling` /
//! `prepareBusinessBillingRevision` in
//! `application/business-contracts.ts` for
//! `POST .../finance/business-bills/{id}/corrections` (201),
//! `POST .../finance/billing-corrections/{id}/post|reject` (200)
//! and `POST .../finance/business-bills/{id}/revisions` (201).
//! The reads execute the registered plans
//! `finance_rd_contract_parent_bill_row`,
//! `finance_rd_contract_child_bill`, `finance_rd_contract_point`,
//! `finance_rd_billing_correction_invoice_row`,
//! `finance_rd_contract_open_period`,
//! `commerce_rd_billing_correction_external_credit`,
//! `finance_rd_billing_correction_recognition_runs`,
//! `finance_rd_billing_correction_journal_lines`,
//! `finance_rd_billing_correction_allocations`,
//! `finance_rd_billing_correction_exists`,
//! `finance_rd_billing_correction_point`,
//! `finance_rd_contract_billing_run`,
//! `finance_rd_contract_posted_credit`,
//! `finance_rd_contract_recognition_exists`,
//! `finance_rd_contract_bill_contract_id`, the C5b configuration
//! plans, `finance_rd_fin2_postable_invoice`,
//! `finance_rd_money_reversal_source` and
//! `finance_rd_money_carry_source` verbatim on the caller's
//! serializable unit. Billing math is the C5b port
//! (`contract_billing_calculation` in
//! `finance_business_contract_command`).
//!
//! Write shape: every write executes with typed binds on the
//! caller's unit using the exact admitted statement SQL
//! (`billing_correction_insert`, `billing_correction_reject`,
//! `billing_invoice_paid`, `billing_correction_post`,
//! `billing_refund_obligation`, `billing_recognition_reverse`,
//! `billing_invoice_created_by`, `billing_run_approve`,
//! `prepare_bill`, `void_contract_invoice`, `finance_stmt_17`,
//! `finance_stmt_18`, `finance_stmt_19`,
//! `money_snapshot_insert`, `money_snapshot_insert2`,
//! `money_snapshot_insert3`;
//! `modules/collaboration/server/src/adapters/notification_statement.rs`,
//! `adapters/finance_owner_write.rs`), and each workflow receipt
//! envelope is committed through the admitted
//! `finance_command_receipt` kind with the retained TS
//! `nativeFinanceCommit` values
//! `[operation, recordId, version, userId, now, command, receipt, key]`
//! (landed C2/C3 shape). Record ids are the TS key-derived ids
//! (`billing-correction-{key}`, `business-bill-{key}`,
//! `refund-{correctionId}`, `owned-reversal-{key}`).
//! Correction decide-post stages, in TS order on this one unit:
//! the credit journal (swapped original invoice lines), one owned
//! reversal per posted recognition run, the credit-total money
//! reversal snapshot, the paid invoice + posted correction (+
//! refund obligation and its notification) with decision
//! evidence, the replacement billing revision (owner-credit
//! form), creator reassignment and the replacement invoice post
//! (or the no-charge approval). Composition owns the session,
//! the `finance.write`/`finance.approve` permissions, the
//! `finance.accounting` purchase decisions (settle-existing for
//! all three operations; the TS wrappers pass no capability, so
//! the purchase-boundary default applies) and the serializable
//! unit; this module rechecks the decided facts, the Company
//! (no branch/department) scope, the `business_contracts` tool
//! gate and the retained guard conditions through its row reads.
use super::finance_business_contract_command::{
    BillingCalculationResult, BusinessBillingInput, BusinessContractInput,
    BusinessObligationInput, BusinessPricingInput, PreparedBusinessBilling,
    PreparedBusinessContract, contract_billing_calculation, validate_billing_input,
    validate_contract_input,
};
use super::company_money_read::company_currency_scales;
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::money_snapshot::money_snapshot_scale;
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use crate::domain::money::{
    decimal_to_units, decimal_units_with_max, half_away, js_trim, units_to_decimal,
};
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

pub(crate) type Error = PgTransactionError<BusinessError>;

const RECEIPT_KIND: &str = "finance_command_receipt";
const MAX_SAFE: i64 = 9_007_199_254_740_991;
const PREPARE_OPERATION: &str = "finance.billing-correction.prepare";
const REVISE_OPERATION: &str = "finance.business-billing.revise";

/// Organization-id actor for the owner fingerprint and the
/// independent-approver rule. Carries no session proof.
#[derive(Clone, Debug)]
pub struct FinanceBillingCorrectionCommandActor {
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
/// `finance.approve` grants and the purchase decision
/// (`withFinancePurchasedCommand`, settle-existing). When package
/// enforcement is disabled the purchase fact is ignored, exactly
/// like the TS boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinanceBillingCorrectionCommandFacts {
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// Correction prepare wire input (`billingCorrectionSchema` =
/// `billingRevisionSchema` + invoiceExpectedVersion/number/
/// periodId/entryDate, strict). `billing` is the nested billing
/// shape without `expectedVersion`.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BillingCorrectionInput {
    #[serde(deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_u64")]
    pub expected_version: u64,
    #[serde(deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_u64")]
    pub invoice_expected_version: u64,
    pub billing: BillingRevisionBillingInput,
    #[serde(default)]
    pub pricing: Option<BusinessPricingInput>,
    #[serde(default)]
    pub obligations: Option<Vec<BusinessObligationInput>>,
    pub reason: String,
    pub number: String,
    pub period_id: String,
    pub entry_date: String,
}

/// Nested billing shape of `billingRevisionSchema`
/// (`businessBillingSchema` without `expectedVersion`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BillingRevisionBillingInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month: Option<String>,
    pub invoice_date: String,
    pub due_date: String,
    #[serde(default, deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_u64")]
    pub usage_units: u64,
    #[serde(default)]
    pub usage_evidence: String,
}

/// Billing revision wire input (`billingRevisionSchema`, strict).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BillingRevisionInput {
    #[serde(deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_u64")]
    pub expected_version: u64,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_optional_safe_u64"
    )]
    pub invoice_expected_version: Option<u64>,
    pub billing: BillingRevisionBillingInput,
    #[serde(default)]
    pub pricing: Option<BusinessPricingInput>,
    #[serde(default)]
    pub obligations: Option<Vec<BusinessObligationInput>>,
    pub reason: String,
}

/// Correction decision wire input
/// (`billingCorrectionDecisionSchema`, strict; reason 10..2000,
/// unlike the 3..2000 business decision).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BillingCorrectionDecisionInput {
    #[serde(deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_u64")]
    pub expected_version: u64,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedBillingCorrectionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub result: BillingCalculationResult,
    pub credit_total: String,
    pub source_hash: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecidedBillingCorrectionRejectResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PostedBillingCorrectionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub credit_journal_id: String,
    pub replacement_bill_id: String,
    pub credited_minor: i64,
    pub refund_minor: i64,
    pub refund_id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedBusinessBillRevisionResult {
    pub id: String,
    pub invoice_id: Option<String>,
    pub source_hash: String,
    pub result: BillingCalculationResult,
    pub status: String,
}

struct BillRow {
    id: String,
    contract_id: String,
    version: i64,
    billing_key: String,
    service_from: String,
    service_to: String,
    input_json: String,
    result_json: String,
    source_hash: String,
    invoice_id: Option<String>,
    contract_content_json: Option<String>,
    bill_edition: i64,
}

struct ContractRow {
    id: String,
    root_id: String,
    version: i64,
    status: String,
    content_json: String,
    source_hash: String,
}

struct InvoiceRow {
    id: String,
    version: i64,
    status: String,
    journal_status: String,
    journal_id: Option<String>,
    kind: String,
    currency: String,
    chart_id: String,
    debit_account_id: String,
    credit_account_id: String,
    line_revision: i64,
    subtotal_minor: i64,
    tax_minor: i64,
    total_minor: i64,
    base_total_minor: i64,
    outstanding_minor: i64,
    base_outstanding_minor: i64,
    fx_rate_micros: i64,
    posted_date: String,
    party_id: String,
    invoice_number: String,
}

struct CorrectionRow {
    billing_run_id: String,
    number: String,
    input_json: String,
    source_hash: String,
    prepared_by: String,
    status: String,
    version: i64,
}

struct RecognitionRunRow {
    id: String,
    status: String,
    entry_date: String,
    journal_id: Option<String>,
    version: i64,
}

struct JournalLineEvidence {
    journal_id: String,
    account_id: String,
    description: String,
    debit_minor: i64,
    credit_minor: i64,
    dimension_json: String,
}

/// One journal line draft (minor units, transaction currency;
/// functional currency equals it under the two-decimal scale
/// gate, the landed instrument shape).
#[derive(Clone, Debug)]
pub(crate) struct JournalLineDraft {
    pub account_id: String,
    pub description: String,
    pub debit_minor: i64,
    pub credit_minor: i64,
    pub dimensions_json: String,
}

pub(crate) struct ConfigurationAccount {
    pub id: String,
    pub category: String,
    pub control_kind: String,
    pub currency: String,
    pub version: i64,
}

pub(crate) struct ConfigurationTaxCode {
    pub id: String,
    pub code: String,
    pub rate_micros: i64,
    pub effective_from: Option<String>,
    pub effective_to: Option<String>,
}

/// Typed projection of the TS `businessContractConfiguration`
/// return, in plan column order (draft-defined hash input; see
/// the lane REPORT decision D8).
pub(crate) struct ConfigurationEvidence {
    pub chart_id: String,
    pub chart_base_currency: String,
    pub chart_status: String,
    pub accounts: Vec<ConfigurationAccount>,
    pub party_version: i64,
    pub tax_code: Option<ConfigurationTaxCode>,
    pub dimensions: BTreeMap<String, String>,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_BILLING_CORRECTION_COMMAND_UNAVAILABLE",
        "The billing correction command is unavailable.",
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
    let kind = if status == 403 {
        FailureKind::Forbidden
    } else if status == 404 {
        FailureKind::NotFound
    } else if status == 409 {
        FailureKind::Conflict
    } else {
        FailureKind::InvalidInput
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

/// Snapshot lock for every table these commands read or write,
/// including `commerce_returns` for the cross-owner external
/// credit probe and `staff_notifications` for the refund notice.
pub async fn lock_finance_billing_correction_command_sources(
    c: &mut PgConnection,
) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_billing_corrections,finance_business_billing_runs,finance_business_contracts,finance_recognition_runs,finance_invoices,finance_invoice_line_versions,money_transaction_snapshots,finance_journals,finance_journal_lines,finance_accounts,finance_parties,finance_charts,finance_periods,finance_book_rules,finance_dimension_definitions,finance_dimension_values,finance_tax_codes,finance_company_tools,finance_allocations,finance_payments,finance_refund_obligations,decision_evidence,commerce_returns,staff_notifications IN SHARE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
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

fn valid_month(value: &str) -> bool {
    value.chars().count() == 7
        && value.as_bytes().get(4) == Some(&b'-')
        && value.get(0..4).is_some_and(|year| {
            year.bytes().all(|byte| byte.is_ascii_digit())
        })
        && matches!(value.get(5..7), Some("01"|"02"|"03"|"04"|"05"|"06"|"07"|"08"|"09"|"10"|"11"|"12"))
}

fn trimmed_in_range(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    (min..=max).contains(&utf16_len(trimmed)).then(|| trimmed.to_owned())
}

/// Structural mirror of `billingRevisionBillingInput` (the
/// nested `businessBillingSchema` without `expectedVersion`):
/// month shape, real dates, usage bounds. Returns the trimmed
/// usage evidence. Deep pricing/obligation rules are enforced
/// after the merge by `validate_contract_input`.
fn validate_revision_billing(
    billing: &BillingRevisionBillingInput,
) -> Result<String, Error> {
    let fail = || invalid("VALIDATION_FAILED", "Review the billing revision details.");
    if let Some(month) = &billing.month
        && !valid_month(month) {
            return Err(fail());
        }
    if !valid_date(&billing.invoice_date) || !valid_date(&billing.due_date) {
        return Err(fail());
    }
    if billing.usage_units > 1_000_000_000 {
        return Err(fail());
    }
    let evidence = js_trim(&billing.usage_evidence).to_owned();
    if utf16_len(&evidence) > 2000 {
        return Err(fail());
    }
    Ok(evidence)
}

fn check_positive_u64(value: u64) -> Result<i64, Error> {
    i64::try_from(value)
        .ok()
        .filter(|version| *version >= 1)
        .ok_or_else(|| invalid("VALIDATION_FAILED", "Review the billing revision details."))
}

/// Mirror `billingCorrectionSchema` structural bounds (the
/// merged-content superRefine runs later in `stored_content`).
pub fn validate_correction_input(
    input: &BillingCorrectionInput,
) -> Result<(), Error> {
    let fail = || invalid("VALIDATION_FAILED", "Review the billing correction details.");
    check_positive_u64(input.expected_version)?;
    check_positive_u64(input.invoice_expected_version)?;
    validate_revision_billing(&input.billing)?;
    if trimmed_in_range(&input.reason, 3, 2000).is_none()
        || utf16_len(input.number.trim()) < 1
        || utf16_len(input.number.trim()) > 100
        || utf16_len(&input.period_id) < 1
        || !valid_date(&input.entry_date)
    {
        return Err(fail());
    }
    Ok(())
}

/// Mirror `billingRevisionSchema` structural bounds.
pub fn validate_revision_input(input: &BillingRevisionInput) -> Result<(), Error> {
    let fail = || invalid("VALIDATION_FAILED", "Review the billing revision details.");
    check_positive_u64(input.expected_version)?;
    if let Some(version) = input.invoice_expected_version {
        check_positive_u64(version)?;
    }
    validate_revision_billing(&input.billing)?;
    if trimmed_in_range(&input.reason, 3, 2000).is_none() {
        return Err(fail());
    }
    Ok(())
}

/// Mirror `billingCorrectionDecisionSchema` (reason 10..2000).
pub fn validate_correction_decision_input(
    input: &BillingCorrectionDecisionInput,
) -> Result<(), Error> {
    check_positive_u64(input.expected_version)?;
    if trimmed_in_range(&input.reason, 10, 2000).is_none() {
        return Err(invalid(
            "VALIDATION_FAILED",
            "Review the billing correction decision.",
        ));
    }
    Ok(())
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn optional_string(value: &Option<String>) -> String {
    value.as_ref().map_or_else(|| "null".to_owned(), |text| json_string(text))
}

pub(crate) fn dimensions_json(dimensions: &BTreeMap<String, String>) -> String {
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

fn revision_billing_json(billing: &BillingRevisionBillingInput, evidence: &str) -> String {
    let month = billing.month.as_ref().map_or_else(String::new, |value| {
        format!(",\"month\":{}", json_string(value))
    });
    format!(
        "{{\"invoiceDate\":{}{},\"dueDate\":{},\"usageUnits\":{},\"usageEvidence\":{}}}",
        json_string(&billing.invoice_date),
        month,
        json_string(&billing.due_date),
        billing.usage_units,
        json_string(evidence),
    )
}

fn pricing_json(pricing: &BusinessPricingInput) -> String {
    if pricing.kind == "tier" {
        let mut tiers = String::from("[");
        for (index, tier) in pricing.tiers.as_deref().unwrap_or(&[]).iter().enumerate() {
            if index > 0 {
                tiers.push(',');
            }
            let up_to = tier.up_to.map_or_else(|| "null".to_owned(), |value| value.to_string());
            tiers.push_str(&format!(
                "{{\"upTo\":{},\"unitPrice\":{}}}",
                up_to,
                json_string(&tier.unit_price)
            ));
        }
        tiers.push(']');
        format!("{{\"kind\":\"tier\",\"tiers\":{tiers}}}")
    } else {
        format!(
            "{{\"kind\":\"flat\",\"amount\":{}}}",
            json_string(pricing.amount.as_deref().unwrap_or_default())
        )
    }
}

fn obligations_json(obligations: &[BusinessObligationInput]) -> String {
    let mut out = String::from("[");
    for (index, obligation) in obligations.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        let mut milestones = String::from("[");
        for (mindex, milestone) in obligation.milestones.iter().enumerate() {
            if mindex > 0 {
                milestones.push(',');
            }
            milestones.push_str(&format!(
                "{{\"date\":{},\"weight\":{}}}",
                json_string(&milestone.date),
                milestone.weight,
            ));
        }
        milestones.push(']');
        out.push_str(&format!(
            "{{\"key\":{},\"name\":{},\"standalonePrice\":{},\"revenueAccountId\":{},\"mode\":{},\"milestones\":{}}}",
            json_string(&obligation.key),
            json_string(&obligation.name),
            json_string(&obligation.standalone_price),
            json_string(&obligation.revenue_account_id),
            json_string(&obligation.mode),
            milestones,
        ));
    }
    out.push(']');
    out
}

/// Canonical TS-parsed input JSON (Zod output key order with
/// defaults materialized: usageUnits/usageEvidence always
/// present, optional fields only when supplied).
fn correction_input_json(input: &BillingCorrectionInput, evidence: &str) -> String {
    let pricing = input.pricing.as_ref().map_or_else(String::new, |value| {
        format!(",\"pricing\":{}", pricing_json(value))
    });
    let obligations = input.obligations.as_ref().map_or_else(String::new, |value| {
        format!(",\"obligations\":{}", obligations_json(value))
    });
    format!(
        "{{\"expectedVersion\":{},\"invoiceExpectedVersion\":{},\"billing\":{}{}{},\"reason\":{},\"number\":{},\"periodId\":{},\"entryDate\":{}}}",
        input.expected_version,
        input.invoice_expected_version,
        revision_billing_json(&input.billing, evidence),
        pricing,
        obligations,
        json_string(&input.reason),
        json_string(&input.number),
        json_string(&input.period_id),
        json_string(&input.entry_date),
    )
}

fn correction_request_json(bill_id: &str, input: &BillingCorrectionInput, evidence: &str) -> String {
    format!(
        "{{\"billId\":{},\"expectedVersion\":{}",
        json_string(bill_id),
        input.expected_version,
    ) + &correction_input_json(input, evidence)[correction_input_json(input, evidence).find(',').unwrap_or(0)..]
}

fn revision_input_json(input: &BillingRevisionInput, evidence: &str) -> String {
    let invoice_version = input.invoice_expected_version.map_or_else(String::new, |value| {
        format!(",\"invoiceExpectedVersion\":{value}")
    });
    let pricing = input.pricing.as_ref().map_or_else(String::new, |value| {
        format!(",\"pricing\":{}", pricing_json(value))
    });
    let obligations = input.obligations.as_ref().map_or_else(String::new, |value| {
        format!(",\"obligations\":{}", obligations_json(value))
    });
    format!(
        "{{\"expectedVersion\":{}{},\"billing\":{}{}{},\"reason\":{}}}",
        input.expected_version,
        invoice_version,
        revision_billing_json(&input.billing, evidence),
        pricing,
        obligations,
        json_string(&input.reason),
    )
}

/// TS `billingRevisionRequest`: `{parentId, ...parsed fields}`.
fn revision_request_json(parent_id: &str, input: &BillingRevisionInput, evidence: &str) -> String {
    format!(
        "{{\"parentId\":{},\"expectedVersion\":{}",
        json_string(parent_id),
        input.expected_version,
    ) + &revision_input_json(input, evidence)[revision_input_json(input, evidence).find(',').unwrap_or(0)..]
}

fn correction_decision_json(decision: &BillingCorrectionDecisionInput) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{}}}",
        decision.expected_version,
        json_string(&decision.reason),
    )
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

pub(crate) fn sha256_hex(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn fingerprint(
    actor: &FinanceBillingCorrectionCommandActor,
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

fn authority_value(actor: &FinanceBillingCorrectionCommandActor) -> Value {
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

fn authorize_purchase(facts: &FinanceBillingCorrectionCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    Ok(())
}

fn authorize_write(facts: &FinanceBillingCorrectionCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    Ok(())
}

fn authorize_decide(facts: &FinanceBillingCorrectionCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_approve_permission {
        return Err(permission_required());
    }
    Ok(())
}

/// TS correction `companyActor`: Company Finance authority only
/// (no branch or department scope), after the permission check.
fn require_company_scope(actor: &FinanceBillingCorrectionCommandActor) -> Result<(), Error> {
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(rule(
            403,
            "COMPANY_FINANCE_REQUIRED",
            "A posted billing correction requires Company Finance authority.",
        ));
    }
    Ok(())
}

fn same_person(actor: &FinanceBillingCorrectionCommandActor, prepared_by: &str) -> bool {
    actor.user_id == prepared_by
        || actor
            .person_user_ids
            .iter()
            .any(|linked| linked == prepared_by)
}

fn actor_coherent(actor: &FinanceBillingCorrectionCommandActor) -> bool {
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

/// Prepare replay (TS `replayCommand` port).
async fn replay_stored(
    c: &mut PgConnection,
    actor: &FinanceBillingCorrectionCommandActor,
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

/// Decide replay (TS `reviewReplay` port): binds the target id.
async fn replay_decide(
    c: &mut PgConnection,
    actor: &FinanceBillingCorrectionCommandActor,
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
    actor: &FinanceBillingCorrectionCommandActor,
    input: ReceiptCommit<'_, T>,
) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let ReceiptCommit {
        operation,
        record_id,
        version,
        request_hash,
        command,
        now,
        result,
    } = input;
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

async fn commerce_plan_sql(kind: &str, binds: usize) -> Result<String, Error> {
    let plan = erpx_commerce_server::public::native_commerce_read_sql::read_statement(kind)
        .ok_or_else(unavailable)?;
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
    let row = query.fetch_optional(&mut *c).await?;
    Ok(row.is_some())
}

pub(crate) async fn scale_gate(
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

pub(crate) async fn require_business_contracts_tool(
    c: &mut PgConnection,
    company: &str,
) -> Result<(), Error> {
    let sql = plan_sql("finance_rd_company_tool_enabled", 2).await?;
    let enabled = read_exists(c, sql, vec![company, "business_contracts"]).await?;
    if !enabled {
        return Err(tool_disabled());
    }
    Ok(())
}

pub(crate) async fn fresh_id(c: &mut PgConnection) -> Result<String, Error> {
    let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
        .fetch_one(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    Ok(id)
}

/// Parse retained contract content and apply the TS merge
/// (`{...parsed, ...(pricing ? {pricing} : {}), ...(obligations ?
/// {obligations} : {})}` then `businessContractSchema.parse`).
/// Malformed stored content fails closed 503 (the TS Zod throw
/// surface is probed; see the lane REPORT).
pub(crate) fn stored_content(
    content_json: &str,
    pricing: Option<&BusinessPricingInput>,
    obligations: Option<&[BusinessObligationInput]>,
) -> Result<PreparedBusinessContract, Error> {
    let mut value: Value = serde_json::from_str(content_json).map_err(|_| unavailable())?;
    let object = value.as_object_mut().ok_or_else(unavailable)?;
    if let Some(pricing) = pricing {
        let parsed: Value = serde_json::from_str(&pricing_json(pricing)).map_err(|_| unavailable())?;
        object.insert("pricing".to_owned(), parsed);
    }
    if let Some(obligations) = obligations {
        let parsed: Value =
            serde_json::from_str(&obligations_json(obligations)).map_err(|_| unavailable())?;
        object.insert("obligations".to_owned(), parsed);
    }
    let input: BusinessContractInput = serde_json::from_value(value).map_err(|_| unavailable())?;
    validate_contract_input(&input).map_err(|_| unavailable())
}

/// Canonical merged-content JSON written to the revision bill's
/// `contract_content_json` (C5b `contract_input_json` shape via
/// the validated prepared contract fields).
fn prepared_content_json(contract: &PreparedBusinessContract) -> String {
    let pricing = if contract.pricing_kind == "tier" {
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
    } else {
        format!(
            "{{\"kind\":\"flat\",\"amount\":{}}}",
            json_string(contract.flat_amount.as_deref().unwrap_or_default())
        )
    };
    let tax_code = contract.tax_code.as_ref().map_or_else(String::new, |value| {
        format!(",\"taxCode\":{}", json_string(value))
    });
    let tax_account = contract
        .tax_account_id
        .as_ref()
        .map_or_else(String::new, |value| {
            format!(",\"taxAccountId\":{}", json_string(value))
        });
    let parent = contract.parent_id.as_ref().map_or_else(String::new, |value| {
        format!(",\"parentId\":{}", json_string(value))
    });
    let mut obligations = String::from("[");
    for (index, obligation) in contract.obligations.iter().enumerate() {
        if index > 0 {
            obligations.push(',');
        }
        let mut milestones = String::from("[");
        for (mindex, milestone) in obligation.milestones.iter().enumerate() {
            if mindex > 0 {
                milestones.push(',');
            }
            milestones.push_str(&format!(
                "{{\"date\":{},\"weight\":{}}}",
                json_string(&milestone.date),
                milestone.weight,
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
        "{{\"chartId\":{},\"partyId\":{},\"number\":{},\"name\":{},\"currency\":{},\"startDate\":{},\"endDate\":{}{},\"reason\":{},\"cycle\":{},\"pricing\":{},\"receivableAccountId\":{},\"deferredAccountId\":{},\"taxBps\":{}{}{},\"dimensions\":{},\"obligations\":{}}}",
        json_string(&contract.chart_id),
        json_string(&contract.party_id),
        json_string(&contract.number),
        json_string(&contract.name),
        json_string(&contract.currency),
        json_string(&contract.start_date),
        json_string(&contract.end_date),
        parent,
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

/// TS `businessContractConfiguration`: scale gate first, then
/// the active primary-book chart, the secondary-rule probe, the
/// distinct mapped accounts, the active customer, the
/// registered dimensions and the ordinary VAT code (C5b shape).
pub(crate) async fn configuration_evidence(
    c: &mut PgConnection,
    company: &str,
    contract: &PreparedBusinessContract,
) -> Result<ConfigurationEvidence, Error> {
    scale_gate(c, company, &contract.currency).await?;
    let chart_sql = plan_sql("finance_rd_contract_chart_point", 2).await?;
    let chart = sqlx::query(sqlx::AssertSqlSafe(chart_sql))
        .bind(&contract.chart_id)
        .bind(company)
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
    if read_exists(c, secondary_sql, vec![company, &contract.chart_id]).await? {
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
        .bind(company)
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
            version: row.try_get("version")?,
        });
    }
    let by_id = |id: &str| accounts.iter().find(|account| account.id == id);
    let mapping_ok = accounts.len() == ids.len()
        && accounts
            .iter()
            .all(|account| account.currency.as_str() == contract.currency.as_str())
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
        .bind(company)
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
        .bind(company)
        .fetch_all(&mut *c)
        .await?;
    let mut definitions = Vec::with_capacity(dimension_rows.len());
    for row in &dimension_rows {
        definitions.push((
            row.try_get::<String, _>("id")?,
            row.try_get::<String, _>("code")?,
            row.try_get::<i64, _>("required")
                .map(|value| value != 0)
                .unwrap_or_else(|_| row.try_get::<bool, _>("required").unwrap_or(false)),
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
            match value {
                Some(value) => {
                    if !read_exists(
                        c,
                        value_sql.clone(),
                        vec![company, dimension_id, value],
                    )
                    .await?
                    {
                        return Err(rule(
                            422,
                            "DIMENSION_VALUE_REQUIRED",
                            "Complete the Company's active reporting dimensions.",
                        ));
                    }
                }
                None => {
                    return Err(rule(
                        422,
                        "DIMENSION_VALUE_REQUIRED",
                        "Complete the Company's active reporting dimensions.",
                    ));
                }
            }
        }
    }
    let mut tax_code = None;
    if contract.tax_bps != 0 {
        let tax_sql = plan_sql("finance_rd_contract_tax_code", 5).await?;
        let code = contract.tax_code.as_deref().unwrap_or_default();
        let row = sqlx::query(sqlx::AssertSqlSafe(tax_sql))
            .bind(company)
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
            effective_from: row.try_get("effective_from").ok(),
            effective_to: row.try_get("effective_to").ok(),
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

pub(crate) fn configuration_projection(evidence: &ConfigurationEvidence) -> String {
    let mut accounts = String::from("[");
    for (index, account) in evidence.accounts.iter().enumerate() {
        if index > 0 {
            accounts.push(',');
        }
        accounts.push_str(&format!(
            "{{\"id\":{},\"category\":{},\"control_kind\":{},\"currency\":{},\"version\":{}}}",
            json_string(&account.id),
            json_string(&account.category),
            json_string(&account.control_kind),
            json_string(&account.currency),
            account.version,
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
                optional_string(&code.effective_from),
                optional_string(&code.effective_to),
            )
        },
    );
    format!(
        "{{\"chartId\":{},\"chartBaseCurrency\":{},\"chartStatus\":{},\"accounts\":{},\"partyVersion\":{},\"taxCode\":{},\"dimensions\":{}}}",
        json_string(&evidence.chart_id),
        json_string(&evidence.chart_base_currency),
        json_string(&evidence.chart_status),
        accounts,
        evidence.party_version,
        tax_code,
        dimensions_json(&evidence.dimensions),
    )
}

pub(crate) struct PeriodRow {
    pub start_date: String,
    pub end_date: String,
    pub state: String,
}

pub(crate) async fn read_period(
    c: &mut PgConnection,
    period_id: &str,
    company: &str,
) -> Result<Option<PeriodRow>, Error> {
    let sql = plan_sql("finance_rd_engine_period", 2).await?;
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

/// Validate one posted journal (landed instrument shape: active
/// chart in the transaction currency, open period covering the
/// date with no closed-period cover, two-decimal scales, balanced
/// one-sided lines, active chart accounts) and return its
/// TS-derived ids (`journal-{key}` / `J-{key}`).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn validate_journal(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
    period_id: &str,
    entry_date: &str,
    currency: &str,
    lines: &[JournalLineDraft],
    key: &str,
) -> Result<(String, String), Error> {
    let chart_sql = plan_sql("finance_rd_active_chart_base_currency", 2).await?;
    let chart = sqlx::query(sqlx::AssertSqlSafe(chart_sql))
        .bind(chart_id)
        .bind(company)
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
    let period = read_period(c, period_id, company).await?;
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
    let cover_sql = plan_sql("finance_rd_journal_closed_period_cover", 2).await?;
    if read_exists(c, cover_sql, vec![company, entry_date]).await? {
        return Err(conflict(
            "PERIOD_CLOSED",
            "This date is covered by a closed or closing Company period. Use the next open date or independently reopen the period.",
        ));
    }
    scale_gate(c, company, currency).await?;
    scale_gate(c, company, &base_currency).await?;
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
    let accounts_sql = plan_sql("finance_rd_journal_active_account_ids", 3).await?;
    let valid = sqlx::query(sqlx::AssertSqlSafe(accounts_sql))
        .bind(company)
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
    Ok((format!("journal-{key}"), format!("J-{key}")))
}

/// Validate, then insert one posted journal with its lines
/// (typed binds, landed instrument SQL shape).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn insert_posted_journal(
    c: &mut PgConnection,
    company: &str,
    user_id: &str,
    chart_id: &str,
    period_id: &str,
    entry_date: &str,
    currency: &str,
    source_type: &str,
    source_id: &str,
    memo: &str,
    lines: &[JournalLineDraft],
    key: &str,
    now: i64,
) -> Result<String, Error> {
    let (journal_id, number) =
        validate_journal(c, company, chart_id, period_id, entry_date, currency, lines, key)
            .await?;
    let result = sqlx::query(
        "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,is_opening,status,created_by,posted_by,posted_at,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18)",
    )
    .bind(&journal_id)
    .bind(company)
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
    .bind(user_id)
    .bind(user_id)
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

/// TS `prepareOwnedJournalReversal` typed equivalent: posted
/// source journal for (source_type, source_id), reversal date on
/// or after the source, open period; inserts the reversal
/// journal (`REV-{key}`, source_type `reversal` except the
/// book-adjustment passthrough), swapped lines, and flips the
/// source to `reversed`. Returns `owned-reversal-{key}`.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn insert_owned_reversal(
    c: &mut PgConnection,
    company: &str,
    user_id: &str,
    source_journal_id: &str,
    source_type: &str,
    source_id: &str,
    period_id: &str,
    entry_date: &str,
    reason: &str,
    key: &str,
    now: i64,
) -> Result<String, Error> {
    let source_sql = plan_sql("finance_rd_owned_reversal_source_journal", 4).await?;
    let source = sqlx::query(sqlx::AssertSqlSafe(source_sql))
        .bind(source_journal_id)
        .bind(company)
        .bind(source_type)
        .bind(source_id)
        .fetch_optional(&mut *c)
        .await?;
    let Some(source) = source else {
        return Err(conflict(
            "SOURCE_JOURNAL_CHANGED",
            "The originating journal is unavailable for reversal.",
        ));
    };
    let source_entry_date: String = source.try_get("entry_date")?;
    if entry_date < source_entry_date.as_str() {
        return Err(invalid(
            "REVERSAL_BEFORE_SOURCE",
            "Reverse on or after the original accounting date.",
        ));
    }
    let period = read_period(c, period_id, company).await?;
    let period_open = period.as_ref().is_some_and(|period| {
        period.state == "open"
            && entry_date >= period.start_date.as_str()
            && entry_date <= period.end_date.as_str()
    });
    if !period_open {
        return Err(conflict(
            "PERIOD_CLOSED",
            "The accounting period does not accept postings.",
        ));
    }
    let reversal_id = format!("owned-reversal-{key}");
    let journal_source_type = if source_type == "book_adjustment" {
        "book_adjustment"
    } else {
        "reversal"
    };
    let inserted = sqlx::query(
        "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,status,created_by,posted_by,posted_at,created_at,updated_at) SELECT $1,company_id,chart_id,$2,$3,$4,currency,fx_rate_micros,$5,id,$6,'posted',$7,$8,$9,$10,$11 FROM finance_journals WHERE id=$12 AND company_id=$13",
    )
    .bind(&reversal_id)
    .bind(period_id)
    .bind(format!("REV-{key}"))
    .bind(entry_date)
    .bind(journal_source_type)
    .bind(reason)
    .bind(user_id)
    .bind(user_id)
    .bind(now)
    .bind(now)
    .bind(now)
    .bind(source_journal_id)
    .bind(company)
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
    .bind(source_journal_id)
    .execute(&mut *c)
    .await?;
    if lines.rows_affected() == 0 {
        return Err(unavailable());
    }
    let reversed = sqlx::query(
        "UPDATE finance_journals SET status='reversed',version=version+1,reversed_by=$1,reversed_at=$2,updated_at=$3 WHERE id=$4",
    )
    .bind(user_id)
    .bind(now)
    .bind(now)
    .bind(source_journal_id)
    .execute(&mut *c)
    .await?;
    if reversed.rows_affected() != 1 {
        return Err(unavailable());
    }
    Ok(reversal_id)
}

/// Retained-layout decision evidence row (9-bind
/// `decision_evidence` insert, workflow owner shape).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn decision_evidence_insert(
    c: &mut PgConnection,
    id: &str,
    command_id: &str,
    record_id: &str,
    action: &str,
    actor_id: &str,
    assignment_id: &str,
    reviewed_version: i64,
    input_digest: &str,
    now: i64,
) -> Result<(), Error> {
    let result = sqlx::query(
        "INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(id)
    .bind(command_id)
    .bind(record_id)
    .bind(action)
    .bind(actor_id)
    .bind(assignment_id)
    .bind(reviewed_version)
    .bind(input_digest)
    .bind(now)
    .execute(&mut *c)
    .await?;
    if result.rows_affected() != 1 {
        return Err(unavailable());
    }
    Ok(())
}

fn bill_row(row: &sqlx::postgres::PgRow) -> Result<BillRow, Error> {
    Ok(BillRow {
        id: row.try_get("id")?,
        contract_id: row.try_get("contract_id")?,
        version: row.try_get("version")?,
        billing_key: row.try_get("billing_key")?,
        service_from: row.try_get("service_from")?,
        service_to: row.try_get("service_to")?,
        input_json: row.try_get("input_json")?,
        result_json: row.try_get("result_json")?,
        source_hash: row.try_get("source_hash")?,
        invoice_id: row.try_get("invoice_id")?,
        contract_content_json: row.try_get("contract_content_json")?,
        bill_edition: row.try_get("bill_edition")?,
    })
}

async fn get_bill_parent(
    c: &mut PgConnection,
    company: &str,
    bill_id: &str,
) -> Result<Option<BillRow>, Error> {
    let sql = plan_sql("finance_rd_contract_parent_bill_row", 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(bill_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| bill_row(&row)).transpose()
}

async fn has_child_bill(c: &mut PgConnection, bill_id: &str) -> Result<bool, Error> {
    let sql = plan_sql("finance_rd_contract_child_bill", 1).await?;
    read_exists(c, sql, vec![bill_id]).await
}

async fn get_contract(
    c: &mut PgConnection,
    company: &str,
    contract_id: &str,
) -> Result<Option<ContractRow>, Error> {
    let sql = plan_sql("finance_rd_contract_point", 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(contract_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(ContractRow {
            id: row.try_get("id")?,
            root_id: row.try_get("root_id")?,
            version: row.try_get("version")?,
            status: row.try_get("status")?,
            content_json: row.try_get("content_json")?,
            source_hash: row.try_get("source_hash")?,
        })
    })
    .transpose()
}

fn invoice_row(row: &sqlx::postgres::PgRow) -> Result<InvoiceRow, Error> {
    Ok(InvoiceRow {
        id: row.try_get("id")?,
        version: row.try_get("version")?,
        status: row.try_get("status")?,
        journal_status: row.try_get("journal_status")?,
        journal_id: row.try_get("journal_id")?,
        kind: row.try_get("kind")?,
        currency: row.try_get("currency")?,
        chart_id: row.try_get("chart_id")?,
        debit_account_id: row.try_get("debit_account_id")?,
        credit_account_id: row.try_get("credit_account_id")?,
        line_revision: row.try_get("line_revision")?,
        subtotal_minor: row.try_get("subtotal_minor")?,
        tax_minor: row.try_get("tax_minor")?,
        total_minor: row.try_get("total_minor")?,
        base_total_minor: row.try_get("base_total_minor")?,
        outstanding_minor: row.try_get("outstanding_minor")?,
        base_outstanding_minor: row.try_get("base_outstanding_minor")?,
        fx_rate_micros: row.try_get("fx_rate_micros")?,
        posted_date: row.try_get("posted_date")?,
        party_id: row.try_get("party_id")?,
        invoice_number: row.try_get("invoice_number")?,
    })
}

async fn get_correction_invoice(
    c: &mut PgConnection,
    company: &str,
    invoice_id: &str,
) -> Result<Option<InvoiceRow>, Error> {
    let sql = plan_sql("finance_rd_billing_correction_invoice_row", 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(invoice_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| invoice_row(&row)).transpose()
}

async fn get_recognition_runs(
    c: &mut PgConnection,
    bill_id: &str,
) -> Result<Vec<RecognitionRunRow>, Error> {
    let sql = plan_sql("finance_rd_billing_correction_recognition_runs", 1).await?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(bill_id)
        .fetch_all(&mut *c)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        out.push(RecognitionRunRow {
            id: row.try_get("id")?,
            status: row.try_get("status")?,
            entry_date: row.try_get("entry_date")?,
            journal_id: row.try_get("journal_id")?,
            version: row.try_get("version")?,
        });
    }
    Ok(out)
}

async fn get_correction_journal_lines(
    c: &mut PgConnection,
    company: &str,
    invoice_journal_id: &str,
    bill_id: &str,
) -> Result<Vec<JournalLineEvidence>, Error> {
    let sql = plan_sql("finance_rd_billing_correction_journal_lines", 3).await?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(invoice_journal_id)
        .bind(bill_id)
        .fetch_all(&mut *c)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        out.push(JournalLineEvidence {
            journal_id: row.try_get("id")?,
            account_id: row.try_get("account_id")?,
            description: row.try_get("description")?,
            debit_minor: row.try_get("debit_minor")?,
            credit_minor: row.try_get("credit_minor")?,
            dimension_json: row.try_get("dimension_json")?,
        });
    }
    Ok(out)
}

/// Allocation evidence projection for the source hash (rows are
/// only hashed by the TS source; the draft hashes ids/statuses).
async fn get_allocation_projection(
    c: &mut PgConnection,
    invoice_id: &str,
) -> Result<String, Error> {
    let sql = plan_sql("finance_rd_billing_correction_allocations", 1).await?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(invoice_id)
        .fetch_all(&mut *c)
        .await?;
    let mut out = String::from("[");
    for (index, row) in rows.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        let id: String = row.try_get("id")?;
        let payment_status: String = row.try_get("payment_status")?;
        out.push_str(&format!(
            "{{\"id\":{},\"paymentStatus\":{}}}",
            json_string(&id),
            json_string(&payment_status),
        ));
    }
    out.push(']');
    Ok(out)
}

async fn get_correction(
    c: &mut PgConnection,
    company: &str,
    id: &str,
) -> Result<Option<CorrectionRow>, Error> {
    let sql = plan_sql("finance_rd_billing_correction_point", 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(CorrectionRow {
            billing_run_id: row.try_get("billing_run_id")?,
            number: row.try_get("number")?,
            input_json: row.try_get("input_json")?,
            source_hash: row.try_get("source_hash")?,
            prepared_by: row.try_get("prepared_by")?,
            status: row.try_get("status")?,
            version: row.try_get("version")?,
        })
    })
    .transpose()
}

struct ParentBillRow {
    bill: BillRow,
    original_invoice_status: Option<String>,
    original_invoice_version: Option<i64>,
    original_journal_id: Option<String>,
    original_posted_at: Option<i64>,
}

async fn get_parent_bill(
    c: &mut PgConnection,
    company: &str,
    parent_id: &str,
    contract_id: &str,
) -> Result<Option<ParentBillRow>, Error> {
    let sql = plan_sql("finance_rd_contract_billing_run", 3).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(parent_id)
        .bind(company)
        .bind(contract_id)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(ParentBillRow {
            bill: bill_row(&row)?,
            original_invoice_status: row.try_get("original_invoice_status")?,
            original_invoice_version: row.try_get("original_invoice_version")?,
            original_journal_id: row.try_get("original_journal_id")?,
            original_posted_at: row.try_get("original_posted_at")?,
        })
    })
    .transpose()
}

async fn bill_contract_id(
    c: &mut PgConnection,
    company: &str,
    bill_id: &str,
) -> Result<Option<String>, Error> {
    let sql = plan_sql("finance_rd_contract_bill_contract_id", 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(bill_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| Ok(row.try_get::<String, _>("contract_id")?))
        .transpose()
}

struct CorrectionSource {
    bill: BillRow,
    contract: ContractRow,
    invoice: InvoiceRow,
    content: PreparedBusinessContract,
    config: ConfigurationEvidence,
    result: BillingCalculationResult,
    runs: Vec<RecognitionRunRow>,
    journals: Vec<JournalLineEvidence>,
    allocations_json: String,
    source_hash: String,
}

fn minor_of(decimal: &str) -> Result<i64, Error> {
    decimal_to_units(decimal, 2)
        .map_err(|_| unavailable())?
        .to_i64()
        .ok_or_else(unavailable)
}

fn posted_invoice_matches(
    invoice: &InvoiceRow,
    content: &PreparedBusinessContract,
    expected_invoice_version: i64,
    old_subtotal: &str,
    old_tax: &str,
) -> Result<bool, Error> {
    Ok(matches!(
        invoice.status.as_str(),
        "posted" | "partially_paid" | "paid"
    ) && invoice.journal_status == "posted"
        && invoice.version == expected_invoice_version
        && invoice.kind == "receivable"
        && invoice.party_id == content.party_id
        && invoice.currency == content.currency
        && invoice.chart_id == content.chart_id
        && invoice.debit_account_id == content.receivable_account_id
        && invoice.credit_account_id == content.deferred_account_id
        && invoice.line_revision == 1
        && invoice.subtotal_minor == minor_of(old_subtotal)?
        && invoice.tax_minor == minor_of(old_tax)?
        && invoice.base_total_minor == invoice.total_minor
        && invoice.base_outstanding_minor == invoice.outstanding_minor
        && invoice.fx_rate_micros == 1_000_000)
}

/// TS correction `source()`: current posted bill edition without
/// a child, retained contract evidence, merged content +
/// configuration, the posted functional-currency invoice
/// reconciled to the old result, chronology + open period, no
/// external credit, no draft/future posted recognition, and the
/// corrected calculation retaining the original window. The
/// source hash is a draft-defined typed projection (TS hashes
/// full driver rows; see REPORT D8).
async fn correction_source(
    c: &mut PgConnection,
    actor: &FinanceBillingCorrectionCommandActor,
    bill_id: &str,
    input: &BillingCorrectionInput,
    evidence: &str,
) -> Result<CorrectionSource, Error> {
    let bill = get_bill_parent(c, &actor.company_id, bill_id)
        .await?
        .ok_or_else(|| {
            rule(
                404,
                "BILLING_RUN_NOT_FOUND",
                "Billing run not found in this Company.",
            )
        })?;
    let expected_bill_version = i64::try_from(input.expected_version).map_err(|_| unavailable())?;
    if bill.version != expected_bill_version
        || bill.invoice_id.is_none()
        || has_child_bill(c, &bill.id).await?
    {
        return Err(conflict(
            "BILLING_REVISION_SOURCE_CHANGED",
            "Correct the current posted billing edition.",
        ));
    }
    let contract = get_contract(c, &actor.company_id, &bill.contract_id)
        .await?
        .ok_or_else(unavailable)?;
    if !matches!(contract.status.as_str(), "active" | "cancelled" | "superseded") {
        return Err(conflict(
            "CONTRACT_CHANGED",
            "Retained approved contract evidence is required.",
        ));
    }
    let base_content = bill
        .contract_content_json
        .as_deref()
        .unwrap_or(contract.content_json.as_str());
    let content = stored_content(
        base_content,
        input.pricing.as_ref(),
        input.obligations.as_deref(),
    )?;
    let config = configuration_evidence(c, &actor.company_id, &content).await?;
    let invoice_id = bill.invoice_id.clone().ok_or_else(unavailable)?;
    let invoice = get_correction_invoice(c, &actor.company_id, &invoice_id)
        .await?
        .ok_or_else(unavailable)?;
    let old_result: Value =
        serde_json::from_str(&bill.result_json).map_err(|_| unavailable())?;
    let old_subtotal = old_result
        .get("subtotal")
        .and_then(Value::as_str)
        .ok_or_else(unavailable)?;
    let old_tax = old_result
        .get("tax")
        .and_then(Value::as_str)
        .ok_or_else(unavailable)?;
    let invoice_ok = posted_invoice_matches(
        &invoice,
        &content,
        i64::try_from(input.invoice_expected_version).map_err(|_| unavailable())?,
        old_subtotal,
        old_tax,
    )?;
    if !invoice_ok {
        return Err(conflict(
            "BILLING_POSTED_SOURCE_CHANGED",
            "Refresh the original posted functional-currency invoice and its reconciled control balance.",
        ));
    }
    if input.entry_date.as_str() < invoice.posted_date.as_str()
        || input.billing.invoice_date != input.entry_date
        || input.billing.due_date.as_str() < input.entry_date.as_str()
    {
        return Err(rule(
            422,
            "BILLING_CORRECTION_DATE_INVALID",
            "Date the credit and replacement together, on or after the original accounting date.",
        ));
    }
    let open_sql = plan_sql("finance_rd_contract_open_period", 4).await?;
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
            "Choose an open period for the correction date.",
        ));
    }
    let credit_sql =
        commerce_plan_sql("commerce_rd_billing_correction_external_credit", 1).await?;
    if read_exists(c, credit_sql, vec![&invoice.id]).await? {
        return Err(conflict(
            "BILLING_EXTERNAL_CREDIT_EXISTS",
            "Resolve other source credits before correcting business billing.",
        ));
    }
    let runs = get_recognition_runs(c, &bill.id).await?;
    if runs.iter().any(|run| {
        run.status == "draft"
            || (run.status == "posted" && run.entry_date.as_str() > input.entry_date.as_str())
    }) {
        return Err(conflict(
            "BILLING_RECOGNITION_REVIEW_REQUIRED",
            "Resolve draft recognition and date the correction after all posted recognition.",
        ));
    }
    let journals = get_correction_journal_lines(
        c,
        &actor.company_id,
        invoice.journal_id.as_deref().unwrap_or_default(),
        &bill.id,
    )
    .await?;
    let allocations_json = get_allocation_projection(c, &invoice.id).await?;
    let billing = PreparedBusinessBilling {
        expected_version: contract.version,
        month: input.billing.month.clone(),
        invoice_date: input.billing.invoice_date.clone(),
        due_date: input.billing.due_date.clone(),
        usage_units: i64::try_from(input.billing.usage_units).map_err(|_| unavailable())?,
        usage_evidence: evidence.to_owned(),
    };
    let result = contract_billing_calculation(&content, &billing)?;
    if result.billing_key != bill.billing_key
        || result.service_from != bill.service_from
        || result.service_to != bill.service_to
    {
        return Err(rule(
            422,
            "BILLING_REVISION_WINDOW_CHANGED",
            "Retain the exact original service window.",
        ));
    }
    let mut runs_json = String::from("[");
    for (index, run) in runs.iter().enumerate() {
        if index > 0 {
            runs_json.push(',');
        }
        runs_json.push_str(&format!(
            "{{\"id\":{},\"status\":{},\"entryDate\":{}}}",
            json_string(&run.id),
            json_string(&run.status),
            json_string(&run.entry_date),
        ));
    }
    runs_json.push(']');
    let mut journals_json = String::from("[");
    for (index, line) in journals.iter().enumerate() {
        if index > 0 {
            journals_json.push(',');
        }
        journals_json.push_str(&format!(
            "{{\"journalId\":{},\"accountId\":{},\"debitMinor\":{},\"creditMinor\":{}}}",
            json_string(&line.journal_id),
            json_string(&line.account_id),
            line.debit_minor,
            line.credit_minor,
        ));
    }
    journals_json.push(']');
    let evidence_json = format!(
        "{{\"bill\":{{\"id\":{},\"version\":{},\"billingKey\":{},\"serviceFrom\":{},\"serviceTo\":{},\"sourceHash\":{}}},\"contract\":{{\"id\":{},\"version\":{},\"status\":{},\"sourceHash\":{}}},\"invoice\":{{\"id\":{},\"version\":{},\"status\":{},\"subtotalMinor\":{},\"taxMinor\":{},\"totalMinor\":{},\"outstandingMinor\":{},\"journalId\":{}}},\"runs\":{},\"journals\":{},\"allocations\":{},\"config\":{},\"content\":{},\"result\":{}}}",
        json_string(&bill.id),
        bill.version,
        json_string(&bill.billing_key),
        json_string(&bill.service_from),
        json_string(&bill.service_to),
        json_string(&bill.source_hash),
        json_string(&contract.id),
        contract.version,
        json_string(&contract.status),
        json_string(&contract.source_hash),
        json_string(&invoice.id),
        invoice.version,
        json_string(&invoice.status),
        invoice.subtotal_minor,
        invoice.tax_minor,
        invoice.total_minor,
        invoice.outstanding_minor,
        optional_string(&invoice.journal_id),
        runs_json,
        journals_json,
        allocations_json,
        configuration_projection(&config),
        prepared_content_json(&content),
        billing_calculation_json(&result),
    );
    let source_hash = sha256_hex(&evidence_json);
    Ok(CorrectionSource {
        bill,
        contract,
        invoice,
        content,
        config,
        result,
        runs,
        journals,
        allocations_json,
        source_hash,
    })
}

struct FxQuote {
    usd_units: i128,
    rate_id: Option<String>,
    used_latest_fallback: bool,
}

fn fx_usd_units(amount_minor: i64, rate: &str) -> Result<i128, Error> {
    let source = decimal_units_with_max(rate, 18, 18).map_err(|_| {
        invalid(
            "MANUAL_RATE_REQUIRED",
            "A confirmed manual currency rate is required.",
        )
    })?;
    if source.is_zero() || source.is_negative() {
        return Err(invalid(
            "MANUAL_RATE_REQUIRED",
            "A confirmed manual currency rate is required.",
        ));
    }
    let numerator = BigInt::from(amount_minor) * BigInt::from(10_u8).pow(18);
    let usd = half_away(&numerator, &source).map_err(|_| {
        invalid(
            "MANUAL_RATE_REQUIRED",
            "A confirmed manual currency rate is required.",
        )
    })?;
    usd.to_i128().ok_or_else(|| {
        invalid(
            "MONEY_OVERFLOW",
            "Money conversion exceeds its exact bounds.",
        )
    })
}

/// Manual-rate FX quote for money snapshots (landed
/// sales-invoice shape: dated rate preferred, latest confirmed
/// fallback, USD identity).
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

struct InvoiceDraftFacts {
    id: String,
    version: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct InvoiceCreateResult {
    id: String,
    total: String,
    outstanding: String,
    status: String,
    version: i64,
}

fn line_account_json(row: &sqlx::postgres::PgRow, prefix: &str) -> Result<String, Error> {
    let get = |field: &str| row.try_get::<String, &str>(format!("{prefix}{field}").as_str());
    let version: i64 = row.try_get::<i64, &str>(format!("{prefix}version").as_str())?;
    Ok(format!(
        "{{\"id\":{},\"chart_id\":{},\"code\":{},\"name\":{},\"category\":{},\"currency\":{},\"version\":{},\"status\":{}}}",
        json_string(&get("id")?),
        json_string(&get("chart_id")?),
        json_string(&get("code")?),
        json_string(&get("name")?),
        json_string(&get("category")?),
        json_string(&get("currency")?),
        version,
        json_string(&get("status")?),
    ))
}

/// TS `createInvoice` draft-create subset the billing ports call
/// (whole-document revision, `{billingKey}-invoice` nested key):
/// amount/date/tax/account gates, invoice row
/// (`finance_stmt_17`), line-mode update (`finance_stmt_18`),
/// whole-document line version and `draft:v1` snapshot, typed
/// binds plus the nested `finance.invoice.create` receipt.
#[allow(clippy::too_many_arguments)]
async fn create_billing_invoice(
    c: &mut PgConnection,
    actor: &FinanceBillingCorrectionCommandActor,
    inner_key_text: &str,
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
    let invoice_id = format!("invoice-{inner_key_text}");
    let inner_key =
        CommandKey::new(inner_key_text.to_owned()).map_err(|_| unavailable())?;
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
    scale_gate(c, &actor.company_id, currency).await?;
    let subtotal = decimal_to_units(subtotal_text, 2).map_err(|_| unavailable())?;
    let tax = decimal_to_units(tax_text, 2).map_err(|_| unavailable())?;
    let total = &subtotal + &tax;
    let (subtotal_minor, tax_minor, total_minor) = match (subtotal.to_i64(), tax.to_i64(), total.to_i64()) {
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
    let mut account_ids = vec![debit_account_id.to_owned(), credit_account_id.to_owned()];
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
    let accounts_sql = plan_sql("finance_rd_invoice_accounts_ids", 3).await?;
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
    let mut line_json_by_id: BTreeMap<String, String> = BTreeMap::new();
    let mut line_status_ok = line_rows.len() == account_ids.len();
    let mut line_charts: BTreeSet<String> = BTreeSet::new();
    for row in &line_rows {
        let id: String = row.try_get("id")?;
        let chart_id: String = row.try_get("chart_id")?;
        let status: String = row.try_get("status")?;
        let row_currency: String = row.try_get("currency")?;
        line_charts.insert(chart_id);
        if status != "active" || row_currency != currency {
            line_status_ok = false;
        }
        line_json_by_id.insert(id, line_account_json(row, "")?);
    }
    if !line_status_ok || line_charts.len() != 1 {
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
    let party_json = format!(
        "{{\"id\":{},\"code\":{},\"name\":{},\"kind\":{},\"currency\":{},\"tax_registration\":{},\"version\":{},\"status\":{}}}",
        json_string(&party.try_get::<String, _>("id")?),
        json_string(&party.try_get::<String, _>("code")?),
        json_string(&party.try_get::<String, _>("name")?),
        json_string(&party.try_get::<String, _>("kind")?),
        json_string(&party.try_get::<String, _>("currency")?),
        optional_string(&party.try_get::<Option<String>, _>("tax_registration")?),
        party.try_get::<i64, _>("version")?,
        json_string(&party.try_get::<String, _>("status")?),
    );
    let by_id = |id: &str| {
        line_json_by_id
            .get(id)
            .cloned()
            .ok_or_else(unavailable)
    };
    let snapshot = format!(
        "{{\"schema\":\"finance.invoice.line.v1\",\"companyId\":{},\"invoiceDate\":{},\"invoiceNumber\":{},\"kind\":\"receivable\",\"taxCode\":{},\"party\":{},\"netAccount\":{},\"taxAccount\":{},\"controlAccount\":{}}}",
        json_string(&actor.company_id),
        json_string(invoice_date),
        json_string(invoice_number),
        optional_string(&tax_code.map(str::to_owned)),
        party_json,
        by_id(credit_account_id)?,
        match tax_account_id {
            Some(tax_account) if tax_minor > 0 => by_id(tax_account)?,
            _ => "null".to_owned(),
        },
        by_id(debit_account_id)?,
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
        total: units_to_decimal(&total, 2).map_err(|_| unavailable())?,
        outstanding: units_to_decimal(&total, 2).map_err(|_| unavailable())?,
        status: "draft".to_owned(),
        version: 1,
    };
    let hash = fingerprint(actor, "finance.invoice.create", &invoice_id, &input_json);
    let _ = commit_receipt(
        c,
        actor,
        ReceiptCommit {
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

/// TS `snapshotMoneyReversal` for the original invoice total:
/// plan from `finance_rd_money_reversal_source`, insert3 row
/// with negated units and zero USD units.
async fn insert_money_reversal(
    c: &mut PgConnection,
    company: &str,
    correction_id: &str,
    entry_date: &str,
    amount_units: i64,
    original_invoice_id: &str,
    now: i64,
) -> Result<(), Error> {
    let sql = plan_sql("finance_rd_money_reversal_source", 4).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind("finance_invoice")
        .bind(original_invoice_id)
        .bind("total")
        .fetch_optional(&mut *c)
        .await?;
    let Some(row) = row else {
        return Err(rule(
            404,
            "MONEY_SOURCE_SNAPSHOT_NOT_FOUND",
            "The original money evidence is unavailable in this Company.",
        ));
    };
    let original_units_text: String = row.try_get("amount_units")?;
    let original_units: i128 = original_units_text.parse().map_err(|_| unavailable())?;
    if amount_units <= 0 || i128::from(amount_units) > original_units {
        return Err(invalid(
            "INVALID_REVERSAL_AMOUNT",
            "The reversal exceeds the positive original money evidence.",
        ));
    }
    let currency: String = row.try_get("currency")?;
    let currency_scale = i64::from(row.try_get::<i16, _>("currency_scale")?);
    let rate_id: Option<String> = row.try_get("fx_rate_id")?;
    let fallback: bool = row.try_get("used_latest_fallback")?;
    let result = sqlx::query(
        "INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at,original_source_type,original_source_id,original_amount_kind) VALUES($1,$2,$3,$4,$5::date,$6,$7,$8::numeric,$9::numeric,$10,$11,$12,$13,$14,$15)",
    )
    .bind(company)
    .bind("finance_billing_correction")
    .bind(correction_id)
    .bind("credit_total")
    .bind(entry_date)
    .bind(currency)
    .bind(currency_scale)
    .bind((-i128::from(amount_units)).to_string())
    .bind("0")
    .bind(rate_id.as_deref())
    .bind(fallback)
    .bind(now)
    .bind("finance_invoice")
    .bind(original_invoice_id)
    .bind("total")
    .execute(&mut *c)
    .await?;
    if result.rows_affected() != 1 {
        return Err(unavailable());
    }
    Ok(())
}

fn carry_usd(source_usd: i128, total_minor: i64, source_amount: i128) -> Result<BigInt, Error> {
    let numerator = BigInt::from(source_usd) * BigInt::from(total_minor);
    crate::domain::money::half_away(&numerator, &BigInt::from(source_amount)).map_err(|_| {
        invalid(
            "MONEY_CARRY_SOURCE_INVALID",
            "Choose a positive immutable monetary source in this Company for the handoff.",
        )
    })
}

/// Posted-money carry for the replacement invoice: when the
/// `draft:v1` snapshot exists (always for drafts this module
/// creates), insert2 `total` carried from it with proportional
/// USD rounding; otherwise a fresh `money_snapshot_insert` row
/// from the manual-rate quote (TS `legacyMoneySnapshot`).
async fn insert_posted_money_carry(
    c: &mut PgConnection,
    company: &str,
    invoice_id: &str,
    invoice_date: &str,
    currency: &str,
    total_minor: i64,
    now: i64,
) -> Result<(), Error> {
    let exists_sql = plan_sql("finance_rd_money_invoice_snapshot_exists", 3).await?;
    let has_draft = read_exists(
        c,
        exists_sql,
        vec![company, invoice_id, "draft:v1"],
    )
    .await?;
    if !has_draft {
        let money = fx_quote(c, company, currency, invoice_date, total_minor).await?;
        let result = sqlx::query(
            "INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at) VALUES($1,'finance_invoice',$2,'total',$3::date,$4,2,$5::numeric,$6::numeric,$7,$8,$9)",
        )
        .bind(company)
        .bind(invoice_id)
        .bind(invoice_date)
        .bind(currency)
        .bind(total_minor.to_string())
        .bind(money.usd_units.to_string())
        .bind(money.rate_id.as_deref())
        .bind(money.used_latest_fallback)
        .bind(now)
        .execute(&mut *c)
        .await?;
        if result.rows_affected() != 1 {
            return Err(unavailable());
        }
        return Ok(());
    }
    let sql = plan_sql("finance_rd_money_carry_source", 4).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind("finance_invoice")
        .bind(invoice_id)
        .bind("draft:v1")
        .fetch_optional(&mut *c)
        .await?;
    let Some(row) = row else {
        return Err(invalid(
            "MONEY_CARRY_SOURCE_INVALID",
            "Choose a positive immutable monetary source in this Company for the handoff.",
        ));
    };
    let source_amount_text: String = row.try_get("amount_units")?;
    let source_usd_text: String = row.try_get("usd_units")?;
    let source_amount: i128 = source_amount_text.parse().map_err(|_| unavailable())?;
    let source_usd: i128 = source_usd_text.parse().map_err(|_| unavailable())?;
    let original_source_type: Option<String> = row.try_get("original_source_type")?;
    if source_amount <= 0
        || original_source_type.is_some()
        || total_minor < 0
        || i128::from(total_minor) > source_amount
    {
        return Err(invalid(
            "MONEY_CARRY_SOURCE_INVALID",
            "Choose a positive immutable monetary source in this Company for the handoff.",
        ));
    }
    let usd = carry_usd(source_usd, total_minor, source_amount)?;
    let currency_scale = i64::from(row.try_get::<i16, _>("currency_scale")?);
    let rate_id: Option<String> = row.try_get("fx_rate_id")?;
    let fallback: bool = row.try_get("used_latest_fallback")?;
    let result = sqlx::query(
        "INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at,carried_source_type,carried_source_id,carried_amount_kind,carried_allocation_offset_units) VALUES($1,'finance_invoice',$2,'total',$3::date,$4,$5,$6::numeric,$7::numeric,$8,$9,$10,'finance_invoice',$2,'draft:v1',NULL)",
    )
    .bind(company)
    .bind(invoice_id)
    .bind(invoice_date)
    .bind(currency)
    .bind(currency_scale)
    .bind(total_minor.to_string())
    .bind(usd.to_string())
    .bind(rate_id.as_deref())
    .bind(fallback)
    .bind(now)
    .execute(&mut *c)
    .await?;
    if result.rows_affected() != 1 {
        return Err(unavailable());
    }
    Ok(())
}

fn parse_calculation(value: &Value) -> Result<BillingCalculationResult, Error> {
    let get = |field: &str| {
        value
            .get(field)
            .and_then(Value::as_str)
            .ok_or_else(unavailable)
            .map(str::to_owned)
    };
    let mut allocations = Vec::new();
    for item in value
        .get("allocations")
        .and_then(Value::as_array)
        .ok_or_else(unavailable)?
    {
        allocations.push(super::finance_business_contract_command::BillingAllocationResult {
            key: item
                .get("key")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            amount: item
                .get("amount")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
        });
    }
    let mut items = Vec::new();
    for item in value
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(unavailable)?
    {
        let text = |field: &str| {
            item.get(field)
                .and_then(Value::as_str)
                .ok_or_else(unavailable)
                .map(str::to_owned)
        };
        items.push(super::finance_business_contract_command::RecognitionItemResult {
            key: text("key")?,
            obligation_key: text("obligationKey")?,
            name: text("name")?,
            date: text("date")?,
            account_id: text("accountId")?,
            amount: text("amount")?,
        });
    }
    Ok(BillingCalculationResult {
        service_from: get("serviceFrom")?,
        service_to: get("serviceTo")?,
        billing_key: get("billingKey")?,
        subtotal: get("subtotal")?,
        tax: get("tax")?,
        total: get("total")?,
        allocations,
        items,
    })
}

fn billing_full_json(billing: &PreparedBusinessBilling) -> String {
    let month = billing.month.as_ref().map_or_else(String::new, |value| {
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

struct ReplacementRequest {
    parent_id: String,
    parent_expected_version: i64,
    invoice_expected_version: Option<i64>,
    billing: PreparedBusinessBilling,
    pricing: Option<BusinessPricingInput>,
    obligations: Option<Vec<BusinessObligationInput>>,
    reason: String,
    correction_id: Option<String>,
}

fn replacement_request_json(req: &ReplacementRequest) -> String {
    let view = BillingRevisionInput {
        expected_version: u64::try_from(req.parent_expected_version).unwrap_or(0),
        invoice_expected_version: req
            .invoice_expected_version
            .and_then(|version| u64::try_from(version).ok()),
        billing: BillingRevisionBillingInput {
            month: req.billing.month.clone(),
            invoice_date: req.billing.invoice_date.clone(),
            due_date: req.billing.due_date.clone(),
            usage_units: u64::try_from(req.billing.usage_units).unwrap_or(0),
            usage_evidence: req.billing.usage_evidence.clone(),
        },
        pricing: req.pricing.clone(),
        obligations: req.obligations.clone(),
        reason: req.reason.clone(),
    };
    revision_request_json(&req.parent_id, &view, &req.billing.usage_evidence)
}

/// Shared revision core (TS `prepareBusinessBilling` revision
/// branch): owner-credit form when `correction_id` is present
/// (posted correction), standalone unposted form otherwise
/// (parent draft invoice voided in the same unit). Guard
/// conditions are rechecked from the rows read on this unit
/// (landed C2/C3 D3 shape); the deferred DB revision guards
/// (migrations 1007/1008) still enforce the invariants at
/// commit.
async fn prepare_replacement_billing(
    c: &mut PgConnection,
    actor: &FinanceBillingCorrectionCommandActor,
    command: &CommandKey,
    contract_id: &str,
    req: &ReplacementRequest,
    now: i64,
) -> Result<PreparedBusinessBillRevisionResult, Error> {
    let id = format!("business-bill-{}", command.as_str());
    let request_json = replacement_request_json(req);
    if let Some(raw) = replay_stored(c, actor, command, REVISE_OPERATION, &request_json).await? {
        let value: Value = serde_json::from_str(&raw).map_err(|_| unavailable())?;
        return Ok(PreparedBusinessBillRevisionResult {
            id: value
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            invoice_id: value
                .get("invoiceId")
                .and_then(Value::as_str)
                .map(str::to_owned),
            source_hash: value
                .get("sourceHash")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            result: parse_calculation(value.get("result").ok_or_else(unavailable)?)?,
            status: value
                .get("status")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
        });
    }
    require_business_contracts_tool(c, &actor.company_id).await?;
    let owner_credit_prepared_by: Option<String> = match &req.correction_id {
        Some(correction_id) => {
            let sql = plan_sql("finance_rd_contract_posted_credit", 4).await?;
            let row = sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(correction_id)
                .bind(&actor.company_id)
                .bind(&actor.user_id)
                .bind(&id)
                .fetch_optional(&mut *c)
                .await?;
            let Some(row) = row else {
                return Err(conflict(
                    "BILLING_CREDIT_OWNER_REQUIRED",
                    "Replacement billing requires the independent credit owner transaction.",
                ));
            };
            let billing_run_id: String = row.try_get("billing_run_id")?;
            let prepared_by: String = row.try_get("prepared_by")?;
            if billing_run_id != req.parent_id || same_person(actor, &prepared_by) {
                return Err(conflict(
                    "BILLING_CREDIT_OWNER_REQUIRED",
                    "Replacement billing requires the independent credit owner transaction.",
                ));
            }
            Some(prepared_by)
        }
        None => None,
    };
    let contract = get_contract(c, &actor.company_id, contract_id)
        .await?
        .ok_or_else(unavailable)?;
    if !matches!(contract.status.as_str(), "active" | "cancelled" | "superseded")
        || contract.version != req.billing.expected_version
    {
        return Err(conflict(
            "CONTRACT_CHANGED",
            "Billing requires the current independently approved contract edition.",
        ));
    }
    let parent = get_parent_bill(c, &actor.company_id, &req.parent_id, contract_id)
        .await?
        .ok_or_else(|| {
            conflict(
                "BILLING_REVISION_SOURCE_CHANGED",
                "Choose the current retained billing edition and refresh its version.",
            )
        })?;
    if parent.bill.version != req.parent_expected_version
        || has_child_bill(c, &parent.bill.id).await?
    {
        return Err(conflict(
            "BILLING_REVISION_SOURCE_CHANGED",
            "Choose the current retained billing edition and refresh its version.",
        ));
    }
    if parent.bill.invoice_id.is_some()
        && parent.original_invoice_version != req.invoice_expected_version
    {
        return Err(conflict(
            "BILLING_INVOICE_CHANGED",
            "Refresh the current original invoice version before preparing a correction.",
        ));
    }
    if owner_credit_prepared_by.is_none() && parent.bill.invoice_id.is_some() {
        let unposted = matches!(
            parent.original_invoice_status.as_deref(),
            Some("draft") | Some("voided")
        ) && parent.original_journal_id.is_none()
            && parent.original_posted_at.is_none()
            && parent.original_invoice_version == req.invoice_expected_version;
        if !unposted {
            return Err(conflict(
                "BILLING_POSTED_CORRECTION_REQUIRED",
                "A posted or paid bill requires a reviewed credit/debit correction through its accounting and tax owners. This revision applies to an unposted bill.",
            ));
        }
    }
    let recognition_sql = plan_sql("finance_rd_contract_recognition_exists", 1).await?;
    if read_exists(c, recognition_sql, vec![&parent.bill.id]).await? {
        return Err(conflict(
            "BILLING_POSTED_CORRECTION_REQUIRED",
            "Resolve the owned revenue recognition before preparing a billing correction.",
        ));
    }
    let parent_input: Value =
        serde_json::from_str(&parent.bill.input_json).map_err(|_| unavailable())?;
    let parent_invoice_date = parent_input
        .get("invoiceDate")
        .and_then(Value::as_str)
        .ok_or_else(unavailable)?;
    if req.billing.invoice_date.as_str() < parent_invoice_date {
        return Err(rule(
            422,
            "BILLING_REVISION_DATE_INVALID",
            "Date the corrected bill on or after its previous invoice date.",
        ));
    }
    let base_content = parent
        .bill
        .contract_content_json
        .as_deref()
        .unwrap_or(contract.content_json.as_str());
    let content = stored_content(
        base_content,
        req.pricing.as_ref(),
        req.obligations.as_deref(),
    )?;
    let _config = configuration_evidence(c, &actor.company_id, &content).await?;
    let calculation = contract_billing_calculation(&content, &req.billing)?;
    let no_charge = decimal_to_units(&calculation.subtotal, 2)
        .map(|units| units.is_zero())
        .unwrap_or(false);
    if calculation.billing_key != parent.bill.billing_key
        || calculation.service_from != parent.bill.service_from
        || calculation.service_to != parent.bill.service_to
    {
        return Err(rule(
            422,
            "BILLING_REVISION_WINDOW_CHANGED",
            "Retain this original service window. Prepare a different month through the normal billing workflow.",
        ));
    }
    let invoice = if no_charge {
        None
    } else {
        let prefix: String = content.number.chars().take(60).collect();
        let number = format!(
            "{}-{}-b{}",
            prefix,
            calculation.billing_key,
            parent.bill.bill_edition + 1
        );
        let inner_key = format!("{}-invoice", command.as_str());
        Some(
            create_billing_invoice(
                c,
                actor,
                &inner_key,
                &content.party_id,
                &number,
                &req.billing.invoice_date,
                &req.billing.due_date,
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
        "{{\"contractId\":{},\"contractVersion\":{},\"contractHash\":{},\"input\":{},\"result\":{},\"parentBillId\":{},\"parentVersion\":{},\"parentHash\":{},\"terms\":{},\"reason\":{}}}",
        json_string(&contract.id),
        contract.version,
        json_string(&contract.source_hash),
        billing_full_json(&req.billing),
        billing_calculation_json(&calculation),
        json_string(&parent.bill.id),
        parent.bill.version,
        json_string(&parent.bill.source_hash),
        prepared_content_json(&content),
        json_string(&req.reason),
    ));
    if let Some(parent_invoice_id) = &parent.bill.invoice_id
        && owner_credit_prepared_by.is_none() {
            let voided = sqlx::query(
                "UPDATE finance_invoices SET status='voided',outstanding_minor=0,base_outstanding_minor=0,version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3",
            )
            .bind(now)
            .bind(parent_invoice_id)
            .bind(&actor.company_id)
            .execute(&mut *c)
            .await?;
            if voided.rows_affected() != 1 {
                return Err(unavailable());
            }
        }
    let created_by = owner_credit_prepared_by
        .clone()
        .unwrap_or_else(|| actor.user_id.clone());
    let inserted = sqlx::query(
        "INSERT INTO finance_business_billing_runs(id,company_id,contract_id,root_id,contract_version,billing_key,service_from,service_to,input_json,result_json,source_hash,invoice_id,invoice_version,created_by,created_at,no_charge_status,parent_run_id,parent_version,bill_edition,contract_content_json,revision_reason) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21)",
    )
    .bind(&id)
    .bind(&actor.company_id)
    .bind(contract_id)
    .bind(&contract.root_id)
    .bind(contract.version)
    .bind(&calculation.billing_key)
    .bind(&calculation.service_from)
    .bind(&calculation.service_to)
    .bind(billing_full_json(&req.billing))
    .bind(billing_calculation_json(&calculation))
    .bind(&hash)
    .bind(invoice.as_ref().map(|invoice| invoice.id.clone()))
    .bind(invoice.as_ref().map(|invoice| invoice.version))
    .bind(&created_by)
    .bind(now)
    .bind(if no_charge { Some("draft") } else { None })
    .bind(parent.bill.id.clone())
    .bind(parent.bill.version)
    .bind(parent.bill.bill_edition + 1)
    .bind(prepared_content_json(&content))
    .bind(req.reason.clone())
    .execute(&mut *c)
    .await?;
    if inserted.rows_affected() != 1 {
        return Err(unavailable());
    }
    let result = PreparedBusinessBillRevisionResult {
        id: id.clone(),
        invoice_id: invoice.as_ref().map(|invoice| invoice.id.clone()),
        source_hash: hash,
        result: calculation,
        status: if no_charge {
            "no_charge_draft".to_owned()
        } else {
            "draft".to_owned()
        },
    };
    let request_hash = fingerprint(actor, REVISE_OPERATION, &id, &request_json);
    commit_receipt(
        c,
        actor,
        ReceiptCommit {
            operation: REVISE_OPERATION,
            record_id: &id,
            version: 1,
            request_hash: &request_hash,
            command,
            now,
            result: &result,
        },
    )
    .await?;
    Ok(result)
}

/// Replacement invoice post (TS `postInvoice` whole-document
/// subset for the draft this module created): postable draft,
/// independent approver, version 1, journal + posted-money carry
/// + `finance_stmt_19` + nested `finance.invoice.post` receipt.
#[allow(clippy::too_many_arguments)]
async fn post_replacement_invoice(
    c: &mut PgConnection,
    actor: &FinanceBillingCorrectionCommandActor,
    facts: &FinanceBillingCorrectionCommandFacts,
    invoice_id: &str,
    period_id: &str,
    entry_date: &str,
    post_key_text: &str,
    now: i64,
) -> Result<(), Error> {
    let sql = plan_sql("finance_rd_fin2_postable_invoice", 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(invoice_id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *c)
        .await?;
    let Some(row) = row else {
        return Err(rule(
            404,
            "INVOICE_NOT_FOUND",
            "A postable draft invoice was not found.",
        ));
    };
    let version: i64 = row.try_get("version")?;
    let created_by: String = row.try_get("created_by")?;
    if same_person(actor, &created_by) || !facts.has_approve_permission {
        return Err(rule(
            403,
            "INDEPENDENT_APPROVER_REQUIRED",
            "A different finance approver must post a standalone invoice.",
        ));
    }
    if version != 1 {
        return Err(conflict(
            "VERSION_CONFLICT",
            "The invoice changed. Refresh its Debit / Credit before posting.",
        ));
    }
    let tax_minor: i64 = row.try_get("tax_minor")?;
    let subtotal_minor: i64 = row.try_get("subtotal_minor")?;
    let total_minor: i64 = row.try_get("total_minor")?;
    let tax_account_id: Option<String> = row.try_get("tax_account_id")?;
    if tax_minor != 0 && tax_account_id.is_none() {
        return Err(rule(
            422,
            "TAX_ACCOUNT_REQUIRED",
            "This invoice needs a separate tax posting account.",
        ));
    }
    let debit_account_id: String = row.try_get("debit_account_id")?;
    let credit_account_id: String = row.try_get("credit_account_id")?;
    let currency: String = row.try_get("currency")?;
    let invoice_number: String = row.try_get("invoice_number")?;
    let invoice_date: String = row.try_get("invoice_date")?;
    let chart_sql = plan_sql("finance_rd_fin2_invoice_chart", 2).await?;
    let chart = sqlx::query(sqlx::AssertSqlSafe(chart_sql))
        .bind(&debit_account_id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *c)
        .await?;
    let Some(chart) = chart else {
        return Err(rule(
            422,
            "ACCOUNT_INVALID",
            "Invoice account is unavailable.",
        ));
    };
    let chart_id: String = chart.try_get("chart_id")?;
    let mut lines = vec![
        JournalLineDraft {
            account_id: debit_account_id.clone(),
            description: String::new(),
            debit_minor: total_minor,
            credit_minor: 0,
            dimensions_json: "{}".to_owned(),
        },
        JournalLineDraft {
            account_id: credit_account_id,
            description: String::new(),
            debit_minor: 0,
            credit_minor: subtotal_minor,
            dimensions_json: "{}".to_owned(),
        },
    ];
    if tax_minor != 0 {
        lines.push(JournalLineDraft {
            account_id: tax_account_id.ok_or_else(unavailable)?,
            description: String::new(),
            debit_minor: 0,
            credit_minor: tax_minor,
            dimensions_json: "{}".to_owned(),
        });
    }
    let journal_id = insert_posted_journal(
        c,
        &actor.company_id,
        &actor.user_id,
        &chart_id,
        period_id,
        entry_date,
        &currency,
        "invoice",
        invoice_id,
        &format!("Invoice {invoice_number}"),
        &lines,
        post_key_text,
        now,
    )
    .await?;
    insert_posted_money_carry(
        c,
        &actor.company_id,
        invoice_id,
        &invoice_date,
        &currency,
        total_minor,
        now,
    )
    .await?;
    let updated = sqlx::query(
        "UPDATE finance_invoices SET status='posted',journal_id=$1,fx_rate_micros=$2,base_total_minor=$3,base_outstanding_minor=$4,approved_by=$5,posted_at=$6,version=version+1,updated_at=$7 WHERE id=$8",
    )
    .bind(&journal_id)
    .bind(1_000_000_i64)
    .bind(total_minor)
    .bind(total_minor)
    .bind(&actor.user_id)
    .bind(now)
    .bind(now)
    .bind(invoice_id)
    .execute(&mut *c)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(unavailable());
    }
    #[derive(Clone, Serialize)]
    #[serde(rename_all = "camelCase")]
    struct PostResult {
        id: String,
        status: String,
        journal_id: String,
    }
    let post_key = CommandKey::new(post_key_text.to_owned()).map_err(|_| unavailable())?;
    let input_json = format!(
        "{{\"periodId\":{},\"entryDate\":{},\"expectedVersion\":1}}",
        json_string(period_id),
        json_string(entry_date),
    );
    let hash = fingerprint(actor, "finance.invoice.post", invoice_id, &input_json);
    let result = PostResult {
        id: invoice_id.to_owned(),
        status: "posted".to_owned(),
        journal_id,
    };
    commit_receipt(
        c,
        actor,
        ReceiptCommit {
            operation: "finance.invoice.post",
            record_id: invoice_id,
            version: version + 1,
            request_hash: &hash,
            command: &post_key,
            now,
            result: &result,
        },
    )
    .await?;
    Ok(())
}

/// TS `prepareBillingCorrection`: Company write authority,
/// replay, tool gate, retained source, one-current-correction
/// check, then the draft correction row (corrected result +
/// source JSON snapshot + original invoice minors) and receipt.
pub async fn prepare_billing_correction(
    c: &mut PgConnection,
    actor: &FinanceBillingCorrectionCommandActor,
    facts: &FinanceBillingCorrectionCommandFacts,
    command: &CommandKey,
    bill_id: &str,
    input: &BillingCorrectionInput,
    now: i64,
) -> Result<PreparedBillingCorrectionResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    require_company_scope(actor)?;
    validate_correction_input(input)?;
    let evidence = validate_revision_billing(&input.billing)?;
    let id = format!("billing-correction-{}", command.as_str());
    let request_json = correction_request_json(bill_id, input, &evidence);
    if let Some(raw) = replay_stored(c, actor, command, PREPARE_OPERATION, &request_json).await? {
        let value: Value = serde_json::from_str(&raw).map_err(|_| unavailable())?;
        return Ok(PreparedBillingCorrectionResult {
            id: value
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            status: value
                .get("status")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            version: value
                .get("version")
                .and_then(Value::as_i64)
                .ok_or_else(unavailable)?,
            result: parse_calculation(value.get("result").ok_or_else(unavailable)?)?,
            credit_total: value
                .get("creditTotal")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            source_hash: value
                .get("sourceHash")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
        });
    }
    require_business_contracts_tool(c, &actor.company_id).await?;
    let source = correction_source(c, actor, bill_id, input, &evidence).await?;
    let exists_sql = plan_sql("finance_rd_billing_correction_exists", 1).await?;
    if read_exists(c, exists_sql, vec![bill_id]).await? {
        return Err(conflict(
            "BILLING_CORRECTION_EXISTS",
            "Review the retained correction for this bill.",
        ));
    }
    let source_json = format!(
        "{{\"bill\":{},\"contract\":{},\"invoice\":{},\"runs\":[{}],\"journals\":[{}],\"allocations\":{},\"config\":{},\"content\":{},\"result\":{},\"sourceHash\":{}}}",
        json_string(&source.bill.id),
        json_string(&source.contract.id),
        json_string(&source.invoice.id),
        source
            .runs
            .iter()
            .map(|run| json_string(&run.id))
            .collect::<Vec<_>>()
            .join(","),
        source
            .journals
            .iter()
            .map(|line| json_string(&line.journal_id))
            .collect::<Vec<_>>()
            .join(","),
        source.allocations_json,
        configuration_projection(&source.config),
        prepared_content_json(&source.content),
        billing_calculation_json(&source.result),
        json_string(&source.source_hash),
    );
    let inserted = sqlx::query(
        "INSERT INTO finance_billing_corrections(id,company_id,billing_run_id,invoice_id,number,entry_date,period_id,input_json,result_json,source_hash,source_json,subtotal_minor,tax_minor,total_minor,prepared_by,reason,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18)",
    )
    .bind(&id)
    .bind(&actor.company_id)
    .bind(bill_id)
    .bind(&source.invoice.id)
    .bind(&input.number)
    .bind(&input.entry_date)
    .bind(&input.period_id)
    .bind(correction_input_json(input, &evidence))
    .bind(billing_calculation_json(&source.result))
    .bind(&source.source_hash)
    .bind(source_json)
    .bind(source.invoice.subtotal_minor)
    .bind(source.invoice.tax_minor)
    .bind(source.invoice.total_minor)
    .bind(&actor.user_id)
    .bind(&input.reason)
    .bind(now)
    .bind(now)
    .execute(&mut *c)
    .await?;
    if inserted.rows_affected() != 1 {
        return Err(unavailable());
    }
    let result = PreparedBillingCorrectionResult {
        id: id.clone(),
        status: "draft".to_owned(),
        version: 1,
        result: source.result,
        credit_total: units_to_decimal(&BigInt::from(source.invoice.total_minor), 2).map_err(|_| unavailable())?,
        source_hash: source.source_hash,
    };
    let request_hash = fingerprint(actor, PREPARE_OPERATION, &id, &request_json);
    commit_receipt(
        c,
        actor,
        ReceiptCommit {
            operation: PREPARE_OPERATION,
            record_id: &id,
            version: 1,
            request_hash: &request_hash,
            command,
            now,
            result: &result,
        },
    )
        .await?;
    Ok(result)
}

fn parse_correction_input(raw: &str) -> Result<BillingCorrectionInput, Error> {
    let value: Value = serde_json::from_str(raw).map_err(|_| unavailable())?;
    let input: BillingCorrectionInput =
        serde_json::from_value(value).map_err(|_| unavailable())?;
    validate_correction_input(&input)?;
    Ok(input)
}

/// Refund notification insert (collaboration
/// `finance_refund_notification_statement`, audience `approval`
/// eligibility text verbatim; for billing refunds the inner
/// commerce-returns join yields no recipients, bug-for-bug).
async fn insert_refund_notification(
    c: &mut PgConnection,
    company: &str,
    refund_id: &str,
    command_text: &str,
    actor_user_id: &str,
) -> Result<(), Error> {
    let exists: Option<String> = sqlx::query_scalar(
        "SELECT id FROM finance_refund_obligations WHERE id=$1 AND company_id=$2",
    )
    .bind(refund_id)
    .bind(company)
    .fetch_optional(&mut *c)
    .await?;
    if exists.is_none() {
        return Err(unavailable());
    }
    sqlx::query(
        "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) SELECT DISTINCT $1||'-'||a.user_id,o.company_id,a.user_id,'refund',o.id,o.version,$2,floor(extract(epoch FROM clock_timestamp())*1000)::bigint FROM finance_refund_obligations o JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"order_id\",\"fulfillment_id\",\"invoice_id\",\"kind\",\"number\",\"return_date\",\"reason\",\"status\",\"subtotal_minor\",\"tax_minor\",\"total_minor\",\"stock_journal_id\",\"credit_journal_id\",\"version\",\"requested_by\",\"approved_by\",\"created_at\",\"updated_at\",\"credited_minor\",\"refund_minor\",\"base_credit_minor\",\"base_credited_minor\",\"base_refund_minor\",\"fx_journal_id\",\"goods_fx_journal_id\" FROM commerce_returns) r ON r.id=o.return_id LEFT JOIN finance_billing_corrections c ON c.id=o.billing_correction_id AND c.company_id=o.company_id JOIN (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a ON a.company_id=o.company_id WHERE o.id=$3 AND a.user_id<>$4 AND a.role IN ('holding_owner','finance_approver') AND a.user_id<>o.created_by AND a.user_id<>COALESCE(r.requested_by,c.prepared_by) AND a.revoked_at IS NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=o.branch_id OR a.scope_kind='department' AND a.scope_node_id=o.department_id)",
    )
    .bind(command_text)
    .bind("Reviewed billing credit requires independent refund beneficiary approval")
    .bind(refund_id)
    .bind(actor_user_id)
    .execute(&mut *c)
    .await?;
    Ok(())
}

/// TS `decideBillingCorrection` reject arm: independent review,
/// no tool gate, no source re-read; predicated reject update +
/// receipt.
pub async fn reject_billing_correction(
    c: &mut PgConnection,
    actor: &FinanceBillingCorrectionCommandActor,
    facts: &FinanceBillingCorrectionCommandFacts,
    command: &CommandKey,
    correction_id: &str,
    input: &BillingCorrectionDecisionInput,
    now: i64,
) -> Result<DecidedBillingCorrectionRejectResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_decide(facts)?;
    require_company_scope(actor)?;
    validate_correction_decision_input(input)?;
    let operation = "finance.billing-correction.reject";
    let input_json = correction_decision_json(input);
    if let Some(raw) = replay_decide(c, actor, command, operation, correction_id, &input_json).await? {
        let value: Value = serde_json::from_str(&raw).map_err(|_| unavailable())?;
        return Ok(DecidedBillingCorrectionRejectResult {
            id: value
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            status: value
                .get("status")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            version: value
                .get("version")
                .and_then(Value::as_i64)
                .ok_or_else(unavailable)?,
        });
    }
    let row = get_correction(c, &actor.company_id, correction_id)
        .await?
        .ok_or_else(|| {
            rule(
                404,
                "BILLING_CORRECTION_NOT_FOUND",
                "Billing correction not found in this Company.",
            )
        })?;
    let expected = i64::try_from(input.expected_version).map_err(|_| unavailable())?;
    if row.status != "draft" || row.version != expected {
        return Err(conflict(
            "BILLING_CORRECTION_CHANGED",
            "Refresh the prepared correction before deciding.",
        ));
    }
    if same_person(actor, &row.prepared_by) {
        return Err(rule(
            403,
            "INDEPENDENT_APPROVER_REQUIRED",
            "Another Finance person must review the credit, allocation and refund evidence.",
        ));
    }
    let version = expected + 1;
    let updated = sqlx::query(
        "UPDATE finance_billing_corrections SET status='rejected',version=$1,reviewed_by=$2,review_reason=$3,updated_at=$4 WHERE id=$5 AND status='draft' AND version=$6",
    )
    .bind(version)
    .bind(&actor.user_id)
    .bind(&input.reason)
    .bind(now)
    .bind(correction_id)
    .bind(expected)
    .execute(&mut *c)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(unavailable());
    }
    let result = DecidedBillingCorrectionRejectResult {
        id: correction_id.to_owned(),
        status: "rejected".to_owned(),
        version,
    };
    let hash = fingerprint(actor, operation, correction_id, &input_json);
    commit_receipt(
        c,
        actor,
        ReceiptCommit {
            operation,
            record_id: correction_id,
            version,
            request_hash: &hash,
            command,
            now,
            result: &result,
        },
    )
        .await?;
    Ok(result)
}

/// TS `decideBillingCorrection` post arm, in TS order on this
/// unit: tool gate, retained-source re-read + hash, credit
/// journal, posted-recognition reversals, money reversal, paid
/// invoice + posted correction (+ refund obligation/notification)
/// with decision evidence and receipt, replacement revision,
/// creator reassignment + invoice post (or no-charge approval).
pub async fn post_billing_correction(
    c: &mut PgConnection,
    actor: &FinanceBillingCorrectionCommandActor,
    facts: &FinanceBillingCorrectionCommandFacts,
    command: &CommandKey,
    correction_id: &str,
    input: &BillingCorrectionDecisionInput,
    now: i64,
) -> Result<PostedBillingCorrectionResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_decide(facts)?;
    require_company_scope(actor)?;
    validate_correction_decision_input(input)?;
    let operation = "finance.billing-correction.post";
    let input_json = correction_decision_json(input);
    if let Some(raw) = replay_decide(c, actor, command, operation, correction_id, &input_json).await? {
        let value: Value = serde_json::from_str(&raw).map_err(|_| unavailable())?;
        return Ok(PostedBillingCorrectionResult {
            id: value
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            status: value
                .get("status")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            version: value
                .get("version")
                .and_then(Value::as_i64)
                .ok_or_else(unavailable)?,
            credit_journal_id: value
                .get("creditJournalId")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            replacement_bill_id: value
                .get("replacementBillId")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            credited_minor: value
                .get("creditedMinor")
                .and_then(Value::as_i64)
                .ok_or_else(unavailable)?,
            refund_minor: value
                .get("refundMinor")
                .and_then(Value::as_i64)
                .ok_or_else(unavailable)?,
            refund_id: value
                .get("refundId")
                .and_then(Value::as_str)
                .map(str::to_owned),
        });
    }
    let row = get_correction(c, &actor.company_id, correction_id)
        .await?
        .ok_or_else(|| {
            rule(
                404,
                "BILLING_CORRECTION_NOT_FOUND",
                "Billing correction not found in this Company.",
            )
        })?;
    let expected = i64::try_from(input.expected_version).map_err(|_| unavailable())?;
    if row.status != "draft" || row.version != expected {
        return Err(conflict(
            "BILLING_CORRECTION_CHANGED",
            "Refresh the prepared correction before deciding.",
        ));
    }
    if same_person(actor, &row.prepared_by) {
        return Err(rule(
            403,
            "INDEPENDENT_APPROVER_REQUIRED",
            "Another Finance person must review the credit, allocation and refund evidence.",
        ));
    }
    require_business_contracts_tool(c, &actor.company_id).await?;
    let request = parse_correction_input(&row.input_json)?;
    let evidence = validate_revision_billing(&request.billing)?;
    let source = correction_source(c, actor, &row.billing_run_id, &request, &evidence).await?;
    if source.source_hash != row.source_hash {
        return Err(conflict(
            "BILLING_CORRECTION_SOURCE_CHANGED",
            "Payments, recognition, terms or account evidence changed. Reject this correction and prepare current evidence.",
        ));
    }
    let invoice_journal_id = source
        .invoice
        .journal_id
        .clone()
        .ok_or_else(unavailable)?;
    let mut credit_lines: Vec<JournalLineDraft> = Vec::new();
    for line in source
        .journals
        .iter()
        .filter(|line| line.journal_id == invoice_journal_id)
    {
        credit_lines.push(JournalLineDraft {
            account_id: line.account_id.clone(),
            description: line.description.clone(),
            debit_minor: line.credit_minor,
            credit_minor: line.debit_minor,
            dimensions_json: line.dimension_json.clone(),
        });
    }
    let credit_key = format!("{}:credit", command.as_str());
    let credit_journal_id = insert_posted_journal(
        c,
        &actor.company_id,
        &actor.user_id,
        &source.content.chart_id,
        &request.period_id,
        &request.entry_date,
        &source.content.currency,
        "business_billing_credit",
        correction_id,
        &format!(
            "Credit {} for retained invoice {}",
            row.number, source.invoice.invoice_number
        ),
        &credit_lines,
        &credit_key,
        now,
    )
    .await?;
    for run in source.runs.iter().filter(|run| run.status == "posted") {
        let run_journal_id = run.journal_id.clone().ok_or_else(unavailable)?;
        let reversal_key = format!("{}:recognition:{}", command.as_str(), run.id);
        let reversal_id = insert_owned_reversal(
            c,
            &actor.company_id,
            &actor.user_id,
            &run_journal_id,
            "business_recognition",
            &run.id,
            &request.period_id,
            &request.entry_date,
            &input.reason,
            &reversal_key,
            now,
        )
        .await?;
        let reversed = sqlx::query(
            "UPDATE finance_recognition_runs SET status='reversed',version=version+1,reversal_journal_id=$1,reason=$2,updated_at=$3 WHERE id=$4 AND version=$5 AND status='posted'",
        )
        .bind(reversal_id)
        .bind(&input.reason)
        .bind(now)
        .bind(&run.id)
        .bind(run.version)
        .execute(&mut *c)
        .await?;
        if reversed.rows_affected() != 1 {
            return Err(unavailable());
        }
    }
    insert_money_reversal(
        c,
        &actor.company_id,
        correction_id,
        &request.entry_date,
        source.invoice.total_minor,
        &source.invoice.id,
        now,
    )
    .await?;
    let credited_minor = source.invoice.outstanding_minor;
    let refund_minor = source.invoice.total_minor - credited_minor;
    let refund_id = if refund_minor != 0 {
        Some(format!("refund-{correction_id}"))
    } else {
        None
    };
    let replacement_key_text = format!("{}:replacement", command.as_str());
    let replacement_bill_id = format!("business-bill-{replacement_key_text}");
    let version = expected + 1;
    let paid = sqlx::query(
        "UPDATE finance_invoices SET outstanding_minor=0,base_outstanding_minor=0,status='paid',version=version+1,updated_at=$1 WHERE id=$2",
    )
    .bind(now)
    .bind(&source.invoice.id)
    .execute(&mut *c)
    .await?;
    if paid.rows_affected() != 1 {
        return Err(unavailable());
    }
    let posted = sqlx::query(
        "UPDATE finance_billing_corrections SET status='posted',version=$1,reviewed_by=$2,review_reason=$3,credit_journal_id=$4,replacement_bill_id=$5,credited_minor=$6,refund_minor=$7,updated_at=$8 WHERE id=$9 AND status='draft' AND version=$10",
    )
    .bind(version)
    .bind(&actor.user_id)
    .bind(&input.reason)
    .bind(&credit_journal_id)
    .bind(&replacement_bill_id)
    .bind(credited_minor)
    .bind(refund_minor)
    .bind(now)
    .bind(correction_id)
    .bind(expected)
    .execute(&mut *c)
    .await?;
    if posted.rows_affected() != 1 {
        return Err(unavailable());
    }
    if let Some(refund_id) = &refund_id {
        let inserted = sqlx::query(
            "INSERT INTO finance_refund_obligations(id,company_id,billing_correction_id,invoice_id,party_id,direction,currency,chart_id,balance_account_id,amount_minor,outstanding_minor,base_amount_minor,base_outstanding_minor,source_credit_journal_id,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,'outgoing',$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16)",
        )
        .bind(refund_id)
        .bind(&actor.company_id)
        .bind(correction_id)
        .bind(&source.invoice.id)
        .bind(&source.invoice.party_id)
        .bind(&source.content.currency)
        .bind(&source.content.chart_id)
        .bind(&source.content.receivable_account_id)
        .bind(refund_minor)
        .bind(refund_minor)
        .bind(refund_minor)
        .bind(refund_minor)
        .bind(&credit_journal_id)
        .bind(&row.prepared_by)
        .bind(now)
        .bind(now)
        .execute(&mut *c)
        .await?;
        if inserted.rows_affected() != 1 {
            return Err(unavailable());
        }
        insert_refund_notification(
            c,
            &actor.company_id,
            refund_id,
            command.as_str(),
            &actor.user_id,
        )
        .await?;
    }
    let response = PostedBillingCorrectionResult {
        id: correction_id.to_owned(),
        status: "posted".to_owned(),
        version,
        credit_journal_id: credit_journal_id.clone(),
        replacement_bill_id: replacement_bill_id.clone(),
        credited_minor,
        refund_minor,
        refund_id: refund_id.clone(),
    };
    let hash = fingerprint(actor, operation, correction_id, &input_json);
    commit_receipt(
        c,
        actor,
        ReceiptCommit {
            operation,
            record_id: correction_id,
            version,
            request_hash: &hash,
            command,
            now,
            result: &response,
        },
    )
        .await?;
    let decision_id = fresh_id(c).await?;
    let decision_hash = sha256_hex(&input_json);
    decision_evidence_insert(
        c,
        &decision_id,
        command.as_str(),
        correction_id,
        operation,
        &actor.user_id,
        &actor.assignment_id,
        expected,
        &decision_hash,
        now,
    )
    .await?;
    let replacement_command =
        CommandKey::new(replacement_key_text.clone()).map_err(|_| unavailable())?;
    let replacement_billing = PreparedBusinessBilling {
        expected_version: source.contract.version,
        month: request.billing.month.clone(),
        invoice_date: request.billing.invoice_date.clone(),
        due_date: request.billing.due_date.clone(),
        usage_units: i64::try_from(request.billing.usage_units).map_err(|_| unavailable())?,
        usage_evidence: evidence.clone(),
    };
    let req = ReplacementRequest {
        parent_id: source.bill.id.clone(),
        parent_expected_version: i64::try_from(request.expected_version).map_err(|_| unavailable())?,
        invoice_expected_version: Some(source.invoice.version + 1),
        billing: replacement_billing,
        pricing: request.pricing.clone(),
        obligations: request.obligations.clone(),
        reason: request.reason.clone(),
        correction_id: Some(correction_id.to_owned()),
    };
    let replacement = prepare_replacement_billing(
        c,
        actor,
        &replacement_command,
        &source.contract.id,
        &req,
        now,
    )
    .await?;
    if let Some(invoice_id) = &replacement.invoice_id {
        let reassigned = sqlx::query(
            "UPDATE finance_invoices SET created_by=$1 WHERE id=$2 AND company_id=$3 AND status='draft' AND version=1",
        )
        .bind(&row.prepared_by)
        .bind(invoice_id)
        .bind(&actor.company_id)
        .execute(&mut *c)
        .await?;
        if reassigned.rows_affected() != 1 {
            return Err(unavailable());
        }
        let post_key_text = format!("{}:replacement-post", command.as_str());
        post_replacement_invoice(
            c,
            actor,
            facts,
            invoice_id,
            &request.period_id,
            &request.entry_date,
            &post_key_text,
            now,
        )
        .await?;
    } else {
        let approved = sqlx::query(
            "UPDATE finance_business_billing_runs SET no_charge_status='approved',reviewed_by=$1,review_reason=$2,version=version+1 WHERE id=$3 AND company_id=$4 AND no_charge_status='draft'",
        )
        .bind(&actor.user_id)
        .bind(&input.reason)
        .bind(&replacement_bill_id)
        .bind(&actor.company_id)
        .execute(&mut *c)
        .await?;
        if approved.rows_affected() != 1 {
            return Err(unavailable());
        }
    }
    Ok(response)
}

/// TS `prepareBusinessBillingRevision`: outer replay, parent
/// contract lookup (404), then the shared revision core with
/// the contract's current version as the billing expectation.
pub async fn prepare_business_billing_revision(
    c: &mut PgConnection,
    actor: &FinanceBillingCorrectionCommandActor,
    facts: &FinanceBillingCorrectionCommandFacts,
    command: &CommandKey,
    parent_id: &str,
    input: &BillingRevisionInput,
    now: i64,
) -> Result<PreparedBusinessBillRevisionResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    validate_revision_input(input)?;
    let evidence = validate_revision_billing(&input.billing)?;
    let request_json = revision_request_json(parent_id, input, &evidence);
    if let Some(raw) = replay_stored(c, actor, command, REVISE_OPERATION, &request_json).await? {
        let value: Value = serde_json::from_str(&raw).map_err(|_| unavailable())?;
        return Ok(PreparedBusinessBillRevisionResult {
            id: value
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            invoice_id: value
                .get("invoiceId")
                .and_then(Value::as_str)
                .map(str::to_owned),
            source_hash: value
                .get("sourceHash")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            result: parse_calculation(value.get("result").ok_or_else(unavailable)?)?,
            status: value
                .get("status")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
        });
    }
    let contract_id = bill_contract_id(c, &actor.company_id, parent_id)
        .await?
        .ok_or_else(|| {
            rule(
                404,
                "BILLING_RUN_NOT_FOUND",
                "Billing run not found in this Company.",
            )
        })?;
    let contract = get_contract(c, &actor.company_id, &contract_id)
        .await?
        .ok_or_else(unavailable)?;
    let billing_input = BusinessBillingInput {
        expected_version: u64::try_from(contract.version).map_err(|_| unavailable())?,
        month: input.billing.month.clone(),
        invoice_date: input.billing.invoice_date.clone(),
        due_date: input.billing.due_date.clone(),
        usage_units: input.billing.usage_units,
        usage_evidence: input.billing.usage_evidence.clone(),
    };
    let billing = validate_billing_input(&billing_input).map_err(Error::from)?;
    let req = ReplacementRequest {
        parent_id: parent_id.to_owned(),
        parent_expected_version: i64::try_from(input.expected_version).map_err(|_| unavailable())?,
        invoice_expected_version: input
            .invoice_expected_version
            .and_then(|version| i64::try_from(version).ok()),
        billing,
        pricing: input.pricing.clone(),
        obligations: input.obligations.clone(),
        reason: js_trim(&input.reason).to_owned(),
        correction_id: None,
    };
    prepare_replacement_billing(c, actor, command, &contract_id, &req, now).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> FinanceBillingCorrectionCommandActor {
        FinanceBillingCorrectionCommandActor {
            user_id: "reviewer".to_owned(),
            assignment_id: "assignment".to_owned(),
            role: "finance_approver".to_owned(),
            authority: None,
            iam: None,
            company_id: "company".to_owned(),
            branch_id: None,
            department_id: None,
            person_user_ids: vec!["reviewer-alias".to_owned()],
        }
    }

    fn facts() -> FinanceBillingCorrectionCommandFacts {
        FinanceBillingCorrectionCommandFacts {
            has_write_permission: true,
            has_approve_permission: true,
            purchased: true,
            enforcement_disabled: false,
        }
    }

    fn business_code(error: &Error) -> &str {
        match error {
            Error::Business(error) => &error.code,
            Error::Persistence(_) => "PERSISTENCE",
        }
    }

    #[test]
    fn authorize_checks_purchase_before_permission() {
        let denied = FinanceBillingCorrectionCommandFacts {
            has_write_permission: true,
            has_approve_permission: true,
            purchased: false,
            enforcement_disabled: false,
        };
        let error = authorize_write(&denied).unwrap_err();
        assert_eq!(business_code(&error), "PACKAGE_REQUIRED");
        let no_write = FinanceBillingCorrectionCommandFacts {
            has_write_permission: false,
            ..facts()
        };
        assert_eq!(
            business_code(&authorize_write(&no_write).unwrap_err()),
            "PERMISSION_REQUIRED"
        );
        assert!(authorize_write(&facts()).is_ok());
        assert!(authorize_decide(&facts()).is_ok());
    }

    #[test]
    fn company_scope_rejects_branch_and_department_actors() {
        let mut scoped = actor();
        scoped.department_id = Some("department".to_owned());
        let error = require_company_scope(&scoped).unwrap_err();
        assert_eq!(business_code(&error), "COMPANY_FINANCE_REQUIRED");
        assert!(require_company_scope(&actor()).is_ok());
    }

    #[test]
    fn same_person_covers_linked_aliases() {
        assert!(same_person(&actor(), "reviewer"));
        assert!(same_person(&actor(), "reviewer-alias"));
        assert!(!same_person(&actor(), "preparer"));
    }

    #[test]
    fn correction_decision_reason_floor_is_ten() {
        let short = BillingCorrectionDecisionInput {
            expected_version: 1,
            reason: "too short".to_owned(),
        };
        assert!(validate_correction_decision_input(&short).is_err());
        let ok = BillingCorrectionDecisionInput {
            expected_version: 1,
            reason: "Independent credit review".to_owned(),
        };
        assert!(validate_correction_decision_input(&ok).is_ok());
    }

    #[test]
    fn correction_request_json_pins_ts_key_order() {
        let input = BillingCorrectionInput {
            expected_version: 2,
            invoice_expected_version: 2,
            billing: BillingRevisionBillingInput {
                month: None,
                invoice_date: "2026-09-05".to_owned(),
                due_date: "2026-09-30".to_owned(),
                usage_units: 0,
                usage_evidence: String::new(),
            },
            pricing: None,
            obligations: None,
            reason: "Reviewed correction".to_owned(),
            number: "CREDIT-1".to_owned(),
            period_id: "period".to_owned(),
            entry_date: "2026-09-05".to_owned(),
        };
        let json = correction_request_json("bill", &input, "");
        assert_eq!(
            json,
            "{\"billId\":\"bill\",\"expectedVersion\":2,\"invoiceExpectedVersion\":2,\"billing\":{\"invoiceDate\":\"2026-09-05\",\"dueDate\":\"2026-09-30\",\"usageUnits\":0,\"usageEvidence\":\"\"},\"reason\":\"Reviewed correction\",\"number\":\"CREDIT-1\",\"periodId\":\"period\",\"entryDate\":\"2026-09-05\"}"
        );
    }

    fn posted_invoice() -> InvoiceRow {
        InvoiceRow {
            id: "invoice".to_owned(),
            version: 2,
            status: "posted".to_owned(),
            journal_status: "posted".to_owned(),
            journal_id: Some("journal".to_owned()),
            kind: "receivable".to_owned(),
            currency: "THB".to_owned(),
            chart_id: "chart".to_owned(),
            debit_account_id: "receivable-account".to_owned(),
            credit_account_id: "deferred-account".to_owned(),
            line_revision: 1,
            subtotal_minor: 10000,
            tax_minor: 700,
            total_minor: 10700,
            base_total_minor: 10700,
            outstanding_minor: 10700,
            base_outstanding_minor: 10700,
            fx_rate_micros: 1_000_000,
            posted_date: "2026-09-01".to_owned(),
            party_id: "customer".to_owned(),
            invoice_number: "INV-1".to_owned(),
        }
    }

    fn posted_content() -> PreparedBusinessContract {
        PreparedBusinessContract {
            chart_id: "chart".to_owned(),
            party_id: "customer".to_owned(),
            number: "CONTRACT-1".to_owned(),
            name: "Contract".to_owned(),
            currency: "THB".to_owned(),
            start_date: "2026-09-01".to_owned(),
            end_date: "2027-08-31".to_owned(),
            parent_id: None,
            expected_version: None,
            reason: "Reason".to_owned(),
            cycle: "monthly".to_owned(),
            pricing_kind: "flat".to_owned(),
            flat_amount: Some("100.00".to_owned()),
            tiers: Vec::new(),
            receivable_account_id: "receivable-account".to_owned(),
            deferred_account_id: "deferred-account".to_owned(),
            tax_bps: 700,
            tax_code: None,
            tax_account_id: None,
            dimensions: BTreeMap::new(),
            obligations: Vec::new(),
        }
    }

    #[test]
    fn posted_invoice_matches_matching_party() {
        assert_eq!(
            posted_invoice_matches(&posted_invoice(), &posted_content(), 2, "100.00", "7.00")
                .unwrap(),
            true
        );
    }

    #[test]
    fn posted_invoice_rejects_divergent_party() {
        let mut invoice = posted_invoice();
        invoice.party_id = "other-customer".to_owned();
        assert_eq!(
            posted_invoice_matches(&invoice, &posted_content(), 2, "100.00", "7.00").unwrap(),
            false
        );
    }

    #[test]
    fn carry_usd_matches_positive_rounding_parity() {
        for (source_usd, source_amount, total_minor, expected) in [
            (100_i128, 3_i128, 0_i64, 0_i128),
            (100, 3, 1, 33),
            (100, 3, 2, 67),
            (100, 3, 3, 100),
            (1, 2, 1, 1),
            (5, 10, 1, 1),
            (5, 10, 3, 2),
            (5, 10, 10, 5),
        ] {
            assert_eq!(
                carry_usd(source_usd, total_minor, source_amount).ok(),
                Some(BigInt::from(expected))
            );
        }
    }

    #[test]
    fn carry_usd_rounds_negative_half_away() {
        assert_eq!(carry_usd(-100, 1, 3).ok(), Some(BigInt::from(-33)));
        assert_eq!(carry_usd(-100, 2, 3).ok(), Some(BigInt::from(-67)));
        assert_eq!(carry_usd(-1, 1, 2).ok(), Some(BigInt::from(-1)));
        assert_eq!(carry_usd(-5, 1, 10).ok(), Some(BigInt::from(-1)));
    }

    #[test]
    fn carry_usd_handles_tiny_rate_draft_without_overflow() {
        let source_amount = i128::from(MAX_SAFE);
        let source_usd = source_amount * 1_000_000_000_000_000_000_i128;
        assert_eq!(
            carry_usd(source_usd, MAX_SAFE, source_amount).ok(),
            Some(BigInt::from(source_usd))
        );
        let half_total = MAX_SAFE / 2;
        assert_eq!(
            carry_usd(source_usd, half_total, source_amount).ok(),
            Some(BigInt::from(half_total) * BigInt::from(10_u8).pow(18))
        );
        assert_eq!(
            carry_usd(source_usd, 0, source_amount).ok(),
            Some(BigInt::zero())
        );
    }

    #[test]
    fn carry_usd_rejects_non_positive_source_amount() {
        assert_eq!(
            business_code(
                &carry_usd(100, 1, 0)
                    .err()
                    .expect("zero source must be rejected")
            ),
            "MONEY_CARRY_SOURCE_INVALID"
        );
    }

    fn rate_units(rate: &str) -> String {
        decimal_units_with_max(rate, 18, 18).unwrap().to_string()
    }

    #[test]
    fn parser_accepts_exact_schema_bounds() {
        assert_eq!(rate_units("36"), "36000000000000000000");
        assert_eq!(rate_units("0.000000000000000001"), "1");
        assert_eq!(
            rate_units("99999999999999999999.999999999999999999"),
            "9".repeat(38)
        );
        assert_eq!(rate_units("35.5000000000000000000"), "35500000000000000000");
        assert_eq!(rate_units("0"), "0");
        assert_eq!(rate_units("-35.5"), "-35500000000000000000");
    }

    #[test]
    fn parser_rejects_beyond_precision_and_invalid() {
        for rate in [
            "0.0000000000000000001",
            "35.5000000000000000001",
            "abc",
            "",
            "1.2.3",
            ".5",
            "5.",
        ] {
            assert!(
                decimal_units_with_max(rate, 18, 18).is_err(),
                "should reject rate {rate:?}"
            );
        }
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
    }

    #[test]
    fn quote_handles_schema_valid_extremes_without_overflow() {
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
                business_code(&fx_usd_units(1, rate).err().expect("rate must be rejected")),
                "MANUAL_RATE_REQUIRED",
                "should reject rate {rate:?}"
            );
        }
    }
}

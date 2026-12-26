//! Native Finance deterministic calculation-run commands.
//!
//! Owner successors of the retained TS chain
//! `adapters/finance-engines.ts` (`createCalculationRun` /
//! `decideCalculationRun` over `application/engines.ts`) for
//! `POST .../finance/calculation-runs` (201) and
//! `POST .../finance/calculation-runs/{id}/review|approve|reject`
//! (200). The reads execute the registered plans
//! `finance_rd_engine_period_exists`,
//! `finance_rd_engine_policy_approved` and
//! `finance_rd_engine_calculation_run` verbatim on the caller's
//! serializable unit (only `?` renumbered to `$n`). The
//! deterministic engines are the landed Rust ports
//! (`calculate_finance` in `domain/calculation_methods.rs`, all
//! six kinds); the allocation tie-break collation is
//! `FinanceCollation::english()` (landed owner pattern).
//!
//! Write shape: every write executes with typed binds on the
//! caller's unit using the exact admitted statement SQL
//! (`finance_calc_run_prepare` run insert,
//! `finance_calc_event_prepare` event insert,
//! `finance_calc_run_decide` update, `finance_calc_event_decide`
//! event insert; `notification_statement.rs` via
//! `finance_owner_write_postgres.rs` `collab_calc_run_*`), the
//! retained guard `finance_guard_engine_run_version` rechecked
//! before the decide update (landed D3 shape), and each workflow
//! receipt envelope committed through the admitted
//! `finance_command_receipt` kind with the retained TS
//! `nativeFinanceCommit` values (landed C2/C3 shape). Prepare
//! record ids are key-derived (`calc-{key}`, TS `runId`), and
//! the source hash is the TS `digest` input byte-for-byte
//! (REPORT D-hash). Composition owns the session, the
//! `finance.write` / `finance.approve` permissions, the
//! `finance.advanced` purchase decisions (explicit capability
//! in the TS wrappers; new-work prepare, settle-existing
//! decide) and the serializable unit; this module rechecks the
//! decided facts and the Company (no branch/department) scope.
use super::finance_billing_correction_command::{fresh_id, sha256_hex};
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use crate::domain::calculation_methods::{
    AllocationInput, ConsolidationInput, FinanceCalculation,
    ReconciliationInput, ThaiStatutoryInput, calculate_finance,
};
use crate::domain::calculations::{CashFlowInput, ManufacturingInput};
use crate::domain::company_money::FinanceCollation;
use crate::domain::money::js_trim;
use erpx_platform_runtime_server::public::postgres::{
    PersistenceError, PgTransactionError,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row};

pub(crate) type Error = PgTransactionError<BusinessError>;

const RECEIPT_KIND: &str = "finance_command_receipt";
const PREPARE_OPERATION: &str = "finance.calculation.prepare";
const REVIEW_OPERATION: &str = "finance.calculation.review";
const APPROVE_OPERATION: &str = "finance.calculation.approve";
const REJECT_OPERATION: &str = "finance.calculation.reject";

/// Organization-id actor for the owner fingerprint. Carries no
/// session proof. The TS decide self-review rule compares the
/// preparer directly (`prepared_by === actor.userId`), so
/// `person_user_ids` is carried for composition parity but never
/// consulted by this module (REPORT D-self).
#[derive(Clone, Debug)]
pub struct FinanceCalculationRunCommandActor {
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
/// `finance.approve` grants and the purchase decision
/// (`withFinancePurchasedCommand`, explicit `finance.advanced`,
/// new-work for prepare and settle-existing for decide). When
/// package enforcement is disabled the purchase fact is ignored,
/// exactly like the TS boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinanceCalculationRunCommandFacts {
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// Discriminated calculation body (`calculationInput` in
/// `domain/engines.ts`): the `kind` tag plus the kind-specific
/// `input` object. Inner unknown fields are stripped by serde
/// exactly like the Zod schemas; the landed inner structs carry
/// the Zod defaults (consolidation/thai `"0"`, manufacturing
/// empty receipts/issues), so re-serialization materializes them.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", content = "input", rename_all = "snake_case")]
pub enum CalculationRunKindInput {
    Allocation(AllocationInput),
    CashFlow(CashFlowInput),
    Consolidation(ConsolidationInput),
    ThaiStatutory(ThaiStatutoryInput),
    ManufacturingCost(ManufacturingInput),
    Reconciliation(ReconciliationInput),
}

/// Create wire input (`calculationRunSchema`): the shared base
/// fields plus the discriminated kind/input pair.
///
/// Hand-written `Deserialize`: `#[serde(flatten)]` over the
/// adjacently tagged `CalculationRunKindInput` no longer
/// dispatches on `kind` under the current serde (it falls back
/// to variant trial and surfaces the last variant's missing
/// field, e.g. `abnormalScrapCost`). The outer helper keeps
/// `deny_unknown_fields` and the safe-integer readers; the
/// `kind` tag then selects the inner body explicitly. Inner
/// unknown fields stay stripped, exactly as before.
#[derive(Clone, Debug)]
pub struct CalculationRunCreateInput {
    pub period_id: Option<String>,
    pub currency: String,
    pub currency_scale: Option<i64>,
    pub policy_id: Option<String>,
    pub policy_version: Option<i64>,
    pub calculation: CalculationRunKindInput,
}

impl<'de> Deserialize<'de> for CalculationRunCreateInput {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Outer {
            #[serde(default)]
            period_id: Option<String>,
            currency: String,
            #[serde(
                default,
                deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_optional_safe_i64"
            )]
            currency_scale: Option<i64>,
            #[serde(default)]
            policy_id: Option<String>,
            #[serde(
                default,
                deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_optional_safe_i64"
            )]
            policy_version: Option<i64>,
            kind: String,
            input: serde_json::Value,
        }
        let outer = Outer::deserialize(deserializer)?;
        let calculation = match outer.kind.as_str() {
            "allocation" => CalculationRunKindInput::Allocation(
                serde_json::from_value(outer.input).map_err(serde::de::Error::custom)?,
            ),
            "cash_flow" => CalculationRunKindInput::CashFlow(
                serde_json::from_value(outer.input).map_err(serde::de::Error::custom)?,
            ),
            "consolidation" => CalculationRunKindInput::Consolidation(
                serde_json::from_value(outer.input).map_err(serde::de::Error::custom)?,
            ),
            "thai_statutory" => CalculationRunKindInput::ThaiStatutory(
                serde_json::from_value(outer.input).map_err(serde::de::Error::custom)?,
            ),
            "manufacturing_cost" => CalculationRunKindInput::ManufacturingCost(
                serde_json::from_value(outer.input).map_err(serde::de::Error::custom)?,
            ),
            "reconciliation" => CalculationRunKindInput::Reconciliation(
                serde_json::from_value(outer.input).map_err(serde::de::Error::custom)?,
            ),
            other => {
                return Err(serde::de::Error::unknown_variant(
                    other,
                    &[
                        "allocation",
                        "cash_flow",
                        "consolidation",
                        "thai_statutory",
                        "manufacturing_cost",
                        "reconciliation",
                    ],
                ));
            }
        };
        Ok(Self {
            period_id: outer.period_id,
            currency: outer.currency,
            currency_scale: outer.currency_scale,
            policy_id: outer.policy_id,
            policy_version: outer.policy_version,
            calculation,
        })
    }
}

/// Decide wire input (`calculationDecisionSchema`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CalculationDecisionInput {
    #[serde(deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_u64")]
    pub expected_version: u64,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedCalculationRunResult {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub version: i64,
    pub source_hash: String,
    pub result: Value,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecidedCalculationRunResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// Normalized create facts after the Zod-mirror validation:
/// upper-cased currency, resolved scale and policy version.
#[derive(Clone, Debug)]
pub struct ValidatedCalculationCreate {
    pub currency: String,
    pub scale: u8,
    pub policy_version: i64,
}

fn kind_literal(kind: &CalculationRunKindInput) -> &'static str {
    match kind {
        CalculationRunKindInput::Allocation(_) => "allocation",
        CalculationRunKindInput::CashFlow(_) => "cash_flow",
        CalculationRunKindInput::Consolidation(_) => "consolidation",
        CalculationRunKindInput::ThaiStatutory(_) => "thai_statutory",
        CalculationRunKindInput::ManufacturingCost(_) => "manufacturing_cost",
        CalculationRunKindInput::Reconciliation(_) => "reconciliation",
    }
}

fn kind_label(kind: &CalculationRunKindInput) -> &'static str {
    match kind {
        CalculationRunKindInput::Allocation(_) => "Allocation",
        CalculationRunKindInput::CashFlow(_) => "Cash flow",
        CalculationRunKindInput::Consolidation(_) => "NCI / Equity / Goodwill",
        CalculationRunKindInput::ThaiStatutory(_) => "Thai statutory",
        CalculationRunKindInput::ManufacturingCost(_) => "Manufacturing cost",
        CalculationRunKindInput::Reconciliation(_) => "Reconciliation",
    }
}

fn operation_for(action: &str) -> Option<&'static str> {
    match action {
        "review" => Some(REVIEW_OPERATION),
        "approve" => Some(APPROVE_OPERATION),
        "reject" => Some(REJECT_OPERATION),
        _ => None,
    }
}

fn finance_calculation(kind: &CalculationRunKindInput) -> FinanceCalculation {
    match kind {
        CalculationRunKindInput::Allocation(input) => {
            FinanceCalculation::Allocation(input.clone())
        }
        CalculationRunKindInput::CashFlow(input) => FinanceCalculation::CashFlow(input.clone()),
        CalculationRunKindInput::Consolidation(input) => {
            FinanceCalculation::Consolidation(input.clone())
        }
        CalculationRunKindInput::ThaiStatutory(input) => {
            FinanceCalculation::ThaiStatutory(input.clone())
        }
        CalculationRunKindInput::ManufacturingCost(input) => {
            FinanceCalculation::ManufacturingCost(input.clone())
        }
        CalculationRunKindInput::Reconciliation(input) => {
            FinanceCalculation::Reconciliation(input.clone())
        }
    }
}

/// Zod `decimal` regex (`^-?\d+(?:\.\d+)?$`); `nonnegative`
/// adds the TS refine (`!value.startsWith("-")`, so `-0` fails).
fn valid_decimal(value: &str, nonnegative: bool) -> bool {
    if nonnegative && value.starts_with('-') {
        return false;
    }
    let digits = value.strip_prefix('-').unwrap_or(value);
    let (whole, fraction) = match digits.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (digits, None),
    };
    !whole.is_empty()
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && match fraction {
            Some(fraction) => {
                !fraction.is_empty() && fraction.bytes().all(|byte| byte.is_ascii_digit())
            }
            None => true,
        }
}

fn valid_quantity(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

/// Mirror `calculationRunSchema` structural bounds (`domain/
/// engines.ts`): currency length 3 (upper-cased), scale int
/// 0..12 default 2, policy version positive default 1, optional
/// ids min length 1, then the kind-specific decimal/quantity
/// regexes and array minimums.
pub fn validate_calculation_input(
    input: &CalculationRunCreateInput,
) -> Result<ValidatedCalculationCreate, Error> {
    let fail = || invalid("VALIDATION_FAILED", "Review the calculation run details.");
    if input.currency.encode_utf16().count() != 3 {
        return Err(fail());
    }
    let scale = input.currency_scale.unwrap_or(2);
    if !(0..=12).contains(&scale) {
        return Err(fail());
    }
    let policy_version = input.policy_version.unwrap_or(1);
    if policy_version < 1 {
        return Err(fail());
    }
    if input
        .period_id
        .as_ref()
        .is_some_and(|value| value.encode_utf16().count() < 1)
        || input
            .policy_id
            .as_ref()
            .is_some_and(|value| value.encode_utf16().count() < 1)
    {
        return Err(fail());
    }
    let valid = match &input.calculation {
        CalculationRunKindInput::Allocation(body) => {
            valid_decimal(&body.total, false)
                && !body.weights.is_empty()
                && body.weights.iter().all(|row| {
                    row.key.encode_utf16().count() >= 1 && valid_decimal(&row.weight, true)
                })
        }
        CalculationRunKindInput::CashFlow(body) => {
            valid_decimal(&body.opening_cash, false)
                && valid_decimal(&body.closing_cash, false)
                && valid_decimal(&body.profit, false)
                && valid_decimal(&body.non_cash_adjustments, false)
                && valid_decimal(&body.working_capital_change, false)
                && valid_decimal(&body.investing, false)
                && valid_decimal(&body.financing, false)
                && valid_decimal(&body.fx_effect, false)
        }
        CalculationRunKindInput::Consolidation(body) => {
            valid_decimal(&body.consideration, false)
                && valid_decimal(&body.fair_value_net_assets, false)
                && body.parent_bps <= 10_000
                && body.associate_bps <= 10_000
                && valid_decimal(&body.previous_interest, false)
                && valid_decimal(&body.nci_fair_value, false)
                && valid_decimal(&body.opening_nci, false)
                && valid_decimal(&body.subsidiary_profit, false)
                && valid_decimal(&body.subsidiary_oci, false)
                && valid_decimal(&body.subsidiary_dividends, false)
                && valid_decimal(&body.nci_ownership_change, false)
                && valid_decimal(&body.associate_opening, false)
                && valid_decimal(&body.associate_profit, false)
                && valid_decimal(&body.associate_oci, false)
                && valid_decimal(&body.associate_dividends, false)
                && valid_decimal(&body.associate_impairment, false)
        }
        CalculationRunKindInput::ThaiStatutory(body) => {
            valid_decimal(&body.output_vat, true)
                && valid_decimal(&body.input_vat, true)
                && valid_decimal(&body.disallowed_input_vat, true)
                && valid_decimal(&body.prior_credit, true)
                && valid_decimal(&body.pnd3_withholding, true)
                && valid_decimal(&body.pnd53_withholding, true)
                && valid_decimal(&body.pp36_vat, true)
                && valid_decimal(&body.pnd54_withholding, true)
        }
        CalculationRunKindInput::ManufacturingCost(body) => {
            valid_quantity(&body.opening_quantity_milli)
                && valid_decimal(&body.opening_value, true)
                && body.receipts.iter().all(|row| {
                    valid_quantity(&row.quantity_milli) && valid_decimal(&row.value, true)
                })
                && body
                    .issues
                    .iter()
                    .all(|row| valid_quantity(&row.quantity_milli))
                && valid_decimal(&body.labor, true)
                && valid_decimal(&body.overhead, true)
                && valid_decimal(&body.abnormal_scrap_cost, true)
                && valid_quantity(&body.output_quantity_milli)
        }
        CalculationRunKindInput::Reconciliation(body) => {
            valid_decimal(&body.bank_amount, false)
                && !body.allocations.is_empty()
                && body.allocations.iter().all(|row| {
                    row.reference.encode_utf16().count() >= 1
                        && valid_decimal(&row.amount, false)
                })
        }
    };
    if !valid {
        return Err(fail());
    }
    Ok(ValidatedCalculationCreate {
        currency: input.currency.to_uppercase(),
        scale: u8::try_from(scale).map_err(|_| fail())?,
        policy_version,
    })
}

/// Mirror `calculationDecisionSchema` (`expectedVersion`
/// positive int, `reason` trimmed 3..1000). Returns the
/// trimmed reason.
pub fn validate_decision_input(input: &CalculationDecisionInput) -> Result<String, Error> {
    check_positive_u64(input.expected_version)?;
    trimmed_in_range(&input.reason, 3, 1000)
        .ok_or_else(|| invalid("VALIDATION_FAILED", "Review the calculation decision."))
}

/// Stored `input_json` and the `input` member of the source-hash
/// and fingerprint JSON: TS `JSON.stringify(parsed.input)` over
/// the Zod-parsed inner object (defaults materialized, keys in
/// schema order, bps as JSON numbers).
fn inner_input_json(kind: &CalculationRunKindInput) -> String {
    match kind {
        CalculationRunKindInput::Allocation(body) => {
            let mut weights = String::from("[");
            for (index, row) in body.weights.iter().enumerate() {
                if index > 0 {
                    weights.push(',');
                }
                weights.push_str(&format!(
                    "{{\"key\":{},\"weight\":{}}}",
                    json_string(&row.key),
                    json_string(&row.weight)
                ));
            }
            weights.push(']');
            format!(
                "{{\"total\":{},\"weights\":{}}}",
                json_string(&body.total),
                weights
            )
        }
        CalculationRunKindInput::CashFlow(body) => format!(
            "{{\"openingCash\":{},\"closingCash\":{},\"profit\":{},\"nonCashAdjustments\":{},\"workingCapitalChange\":{},\"investing\":{},\"financing\":{},\"fxEffect\":{}}}",
            json_string(&body.opening_cash),
            json_string(&body.closing_cash),
            json_string(&body.profit),
            json_string(&body.non_cash_adjustments),
            json_string(&body.working_capital_change),
            json_string(&body.investing),
            json_string(&body.financing),
            json_string(&body.fx_effect)
        ),
        CalculationRunKindInput::Consolidation(body) => format!(
            "{{\"consideration\":{},\"previousInterest\":{},\"fairValueNetAssets\":{},\"nciFairValue\":{},\"parentBps\":{},\"openingNci\":{},\"subsidiaryProfit\":{},\"subsidiaryOci\":{},\"subsidiaryDividends\":{},\"nciOwnershipChange\":{},\"associateOpening\":{},\"associateBps\":{},\"associateProfit\":{},\"associateOci\":{},\"associateDividends\":{},\"associateImpairment\":{}}}",
            json_string(&body.consideration),
            json_string(&body.previous_interest),
            json_string(&body.fair_value_net_assets),
            json_string(&body.nci_fair_value),
            body.parent_bps,
            json_string(&body.opening_nci),
            json_string(&body.subsidiary_profit),
            json_string(&body.subsidiary_oci),
            json_string(&body.subsidiary_dividends),
            json_string(&body.nci_ownership_change),
            json_string(&body.associate_opening),
            body.associate_bps,
            json_string(&body.associate_profit),
            json_string(&body.associate_oci),
            json_string(&body.associate_dividends),
            json_string(&body.associate_impairment)
        ),
        CalculationRunKindInput::ThaiStatutory(body) => format!(
            "{{\"outputVat\":{},\"inputVat\":{},\"disallowedInputVat\":{},\"priorCredit\":{},\"pnd3Withholding\":{},\"pnd53Withholding\":{},\"pp36Vat\":{},\"pnd54Withholding\":{}}}",
            json_string(&body.output_vat),
            json_string(&body.input_vat),
            json_string(&body.disallowed_input_vat),
            json_string(&body.prior_credit),
            json_string(&body.pnd3_withholding),
            json_string(&body.pnd53_withholding),
            json_string(&body.pp36_vat),
            json_string(&body.pnd54_withholding)
        ),
        CalculationRunKindInput::ManufacturingCost(body) => {
            let mut receipts = String::from("[");
            for (index, row) in body.receipts.iter().enumerate() {
                if index > 0 {
                    receipts.push(',');
                }
                receipts.push_str(&format!(
                    "{{\"quantityMilli\":{},\"value\":{}}}",
                    json_string(&row.quantity_milli),
                    json_string(&row.value)
                ));
            }
            receipts.push(']');
            let mut issues = String::from("[");
            for (index, row) in body.issues.iter().enumerate() {
                if index > 0 {
                    issues.push(',');
                }
                issues.push_str(&format!(
                    "{{\"quantityMilli\":{}}}",
                    json_string(&row.quantity_milli)
                ));
            }
            issues.push(']');
            format!(
                "{{\"openingQuantityMilli\":{},\"openingValue\":{},\"receipts\":{},\"issues\":{},\"labor\":{},\"overhead\":{},\"abnormalScrapCost\":{},\"outputQuantityMilli\":{}}}",
                json_string(&body.opening_quantity_milli),
                json_string(&body.opening_value),
                receipts,
                issues,
                json_string(&body.labor),
                json_string(&body.overhead),
                json_string(&body.abnormal_scrap_cost),
                json_string(&body.output_quantity_milli)
            )
        }
        CalculationRunKindInput::Reconciliation(body) => {
            let mut allocations = String::from("[");
            for (index, row) in body.allocations.iter().enumerate() {
                if index > 0 {
                    allocations.push(',');
                }
                allocations.push_str(&format!(
                    "{{\"reference\":{},\"amount\":{}}}",
                    json_string(&row.reference),
                    json_string(&row.amount)
                ));
            }
            allocations.push(']');
            format!(
                "{{\"bankAmount\":{},\"allocations\":{}}}",
                json_string(&body.bank_amount),
                allocations
            )
        }
    }
}

/// Replay fingerprint input (TS `parsed`): base fields in
/// schema order with defaults materialized and the currency
/// upper-cased, then `kind` and the inner `input`. Absent
/// optional ids serialize as `null` (REPORT D-fingerprint).
fn parsed_input_json(
    input: &CalculationRunCreateInput,
    validated: &ValidatedCalculationCreate,
    inner: &str,
) -> String {
    format!(
        "{{\"periodId\":{},\"currency\":{},\"currencyScale\":{},\"policyId\":{},\"policyVersion\":{},\"kind\":{},\"input\":{}}}",
        optional_string(&input.period_id),
        json_string(&validated.currency),
        validated.scale,
        optional_string(&input.policy_id),
        validated.policy_version,
        json_string(kind_literal(&input.calculation)),
        inner
    )
}

/// TS source-hash input, byte-for-byte: `digest({kind, input,
/// policyId ?? null, policyVersion, currency, scale})`.
fn source_hash_json(
    input: &CalculationRunCreateInput,
    validated: &ValidatedCalculationCreate,
    inner: &str,
) -> String {
    format!(
        "{{\"kind\":{},\"input\":{},\"policyId\":{},\"policyVersion\":{},\"currency\":{},\"scale\":{}}}",
        json_string(kind_literal(&input.calculation)),
        inner,
        optional_string(&input.policy_id),
        validated.policy_version,
        json_string(&validated.currency),
        validated.scale
    )
}

/// Stored `explanation_json` (TS `explanation` literal):
/// `{engine, label, sourceHash, inputs: Object.keys(input),
/// humanApprovalRequired}` with `inputs` in parsed inner-key
/// order (defaults included).
fn explanation_json(kind: &CalculationRunKindInput, source_hash: &str) -> String {
    let keys: &[&str] = match kind {
        CalculationRunKindInput::Allocation(_) => &["total", "weights"],
        CalculationRunKindInput::CashFlow(_) => &[
            "openingCash",
            "closingCash",
            "profit",
            "nonCashAdjustments",
            "workingCapitalChange",
            "investing",
            "financing",
            "fxEffect",
        ],
        CalculationRunKindInput::Consolidation(_) => &[
            "consideration",
            "previousInterest",
            "fairValueNetAssets",
            "nciFairValue",
            "parentBps",
            "openingNci",
            "subsidiaryProfit",
            "subsidiaryOci",
            "subsidiaryDividends",
            "nciOwnershipChange",
            "associateOpening",
            "associateBps",
            "associateProfit",
            "associateOci",
            "associateDividends",
            "associateImpairment",
        ],
        CalculationRunKindInput::ThaiStatutory(_) => &[
            "outputVat",
            "inputVat",
            "disallowedInputVat",
            "priorCredit",
            "pnd3Withholding",
            "pnd53Withholding",
            "pp36Vat",
            "pnd54Withholding",
        ],
        CalculationRunKindInput::ManufacturingCost(_) => &[
            "openingQuantityMilli",
            "openingValue",
            "receipts",
            "issues",
            "labor",
            "overhead",
            "abnormalScrapCost",
            "outputQuantityMilli",
        ],
        CalculationRunKindInput::Reconciliation(_) => &["bankAmount", "allocations"],
    };
    let mut inputs = String::from("[");
    for (index, key) in keys.iter().enumerate() {
        if index > 0 {
            inputs.push(',');
        }
        inputs.push_str(&json_string(key));
    }
    inputs.push(']');
    format!(
        "{{\"engine\":\"erpx-deterministic-v1\",\"label\":{},\"sourceHash\":{},\"inputs\":{},\"humanApprovalRequired\":true}}",
        json_string(kind_label(kind)),
        json_string(source_hash),
        inputs
    )
}

/// Decide fingerprint / replay input (TS parsed decision in
/// schema order; reason trimmed).
fn decision_input_json(input: &CalculationDecisionInput, reason: &str) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{}}}",
        input.expected_version,
        json_string(reason)
    )
}

struct RunRow {
    status: String,
    version: i64,
    prepared_by: String,
    explanation_json: String,
    result_json: String,
}

async fn read_run(
    c: &mut PgConnection,
    company: &str,
    run_id: &str,
) -> Result<Option<RunRow>, Error> {
    let sql = plan_sql("finance_rd_engine_calculation_run", 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(run_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(RunRow {
            status: row.try_get("status")?,
            version: row.try_get("version")?,
            prepared_by: row.try_get("prepared_by")?,
            explanation_json: row.try_get("explanation_json")?,
            result_json: row.try_get("result_json")?,
        })
    })
    .transpose()
}


fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_CALCULATION_RUN_COMMAND_UNAVAILABLE",
        "The calculation run command is unavailable.",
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

/// Snapshot lock for every table these commands read or write.
pub async fn lock_finance_calculation_run_command_sources(
    c: &mut PgConnection,
) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_calculation_runs,finance_calculation_events,finance_periods,finance_calculation_policies IN SHARE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn trimmed_in_range(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = js_trim(value);
    (min..=max).contains(&utf16_len(trimmed)).then(|| trimmed.to_owned())
}

fn check_positive_u64(value: u64) -> Result<i64, Error> {
    i64::try_from(value)
        .ok()
        .filter(|version| *version >= 1)
        .ok_or_else(|| invalid("VALIDATION_FAILED", "Review the calculation decision."))
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn optional_string(value: &Option<String>) -> String {
    value.as_ref().map_or_else(|| "null".to_owned(), |text| json_string(text))
}

/// TS `fingerprint` shape (landed C2/C3): `authority`/`iam`
/// unset in this slice, so a TS-minted key replayed on Rust
/// fails closed 409 (REPORT D-fingerprint).
fn fingerprint(
    actor: &FinanceCalculationRunCommandActor,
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

fn authority_value(actor: &FinanceCalculationRunCommandActor) -> Value {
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

fn authorize_purchase(facts: &FinanceCalculationRunCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    Ok(())
}

fn authorize_write(facts: &FinanceCalculationRunCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    Ok(())
}

/// TS decide authorization: `finance.write` for review,
/// `finance.approve` for approve/reject (purchase first,
/// exactly like the TS boundary order).
fn authorize_decide(
    facts: &FinanceCalculationRunCommandFacts,
    action: &str,
) -> Result<(), Error> {
    authorize_purchase(facts)?;
    let granted = if action == "review" {
        facts.has_write_permission
    } else {
        facts.has_approve_permission
    };
    if !granted {
        return Err(permission_required());
    }
    Ok(())
}

fn require_company_scope(
    actor: &FinanceCalculationRunCommandActor,
    message: &'static str,
) -> Result<(), Error> {
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(rule(403, "COMPANY_FINANCE_REQUIRED", message));
    }
    Ok(())
}

fn actor_coherent(actor: &FinanceCalculationRunCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && !actor.holding_id.is_empty()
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

/// Prepare replay (TS `priorCommand` port).
async fn replay_stored(
    c: &mut PgConnection,
    actor: &FinanceCalculationRunCommandActor,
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

/// Decide replay (TS `replayCommand` port): binds the run id.
async fn replay_decide(
    c: &mut PgConnection,
    actor: &FinanceCalculationRunCommandActor,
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

struct CalcReceipt<'a, T> {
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
    actor: &FinanceCalculationRunCommandActor,
    arg: CalcReceipt<'_, T>,
) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let CalcReceipt {
        operation,
        record_id,
        version,
        request_hash,
        command,
        now,
        result,
    } = arg;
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

/// Recheck one retained guard condition on this unit (landed
/// D3 shape). A false condition aborts the command closed;
/// the raced surface is probed (REPORT W-FX4).
async fn guard_ok(c: &mut PgConnection, kind: &str, binds: Vec<&str>) -> Result<bool, Error> {
    let guard = super::native_finance_read_sql::guard_statement(kind).ok_or_else(unavailable)?;
    if guard.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = format!("SELECT ({})", postgres_sql(guard.condition));
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        query = query.bind(bind);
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

fn stored_string(value: &Value, key: &str) -> Result<String, Error> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(unavailable)
}

fn stored_i64(value: &Value, key: &str) -> Result<i64, Error> {
    value.get(key).and_then(Value::as_i64).ok_or_else(unavailable)
}

/// TS `createCalculationRun`, in TS order on this unit: write
/// permission, Company scope, schema, `calc-{key}` run id,
/// replay, period exists, policy approved, deterministic
/// calculation, run + prepare event, receipt.
pub async fn create_calculation_run(
    c: &mut PgConnection,
    actor: &FinanceCalculationRunCommandActor,
    facts: &FinanceCalculationRunCommandFacts,
    command: &CommandKey,
    input: &CalculationRunCreateInput,
    now: i64,
) -> Result<PreparedCalculationRunResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    require_company_scope(
        actor,
        "Use a Company finance assignment to prepare calculations.",
    )?;
    let validated = validate_calculation_input(input)?;
    let inner = inner_input_json(&input.calculation);
    let request_json = parsed_input_json(input, &validated, &inner);
    let run_id = format!("calc-{}", command.as_str());
    if let Some(raw) = replay_stored(c, actor, command, PREPARE_OPERATION, &request_json).await? {
        let value: Value = serde_json::from_str(&raw).map_err(|_| unavailable())?;
        return Ok(PreparedCalculationRunResult {
            id: stored_string(&value, "id")?,
            kind: stored_string(&value, "kind")?,
            status: stored_string(&value, "status")?,
            version: stored_i64(&value, "version")?,
            source_hash: stored_string(&value, "sourceHash")?,
            result: value.get("result").cloned().ok_or_else(unavailable)?,
        });
    }
    if let Some(period_id) = &input.period_id {
        let sql = plan_sql("finance_rd_engine_period_exists", 2).await?;
        if !read_exists(c, sql, vec![period_id.as_str(), &actor.company_id]).await? {
            return Err(rule(
                404,
                "PERIOD_NOT_FOUND",
                "Accounting period not found.",
            ));
        }
    }
    if let Some(policy_id) = &input.policy_id {
        let version_text = validated.policy_version.to_string();
        let sql = plan_sql("finance_rd_engine_policy_approved", 3).await?;
        if !read_exists(
            c,
            sql,
            vec![policy_id.as_str(), &actor.company_id, &version_text],
        )
        .await?
        {
            return Err(conflict(
                "POLICY_NOT_APPROVED",
                "The selected calculation policy and version must be approved.",
            ));
        }
    }
    let calculation = finance_calculation(&input.calculation);
    let collation = FinanceCollation::english().map_err(|_| unavailable())?;
    let result = calculate_finance(&calculation, validated.scale, &collation).map_err(|cause| {
        invalid(
            "CALCULATION_INVALID",
            Box::leak(cause.0.into_boxed_str()),
        )
    })?;
    let source_hash = sha256_hex(&source_hash_json(input, &validated, &inner));
    let result_json = serde_json::to_string(&result).map_err(|_| unavailable())?;
    let explanation = explanation_json(&input.calculation, &source_hash);
    let inserted = sqlx::query(
        "INSERT INTO finance_calculation_runs(id,company_id,holding_id,kind,policy_id,policy_version,period_id,currency,currency_scale,source_hash,input_json,result_json,explanation_json,status,version,prepared_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,'prepared',1,$14,$15,$16)",
    )
    .bind(&run_id)
    .bind(&actor.company_id)
    .bind(&actor.holding_id)
    .bind(kind_literal(&input.calculation))
    .bind(input.policy_id.clone())
    .bind(validated.policy_version)
    .bind(input.period_id.clone())
    .bind(&validated.currency)
    .bind(i64::from(validated.scale))
    .bind(&source_hash)
    .bind(&inner)
    .bind(&result_json)
    .bind(&explanation)
    .bind(&actor.user_id)
    .bind(now)
    .bind(now)
    .execute(&mut *c)
    .await?;
    if inserted.rows_affected() != 1 {
        return Err(unavailable());
    }
    let event_id = fresh_id(c).await?;
    let event_hash = sha256_hex(&result_json);
    let inserted = sqlx::query(
        "INSERT INTO finance_calculation_events VALUES($1,$2,1,'prepare',$3,'Prepared deterministic calculation',$4,$5)",
    )
    .bind(&event_id)
    .bind(&run_id)
    .bind(&actor.user_id)
    .bind(&event_hash)
    .bind(now)
    .execute(&mut *c)
    .await?;
    if inserted.rows_affected() != 1 {
        return Err(unavailable());
    }
    let prepared = PreparedCalculationRunResult {
        id: run_id.clone(),
        kind: kind_literal(&input.calculation).to_owned(),
        status: "prepared".to_owned(),
        version: 1,
        source_hash,
        result: serde_json::to_value(&result).map_err(|_| unavailable())?,
    };
    let request_hash = fingerprint(actor, PREPARE_OPERATION, &run_id, &request_json);
    commit_receipt(
        c,
        actor,
        CalcReceipt {
            operation: PREPARE_OPERATION,
            record_id: &run_id,
            version: 1,
            request_hash: &request_hash,
            command,
            now,
            result: &prepared,
        },
    )
    .await?;
    Ok(prepared)
}

pub struct CalcDecide<'a> {
    pub command: &'a CommandKey,
    pub run_id: &'a str,
    pub action: &'a str,
    pub input: &'a CalculationDecisionInput,
    pub now: i64,
}

/// TS `decideCalculationRun`, in TS order on this unit: write
/// (review) or approve permission, Company scope, decide
/// schema, run read, source-engine gates, transition, version,
/// direct self-review, replay, run-version guard, predicated
/// update + decide event, receipt. Replay sits after the row
/// checks exactly like the TS commit (REPORT D-replay): a
/// same-key retry after a successful decide surfaces the
/// transition error on both routes.
pub async fn decide_calculation_run(
    c: &mut PgConnection,
    actor: &FinanceCalculationRunCommandActor,
    facts: &FinanceCalculationRunCommandFacts,
    arg: CalcDecide<'_>,
) -> Result<DecidedCalculationRunResult, Error> {
    let CalcDecide {
        command,
        run_id,
        action,
        input,
        now,
    } = arg;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let operation = operation_for(action).ok_or_else(unavailable)?;
    authorize_decide(facts, action)?;
    require_company_scope(
        actor,
        "Use a Company finance assignment to decide calculations.",
    )?;
    let reason = validate_decision_input(input)?;
    let run = read_run(c, &actor.company_id, run_id).await?.ok_or_else(|| {
        rule(
            404,
            "CALCULATION_NOT_FOUND",
            "Calculation run not found.",
        )
    })?;
    let explanation: Value =
        serde_json::from_str(&run.explanation_json).map_err(|_| unavailable())?;
    match explanation.get("engine").and_then(Value::as_str) {
        Some("source-vat-register-v1") => {
            return Err(conflict(
                "VAT_PACKAGE_WORKFLOW_REQUIRED",
                "Review this source-derived calculation through its VAT filing package.",
            ));
        }
        Some("source-acquisition-v1") => {
            return Err(conflict(
                "ACQUISITION_WORKFLOW_REQUIRED",
                "Review this source-derived calculation through its acquisition evidence.",
            ));
        }
        _ => {}
    }
    let expected = if action == "review" {
        "prepared"
    } else {
        "reviewed"
    };
    let next = if action == "reject" {
        "rejected"
    } else if action == "review" {
        "reviewed"
    } else {
        "approved"
    };
    if run.status != expected
        && !(action == "reject" && (run.status == "prepared" || run.status == "reviewed"))
    {
        return Err(conflict(
            "INVALID_CALCULATION_TRANSITION",
            Box::leak(format!("Calculation must be {expected} before {action}.").into_boxed_str()),
        ));
    }
    let expected_version =
        i64::try_from(input.expected_version).map_err(|_| unavailable())?;
    if run.version != expected_version {
        return Err(conflict(
            "VERSION_CONFLICT",
            "The calculation changed. Refresh and review again.",
        ));
    }
    if run.prepared_by == actor.user_id {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "A different person must review or approve this calculation.",
        ));
    }
    let input_json = decision_input_json(input, &reason);
    if let Some(raw) = replay_decide(c, actor, command, operation, run_id, &input_json).await? {
        let value: Value = serde_json::from_str(&raw).map_err(|_| unavailable())?;
        return Ok(DecidedCalculationRunResult {
            id: stored_string(&value, "id")?,
            status: stored_string(&value, "status")?,
            version: stored_i64(&value, "version")?,
        });
    }
    let version_text = run.version.to_string();
    if !guard_ok(
        c,
        "finance_guard_engine_run_version",
        vec![run_id, &actor.company_id, &run.status, &version_text],
    )
    .await?
    {
        return Err(unavailable());
    }
    let updated = if action == "review" {
        sqlx::query(
            "UPDATE finance_calculation_runs SET status=$1,version=version+1,updated_at=$2,reviewed_by=$3 WHERE id=$4 AND company_id=$5 AND status=$6 AND version=$7",
        )
        .bind(next)
        .bind(now)
        .bind(&actor.user_id)
        .bind(run_id)
        .bind(&actor.company_id)
        .bind(&run.status)
        .bind(run.version)
        .execute(&mut *c)
        .await?
    } else {
        sqlx::query(
            "UPDATE finance_calculation_runs SET status=$1,version=version+1,updated_at=$2,approved_by=$3 WHERE id=$4 AND company_id=$5 AND status=$6 AND version=$7",
        )
        .bind(next)
        .bind(now)
        .bind(&actor.user_id)
        .bind(run_id)
        .bind(&actor.company_id)
        .bind(&run.status)
        .bind(run.version)
        .execute(&mut *c)
        .await?
    };
    if updated.rows_affected() != 1 {
        return Err(unavailable());
    }
    let new_version = run.version + 1;
    let event_id = fresh_id(c).await?;
    let event_hash = sha256_hex(&run.result_json);
    let inserted = sqlx::query(
        "INSERT INTO finance_calculation_events VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(&event_id)
    .bind(run_id)
    .bind(new_version)
    .bind(action)
    .bind(&actor.user_id)
    .bind(&reason)
    .bind(&event_hash)
    .bind(now)
    .execute(&mut *c)
    .await?;
    if inserted.rows_affected() != 1 {
        return Err(unavailable());
    }
    let decided = DecidedCalculationRunResult {
        id: run_id.to_owned(),
        status: next.to_owned(),
        version: new_version,
    };
    let request_hash = fingerprint(actor, operation, run_id, &input_json);
    commit_receipt(
        c,
        actor,
        CalcReceipt {
            operation,
            record_id: run_id,
            version: new_version,
            request_hash: &request_hash,
            command,
            now,
            result: &decided,
        },
    )
    .await?;
    Ok(decided)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create(text: &str) -> CalculationRunCreateInput {
        serde_json::from_str(text).unwrap()
    }



    #[test]
    fn validators_mirror_schemas() {
        let valid = create(
            r#"{"currency":"thb","kind":"reconciliation","input":{"bankAmount":"10.00","allocations":[{"reference":"r1","amount":"10.00"}]}}"#,
        );
        let validated = validate_calculation_input(&valid).unwrap();
        assert_eq!(validated.currency, "THB");
        assert_eq!(validated.scale, 2);
        assert_eq!(validated.policy_version, 1);
        let bad_bps = create(
            r#"{"currency":"THB","kind":"consolidation","input":{"consideration":"1","fairValueNetAssets":"1","parentBps":10001}}"#,
        );
        assert!(validate_calculation_input(&bad_bps).is_err());
        let bad_scale = create(
            r#"{"currency":"THB","currencyScale":13,"kind":"reconciliation","input":{"bankAmount":"10.00","allocations":[{"reference":"r1","amount":"10.00"}]}}"#,
        );
        assert!(validate_calculation_input(&bad_scale).is_err());
        let bad_currency = create(
            r#"{"currency":"TH","kind":"reconciliation","input":{"bankAmount":"10.00","allocations":[{"reference":"r1","amount":"10.00"}]}}"#,
        );
        assert!(validate_calculation_input(&bad_currency).is_err());
        let bad_weight = create(
            r#"{"currency":"THB","kind":"allocation","input":{"total":"10.00","weights":[{"key":"a","weight":"-1"}]}}"#,
        );
        assert!(validate_calculation_input(&bad_weight).is_err());
        let bad_quantity = create(
            r#"{"currency":"THB","kind":"manufacturing_cost","input":{"openingQuantityMilli":"1.5","openingValue":"0","labor":"0","overhead":"0","abnormalScrapCost":"0","outputQuantityMilli":"1"}}"#,
        );
        assert!(validate_calculation_input(&bad_quantity).is_err());
        let decision = CalculationDecisionInput {
            expected_version: 1,
            reason: "  Independent review done  ".to_owned(),
        };
        assert_eq!(validate_decision_input(&decision).unwrap(), "Independent review done");
        let long = CalculationDecisionInput {
            expected_version: 1,
            reason: "x".repeat(1001),
        };
        assert!(validate_decision_input(&long).is_err());
        let zero = CalculationDecisionInput {
            expected_version: 0,
            reason: "Independent review done".to_owned(),
        };
        assert!(validate_decision_input(&zero).is_err());
    }

    #[test]
    fn canonical_json_builders_keep_field_order() {
        let input = create(
            r#"{"currency":"thb","kind":"consolidation","input":{"consideration":"100","fairValueNetAssets":"80","parentBps":7500}}"#,
        );
        let validated = validate_calculation_input(&input).unwrap();
        let inner = inner_input_json(&input.calculation);
        assert_eq!(
            inner,
            "{\"consideration\":\"100\",\"previousInterest\":\"0\",\"fairValueNetAssets\":\"80\",\"nciFairValue\":\"0\",\"parentBps\":7500,\"openingNci\":\"0\",\"subsidiaryProfit\":\"0\",\"subsidiaryOci\":\"0\",\"subsidiaryDividends\":\"0\",\"nciOwnershipChange\":\"0\",\"associateOpening\":\"0\",\"associateBps\":0,\"associateProfit\":\"0\",\"associateOci\":\"0\",\"associateDividends\":\"0\",\"associateImpairment\":\"0\"}"
        );
        assert_eq!(
            parsed_input_json(&input, &validated, &inner),
            format!(
                "{{\"periodId\":null,\"currency\":\"THB\",\"currencyScale\":2,\"policyId\":null,\"policyVersion\":1,\"kind\":\"consolidation\",\"input\":{inner}}}"
            )
        );
        assert_eq!(
            source_hash_json(&input, &validated, &inner),
            format!(
                "{{\"kind\":\"consolidation\",\"input\":{inner},\"policyId\":null,\"policyVersion\":1,\"currency\":\"THB\",\"scale\":2}}"
            )
        );
        assert_eq!(
            explanation_json(&input.calculation, "hash-1"),
            "{\"engine\":\"erpx-deterministic-v1\",\"label\":\"NCI / Equity / Goodwill\",\"sourceHash\":\"hash-1\",\"inputs\":[\"consideration\",\"previousInterest\",\"fairValueNetAssets\",\"nciFairValue\",\"parentBps\",\"openingNci\",\"subsidiaryProfit\",\"subsidiaryOci\",\"subsidiaryDividends\",\"nciOwnershipChange\",\"associateOpening\",\"associateBps\",\"associateProfit\",\"associateOci\",\"associateDividends\",\"associateImpairment\"],\"humanApprovalRequired\":true}"
        );
        let decision = CalculationDecisionInput {
            expected_version: 2,
            reason: "unused".to_owned(),
        };
        assert_eq!(
            decision_input_json(&decision, "Independent review"),
            "{\"expectedVersion\":2,\"reason\":\"Independent review\"}"
        );
    }
}

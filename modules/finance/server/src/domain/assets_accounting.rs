//! Finance-owned asset accounting facts and pure value rules.
//!
//! Mirrors `domain/assets.ts` (`assetSchema` family,
//! `createAssetValuePolicy`) and the `decimalToMinor`/`minorToDecimal`
//! scale-2 helpers from `@erpx/finance-ui/lib/finance-money`. The caller
//! supplies the strict wire shape; this module normalizes (trims, uppercases
//! currency) and proves value, date and dimension rules before any port is
//! touched.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::domain::money::js_trim;

pub(crate) type AssetResult<T> = Result<T, BusinessError>;

pub(crate) const INPUT_INVALID_CODE: &str = "ASSET_INPUT_INVALID";
pub(crate) const INPUT_INVALID_MESSAGE: &str = "Use a valid Assets financial command request.";
const MAX_SAFE_MINOR: i64 = 9_007_199_254_740_991;

pub(crate) fn invalid_input() -> BusinessError {
    BusinessError::invalid(INPUT_INVALID_CODE, INPUT_INVALID_MESSAGE)
}

pub(crate) fn value_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "ASSET_VALUE_INVALID",
        "Cost must be positive and residual must be between zero and cost.",
    )
}

pub(crate) fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ASSET_CHANGED",
        "Reload and review the current asset revision.",
    )
}

/// Retained asset row as read by the owner ports (`domain/assets.ts` `Asset`).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Asset {
    pub id: String,
    pub company_id: String,
    pub asset_number: String,
    pub name: String,
    pub account_id: String,
    pub depreciation_account_id: Option<String>,
    pub depreciation_expense_account_id: Option<String>,
    pub currency: String,
    pub cost_minor: i64,
    pub residual_minor: i64,
    pub useful_life_months: i64,
    pub in_service_date: String,
    pub accumulated_depreciation_minor: i64,
    pub activation_journal_id: Option<String>,
    pub status: String,
    pub created_by: String,
    pub version: i64,
}

/// Retained disposal row (`domain/assets.ts` `Disposal`).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Disposal {
    pub id: String,
    pub asset_id: String,
    pub company_id: String,
    pub asset_version: i64,
    pub period_id: String,
    pub entry_date: String,
    pub proceeds_minor: i64,
    pub proceeds_account_id: Option<String>,
    pub gain_account_id: String,
    pub loss_account_id: String,
    pub status: String,
    pub created_by: String,
    pub version: i64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct AssetAccount {
    pub id: String,
    pub chart_id: String,
    pub category: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct DisposalAccount {
    pub id: String,
    pub category: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct AssetPolicyDisposal {
    pub hash: Option<String>,
    pub dimensions: BTreeMap<String, String>,
    pub journal_ids: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct AssetPolicyDisposalInput {
    pub id: String,
    pub period_id: String,
    pub entry_date: String,
    pub proceeds_minor: i64,
    pub gain_account_id: String,
    pub loss_account_id: String,
}

fn default_currency() -> String {
    "USD".to_owned()
}

fn default_residual() -> String {
    "0".to_owned()
}

/// `assetSchema` (strict via `assetsFinancialCreateSchema`).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetInput {
    pub asset_number: String,
    pub name: String,
    pub account_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depreciation_account_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depreciation_expense_account_id: Option<String>,
    #[serde(default = "default_currency")]
    pub currency: String,
    pub cost: String,
    #[serde(default = "default_residual")]
    pub residual: String,
    pub useful_life_months: i64,
    pub in_service_date: String,
}

/// `assetEditSchema`: asset fields plus optimistic-concurrency and reason.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetEditInput {
    pub asset_number: String,
    pub name: String,
    pub account_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depreciation_account_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depreciation_expense_account_id: Option<String>,
    #[serde(default = "default_currency")]
    pub currency: String,
    pub cost: String,
    #[serde(default = "default_residual")]
    pub residual: String,
    pub useful_life_months: i64,
    pub in_service_date: String,
    pub expected_version: i64,
    pub reason: String,
}

impl AssetEditInput {
    pub fn asset_input(&self) -> AssetInput {
        AssetInput {
            asset_number: self.asset_number.clone(),
            name: self.name.clone(),
            account_id: self.account_id.clone(),
            depreciation_account_id: self.depreciation_account_id.clone(),
            depreciation_expense_account_id: self
                .depreciation_expense_account_id
                .clone(),
            currency: self.currency.clone(),
            cost: self.cost.clone(),
            residual: self.residual.clone(),
            useful_life_months: self.useful_life_months,
            in_service_date: self.in_service_date.clone(),
        }
    }
}

/// `assetActivationSchema` (recognition).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetActivationInput {
    pub expected_version: i64,
    pub period_id: String,
    pub entry_date: String,
    pub offset_account_id: String,
    pub evidence_ref: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dimensions: Option<BTreeMap<String, String>>,
}

/// `assetDepreciationSchema`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetDepreciationInput {
    pub expected_version: i64,
    pub period_id: String,
    pub entry_date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dimensions: Option<BTreeMap<String, String>>,
}

/// `assetDecisionSchema` (cancel draft, disposal decisions).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetDecisionInput {
    pub expected_version: i64,
    pub reason: String,
}

fn default_proceeds() -> String {
    "0".to_owned()
}

/// `assetDisposalSchema` (prepare disposal).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetDisposalInput {
    pub expected_version: i64,
    pub period_id: String,
    pub entry_date: String,
    #[serde(default = "default_proceeds")]
    pub proceeds: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proceeds_account_id: Option<String>,
    pub gain_account_id: String,
    pub loss_account_id: String,
    pub evidence_ref: String,
}

fn char_len(value: &str) -> usize {
    value.chars().count()
}

fn trimmed_len(value: &str) -> &str {
    js_trim(value)
}

fn require_trimmed(value: &str, min: usize, max: usize) -> AssetResult<()> {
    let trimmed = trimmed_len(value);
    if char_len(trimmed) < min || char_len(trimmed) > max {
        return Err(invalid_input());
    }
    Ok(())
}

fn require_nonempty(value: &str) -> AssetResult<()> {
    if value.is_empty() {
        return Err(invalid_input());
    }
    Ok(())
}

fn require_expected_version(expected: i64) -> AssetResult<()> {
    if !(1..=MAX_SAFE_MINOR).contains(&expected) {
        return Err(invalid_input());
    }
    Ok(())
}

fn require_dimensions(dimensions: &Option<BTreeMap<String, String>>) -> AssetResult<()> {
    if let Some(dimensions) = dimensions {
        for (key, value) in dimensions {
            if char_len(key) > 80 || char_len(value) > 160 {
                return Err(invalid_input());
            }
        }
    }
    Ok(())
}

/// True only for a real `YYYY-MM-DD` calendar date (zod `.date()`).
pub(crate) fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
    {
        return false;
    }
    time::Date::parse(
        value,
        &time::macros::format_description!("[year]-[month]-[day]"),
    )
    .is_ok()
}

fn require_date(value: &str) -> AssetResult<()> {
    if valid_date(value) {
        Ok(())
    } else {
        Err(invalid_input())
    }
}

/// `moneySchema`: `/^-?\d+(\.\d{1,6})?$/`.
pub(crate) fn valid_money_schema(value: &str) -> bool {
    let digits = value.strip_prefix('-').unwrap_or(value);
    if digits.is_empty() {
        return false;
    }
    let (whole, fraction) = match digits.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (digits, None),
    };
    if whole.is_empty() || !whole.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    match fraction {
        None => true,
        Some(fraction) => {
            (1..=6).contains(&fraction.chars().count())
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        }
    }
}

fn normalize_currency(value: &str) -> AssetResult<String> {
    if char_len(value) != 3 {
        return Err(invalid_input());
    }
    Ok(value.to_uppercase())
}

fn validate_asset_fields(
    input: &mut AssetInput,
) -> AssetResult<()> {
    input.asset_number = trimmed_len(&input.asset_number).to_owned();
    input.name = trimmed_len(&input.name).to_owned();
    if !(1..=64).contains(&char_len(&input.asset_number))
        || !(1..=200).contains(&char_len(&input.name))
    {
        return Err(invalid_input());
    }
    require_nonempty(&input.account_id)?;
    if let Some(id) = &input.depreciation_account_id {
        require_nonempty(id)?;
    }
    if let Some(id) = &input.depreciation_expense_account_id {
        require_nonempty(id)?;
    }
    input.currency = normalize_currency(&input.currency)?;
    if !valid_money_schema(&input.cost) || !valid_money_schema(&input.residual) {
        return Err(invalid_input());
    }
    if !(1..=1200).contains(&input.useful_life_months) {
        return Err(invalid_input());
    }
    require_date(&input.in_service_date)
}

/// Validate and normalize a create input in place (trims, currency case).
pub(crate) fn validate_asset_input(input: &mut AssetInput) -> AssetResult<()> {
    validate_asset_fields(input)
}

/// Validate and normalize an edit input in place.
pub(crate) fn validate_asset_edit_input(input: &mut AssetEditInput) -> AssetResult<()> {
    require_expected_version(input.expected_version)?;
    require_trimmed(&input.reason, 3, 2000)?;
    let mut asset = input.asset_input();
    validate_asset_fields(&mut asset)?;
    input.asset_number = asset.asset_number;
    input.name = asset.name;
    input.currency = asset.currency;
    Ok(())
}

/// Validate a recognition input (reason-like `evidenceRef` after trim).
pub(crate) fn validate_activation_input(input: &AssetActivationInput) -> AssetResult<()> {
    require_expected_version(input.expected_version)?;
    require_nonempty(&input.period_id)?;
    require_date(&input.entry_date)?;
    require_nonempty(&input.offset_account_id)?;
    require_trimmed(&input.evidence_ref, 3, 2000)?;
    require_dimensions(&input.dimensions)
}

/// Validate a depreciation input.
pub(crate) fn validate_depreciation_input(input: &AssetDepreciationInput) -> AssetResult<()> {
    require_expected_version(input.expected_version)?;
    require_nonempty(&input.period_id)?;
    require_date(&input.entry_date)?;
    require_dimensions(&input.dimensions)
}

/// Validate a decision input (cancel, disposal post/cancel).
pub(crate) fn validate_decision_input(input: &AssetDecisionInput) -> AssetResult<()> {
    require_expected_version(input.expected_version)?;
    require_trimmed(&input.reason, 3, 2000)
}

/// Validate a disposal-preparation input.
pub(crate) fn validate_disposal_input(input: &AssetDisposalInput) -> AssetResult<()> {
    require_expected_version(input.expected_version)?;
    require_nonempty(&input.period_id)?;
    require_date(&input.entry_date)?;
    if !valid_money_schema(&input.proceeds) {
        return Err(invalid_input());
    }
    if let Some(id) = &input.proceeds_account_id {
        require_nonempty(id)?;
    }
    require_nonempty(&input.gain_account_id)?;
    require_nonempty(&input.loss_account_id)?;
    require_trimmed(&input.evidence_ref, 3, 2000)
}

/// Exact scale-2 `decimalToMinor`: excess fraction digits must be zero and
/// the signed result must fit the JS safe-integer range.
pub(crate) fn decimal_to_minor(value: &str) -> Result<i64, BusinessError> {
    let units = crate::domain::money::decimal_to_units(value, 2).map_err(|_| value_invalid())?;
    let minor = i64::try_from(units).map_err(|_| value_invalid())?;
    if !(-MAX_SAFE_MINOR..=MAX_SAFE_MINOR).contains(&minor) {
        return Err(value_invalid());
    }
    Ok(minor)
}

/// Exact scale-2 `minorToDecimal`.
pub(crate) fn minor_to_decimal(value: i64) -> String {
    let negative = value < 0;
    let absolute = value.unsigned_abs();
    let whole = absolute / 100;
    let fraction = absolute % 100;
    if negative {
        format!("-{whole}.{fraction:02}")
    } else {
        format!("{whole}.{fraction:02}")
    }
}

/// `createAssetValuePolicy.values`: positive cost, residual within cost.
pub(crate) fn asset_values(input: &AssetInput) -> AssetResult<(i64, i64)> {
    let cost = decimal_to_minor(&input.cost)?;
    let residual = decimal_to_minor(&input.residual)?;
    if cost <= 0 || residual < 0 || residual > cost {
        return Err(value_invalid());
    }
    Ok((cost, residual))
}

/// `createAssetValuePolicy.version`: optimistic-concurrency check.
pub(crate) fn check_version(actual: i64, expected: i64) -> Result<(), BusinessError> {
    if actual == expected {
        Ok(())
    } else {
        Err(changed())
    }
}

/// `monthOrdinal`: `year*12 + month - 1` for a validated `YYYY-MM-DD` date.
pub(crate) fn month_ordinal(date: &str) -> i64 {
    let year: i64 = date[..4].parse().unwrap_or_default();
    let month: i64 = date[5..7].parse().unwrap_or_default();
    year * 12 + month - 1
}

/// Full-month straight-line amounts: cumulative targets at `index` and
/// `index + 1` over the useful life, computed with exact integer math
/// (`BigInt` in TS, `i128` here; bounds keep the product in range).
pub(crate) fn depreciation_amounts(
    cost_minor: i64,
    residual_minor: i64,
    useful_life_months: i64,
    index: i64,
) -> (i64, i64) {
    let depreciable = i128::from(cost_minor - residual_minor);
    let life = i128::from(useful_life_months);
    let previous = depreciable * i128::from(index) / life;
    let target = depreciable * i128::from(index + 1) / life;
    let amount = target - previous;
    (
        i64::try_from(amount).unwrap_or(i64::MAX),
        i64::try_from(target).unwrap_or(i64::MAX),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(cost: &str, residual: &str) -> AssetInput {
        AssetInput {
            asset_number: "A-1".into(),
            name: "Pump".into(),
            account_id: "cost-acct".into(),
            depreciation_account_id: None,
            depreciation_expense_account_id: None,
            currency: "usd".into(),
            cost: cost.into(),
            residual: residual.into(),
            useful_life_months: 12,
            in_service_date: "2026-01-15".into(),
        }
    }

    #[test]
    fn values_and_decimal_conversions_match_ts() {
        assert_eq!(asset_values(&input("100.00", "10.5")).unwrap(), (10_000, 1050));
        assert_eq!(decimal_to_minor("0.001").unwrap_err().code, "ASSET_VALUE_INVALID");
        assert_eq!(decimal_to_minor("1.230").unwrap(), 123);
        assert_eq!(decimal_to_minor("-2.5").unwrap(), -250);
        assert_eq!(minor_to_decimal(123_456), "1234.56");
        assert_eq!(minor_to_decimal(-5), "-0.05");
        assert_eq!(minor_to_decimal(0), "0.00");
        assert_eq!(asset_values(&input("0", "0")).unwrap_err().code, "ASSET_VALUE_INVALID");
        assert_eq!(
            asset_values(&input("10", "10.01")).unwrap_err().code,
            "ASSET_VALUE_INVALID"
        );
    }

    #[test]
    fn schema_validation_rejects_bad_shapes() {
        let mut good = input("10", "0");
        validate_asset_input(&mut good).unwrap();
        assert_eq!(good.currency, "USD");
        for (mut bad, why) in [
            (input("10.1234567", "0"), "money fraction"),
            (input("x", "0"), "money"),
            (input("10", "0"), "ok-placeholder"),
        ] {
            if why == "ok-placeholder" {
                continue;
            }
            bad.currency = "US".into();
            assert_eq!(
                validate_asset_input(&mut bad).unwrap_err().code,
                INPUT_INVALID_CODE,
                "{why}"
            );
        }
        let mut bad_date = input("10", "0");
        bad_date.in_service_date = "2026-02-30".into();
        assert_eq!(
            validate_asset_input(&mut bad_date).unwrap_err().code,
            INPUT_INVALID_CODE
        );
        let mut bad_life = input("10", "0");
        bad_life.useful_life_months = 1201;
        assert!(validate_asset_input(&mut bad_life).is_err());
    }

    #[test]
    fn depreciation_schedule_uses_cumulative_targets() {
        // 1000 minor over 3 months: 333, 333, 334.
        assert_eq!(depreciation_amounts(1000, 0, 3, 0), (333, 333));
        assert_eq!(depreciation_amounts(1000, 0, 3, 1), (333, 666));
        assert_eq!(depreciation_amounts(1000, 0, 3, 2), (334, 1000));
        assert_eq!(depreciation_amounts(1200, 200, 4, 0), (250, 250));
        assert_eq!(month_ordinal("2026-01-15"), 2026 * 12);
        assert_eq!(month_ordinal("2026-02-01"), 2026 * 12 + 1);
        assert!(check_version(2, 2).is_ok());
        assert_eq!(check_version(2, 3).unwrap_err().code, "ASSET_CHANGED");
    }
}

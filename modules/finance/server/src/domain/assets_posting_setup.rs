//! Posting-prerequisite setup shapes for the Assets accounting commands.
//!
//! Mirrors `domain/assets-posting-prerequisites.ts`: every setup request is
//! `{expectedVersion: 0, contextKey, input}` with a strict inner input
//! (`createChartSchema` / `createAccountSchema` / `createPeriodSchema` from
//! `domain/finance.ts`, `manualRateSchema` from `domain/company-money.ts`).
//! Validation and normalization live here; persistence stays behind the
//! `AssetPostingPrerequisitePort` in the application layer.
use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};

use super::assets_accounting::{INPUT_INVALID_CODE, INPUT_INVALID_MESSAGE, valid_date};
use crate::domain::money::js_trim;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AssetPostingSetupKind {
    Chart,
    Account,
    Period,
    Rate,
}

/// A validated setup request handed to the prerequisite port. `input` is the
/// normalized strict inner object (camelCase), never the raw request body.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssetPostingSetupRequest {
    pub kind: AssetPostingSetupKind,
    pub context_key: String,
    pub input: serde_json::Value,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(INPUT_INVALID_CODE, INPUT_INVALID_MESSAGE)
}

fn char_len(value: &str) -> usize {
    value.chars().count()
}

fn require_trimmed(value: &str, min: usize, max: usize) -> Result<String, BusinessError> {
    let trimmed = js_trim(value);
    if char_len(trimmed) < min || char_len(trimmed) > max {
        return Err(invalid());
    }
    Ok(trimmed.to_owned())
}

fn require_currency(value: &str) -> Result<String, BusinessError> {
    if char_len(value) != 3 {
        return Err(invalid());
    }
    Ok(value.to_uppercase())
}

fn valid_context_key(value: &str) -> bool {
    value.chars().count() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ChartInput {
    name: String,
    base_currency: String,
    #[serde(default = "default_basis")]
    accounting_basis: String,
}

fn default_basis() -> String {
    "IFRS".to_owned()
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AccountInput {
    chart_id: String,
    code: String,
    name: String,
    category: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none"
    )]
    parent_id: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    currency: Option<String>,
    #[serde(default)]
    is_control: bool,
    #[serde(default = "default_control_kind")]
    control_kind: String,
}

fn default_control_kind() -> String {
    "none".to_owned()
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PeriodInput {
    name: String,
    start_date: String,
    end_date: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RateInput {
    currency: String,
    effective_date: String,
    currency_per_usd: String,
    #[serde(default)]
    note: String,
}

const ACCOUNT_CATEGORIES: [&str; 7] = [
    "asset",
    "liability",
    "equity",
    "revenue",
    "expense",
    "other_income",
    "other_expense",
];

const CONTROL_KINDS: [&str; 4] = ["none", "receivable", "payable", "bank"];

fn normalize_chart(mut input: ChartInput) -> Result<serde_json::Value, BusinessError> {
    input.name = require_trimmed(&input.name, 1, 160)?;
    input.base_currency = require_currency(&input.base_currency)?;
    input.accounting_basis = require_trimmed_basis(&input.accounting_basis)?;
    serde_json::to_value(input).map_err(|_| invalid())
}

fn require_trimmed_basis(value: &str) -> Result<String, BusinessError> {
    let trimmed = js_trim(value);
    if char_len(trimmed) > 40 {
        return Err(invalid());
    }
    Ok(trimmed.to_owned())
}

fn normalize_account(mut input: AccountInput) -> Result<serde_json::Value, BusinessError> {
    if input.chart_id.is_empty() {
        return Err(invalid());
    }
    input.code = require_trimmed(&input.code, 1, 40)?;
    input.name = require_trimmed(&input.name, 1, 160)?;
    if !ACCOUNT_CATEGORIES.contains(&input.category.as_str()) {
        return Err(invalid());
    }
    if let Some(Some(parent_id)) = &input.parent_id
        && char_len(parent_id) > 128
    {
        return Err(invalid());
    }
    if let Some(currency) = &mut input.currency {
        *currency = require_currency(currency)?;
    }
    if !CONTROL_KINDS.contains(&input.control_kind.as_str()) {
        return Err(invalid());
    }
    serde_json::to_value(input).map_err(|_| invalid())
}

fn normalize_period(mut input: PeriodInput) -> Result<serde_json::Value, BusinessError> {
    input.name = require_trimmed(&input.name, 1, 100)?;
    if !valid_date(&input.start_date) || !valid_date(&input.end_date) {
        return Err(invalid());
    }
    if input.end_date < input.start_date {
        return Err(BusinessError::invalid(
            "INVALID_PERIOD",
            "Period end must be on or after its start.",
        ));
    }
    serde_json::to_value(input).map_err(|_| invalid())
}

fn valid_rate_quote(value: &str) -> bool {
    // /^\d{1,20}(\.\d{1,18})?$/
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    (1..=20).contains(&whole.chars().count())
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && match fraction {
            None => true,
            Some(fraction) => {
                (1..=18).contains(&fraction.chars().count())
                    && fraction.bytes().all(|byte| byte.is_ascii_digit())
            }
        }
}

fn normalize_rate(mut input: RateInput) -> Result<serde_json::Value, BusinessError> {
    // `code` schema: /^[A-Z]{3}$/ plus a known ISO currency; the ISO-known
    // check belongs to the currency-rules owner port used at persistence.
    if input.currency.chars().count() != 3
        || !input
            .currency
            .bytes()
            .all(|byte| byte.is_ascii_uppercase())
        || input.currency == "USD"
    {
        return Err(invalid());
    }
    if !valid_date(&input.effective_date) || !valid_rate_quote(&input.currency_per_usd) {
        return Err(invalid());
    }
    input.note = require_trimmed(&input.note, 0, 500)?;
    serde_json::to_value(input).map_err(|_| invalid())
}

/// Validate a raw setup body for `kind` and return the normalized request.
/// The wrapper is strict: exactly `expectedVersion`, `contextKey`, `input`.
pub fn validate_setup_request(
    kind: AssetPostingSetupKind,
    raw: &serde_json::Value,
) -> Result<AssetPostingSetupRequest, BusinessError> {
    let object = raw.as_object().ok_or_else(invalid)?;
    if object.len() != 3
        || !object.contains_key("expectedVersion")
        || !object.contains_key("contextKey")
        || !object.contains_key("input")
    {
        return Err(invalid());
    }
    let expected = object
        .get("expectedVersion")
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(invalid)?;
    if expected != 0 {
        return Err(invalid());
    }
    let context_key = object
        .get("contextKey")
        .and_then(serde_json::Value::as_str)
        .filter(|value| valid_context_key(value))
        .ok_or_else(invalid)?
        .to_owned();
    let input_value = object.get("input").ok_or_else(invalid)?;
    let input = match kind {
        AssetPostingSetupKind::Chart => {
            normalize_chart(serde_json::from_value(input_value.clone()).map_err(|_| invalid())?)
        }
        AssetPostingSetupKind::Account => normalize_account(
            serde_json::from_value(input_value.clone()).map_err(|_| invalid())?,
        ),
        AssetPostingSetupKind::Period => {
            normalize_period(serde_json::from_value(input_value.clone()).map_err(|_| invalid())?)
        }
        AssetPostingSetupKind::Rate => {
            normalize_rate(serde_json::from_value(input_value.clone()).map_err(|_| invalid())?)
        }
    }?;
    Ok(AssetPostingSetupRequest {
        kind,
        context_key,
        input,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn wrap(input: serde_json::Value) -> serde_json::Value {
        json!({
            "expectedVersion": 0,
            "contextKey": "a".repeat(64),
            "input": input,
        })
    }

    #[test]
    fn chart_account_period_rate_normalize() {
        let chart = validate_setup_request(
            AssetPostingSetupKind::Chart,
            &wrap(json!({"name":" Main ","baseCurrency":"thb"})),
        )
        .unwrap();
        assert_eq!(chart.input["name"], json!("Main"));
        assert_eq!(chart.input["baseCurrency"], json!("THB"));
        assert_eq!(chart.input["accountingBasis"], json!("IFRS"));

        let account = validate_setup_request(
            AssetPostingSetupKind::Account,
            &wrap(json!({"chartId":"c1","code":"1000","name":"Cash","category":"asset"})),
        )
        .unwrap();
        assert_eq!(account.input["category"], json!("asset"));

        let period = validate_setup_request(
            AssetPostingSetupKind::Period,
            &wrap(json!({"name":"2026-01","startDate":"2026-01-01","endDate":"2026-01-31"})),
        )
        .unwrap();
        assert_eq!(period.kind, AssetPostingSetupKind::Period);

        let rate = validate_setup_request(
            AssetPostingSetupKind::Rate,
            &wrap(json!({"currency":"THB","effectiveDate":"2026-01-01","currencyPerUsd":"35.5"})),
        )
        .unwrap();
        assert_eq!(rate.input["currencyPerUsd"], json!("35.5"));
    }

    #[test]
    fn setup_rejections_are_strict() {
        // Wrong expectedVersion literal.
        let mut bad = wrap(json!({"name":"Main","baseCurrency":"THB"}));
        bad["expectedVersion"] = json!(1);
        assert_eq!(
            validate_setup_request(AssetPostingSetupKind::Chart, &bad)
                .unwrap_err()
                .code,
            INPUT_INVALID_CODE
        );
        // Extra wrapper key.
        let mut bad = wrap(json!({"name":"Main","baseCurrency":"THB"}));
        bad["extra"] = json!(true);
        assert!(validate_setup_request(AssetPostingSetupKind::Chart, &bad).is_err());
        // Bad context key case.
        let mut bad = wrap(json!({"name":"Main","baseCurrency":"THB"}));
        bad["contextKey"] = json!("A".repeat(64));
        assert!(validate_setup_request(AssetPostingSetupKind::Chart, &bad).is_err());
        // Unknown inner field (strict).
        assert!(validate_setup_request(
            AssetPostingSetupKind::Chart,
            &wrap(json!({"name":"Main","baseCurrency":"THB","surprise":1}))
        )
        .is_err());
        // USD rate is fixed at 1.
        assert!(validate_setup_request(
            AssetPostingSetupKind::Rate,
            &wrap(json!({"currency":"USD","effectiveDate":"2026-01-01","currencyPerUsd":"1"}))
        )
        .is_err());
        // Bad account category.
        assert!(validate_setup_request(
            AssetPostingSetupKind::Account,
            &wrap(json!({"chartId":"c1","code":"1","name":"X","category":"bogus"}))
        )
        .is_err());
        // Bad period date.
        assert!(validate_setup_request(
            AssetPostingSetupKind::Period,
            &wrap(json!({"name":"P","startDate":"2026-13-01","endDate":"2026-01-31"}))
        )
        .is_err());
    }

    #[test]
    fn backwards_period_is_invalid_and_single_day_period_is_valid() {
        let backwards = validate_setup_request(
            AssetPostingSetupKind::Period,
            &wrap(json!({"name":"P","startDate":"2026-02-01","endDate":"2026-01-01"})),
        )
        .unwrap_err();
        assert_eq!(backwards.code, "INVALID_PERIOD");
        assert_eq!(
            backwards.message,
            "Period end must be on or after its start."
        );
        let single = validate_setup_request(
            AssetPostingSetupKind::Period,
            &wrap(json!({"name":"P","startDate":"2026-01-01","endDate":"2026-01-01"})),
        )
        .unwrap();
        assert_eq!(single.input["startDate"], json!("2026-01-01"));
        assert_eq!(single.input["endDate"], json!("2026-01-01"));
    }
}

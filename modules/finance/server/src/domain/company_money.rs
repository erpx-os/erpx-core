use std::cmp::Ordering;
use std::collections::BTreeMap;

use icu_collator::{Collator, CollatorBorrowed};
use icu_locale::Locale;
use num_bigint::BigInt;
use num_traits::{Signed, ToPrimitive, Zero};
use serde::{Deserialize, Serialize};

use erpx_platform_shared_server::public::BusinessError;
use erpx_workflow_server::public::commands::{CommandActor, CommandJson, command_fingerprint};

use super::journal::JournalError;
use super::money::{FinancePolicyError, decimal_units_with_max, half_away};

#[derive(Clone, Debug, Deserialize)]
pub struct CurrencyDefinition {
    pub code: String,
    pub scale: Option<u8>,
}

pub struct CurrencyRules(BTreeMap<String, Option<u8>>);
impl CurrencyRules {
    pub fn contains(&self, currency: &str) -> bool {
        self.0.contains_key(currency)
    }
    /// Catalogue scale for a code: `Some(Some(scale))` when the ISO scale is
    /// fixed, `Some(None)` when a Company scale must be configured, and
    /// `None` for an unknown code.
    pub fn definition_scale(&self, currency: &str) -> Option<Option<u8>> {
        self.0.get(&currency.to_uppercase()).copied()
    }
    pub fn new(definitions: Vec<CurrencyDefinition>) -> Result<Self, FinancePolicyError> {
        let mut result = BTreeMap::new();
        for definition in definitions {
            if definition.code.chars().count() != 3
                || !definition
                    .code
                    .bytes()
                    .all(|byte| byte.is_ascii_uppercase())
                || definition.scale.is_some_and(|scale| scale > 12)
                || result.insert(definition.code, definition.scale).is_some()
            {
                return Err("Invalid currency catalogue.".into());
            }
        }
        if result.is_empty() {
            return Err("Invalid currency catalogue.".into());
        }
        Ok(Self(result))
    }
    pub fn scale(
        &self,
        currency: &str,
        company_scale: Option<i64>,
    ) -> Result<u8, FinancePolicyError> {
        let definition = self
            .0
            .get(&currency.to_uppercase())
            .ok_or_else(|| FinancePolicyError(format!("Unknown ISO 4217 currency: {currency}")))?;
        let scale = definition
            .map(i64::from)
            .or(company_scale)
            .filter(|value| (0..=12).contains(value));
        scale
            .and_then(|value| u8::try_from(value).ok())
            .ok_or_else(|| {
                FinancePolicyError(format!(
                    "{currency} needs a company currency scale before transactions can be recorded."
                ))
            })
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FunctionalFxEvidence {
    pub micros: i64,
    pub source_rate_id: Option<String>,
    pub target_rate_id: Option<String>,
    pub used_latest_fallback: bool,
}

/// Pin the source runtime's English collation instead of reading the host locale.
pub struct FinanceCollation(CollatorBorrowed<'static>);

impl FinanceCollation {
    pub fn english() -> Result<Self, FinancePolicyError> {
        let locale: Locale = "en-US"
            .parse()
            .map_err(|_| "Finance collation data is unavailable.")?;
        Collator::try_new(locale.into(), Default::default())
            .map(Self)
            .map_err(|_| "Finance collation data is unavailable.".into())
    }
    pub fn compare(&self, left: &str, right: &str) -> Ordering {
        self.0.compare(left, right)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualRate {
    pub id: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    #[serde(deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_i64")]
    pub confirmed_at: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedManualRate {
    pub rate: ManualRate,
    pub used_latest_fallback: bool,
}

pub fn resolve_manual_rate(
    rates: &[ManualRate],
    currency: &str,
    date: &str,
    collation: &FinanceCollation,
) -> Option<ResolvedManualRate> {
    if currency == "USD" {
        return Some(ResolvedManualRate {
            rate: ManualRate {
                id: "USD".to_owned(),
                currency: currency.to_owned(),
                effective_date: date.to_owned(),
                currency_per_usd: "1".to_owned(),
                confirmed_at: 0,
            },
            used_latest_fallback: false,
        });
    }
    let mut matches: Vec<_> = rates
        .iter()
        .filter(|rate| rate.currency == currency)
        .collect();
    matches.sort_by(|left, right| {
        right
            .effective_date
            .cmp(&left.effective_date)
            .then_with(|| right.confirmed_at.cmp(&left.confirmed_at))
            .then_with(|| collation.compare(&right.id, &left.id))
    });
    if let Some(rate) = matches
        .iter()
        .find(|rate| rate.effective_date.as_str() <= date)
    {
        return Some(ResolvedManualRate {
            rate: (*rate).clone(),
            used_latest_fallback: false,
        });
    }
    matches.sort_by(|left, right| {
        right
            .confirmed_at
            .cmp(&left.confirmed_at)
            .then_with(|| collation.compare(&right.id, &left.id))
    });
    matches.first().map(|rate| ResolvedManualRate {
        rate: (*rate).clone(),
        used_latest_fallback: true,
    })
}

pub fn functional_fx_evidence(
    rates: &[ManualRate],
    currency: &str,
    base: &str,
    date: &str,
    collation: &FinanceCollation,
) -> Result<FunctionalFxEvidence, JournalError> {
    if currency == base {
        return Ok(FunctionalFxEvidence {
            micros: 1_000_000,
            source_rate_id: None,
            target_rate_id: None,
            used_latest_fallback: false,
        });
    }
    let source = resolve_manual_rate(rates, currency, date, collation);
    let target = resolve_manual_rate(rates, base, date, collation);
    let (Some(source), Some(target)) = (source, target) else {
        return Err(JournalError::new(
            "MANUAL_RATE_REQUIRED",
            format!("Confirm company manual USD rates for {currency} and {base} before posting."),
        ));
    };
    let source_quote = rate_decimal_units(&source.rate.currency_per_usd, 18)
        .map_err(|error| JournalError::new("FX_RATE_PRECISION", error.0))?;
    let target_quote = rate_decimal_units(&target.rate.currency_per_usd, 18)
        .map_err(|error| JournalError::new("FX_RATE_PRECISION", error.0))?;
    if source_quote <= BigInt::zero() || target_quote <= BigInt::zero() {
        return Err(JournalError::new(
            "FX_RATE_PRECISION",
            "The functional-currency rate is outside this ledger's supported six-decimal precision.",
        ));
    }
    let micros: BigInt = (target_quote * 1_000_000 + &source_quote / 2) / source_quote;
    if micros < BigInt::from(1) || micros > BigInt::from(1_000_000_000_000_i64) {
        return Err(JournalError::new(
            "FX_RATE_PRECISION",
            "The functional-currency rate is outside this ledger's supported six-decimal precision.",
        ));
    }
    Ok(FunctionalFxEvidence { micros: micros.to_i64().ok_or_else(|| JournalError::new("FX_RATE_PRECISION", "The functional-currency rate is outside this ledger's supported six-decimal precision."))?,
        source_rate_id: (source.rate.id != "USD").then_some(source.rate.id), target_rate_id: (target.rate.id != "USD").then_some(target.rate.id), used_latest_fallback: source.used_latest_fallback || target.used_latest_fallback })
}

pub fn rate_decimal_units(value: &str, scale: u8) -> Result<BigInt, FinancePolicyError> {
    decimal_units_with_max(value, scale, 18).map_err(|error| {
        let message = if scale > 18 {
            "Invalid decimal scale.".to_owned()
        } else if error.0 == "Money must be a decimal string." {
            "Enter a decimal amount.".to_owned()
        } else {
            format!("Amount supports {scale} decimal places.")
        };
        FinancePolicyError(message)
    })
}

/// Both quotes are currency units per USD. Round once in target minor units.
pub fn convert_currency_units(
    amount: &BigInt,
    source_scale: u8,
    target_scale: u8,
    source_quote: &str,
    target_quote: &str,
) -> Result<BigInt, FinancePolicyError> {
    let source = rate_decimal_units(source_quote, 18)?;
    let target = rate_decimal_units(target_quote, 18)?;
    if source <= BigInt::zero() || target <= BigInt::zero() {
        return Err("Manual rates must be positive.".into());
    }
    let numerator = amount * target * BigInt::from(10).pow(u32::from(target_scale));
    let denominator = source * BigInt::from(10).pow(u32::from(source_scale));
    half_away(&numerator, &denominator)
}

pub struct AllocationWeight {
    pub key: String,
    pub weight: BigInt,
}
pub struct AllocatedUnits {
    pub key: String,
    pub units: BigInt,
}

pub fn allocate_units(
    total: &BigInt,
    weights: &[AllocationWeight],
    collation: &FinanceCollation,
) -> Result<Vec<AllocatedUnits>, FinancePolicyError> {
    if weights.is_empty() || weights.iter().any(|row| row.weight < BigInt::zero()) {
        return Err("Allocation requires nonnegative weights.".into());
    }
    let denominator: BigInt = weights.iter().map(|row| &row.weight).sum();
    if denominator <= BigInt::zero() {
        return Err("Allocation weights must total more than zero.".into());
    }
    let absolute = total.abs();
    let mut rows: Vec<_> = weights
        .iter()
        .map(|row| AllocatedUnits {
            key: row.key.clone(),
            units: &absolute * &row.weight / &denominator,
        })
        .collect();
    let remainders: Vec<BigInt> = weights
        .iter()
        .map(|row| &absolute * &row.weight % &denominator)
        .collect();
    let allocated: BigInt = rows.iter().map(|row| &row.units).sum();
    let mut remaining = absolute - allocated;
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|left, right| {
        remainders[*right]
            .cmp(&remainders[*left])
            .then_with(|| collation.compare(&rows[*left].key, &rows[*right].key))
    });
    for index in order {
        if remaining.is_zero() {
            break;
        }
        rows[index].units += 1;
        remaining -= 1;
    }
    if total < &BigInt::zero() {
        for row in &mut rows {
            row.units = -row.units.clone();
        }
    }
    Ok(rows)
}

/// Holdings money wire types. Field declaration order is the retained
/// TypeScript wire and receipt-fingerprint order; do not reorder.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CurrencyView {
    pub code: String,
    pub name: String,
    pub scale: Option<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreferenceInput {
    pub currency: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualRateInput {
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub note: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CurrencyScaleInput {
    pub currency: String,
    pub scale: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversionInput {
    pub amount: String,
    pub currency: String,
    pub target_currency: String,
    pub transaction_date: String,
    pub require_rate: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoneyContext {
    pub company_id: String,
    pub default_currency: String,
    pub display_currency: String,
    pub scales: BTreeMap<String, i64>,
    pub rates: Vec<ManualRate>,
    pub currencies: Vec<CurrencyView>,
    pub can_confirm_rate: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoneyAmount {
    pub amount: String,
    pub currency: String,
    pub scale: u8,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConvertedAmount {
    pub amount: String,
    pub currency: String,
    pub scale: u8,
    pub source_rate_version: Option<String>,
    pub target_rate_version: Option<String>,
    pub used_latest_fallback: bool,
    pub reference_only: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ConversionQuote {
    pub original: MoneyAmount,
    pub converted: Option<ConvertedAmount>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PreferenceResult {
    pub currency: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScaleResult {
    pub currency: String,
    pub scale: i64,
}

fn currency_scale_required(rules: &CurrencyRules, currency: &str) -> BusinessError {
    match rules.definition_scale(currency) {
        None => BusinessError::invalid(
            "CURRENCY_SCALE_REQUIRED",
            "Unknown ISO 4217 currency.",
        ),
        Some(_) => BusinessError::invalid(
            "CURRENCY_SCALE_REQUIRED",
            "Configure the currency scale.",
        ),
    }
}

fn amount_supports_message(scale: u8) -> &'static str {
    match scale {
        0 => "Amount supports 0 decimal places.",
        1 => "Amount supports 1 decimal places.",
        2 => "Amount supports 2 decimal places.",
        3 => "Amount supports 3 decimal places.",
        4 => "Amount supports 4 decimal places.",
        5 => "Amount supports 5 decimal places.",
        6 => "Amount supports 6 decimal places.",
        7 => "Amount supports 7 decimal places.",
        8 => "Amount supports 8 decimal places.",
        9 => "Amount supports 9 decimal places.",
        10 => "Amount supports 10 decimal places.",
        11 => "Amount supports 11 decimal places.",
        _ => "Amount supports 12 decimal places.",
    }
}

fn invalid_money_scale(scale: u8, error: &FinancePolicyError) -> BusinessError {
    if error.0 == "Enter a decimal amount." {
        BusinessError::invalid("INVALID_MONEY_SCALE", "Enter a decimal amount.")
    } else {
        BusinessError::invalid("INVALID_MONEY_SCALE", amount_supports_message(scale))
    }
}

fn fx_rate_error(error: &FinancePolicyError) -> BusinessError {
    match error.0.as_str() {
        "Enter a decimal amount." => {
            BusinessError::invalid("INVALID_FX_RATE", "Enter a decimal amount.")
        }
        _ => BusinessError::invalid("INVALID_FX_RATE", "Manual rates must be positive."),
    }
}

/// Quote a conversion exactly as the retained TypeScript
/// `quoteMoneyConversion` does: resolve Company scales for catalogue-null
/// currencies, parse minor units at the source scale, short-circuit a
/// same-currency quote, otherwise convert once through confirmed rates.
pub fn quote_money_conversion(
    rules: &CurrencyRules,
    company_scales: &BTreeMap<String, i64>,
    rates: &[ManualRate],
    input: &ConversionInput,
    collation: &FinanceCollation,
) -> Result<ConversionQuote, BusinessError> {
    let source_scale = rules
        .scale(&input.currency, company_scales.get(&input.currency).copied())
        .map_err(|_| currency_scale_required(rules, &input.currency))?;
    let target_scale = rules
        .scale(
            &input.target_currency,
            company_scales.get(&input.target_currency).copied(),
        )
        .map_err(|_| currency_scale_required(rules, &input.target_currency))?;
    let amount_units = rate_decimal_units(&input.amount, source_scale)
        .map_err(|error| invalid_money_scale(source_scale, &error))?;
    let original = MoneyAmount {
        amount: super::money::units_to_decimal(&amount_units, source_scale).map_err(|_| {
            BusinessError::invalid(
                "INVALID_MONEY_SCALE",
                "Currency scale must be between 0 and 12.",
            )
        })?,
        currency: input.currency.clone(),
        scale: source_scale,
    };
    if input.currency == input.target_currency {
        return Ok(ConversionQuote {
            original,
            converted: Some(ConvertedAmount {
                amount: super::money::units_to_decimal(&amount_units, target_scale).map_err(|_| {
                    BusinessError::invalid(
                        "INVALID_MONEY_SCALE",
                        "Currency scale must be between 0 and 12.",
                    )
                })?,
                currency: input.target_currency.clone(),
                scale: target_scale,
                source_rate_version: None,
                target_rate_version: None,
                used_latest_fallback: false,
                reference_only: !input.require_rate,
            }),
        });
    }
    let source = resolve_manual_rate(rates, &input.currency, &input.transaction_date, collation);
    let target = resolve_manual_rate(
        rates,
        &input.target_currency,
        &input.transaction_date,
        collation,
    );
    let converted = match (&source, &target) {
        (Some(source), Some(target)) => Some((
            convert_currency_units(
                &amount_units,
                source_scale,
                target_scale,
                &source.rate.currency_per_usd,
                &target.rate.currency_per_usd,
            )
            .map_err(|error| fx_rate_error(&error))?,
            source,
            target,
        )),
        _ => None,
    };
    if converted.is_none() && input.require_rate {
        return Err(BusinessError::invalid(
            "MANUAL_RATE_REQUIRED",
            "A confirmed manual rate is required before this transaction can be recorded.",
        ));
    }
    let converted_amount = match converted {
        Some((units, source, target)) => Some(ConvertedAmount {
            amount: super::money::units_to_decimal(&units, target_scale).map_err(|_| {
                BusinessError::invalid(
                    "INVALID_MONEY_SCALE",
                    "Currency scale must be between 0 and 12.",
                )
            })?,
            currency: input.target_currency.clone(),
            scale: target_scale,
            source_rate_version: Some(source.rate.id.clone()),
            target_rate_version: Some(target.rate.id.clone()),
            used_latest_fallback: source.used_latest_fallback || target.used_latest_fallback,
            reference_only: !input.require_rate,
        }),
        None => None,
    };
    Ok(ConversionQuote {
        original,
        converted: converted_amount,
    })
}

pub const MONEY_PREFERENCE_OPERATION: &str = "money.preference.set";
pub const MONEY_RATE_OPERATION: &str = "money.rate.confirm";
pub const MONEY_SCALE_OPERATION: &str = "money.scale.configure";

pub fn money_preference_record_id(company_id: &str, user_id: &str) -> String {
    format!("{company_id}:{user_id}")
}

pub fn money_scale_record_id(company_id: &str, currency: &str) -> String {
    format!("{company_id}:{currency}")
}

/// Workflow receipt fingerprints, byte-identical to the retained TypeScript
/// `commandFingerprint` for the three money operations. Inputs serialize in
/// zod shape order, which is the DTO declaration order above.
pub fn money_preference_fingerprint(
    actor: &CommandActor,
    input: &PreferenceInput,
) -> Result<String, BusinessError> {
    command_fingerprint(
        actor,
        MONEY_PREFERENCE_OPERATION,
        &money_preference_record_id(actor.company_id.as_str(), actor.user_id.as_str()),
        &CommandJson::from_serializable(input)?,
    )
}

pub fn money_rate_fingerprint(
    actor: &CommandActor,
    input: &ManualRateInput,
    id: &str,
) -> Result<String, BusinessError> {
    command_fingerprint(
        actor,
        MONEY_RATE_OPERATION,
        id,
        &CommandJson::from_serializable(input)?,
    )
}

pub fn money_scale_fingerprint(
    actor: &CommandActor,
    input: &CurrencyScaleInput,
) -> Result<String, BusinessError> {
    command_fingerprint(
        actor,
        MONEY_SCALE_OPERATION,
        &money_scale_record_id(actor.company_id.as_str(), &input.currency),
        &CommandJson::from_serializable(input)?,
    )
}

#[cfg(test)]
mod money_holdings_tests {
    use super::*;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, UserId};
    use erpx_workflow_server::public::commands::{CommandField, WorkAuthority};

    fn rules() -> CurrencyRules {
        CurrencyRules::new(vec![
            CurrencyDefinition {
                code: "USD".to_owned(),
                scale: Some(2),
            },
            CurrencyDefinition {
                code: "THB".to_owned(),
                scale: Some(2),
            },
            CurrencyDefinition {
                code: "XAU".to_owned(),
                scale: None,
            },
        ])
        .unwrap()
    }

    fn conversion(amount: &str, currency: &str, target: &str, require_rate: bool) -> ConversionInput {
        ConversionInput {
            amount: amount.to_owned(),
            currency: currency.to_owned(),
            target_currency: target.to_owned(),
            transaction_date: "2026-09-29".to_owned(),
            require_rate,
        }
    }

    fn thb_rate() -> ManualRate {
        ManualRate {
            id: "fx-1".to_owned(),
            currency: "THB".to_owned(),
            effective_date: "2026-01-01".to_owned(),
            currency_per_usd: "36".to_owned(),
            confirmed_at: 1,
        }
    }

    #[test]
    fn quote_same_currency_needs_no_rate() {
        let collation = FinanceCollation::english().unwrap();
        let quote = quote_money_conversion(
            &rules(),
            &BTreeMap::new(),
            &[],
            &conversion("100.00", "THB", "THB", true),
            &collation,
        )
        .unwrap();
        assert_eq!(quote.original.amount, "100.00");
        let converted = quote.converted.unwrap();
        assert_eq!(converted.amount, "100.00");
        assert_eq!(converted.source_rate_version, None);
        assert!(converted.reference_only == false);
    }

    #[test]
    fn quote_usd_to_thb_uses_confirmed_rate() {
        let collation = FinanceCollation::english().unwrap();
        let quote = quote_money_conversion(
            &rules(),
            &BTreeMap::new(),
            &[thb_rate()],
            &conversion("100.00", "USD", "THB", true),
            &collation,
        )
        .unwrap();
        let converted = quote.converted.unwrap();
        assert_eq!(converted.amount, "3600.00");
        assert_eq!(converted.source_rate_version.as_deref(), Some("USD"));
        assert_eq!(converted.target_rate_version.as_deref(), Some("fx-1"));
        assert!(!converted.used_latest_fallback);
    }

    #[test]
    fn quote_pins_scale_precision_and_rate_error_codes() {
        let collation = FinanceCollation::english().unwrap();
        let missing_scale = quote_money_conversion(
            &rules(),
            &BTreeMap::new(),
            &[],
            &conversion("1", "XAU", "USD", false),
            &collation,
        )
        .unwrap_err();
        assert_eq!(missing_scale.code, "CURRENCY_SCALE_REQUIRED");
        assert_eq!(missing_scale.message, "Configure the currency scale.");

        let precision = quote_money_conversion(
            &rules(),
            &BTreeMap::new(),
            &[],
            &conversion("1.001", "USD", "USD", false),
            &collation,
        )
        .unwrap_err();
        assert_eq!(precision.code, "INVALID_MONEY_SCALE");
        assert_eq!(precision.message, "Amount supports 2 decimal places.");

        let no_rate = quote_money_conversion(
            &rules(),
            &BTreeMap::new(),
            &[],
            &conversion("100.00", "USD", "THB", true),
            &collation,
        )
        .unwrap_err();
        assert_eq!(no_rate.code, "MANUAL_RATE_REQUIRED");
    }

    fn actor() -> CommandActor {
        CommandActor {
            user_id: UserId::new("money-approver").unwrap(),
            assignment_id: AssignmentId::new("money-assignment-a").unwrap(),
            role: "finance_approver".to_owned(),
            company_id: CompanyId::new("money-company-a").unwrap(),
            branch_id: CommandField::Null,
            department_id: CommandField::Null,
            authority: CommandField::Value(WorkAuthority {
                session_id: "sess-1".to_owned(),
                revision: 3,
                assignment_version: 2,
            }),
            iam: CommandField::Omitted,
            assignment_scope_kind: "holding".to_owned(),
            assignment_scope_node_id: None,
        }
    }

    // Expected hashes are sha256 of the retained TypeScript
    // `JSON.stringify` fingerprint text for the same actor and inputs.
    #[test]
    fn fingerprints_match_typescript_command_text() {
        assert_eq!(
            money_preference_fingerprint(
                &actor(),
                &PreferenceInput {
                    currency: "KWD".to_owned()
                },
            )
            .unwrap(),
            "728d605c9403334b263ecd4feb723471c33e6bf86f4f7112337b06784107bf3c"
        );
        assert_eq!(
            money_rate_fingerprint(
                &actor(),
                &ManualRateInput {
                    currency: "THB".to_owned(),
                    effective_date: "2026-09-29".to_owned(),
                    currency_per_usd: "36".to_owned(),
                    note: "manual rate".to_owned(),
                },
                "fx-test-id",
            )
            .unwrap(),
            "b5fb30bd7629a0d15b9b697ba7c6626bb0f24add0c0e7ed29a86cd186d2554ad"
        );
        assert_eq!(
            money_scale_fingerprint(
                &actor(),
                &CurrencyScaleInput {
                    currency: "XAU".to_owned(),
                    scale: 6,
                },
            )
            .unwrap(),
            "44ad3c92f8836016c8e6b659ae2e3c4a09c08be2201cc127f0c258b6f87d091c"
        );
    }
}

//! POS Company pricing policy and per-bill money calculation. No IO or authority.
use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};
const MAX_MINOR: i64 = 9_007_199_254_740_991;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PosChargeBase {
    NetItemsExcludingTax,
    NetItemsIncludingTax,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PosChargeRounding {
    HalfUp,
    Down,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PosServicePolicy {
    pub version: u8,
    pub enabled: bool,
    pub rate_bps: i64,
    pub minimum_guests: i64,
    pub base: PosChargeBase,
    pub rounding: PosChargeRounding,
    pub dine_in_only: bool,
    pub tax_bps: i64,
    pub tax_inclusive: bool,
    pub revenue_account_id: Option<String>,
    pub substitutions_enabled: bool,
    pub substitution_price_minor: i64,
    pub demo_default: bool,
    pub provenance: String,
}
impl Default for PosServicePolicy {
    fn default() -> Self {
        Self{version:1,enabled:false,rate_bps:1800,minimum_guests:6,base:PosChargeBase::NetItemsExcludingTax,rounding:PosChargeRounding::HalfUp,dine_in_only:true,tax_bps:0,tax_inclusive:false,revenue_account_id:None,substitutions_enabled:false,substitution_price_minor:200,demo_default:true,provenance:"Demo application and tax rules — confirm with the restaurant. Published menu states 18% mandatory gratuity for parties of 6+ and $2 substitutions; substitution eligibility is configured per choice.".into()}
    }
}
fn invalid() -> BusinessError {
    BusinessError::invalid(
        "POS_SERVICE_POLICY_INVALID",
        "Review the Company gratuity and substitution policy.",
    )
}
fn money() -> BusinessError {
    BusinessError::invalid(
        "POS_MONEY_INVALID",
        "The pricing policy exceeds supported money amounts.",
    )
}
impl PosServicePolicy {
    pub fn parse(value: &str) -> Result<Self, BusinessError> {
        let value: Self = serde_json::from_str(value).map_err(|_| invalid())?;
        value.validate()?;
        Ok(value)
    }
    pub fn validate(&self) -> Result<(), BusinessError> {
        if self.version != 1
            || !(0..=10000).contains(&self.rate_bps)
            || !(1..=100).contains(&self.minimum_guests)
            || !(0..=10000).contains(&self.tax_bps)
            || !(0..=MAX_MINOR).contains(&self.substitution_price_minor)
            || self.provenance.trim().is_empty()
            || self.provenance.chars().count() > 500
            || self.provenance.chars().any(char::is_control)
            || self.revenue_account_id.as_ref().is_some_and(|id| {
                id.is_empty() || id.chars().count() > 200 || id.chars().any(char::is_control)
            })
            || self.enabled && self.revenue_account_id.is_none()
        {
            return Err(invalid());
        }
        Ok(())
    }
    /// Cashiers receive application rules but never private Finance identifiers.
    pub fn public_value(&self)->Result<serde_json::Value,BusinessError>{
        let mut value=serde_json::to_value(self).map_err(|_|invalid())?;
        value.as_object_mut().ok_or_else(invalid)?.remove("revenueAccountId");
        Ok(value)
    }
    pub fn substitution_fee(&self) -> Option<i64> {
        self.substitutions_enabled
            .then_some(self.substitution_price_minor)
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosServiceChargeAmounts {
    pub base_minor: i64,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub total_minor: i64,
}
fn scaled(
    value: i64,
    numerator: i64,
    denominator: i64,
    rounding: PosChargeRounding,
) -> Result<i64, BusinessError> {
    let product = i128::from(value) * i128::from(numerator);
    let extra = match rounding {
        PosChargeRounding::HalfUp => denominator / 2,
        PosChargeRounding::Down => 0,
    };
    let result = (product + i128::from(extra)) / i128::from(denominator);
    i64::try_from(result)
        .ok()
        .filter(|r| (0..=MAX_MINOR).contains(r))
        .ok_or_else(money)
}
pub fn service_charge_amounts(
    policy: &PosServicePolicy,
    net_items_minor: i64,
    item_tax_minor: i64,
    guests: i64,
    service_mode: &str,
) -> Result<PosServiceChargeAmounts, BusinessError> {
    policy.validate()?;
    if !(0..=MAX_MINOR).contains(&net_items_minor)
        || !(0..=MAX_MINOR).contains(&item_tax_minor)
        || !(0..=100).contains(&guests)
        || !["retail", "dine_in", "takeaway"].contains(&service_mode)
    {
        return Err(money());
    }
    let base = match policy.base {
        PosChargeBase::NetItemsExcludingTax => net_items_minor,
        PosChargeBase::NetItemsIncludingTax => net_items_minor
            .checked_add(item_tax_minor)
            .filter(|v| *v <= MAX_MINOR)
            .ok_or_else(money)?,
    };
    let applies = policy.enabled
        && guests >= policy.minimum_guests
        && (!policy.dine_in_only || service_mode == "dine_in");
    let amount = if applies {
        scaled(base, policy.rate_bps, 10000, policy.rounding)?
    } else {
        0
    };
    let (subtotal, tax) = if policy.tax_inclusive {
        let subtotal = scaled(
            amount,
            10000,
            10000 + policy.tax_bps,
            PosChargeRounding::HalfUp,
        )?;
        (subtotal, amount - subtotal)
    } else {
        (
            amount,
            scaled(amount, policy.tax_bps, 10000, PosChargeRounding::HalfUp)?,
        )
    };
    let total = subtotal
        .checked_add(tax)
        .filter(|v| *v <= MAX_MINOR)
        .ok_or_else(money)?;
    net_items_minor
        .checked_add(item_tax_minor)
        .and_then(|v| v.checked_add(total))
        .filter(|v| *v <= MAX_MINOR)
        .ok_or_else(money)?;
    Ok(PosServiceChargeAmounts {
        base_minor: base,
        subtotal_minor: subtotal,
        tax_minor: tax,
        total_minor: total,
    })
}

/// Actual POS-owned charge facts. Policy/account identity is frozen at bill
/// creation; the amounts follow its current menu lines while it remains unpaid.
#[derive(Clone, Debug)]
pub struct PosSaleCharge {
    pub sale_id: String,
    pub policy: PosServicePolicy,
    pub guest_count: i64,
    pub label: String,
    pub amounts: PosServiceChargeAmounts,
}

#[derive(Clone, Debug)]
pub struct PosRefundChargeBasis {
    pub charge: PosSaleCharge,
    pub original_menu_minor: i64,
    pub reserved_menu_minor: i64,
    pub reserved_charge_subtotal_minor: i64,
    pub reserved_charge_tax_minor: i64,
}

/// A rejected earlier request can leave later reservations with a rounding
/// cent. Subtract actual surviving reservations, rather than assuming their
/// former ordinal. The last complete return receives exactly the remainder.
pub fn refund_service_charge(
    source: &PosRefundChargeBasis,
    menu_refund_minor: i64,
) -> Result<PosServiceChargeAmounts, BusinessError> {
    let original = source.original_menu_minor;
    let reserved = source.reserved_menu_minor;
    if !(0..=MAX_MINOR).contains(&original)
        || !(0..=MAX_MINOR).contains(&reserved)
        || !(0..=MAX_MINOR).contains(&menu_refund_minor)
        || reserved
            .checked_add(menu_refund_minor)
            .is_none_or(|v| v > original)
    {
        return Err(money());
    }
    let next = reserved + menu_refund_minor;
    let allocate = |amount: i64, previous: i64| -> Result<i64, BusinessError> {
        if !(0..=amount).contains(&previous) || amount > MAX_MINOR {
            return Err(money());
        }
        if original == 0 {
            return if amount == 0 { Ok(0) } else { Err(money()) };
        }
        let target = scaled(amount, next, original, PosChargeRounding::HalfUp)?;
        Ok((target - previous).max(0).min(amount - previous))
    };
    let subtotal = allocate(
        source.charge.amounts.subtotal_minor,
        source.reserved_charge_subtotal_minor,
    )?;
    let tax = allocate(
        source.charge.amounts.tax_minor,
        source.reserved_charge_tax_minor,
    )?;
    let total = subtotal
        .checked_add(tax)
        .filter(|v| *v <= MAX_MINOR)
        .ok_or_else(money)?;
    Ok(PosServiceChargeAmounts {
        base_minor: menu_refund_minor,
        subtotal_minor: subtotal,
        tax_minor: tax,
        total_minor: total,
    })
}

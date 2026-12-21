//! Native Ecommerce cart/checkout command facts.
//!
//! Validation mirrors the retained TypeScript Zod schemas (`cartSchema`,
//! `lineSchema`, `checkoutSchema` and the cart/checkout subset of
//! `actionSchema` in `domain/commerce.ts`). The `*_values` builders emit the
//! exact positional wave2 owner-write payloads the retained TS repository
//! bound (`adapters/ecommerce.ts`), so the existing owner SQL in
//! `wave2_postgres` stays the single SQL implementation. Sales order
//! creation/transition and Finance quoting remain other owners' ports;
//! their resulting ids/versions are explicit typed inputs here.
use super::actor::EcommerceActor;
use super::command::{
    chars_len, js_trim, not_found, request_invalid, source_invalid, valid_currency,
    valid_identifier, version_conflict,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, RecordId, TimestampMillis};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub const CART_CREATE_OPERATION: &str = "ecommerce.cart.create";
pub const CART_ADD_LINE_OPERATION: &str = "ecommerce.cart.add";
pub const CART_ABANDON_OPERATION: &str = "ecommerce.cart.abandon";
pub const CHECKOUT_CREATE_OPERATION: &str = "ecommerce.checkout";
pub const CHECKOUT_APPROVE_OPERATION: &str = "ecommerce.checkout.approve-order";
pub const CHECKOUT_FULFILLMENT_OPERATION: &str = "ecommerce.checkout.sync-fulfillment";
pub const CHECKOUT_RETURN_OPERATION: &str = "ecommerce.checkout.request-return";

const MAX_MILLI: i64 = 9_007_199_254_740_991;
const MAX_LINKS: usize = 200;
const MAX_RETURN_LINES: usize = 200;

fn valid_version(value: i64) -> bool {
    value >= 1
}

fn valid_cart_currency(value: &str) -> Option<String> {
    if value.chars().count() != 3 {
        return None;
    }
    let currency = value.to_ascii_uppercase();
    valid_currency(&currency).then_some(currency)
}

pub(crate) fn valid_cart_identifier(value: &str) -> bool {
    valid_identifier(value)
        && value != "."
        && value != ".."
        && !value.chars().any(|c| c.is_whitespace() || c.is_control())
        && !value.contains('/')
        && !value.contains('\\')
}

/// Retained `actionSchema.reason`: trimmed, 3..=2000 code points.
fn valid_reason(value: &str) -> Option<String> {
    let reason = js_trim(value);
    ((3..=2000).contains(&chars_len(reason)) && !reason.contains('\0')).then(|| reason.to_owned())
}

/// Exact retained quantity rule `^\d+(\.\d{1,3})?$` into milli-units.
pub fn quantity_milli(value: &str) -> Option<i64> {
    let mut parts = value.split('.');
    let whole = parts.next().unwrap_or_default();
    let fraction = match parts.next() {
        Some(fraction)
            if (1..=3).contains(&fraction.chars().count())
                && fraction.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            fraction
        }
        Some(_) => return None,
        None => "",
    };
    if parts.next().is_some()
        || whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let whole = whole.trim_start_matches('0');
    let whole = if whole.is_empty() { "0" } else { whole };
    if whole.chars().count() > 16 {
        return None;
    }
    let whole_milli = whole.parse::<i64>().ok()?.checked_mul(1000)?;
    let fraction_milli = if fraction.is_empty() {
        0
    } else {
        let digits = fraction.parse::<i64>().ok()?;
        match fraction.chars().count() {
            3 => digits,
            2 => digits * 10,
            _ => digits * 100,
        }
    };
    let milli = whole_milli.checked_add(fraction_milli)?;
    (milli <= MAX_MILLI).then_some(milli)
}

/// Zod `.date()` shape: a real `YYYY-MM-DD` calendar date.
pub fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| value[range].bytes().all(|b| b.is_ascii_digit());
    if !digits(0..4) || !digits(5..7) || !digits(8..10) {
        return false;
    }
    let Ok(year) = value[0..4].parse::<i64>() else {
        return false;
    };
    let Ok(month) = value[5..7].parse::<i64>() else {
        return false;
    };
    let Ok(day) = value[8..10].parse::<i64>() else {
        return false;
    };
    if !(1..=12).contains(&month) || day < 1 {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match month {
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    day <= days
}

#[derive(Clone, Debug)]
pub struct CreateCart {
    pub key: CommandKey,
    pub channel_id: RecordId,
    pub party_id: RecordId,
    pub warehouse_id: RecordId,
    pub currency: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedCart {
    pub id: String,
    pub channel_id: String,
    pub party_id: String,
    pub warehouse_id: String,
    pub currency: String,
}

impl CreateCart {
    pub fn validate(&self) -> Result<ValidatedCart, BusinessError> {
        if !valid_cart_identifier(self.channel_id.as_str())
            || !valid_cart_identifier(self.party_id.as_str())
            || !valid_cart_identifier(self.warehouse_id.as_str())
        {
            return Err(request_invalid());
        }
        let currency = valid_cart_currency(&self.currency).ok_or_else(request_invalid)?;
        Ok(ValidatedCart {
            id: format!("ecommerce-cart-{}", self.key.as_str()),
            channel_id: self.channel_id.as_str().to_owned(),
            party_id: self.party_id.as_str().to_owned(),
            warehouse_id: self.warehouse_id.as_str().to_owned(),
            currency,
        })
    }
}

/// Exact TS `createCart` wave2 payload:
/// `[id, companyId, branchId, departmentId, channelId, partyId, warehouseId,
///   currency, userId, now, now]`.
pub fn cart_create_values(
    cart: &ValidatedCart,
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    user_id: &str,
    now: i64,
) -> Vec<Value> {
    vec![
        json!(cart.id),
        json!(company_id),
        branch_id.map_or(Value::Null, |value| json!(value)),
        department_id.map_or(Value::Null, |value| json!(value)),
        json!(cart.channel_id),
        json!(cart.party_id),
        json!(cart.warehouse_id),
        json!(cart.currency),
        json!(user_id),
        json!(now),
        json!(now),
    ]
}

#[derive(Clone, Debug)]
pub struct AddCartLine {
    pub key: CommandKey,
    pub cart_id: RecordId,
    pub listing_id: RecordId,
    pub listing_version: i64,
    pub expected_version: i64,
    pub quantity: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedCartLine {
    pub cart_id: String,
    pub listing_id: String,
    pub listing_version: i64,
    pub expected_version: i64,
    pub quantity_milli: i64,
    pub line_id: String,
}

impl AddCartLine {
    pub fn validate(&self) -> Result<ValidatedCartLine, BusinessError> {
        if !valid_cart_identifier(self.cart_id.as_str())
            || !valid_cart_identifier(self.listing_id.as_str())
        {
            return Err(request_invalid());
        }
        if !valid_version(self.expected_version) || !valid_version(self.listing_version) {
            return Err(request_invalid());
        }
        let quantity_milli = quantity_milli(&self.quantity).ok_or_else(request_invalid)?;
        Ok(ValidatedCartLine {
            cart_id: self.cart_id.as_str().to_owned(),
            listing_id: self.listing_id.as_str().to_owned(),
            listing_version: self.listing_version,
            expected_version: self.expected_version,
            quantity_milli,
            line_id: format!("ecommerce-cart-line-{}", self.key.as_str()),
        })
    }
}

/// Exact TS `addCartLine` wave2 payload:
/// `[lineId, cartId, listingId, listingVersion, productId, quantityMilli,
///   priceMinor, createdAt, expectedVersion, moneyJson]`.
/// `product_id`/`price_minor` are read from the current listing row inside
/// the same unit by the Postgres backend.
pub fn cart_add_line_values(
    line: &ValidatedCartLine,
    product_id: &str,
    price_minor: i64,
    now: i64,
    money_json: &str,
) -> Vec<Value> {
    vec![
        json!(line.line_id),
        json!(line.cart_id),
        json!(line.listing_id),
        json!(line.listing_version),
        json!(product_id),
        json!(line.quantity_milli),
        json!(price_minor),
        json!(now),
        json!(line.expected_version),
        json!(money_json),
    ]
}

/// TS added-subtotal amount rule:
/// `(quantityMilli * priceMinor + 500) / 1000` (integer division).
pub fn added_subtotal_units(quantity_milli: i64, price_minor: i64) -> Option<i64> {
    quantity_milli
        .checked_mul(price_minor)?
        .checked_add(500)
        .map(|total| total / 1000)
}

#[derive(Clone, Debug)]
pub struct AbandonCart {
    pub key: CommandKey,
    pub cart_id: RecordId,
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedAbandonCart {
    pub cart_id: String,
    pub expected_version: i64,
    pub reason: String,
}

impl AbandonCart {
    pub fn validate(&self) -> Result<ValidatedAbandonCart, BusinessError> {
        if !valid_cart_identifier(self.cart_id.as_str()) {
            return Err(request_invalid());
        }
        if !valid_version(self.expected_version) {
            return Err(request_invalid());
        }
        let reason = valid_reason(&self.reason).ok_or_else(request_invalid)?;
        Ok(ValidatedAbandonCart {
            cart_id: self.cart_id.as_str().to_owned(),
            expected_version: self.expected_version,
            reason,
        })
    }
}

/// Exact TS `abandonCart` wave2 payload: `[now, cartId, expectedVersion]`.
pub fn cart_abandon_values(cart: &ValidatedAbandonCart, now: i64) -> Vec<Value> {
    vec![
        json!(now),
        json!(cart.cart_id),
        json!(cart.expected_version),
    ]
}

#[derive(Clone, Debug)]
pub struct CreateCheckout {
    pub key: CommandKey,
    pub cart_id: RecordId,
    pub expected_version: i64,
    pub order_date: String,
    pub due_date: String,
    /// Commerce-created sales order id (TS `saveOrder` result). The fixed
    /// settlement-version witness `2` is the retained TS value.
    pub sales_order_id: RecordId,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedCheckout {
    pub id: String,
    pub cart_id: String,
    pub expected_version: i64,
    pub sales_order_id: String,
}

impl CreateCheckout {
    pub fn validate(&self) -> Result<ValidatedCheckout, BusinessError> {
        if !valid_cart_identifier(self.cart_id.as_str())
            || !valid_cart_identifier(self.sales_order_id.as_str())
        {
            return Err(request_invalid());
        }
        if !valid_version(self.expected_version)
            || !valid_date(&self.order_date)
            || !valid_date(&self.due_date)
        {
            return Err(request_invalid());
        }
        Ok(ValidatedCheckout {
            id: format!("ecommerce-checkout-{}", self.cart_id.as_str()),
            cart_id: self.cart_id.as_str().to_owned(),
            expected_version: self.expected_version,
            sales_order_id: self.sales_order_id.as_str().to_owned(),
        })
    }
}

/// Exact TS `checkout` wave2 payload:
/// `[now, cartId, checkoutId, cartId, expectedVersion, orderId, 2, userId, now, now]`.
pub fn checkout_create_values(checkout: &ValidatedCheckout, user_id: &str, now: i64) -> Vec<Value> {
    vec![
        json!(now),
        json!(checkout.cart_id),
        json!(checkout.id),
        json!(checkout.cart_id),
        json!(checkout.expected_version),
        json!(checkout.sales_order_id),
        json!(2),
        json!(user_id),
        json!(now),
        json!(now),
    ]
}

/// Retained TS `checkoutCart` empty-lines failure (422 `EMPTY_CART`).
/// Checked after the open-cart/version CAS and before any sales order or
/// checkout row is created, mirroring `application/commerce.ts`.
pub fn empty_cart() -> BusinessError {
    BusinessError::invalid("EMPTY_CART", "Add at least one listing.")
}

/// Refuse checkout creation for a cart with no lines.
pub fn require_non_empty_cart(line_count: usize) -> Result<(), BusinessError> {
    if line_count == 0 {
        Err(empty_cart())
    } else {
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ValidatedCheckoutAction {
    ApproveOrder {
        checkout_id: String,
        expected_version: i64,
        reason: String,
        sales_order_version: i64,
        expires_at: Option<i64>,
    },
    SyncFulfillment {
        checkout_id: String,
        expected_version: i64,
        reason: String,
        status: String,
        sales_order_version: i64,
        links: Vec<ValidatedFulfillmentLink>,
    },
    RequestReturn {
        checkout_id: String,
        expected_version: i64,
        reason: String,
        fulfillment_id: String,
        fulfillment_version: i64,
        date: String,
        commerce_return_id: String,
        return_status: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedFulfillmentLink {
    pub id: String,
    pub fulfillment_id: String,
    pub order_version: i64,
    pub status: String,
    pub created_at: i64,
}

impl ValidatedCheckoutAction {
    pub fn checkout_id(&self) -> &str {
        match self {
            Self::ApproveOrder { checkout_id, .. }
            | Self::SyncFulfillment { checkout_id, .. }
            | Self::RequestReturn { checkout_id, .. } => checkout_id,
        }
    }

    pub fn expected_version(&self) -> i64 {
        match self {
            Self::ApproveOrder {
                expected_version, ..
            }
            | Self::SyncFulfillment {
                expected_version, ..
            }
            | Self::RequestReturn {
                expected_version, ..
            } => *expected_version,
        }
    }

    /// Exact TS wave2 payloads for the three checkout actions.
    /// Confirm: `[orderVersion, now, checkoutId, expectedVersion]`.
    /// Fulfillment: `[status, salesOrderVersion, now, checkoutId, linksJson, expectedVersion]`
    /// where each link is `[linkId, checkoutId, fulfillmentId, orderVersion, status, createdAt]`.
    /// Return: `[linkId, checkoutId, fulfillmentId, commerceReturnId,
    ///   fulfillmentVersion, returnStatus, now, now, checkoutId, expectedVersion]`.
    pub fn values(&self, key: &str, now: i64) -> Vec<Value> {
        match self {
            Self::ApproveOrder {
                checkout_id,
                expected_version,
                sales_order_version,
                ..
            } => vec![
                json!(sales_order_version),
                json!(now),
                json!(checkout_id),
                json!(expected_version),
            ],
            Self::SyncFulfillment {
                checkout_id,
                expected_version,
                status,
                sales_order_version,
                links,
                ..
            } => {
                let links_json = links
                    .iter()
                    .map(|link| {
                        json!([
                            link.id,
                            checkout_id,
                            link.fulfillment_id,
                            link.order_version,
                            link.status,
                            link.created_at
                        ])
                    })
                    .collect::<Vec<Value>>();
                let links_text = serde_json::to_string(&links_json).unwrap_or_default();
                vec![
                    json!(status),
                    json!(sales_order_version),
                    json!(now),
                    json!(checkout_id),
                    json!(links_text),
                    json!(expected_version),
                ]
            }
            Self::RequestReturn {
                checkout_id,
                expected_version,
                fulfillment_id,
                fulfillment_version,
                commerce_return_id,
                return_status,
                ..
            } => vec![
                json!(format!("ecommerce-return-{key}")),
                json!(checkout_id),
                json!(fulfillment_id),
                json!(commerce_return_id),
                json!(fulfillment_version),
                json!(return_status),
                json!(now),
                json!(now),
                json!(checkout_id),
                json!(expected_version),
            ],
        }
    }
}

pub fn valid_checkout_action_common(
    checkout_id: &str,
    expected_version: i64,
    reason: &str,
) -> Option<String> {
    if !valid_identifier(checkout_id) || !valid_version(expected_version) {
        return None;
    }
    valid_reason(reason)
}

pub fn valid_link_id(value: &str) -> bool {
    valid_identifier(value)
}

pub fn max_links() -> usize {
    MAX_LINKS
}

pub fn max_return_lines() -> usize {
    MAX_RETURN_LINES
}

pub const CART_DETAIL_MAX_LINES: usize = 10_000;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CartRecord {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub channel_id: String,
    pub party_id: String,
    pub warehouse_id: String,
    pub currency: String,
    pub status: String,
    pub created_by: String,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CartLineRecord {
    pub id: String,
    pub cart_id: String,
    pub listing_id: String,
    pub listing_version: i64,
    pub product_id: String,
    pub quantity_milli: i64,
    pub price_minor: i64,
    pub ordinal: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CartDetailLine {
    pub id: String,
    pub listing_id: String,
    pub listing_version: i64,
    pub product_id: String,
    pub quantity_milli: i64,
    pub price_minor: i64,
    pub ordinal: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CartDetail {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub channel_id: String,
    pub party_id: String,
    pub warehouse_id: String,
    pub currency: String,
    pub status: String,
    pub version: i64,
    pub lines: Vec<CartDetailLine>,
}

impl CartDetail {
    pub fn to_wire(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

pub fn cart_detail(
    actor: &EcommerceActor,
    cart: &CartRecord,
    mut lines: Vec<CartLineRecord>,
    expected_version: Option<i64>,
    now: TimestampMillis,
) -> Result<CartDetail, BusinessError> {
    actor.require_read(now)?;
    if cart.company_id != actor.company_id.as_str()
        || actor
            .branch_id
            .as_ref()
            .is_some_and(|value| value.as_str() != cart.branch_id)
        || actor.department_id.as_ref().is_some_and(|value| {
            cart.department_id.as_deref() != Some(value.as_str())
        })
    {
        return Err(not_found());
    }
    if !valid_cart_identifier(&cart.id)
        || !valid_cart_identifier(&cart.company_id)
        || !valid_cart_identifier(&cart.branch_id)
        || cart
            .department_id
            .as_deref()
            .is_some_and(|value| !valid_cart_identifier(value))
        || !valid_cart_identifier(&cart.channel_id)
        || !valid_cart_identifier(&cart.party_id)
        || !valid_cart_identifier(&cart.warehouse_id)
        || !valid_currency(&cart.currency)
        || !matches!(cart.status.as_str(), "open" | "checked_out" | "abandoned")
        || !(1..=MAX_MILLI).contains(&cart.version)
        || !valid_cart_identifier(&cart.created_by)
        || cart.created_at < 0
        || cart.updated_at < cart.created_at
        || lines.len() > CART_DETAIL_MAX_LINES
    {
        return Err(source_invalid());
    }
    if expected_version.is_some_and(|value| value != cart.version) {
        return Err(version_conflict());
    }
    let mut ids = BTreeSet::new();
    let mut listings = BTreeSet::new();
    let mut ordinals = BTreeSet::new();
    for line in &lines {
        if line.cart_id != cart.id
            || !valid_cart_identifier(&line.id)
            || !valid_cart_identifier(&line.listing_id)
            || !valid_cart_identifier(&line.product_id)
            || !(1..=MAX_MILLI).contains(&line.listing_version)
            || !(1..=MAX_MILLI).contains(&line.quantity_milli)
            || !(0..=MAX_MILLI).contains(&line.price_minor)
            || !(0..=MAX_MILLI).contains(&line.ordinal)
            || !ids.insert(line.id.as_str())
            || !listings.insert(line.listing_id.as_str())
            || !ordinals.insert(line.ordinal)
        {
            return Err(source_invalid());
        }
    }
    lines.sort_by_key(|line| line.ordinal);
    Ok(CartDetail {
        id: cart.id.clone(),
        company_id: cart.company_id.clone(),
        branch_id: cart.branch_id.clone(),
        department_id: cart.department_id.clone(),
        channel_id: cart.channel_id.clone(),
        party_id: cart.party_id.clone(),
        warehouse_id: cart.warehouse_id.clone(),
        currency: cart.currency.clone(),
        status: cart.status.clone(),
        version: cart.version,
        lines: lines
            .into_iter()
            .map(|line| CartDetailLine {
                id: line.id,
                listing_id: line.listing_id,
                listing_version: line.listing_version,
                product_id: line.product_id,
                quantity_milli: line.quantity_milli,
                price_minor: line.price_minor,
                ordinal: line.ordinal,
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;

    fn key() -> CommandKey {
        CommandKey::new("ecommerce-command-0001").unwrap()
    }

    #[test]
    fn cart_validation_mirrors_ts_schemas() {
        let cart = CreateCart {
            key: key(),
            channel_id: RecordId::new("channel-1").unwrap(),
            party_id: RecordId::new("party-1").unwrap(),
            warehouse_id: RecordId::new("warehouse-1").unwrap(),
            currency: "usd".into(),
        }
        .validate()
        .unwrap();
        assert_eq!(cart.id, "ecommerce-cart-ecommerce-command-0001");
        assert_eq!(cart.currency, "USD");
        let values = cart_create_values(&cart, "company-1", Some("branch-1"), None, "user-1", 42);
        assert_eq!(values.len(), 11);
        assert_eq!(values[1], json!("company-1"));
        assert_eq!(values[3], Value::Null);
        assert_eq!(values[9], json!(42));

        let bad = CreateCart {
            key: key(),
            channel_id: RecordId::new("channel-1").unwrap(),
            party_id: RecordId::new("party-1").unwrap(),
            warehouse_id: RecordId::new("warehouse-1").unwrap(),
            currency: "US".into(),
        }
        .validate();
        assert!(bad.is_err());
    }

    #[test]
    fn quantity_and_date_rules_match_retained_zod() {
        assert_eq!(quantity_milli("2"), Some(2000));
        assert_eq!(quantity_milli("2.5"), Some(2500));
        assert_eq!(quantity_milli("2.125"), Some(2125));
        assert_eq!(quantity_milli("0.001"), Some(1));
        assert_eq!(quantity_milli("2.1234"), None);
        assert_eq!(quantity_milli("-1"), None);
        assert_eq!(quantity_milli("1."), None);
        assert_eq!(quantity_milli("999999999999999999"), None);
        assert!(valid_date("2024-02-29"));
        assert!(!valid_date("2023-02-29"));
        assert!(!valid_date("2024-13-01"));
        assert!(!valid_date("2024-1-01"));
        assert_eq!(added_subtotal_units(2500, 1000), Some(2500));
        assert_eq!(added_subtotal_units(1, 1), Some(0));
    }

    #[test]
    fn checkout_values_match_ts_wave2_payloads() {
        let checkout = CreateCheckout {
            key: key(),
            cart_id: RecordId::new("cart-1").unwrap(),
            expected_version: 3,
            order_date: "2026-01-02".into(),
            due_date: "2026-01-09".into(),
            sales_order_id: RecordId::new("order-1").unwrap(),
        }
        .validate()
        .unwrap();
        assert_eq!(checkout.id, "ecommerce-checkout-cart-1");
        let values = checkout_create_values(&checkout, "user-1", 7);
        assert_eq!(
            values,
            vec![
                json!(7),
                json!("cart-1"),
                json!("ecommerce-checkout-cart-1"),
                json!("cart-1"),
                json!(3),
                json!("order-1"),
                json!(2),
                json!("user-1"),
                json!(7),
                json!(7)
            ]
        );

        let approve = ValidatedCheckoutAction::ApproveOrder {
            checkout_id: "ecommerce-checkout-cart-1".into(),
            expected_version: 1,
            reason: "Independent approval".into(),
            sales_order_version: 5,
            expires_at: None,
        };
        assert_eq!(
            approve.values("k", 9),
            vec![
                json!(5),
                json!(9),
                json!("ecommerce-checkout-cart-1"),
                json!(1)
            ]
        );

        let abandon = AbandonCart {
            key: key(),
            cart_id: RecordId::new("cart-1").unwrap(),
            expected_version: 2,
            reason: "Customer changed their mind".into(),
        }
        .validate()
        .unwrap();
        assert_eq!(
            cart_abandon_values(&abandon, 11),
            vec![json!(11), json!("cart-1"), json!(2)]
        );
        assert_eq!(kind_arities(), (11, 10, 2, 10, 4, 6, 10));
    }

    #[test]
    fn empty_cart_guard_keeps_the_retained_ts_failure() {
        let error = require_non_empty_cart(0).unwrap_err();
        assert_eq!(error.code, "EMPTY_CART");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.message, "Add at least one listing.");
        assert_eq!(empty_cart().code, "EMPTY_CART");
        assert!(require_non_empty_cart(1).is_ok());
        assert!(require_non_empty_cart(200).is_ok());
    }

    fn cart_actor(company: &str, branch: Option<&str>, department: Option<&str>) -> EcommerceActor {
        use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, UserId};
        EcommerceActor {
            user_id: UserId::new("user-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new(company).unwrap(),
            branch_id: branch.map(|value| RecordId::new(value).unwrap()),
            department_id: department.map(|value| RecordId::new(value).unwrap()),
            assignment_id: AssignmentId::new("assignment-1").unwrap(),
            role: None,
            authority_revision: None,
            assignment_version: None,
            permissions: vec!["commerce.read".into()],
            modules: vec!["ecommerce".into()],
            expires_at: 200,
        }
    }

    fn cart_record() -> CartRecord {
        CartRecord {
            id: "cart-1".into(),
            company_id: "co-1".into(),
            branch_id: "branch-1".into(),
            department_id: Some("dept-1".into()),
            channel_id: "channel-1".into(),
            party_id: "party-1".into(),
            warehouse_id: "warehouse-1".into(),
            currency: "THB".into(),
            status: "open".into(),
            created_by: "user-9".into(),
            version: 3,
            created_at: 1,
            updated_at: 2,
        }
    }

    fn cart_line_record(ordinal: i64, listing_id: &str) -> CartLineRecord {
        CartLineRecord {
            id: format!("line-{ordinal}"),
            cart_id: "cart-1".into(),
            listing_id: listing_id.into(),
            listing_version: 2,
            product_id: "product-1".into(),
            quantity_milli: 2500,
            price_minor: 1000,
            ordinal,
        }
    }

    #[test]
    fn cart_detail_projects_redacted_scoped_wire() {
        let actor = cart_actor("co-1", Some("branch-1"), Some("dept-1"));
        let detail = cart_detail(
            &actor,
            &cart_record(),
            vec![
                cart_line_record(1, "listing-2"),
                cart_line_record(0, "listing-1"),
            ],
            Some(3),
            TimestampMillis::new(100),
        )
        .unwrap();
        assert_eq!(detail.lines[0].ordinal, 0);
        assert_eq!(detail.lines[1].ordinal, 1);
        let wire = detail.to_wire();
        let object = wire.as_object().unwrap();
        let mut keys = object.keys().map(String::as_str).collect::<Vec<&str>>();
        keys.sort();
        assert_eq!(
            keys,
            vec![
                "branchId",
                "channelId",
                "companyId",
                "currency",
                "departmentId",
                "id",
                "lines",
                "partyId",
                "status",
                "version",
                "warehouseId"
            ]
        );
        let line = wire["lines"][0].as_object().unwrap();
        let mut line_keys = line.keys().map(String::as_str).collect::<Vec<&str>>();
        line_keys.sort();
        assert_eq!(
            line_keys,
            vec![
                "id",
                "listingId",
                "listingVersion",
                "ordinal",
                "priceMinor",
                "productId",
                "quantityMilli"
            ]
        );
        let text = wire.to_string();
        for protected in [
            "createdBy",
            "createdAt",
            "updatedAt",
            "user-9",
            "cartId",
            "checkout",
            "salesOrderId",
            "money",
            "rateId",
        ] {
            assert!(!text.contains(protected), "must not leak {protected}");
        }
    }

    #[test]
    fn cart_detail_rejects_scope_mismatch_as_not_found() {
        let now = TimestampMillis::new(100);
        let foreign_company = cart_actor("co-2", None, None);
        let error = cart_detail(&foreign_company, &cart_record(), vec![], None, now).unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_RECORD_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
        let foreign_branch = cart_actor("co-1", Some("branch-2"), None);
        let error = cart_detail(&foreign_branch, &cart_record(), vec![], None, now).unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_RECORD_NOT_FOUND");
        let foreign_department = cart_actor("co-1", None, Some("dept-2"));
        let error = cart_detail(&foreign_department, &cart_record(), vec![], None, now).unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_RECORD_NOT_FOUND");
        let company_wide = cart_actor("co-1", None, None);
        assert!(cart_detail(&company_wide, &cart_record(), vec![], None, now).is_ok());
    }

    #[test]
    fn cart_detail_requires_read_matching_version_and_unique_lines() {
        let now = TimestampMillis::new(100);
        let mut denied = cart_actor("co-1", None, None);
        denied.permissions.clear();
        let error = cart_detail(&denied, &cart_record(), vec![], None, now).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        let actor = cart_actor("co-1", None, None);
        let error = cart_detail(&actor, &cart_record(), vec![], Some(99), now).unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_SOURCE_CHANGED");
        let mut stray = cart_line_record(0, "listing-1");
        stray.cart_id = "cart-2".into();
        let error = cart_detail(&actor, &cart_record(), vec![stray], None, now).unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_SOURCE_INVALID");
        let error = cart_detail(
            &actor,
            &cart_record(),
            vec![
                cart_line_record(0, "listing-1"),
                cart_line_record(0, "listing-2"),
            ],
            None,
            now,
        )
        .unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_SOURCE_INVALID");
    }

    #[test]
    fn cart_identifier_create_detail_identity_agrees() {
        for value in [
            "cart-1",
            "café-1",
            "café-cart-☃",
            "かご-ü-1",
            "支店-東京-1",
            "café-dépt-1",
            "公司-ü-1",
            "用户-9",
            "商品-ü-1",
            "目録-0",
        ] {
            assert!(valid_cart_identifier(value), "{value:?}");
        }
        assert!(valid_cart_identifier(&"é".repeat(200)));
        for value in [
            "",
            "bad id",
            "bad\tid",
            " branch-1",
            "branch-1 ",
            "a\u{0001}b",
            ".",
            "..",
            "../branch-1",
            "a/b",
            "a\\b",
        ] {
            assert!(!valid_cart_identifier(value), "{value:?}");
        }
        assert!(!valid_cart_identifier(&"é".repeat(201)));
        assert!(valid_identifier("bad id"));
        assert!(valid_identifier("a/b"));
        assert!(valid_identifier(".."));
        let unicode_cart = CreateCart {
            key: key(),
            channel_id: RecordId::new("caf\u{e9}-1").unwrap(),
            party_id: RecordId::new("party-1").unwrap(),
            warehouse_id: RecordId::new("warehouse-1").unwrap(),
            currency: "usd".into(),
        }
        .validate()
        .unwrap();
        assert_eq!(unicode_cart.channel_id, "caf\u{e9}-1");
        for value in ["bad id", " branch-1", "branch-1 ", "..", "../branch-1", "a/b", "a\\b"] {
            let rejected = CreateCart {
                key: key(),
                channel_id: RecordId::new(value).unwrap(),
                party_id: RecordId::new("party-1").unwrap(),
                warehouse_id: RecordId::new("warehouse-1").unwrap(),
                currency: "usd".into(),
            }
            .validate()
            .unwrap_err();
            assert_eq!(rejected.code, "ECOMMERCE_REQUEST_INVALID", "{value:?}");
            let line = AddCartLine {
                key: key(),
                cart_id: RecordId::new(value).unwrap(),
                listing_id: RecordId::new("listing-1").unwrap(),
                listing_version: 2,
                expected_version: 1,
                quantity: "2".into(),
            }
            .validate()
            .unwrap_err();
            assert_eq!(line.code, "ECOMMERCE_REQUEST_INVALID", "{value:?}");
            let abandon = AbandonCart {
                key: key(),
                cart_id: RecordId::new(value).unwrap(),
                expected_version: 2,
                reason: "Customer changed their mind".into(),
            }
            .validate()
            .unwrap_err();
            assert_eq!(abandon.code, "ECOMMERCE_REQUEST_INVALID", "{value:?}");
            let checkout = CreateCheckout {
                key: key(),
                cart_id: RecordId::new(value).unwrap(),
                expected_version: 3,
                order_date: "2026-01-02".into(),
                due_date: "2026-01-09".into(),
                sales_order_id: RecordId::new("order-1").unwrap(),
            }
            .validate()
            .unwrap_err();
            assert_eq!(checkout.code, "ECOMMERCE_REQUEST_INVALID", "{value:?}");
            let bad_listing = AddCartLine {
                key: key(),
                cart_id: RecordId::new("cart-1").unwrap(),
                listing_id: RecordId::new(value).unwrap(),
                listing_version: 2,
                expected_version: 1,
                quantity: "2".into(),
            }
            .validate()
            .unwrap_err();
            assert_eq!(
                bad_listing.code, "ECOMMERCE_REQUEST_INVALID",
                "listing {value:?}"
            );
            let bad_order = CreateCheckout {
                key: key(),
                cart_id: RecordId::new("cart-1").unwrap(),
                expected_version: 3,
                order_date: "2026-01-02".into(),
                due_date: "2026-01-09".into(),
                sales_order_id: RecordId::new(value).unwrap(),
            }
            .validate()
            .unwrap_err();
            assert_eq!(
                bad_order.code, "ECOMMERCE_REQUEST_INVALID",
                "order {value:?}"
            );
        }
        let unicode_listing = AddCartLine {
            key: key(),
            cart_id: RecordId::new("cart-1").unwrap(),
            listing_id: RecordId::new("目録-0").unwrap(),
            listing_version: 2,
            expected_version: 1,
            quantity: "2".into(),
        }
        .validate()
        .unwrap();
        assert_eq!(unicode_listing.listing_id, "目録-0");
        let unicode_order = CreateCheckout {
            key: key(),
            cart_id: RecordId::new("cart-1").unwrap(),
            expected_version: 3,
            order_date: "2026-01-02".into(),
            due_date: "2026-01-09".into(),
            sales_order_id: RecordId::new("注文-ü-1").unwrap(),
        }
        .validate()
        .unwrap();
        assert_eq!(unicode_order.sales_order_id, "注文-ü-1");
        let now = TimestampMillis::new(100);
        let actor = cart_actor("公司-ü-1", Some("支店-東京-1"), Some("café-dépt-1"));
        let mut unicode_record = cart_record();
        unicode_record.id = "かご-ü-1".into();
        unicode_record.company_id = "公司-ü-1".into();
        unicode_record.branch_id = "支店-東京-1".into();
        unicode_record.department_id = Some("café-dépt-1".into());
        unicode_record.created_by = "用户-9".into();
        let mut unicode_line = cart_line_record(0, "目録-0");
        unicode_line.cart_id = unicode_record.id.clone();
        unicode_line.product_id = "商品-ü-1".into();
        assert!(
            cart_detail(&actor, &unicode_record, vec![unicode_line], Some(3), now).is_ok()
        );
        let scoped = cart_actor("co-1", None, None);
        for value in ["bad id", "bad\tid", " branch-1", "branch-1 ", "..", "../branch-1", "a/b", "a\\b"] {
            let mut bad_branch = cart_record();
            bad_branch.branch_id = value.into();
            let error = cart_detail(&scoped, &bad_branch, vec![], None, now).unwrap_err();
            assert_eq!(error.code, "ECOMMERCE_SOURCE_INVALID", "branch {value:?}");
            let mut bad_id = cart_record();
            bad_id.id = value.into();
            let error = cart_detail(&scoped, &bad_id, vec![], None, now).unwrap_err();
            assert_eq!(error.code, "ECOMMERCE_SOURCE_INVALID", "id {value:?}");
            let mut bad_line = cart_line_record(0, "listing-1");
            bad_line.product_id = value.into();
            let error = cart_detail(&scoped, &cart_record(), vec![bad_line], None, now).unwrap_err();
            assert_eq!(error.code, "ECOMMERCE_SOURCE_INVALID", "product {value:?}");
        }
    }

    fn kind_arities() -> (usize, usize, usize, usize, usize, usize, usize) {
        use crate::domain::wave2::kind_spec;
        (
            kind_spec("cart.create").unwrap().1,
            kind_spec("cart.add-line").unwrap().1,
            kind_spec("cart.abandon").unwrap().1,
            kind_spec("checkout.create").unwrap().1,
            kind_spec("checkout.confirm").unwrap().1,
            kind_spec("checkout.fulfillment").unwrap().1,
            kind_spec("checkout.return").unwrap().1,
        )
    }
}

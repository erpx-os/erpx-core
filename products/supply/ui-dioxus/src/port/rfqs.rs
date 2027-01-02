use super::{
    MAX_SAFE, SupplyError, req_minor, req_text, text_ok, valid_date, valid_key, valid_money_shape,
    valid_quantity_shape, valid_stock_id,
};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rfq {
    pub id: String,
    pub title: String,
    pub status: String,
    pub currency: String,
    pub needed_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqPage {
    pub items: Vec<Rfq>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqCreateLine {
    pub product_id: String,
    pub quantity: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqCreateInput {
    pub title: String,
    pub warehouse_id: String,
    pub needed_date: String,
    pub demand_evidence: String,
    pub lines: Vec<RfqCreateLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqDetailLine {
    pub id: String,
    pub product_id: String,
    pub description: String,
    pub unit: String,
    pub quantity_milli: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqCurrentOffer {
    pub id: String,
    pub supplier_name: String,
    pub reference: String,
    pub valid_until: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqDetail {
    pub rfq: Rfq,
    pub version: i64,
    pub selected_offer_id: Option<String>,
    pub source_blocked: bool,
    pub can_prepare: bool,
    pub can_approve: bool,
    pub can_cancel: Option<bool>,
    pub lines: Vec<RfqDetailLine>,
    pub current: Vec<RfqCurrentOffer>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqSupplierOption {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqSupplierOptions {
    pub items: Vec<RfqSupplierOption>,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqOfferLineInput {
    pub line_id: String,
    pub price: String,
    pub tax_bps: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqOfferInput {
    pub expected_version: i64,
    pub supplier_id: String,
    pub reference: String,
    pub evidence: String,
    pub arrival_date: String,
    pub valid_until: String,
    pub lines: Vec<RfqOfferLineInput>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqTransitionInput {
    pub action: String,
    pub expected_version: i64,
    pub offer_id: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RfqActInput {
    Offer(RfqOfferInput),
    Transition(RfqTransitionInput),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfqActReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
}

pub(crate) fn rfq_of(row: &Value) -> Option<Rfq> {
    let id = req_text(row, "id")?;
    let title = req_text(row, "title")?;
    if id.is_empty() || title.is_empty() {
        return None;
    }
    Some(Rfq {
        id,
        title,
        status: req_text(row, "status")?,
        currency: req_text(row, "currency")?,
        needed_date: req_text(row, "needed_date")?,
    })
}

pub(crate) fn create_body(input: &RfqCreateInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    let title =
        text_ok(&input.title).ok_or_else(|| invalid("Title needs at least 3 characters."))?;
    let demand_evidence = text_ok(&input.demand_evidence)
        .ok_or_else(|| invalid("Demand evidence needs at least 3 characters."))?;
    if input.warehouse_id.is_empty() || input.warehouse_id.len() > 200 {
        return Err(invalid("Choose a warehouse."));
    }
    if !valid_date(&input.needed_date) {
        return Err(invalid("Choose a valid needed date."));
    }
    if !(1..=20).contains(&input.lines.len()) {
        return Err(invalid("Add between 1 and 20 product lines."));
    }
    let mut seen: Vec<&str> = Vec::with_capacity(input.lines.len());
    let mut lines = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        if line.product_id.is_empty() || line.product_id.len() > 200 {
            return Err(invalid("Each line needs a product."));
        }
        if seen.contains(&line.product_id.as_str()) {
            return Err(invalid("Add each product once."));
        }
        seen.push(line.product_id.as_str());
        if !valid_quantity_shape(&line.quantity)
            || !line
                .quantity
                .bytes()
                .any(|byte| (b'1'..=b'9').contains(&byte))
        {
            return Err(invalid(
                "Quantity must be a positive number with up to 3 decimal places.",
            ));
        }
        lines.push(serde_json::json!({
            "productId": line.product_id,
            "quantity": line.quantity,
        }));
    }
    Ok(serde_json::json!({
        "title": title,
        "warehouseId": input.warehouse_id,
        "neededDate": input.needed_date,
        "demandEvidence": demand_evidence,
        "lines": lines,
    })
    .to_string())
}

pub(crate) fn receipt_of(data: &Value, key: &str) -> Result<RfqReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed quotation request receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    if !valid_stock_id(&rid) || rid != format!("rfq-{key}") || version != 1 {
        return Err(bad());
    }
    Ok(RfqReceipt { id: rid, version })
}

pub(crate) fn rfq_line_of(row: &Value) -> Option<RfqDetailLine> {
    let id = req_text(row, "id")?;
    if id.is_empty() || id.len() > 200 {
        return None;
    }
    let quantity_milli = req_minor(row, "quantity_milli")?;
    if !(1..=MAX_SAFE).contains(&quantity_milli) {
        return None;
    }
    Some(RfqDetailLine {
        id,
        product_id: req_text(row, "product_id")?,
        description: req_text(row, "description")?,
        unit: req_text(row, "unit")?,
        quantity_milli,
    })
}

pub(crate) fn rfq_current_of(row: &Value) -> Option<RfqCurrentOffer> {
    let id = req_text(row, "id")?;
    if id.is_empty() || id.len() > 200 {
        return None;
    }
    let valid_until = req_text(row, "valid_until")?;
    if !valid_date(&valid_until) {
        return None;
    }
    Some(RfqCurrentOffer {
        id,
        supplier_name: req_text(row, "supplier_name")?,
        reference: req_text(row, "reference")?,
        valid_until,
    })
}

pub(crate) fn rfq_supplier_of(row: &Value) -> Option<RfqSupplierOption> {
    let id = req_text(row, "id")?;
    if id.is_empty() || id.len() > 200 {
        return None;
    }
    Some(RfqSupplierOption {
        id,
        name: req_text(row, "name")?,
    })
}

fn act_expected_version(input: &RfqActInput) -> i64 {
    match input {
        RfqActInput::Offer(offer) => offer.expected_version,
        RfqActInput::Transition(transition) => transition.expected_version,
    }
}

fn act_want_status(input: &RfqActInput) -> &'static str {
    match input {
        RfqActInput::Offer(_) => "collecting",
        RfqActInput::Transition(transition) => match transition.action.as_str() {
            "submit" => "review",
            "approve" => "approved",
            "cancel" => "cancelled",
            _ => "collecting",
        },
    }
}

fn offer_body(input: &RfqOfferInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid("Refresh the request before recording an offer."));
    }
    if input.supplier_id.is_empty() || input.supplier_id.len() > 200 {
        return Err(invalid("Choose a supplier."));
    }
    let reference =
        text_ok(&input.reference).ok_or_else(|| invalid("Reference needs at least 3 characters."))?;
    let evidence =
        text_ok(&input.evidence).ok_or_else(|| invalid("Evidence needs at least 3 characters."))?;
    if !valid_date(&input.arrival_date) {
        return Err(invalid("Choose a valid arrival date."));
    }
    if !valid_date(&input.valid_until) {
        return Err(invalid("Choose a valid quote expiry date."));
    }
    if !(1..=20).contains(&input.lines.len()) {
        return Err(invalid("Quote between 1 and 20 offer lines."));
    }
    let mut seen: Vec<&str> = Vec::with_capacity(input.lines.len());
    let mut lines = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        if line.line_id.is_empty() || line.line_id.len() > 200 {
            return Err(invalid("Each offer line needs a demand line."));
        }
        if seen.contains(&line.line_id.as_str()) {
            return Err(invalid("Quote each demand line once."));
        }
        seen.push(line.line_id.as_str());
        if !valid_money_shape(&line.price) {
            return Err(invalid("Offer price must be an amount with up to 2 decimal places."));
        }
        if !(0..=10_000).contains(&line.tax_bps) {
            return Err(invalid("Offer tax must be between 0 and 100 percent."));
        }
        lines.push(serde_json::json!({
            "lineId": line.line_id,
            "price": line.price,
            "taxBps": line.tax_bps,
        }));
    }
    Ok(serde_json::json!({
        "action": "offer",
        "expectedVersion": input.expected_version,
        "supplierId": input.supplier_id,
        "reference": reference,
        "evidence": evidence,
        "arrivalDate": input.arrival_date,
        "validUntil": input.valid_until,
        "attachmentSetIds": [],
        "lines": lines,
    })
    .to_string())
}

fn rfq_transition_body(input: &RfqTransitionInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !matches!(input.action.as_str(), "submit" | "approve" | "return" | "cancel") {
        return Err(invalid("Choose an available action."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid("Refresh the request before deciding."));
    }
    let reason =
        text_ok(&input.reason).ok_or_else(|| invalid("Reason needs at least 3 characters."))?;
    let mut body = serde_json::json!({
        "action": input.action,
        "expectedVersion": input.expected_version,
        "reason": reason,
    });
    if let Some(offer_id) = &input.offer_id {
        if offer_id.is_empty() || offer_id.len() > 200 {
            return Err(invalid("Choose a valid supplier offer."));
        }
        body["offerId"] = Value::String(offer_id.clone());
    }
    Ok(body.to_string())
}

pub(crate) fn act_body(input: &RfqActInput, key: &str) -> Result<String, SupplyError> {
    match input {
        RfqActInput::Offer(offer) => offer_body(offer, key),
        RfqActInput::Transition(transition) => rfq_transition_body(transition, key),
    }
}

pub(crate) fn act_receipt_of(data: &Value, id: &str, input: &RfqActInput) -> Result<RfqActReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed quotation request receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    let status = req_text(data, "status").ok_or_else(bad)?;
    let want_version = act_expected_version(input).checked_add(1).ok_or_else(bad)?;
    if rid != id || version != want_version || status != act_want_status(input) {
        return Err(bad());
    }
    Ok(RfqActReceipt {
        id: rid,
        version,
        status,
    })
}

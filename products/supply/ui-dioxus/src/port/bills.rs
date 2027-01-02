use super::{
    MAX_SAFE, SupplyError, bounded_at_least_zero, req_minor, req_text, text_ok, valid_date,
    valid_key, valid_price_shape, valid_quantity_shape,
};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bill {
    pub id: String,
    pub reference: String,
    pub supplier: String,
    pub order_number: String,
    pub total_minor: i64,
    pub currency: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillAccount {
    pub id: String,
    pub code: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillDetail {
    pub bill: Bill,
    pub order_id: String,
    pub version: i64,
    pub can_review: bool,
    pub can_prepare: bool,
    pub quantity_matches: bool,
    pub price_variance: bool,
    pub fulfillment_id: String,
    pub fulfillment_version: i64,
    pub invoice_date: String,
    pub due_date: String,
    pub invoice_id: Option<String>,
    pub receipt_count: i64,
    pub variance_account_id: Option<String>,
    pub accounts: Vec<BillAccount>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillDecisionInput {
    pub action: String,
    pub expected_version: i64,
    pub reason: String,
    pub variance_account_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillDecisionReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillInvoiceReceipt {
    pub id: String,
    pub invoice_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureReceiptRef {
    pub fulfillment_id: String,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillCaptureLine {
    pub fulfillment_line_id: String,
    pub quantity: String,
    pub price: String,
    pub tax_bps: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillCaptureInput {
    pub receipts: Vec<CaptureReceiptRef>,
    pub reference: String,
    pub invoice_date: String,
    pub due_date: String,
    pub evidence: String,
    pub lines: Vec<BillCaptureLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillCaptureReceipt {
    pub id: String,
    pub version: i64,
    pub receipt_count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillPage {
    pub items: Vec<Bill>,
}

pub(crate) fn bill_proof(raw: &Value, data: &Value) -> (bool, bool) {
    let server = matches!(raw.get("quantity_matches"), Some(Value::Bool(true)));
    let Some(lines) = data.get("lines").and_then(Value::as_array) else {
        return (false, true);
    };
    if lines.is_empty() {
        return (false, true);
    }
    let mut quantity_ok = true;
    let mut variance = false;
    for line in lines {
        let expected_qty = req_minor(line, "expected_quantity_milli");
        let quantity = req_minor(line, "quantity_milli");
        let expected_subtotal = req_minor(line, "expected_subtotal_minor");
        let subtotal = req_minor(line, "subtotal_minor");
        let valid = expected_qty.is_some_and(|value| (1..=MAX_SAFE).contains(&value))
            && quantity.is_some_and(|value| (1..=MAX_SAFE).contains(&value))
            && expected_subtotal.is_some_and(bounded_at_least_zero)
            && subtotal.is_some_and(bounded_at_least_zero);
        if !valid {
            return (false, true);
        }
        if quantity != expected_qty {
            quantity_ok = false;
        }
        if subtotal != expected_subtotal {
            variance = true;
        }
    }
    (server && quantity_ok, variance)
}

pub(crate) fn bill_of(row: &Value) -> Option<Bill> {
    let id = req_text(row, "id")?;
    let reference = req_text(row, "reference")?;
    if id.is_empty() || reference.is_empty() {
        return None;
    }
    Some(Bill {
        id,
        reference,
        supplier: req_text(row, "supplier_name")?,
        order_number: req_text(row, "order_number")?,
        total_minor: req_minor(row, "subtotal_minor")?.checked_add(req_minor(row, "tax_minor")?)?,
        currency: req_text(row, "currency")?,
        state: req_text(row, "status")?,
    })
}

pub(crate) fn account_of(row: &Value) -> Option<BillAccount> {
    let id = req_text(row, "id")?;
    if id.is_empty() || id.len() > 200 {
        return None;
    }
    Some(BillAccount {
        id,
        code: req_text(row, "code")?,
        name: req_text(row, "name")?,
    })
}

pub(crate) fn valid_match_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

pub(crate) fn decide_body(input: &BillDecisionInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if input.action != "approve" && input.action != "return" {
        return Err(invalid("Choose approve or return."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid("Refresh the bill before deciding."));
    }
    let reason =
        text_ok(&input.reason).ok_or_else(|| invalid("Reason needs at least 3 characters."))?;
    let mut body = serde_json::json!({
        "action": input.action,
        "expectedVersion": input.expected_version,
        "reason": reason,
    });
    if let Some(account) = &input.variance_account_id {
        if account.is_empty() || account.len() > 200 {
            return Err(invalid("Choose a valid variance account."));
        }
        body["varianceAccountId"] = Value::String(account.clone());
    }
    Ok(body.to_string())
}

fn bill_receipt_shape_ok(data: &Value, voided_ok: bool) -> bool {
    let Some(object) = data.as_object() else {
        return false;
    };
    object.keys().all(|key| {
        matches!(
            key.as_str(),
            "id" | "version" | "receiptCount" | "status" | "matchingMode"
        ) || (voided_ok && key == "voidedInvoiceId")
    })
}

fn absent_or_null(data: &Value, key: &str) -> bool {
    matches!(data.get(key), None | Some(Value::Null))
}

pub(crate) fn decide_receipt_of(
    data: &Value,
    id: &str,
    input: &BillDecisionInput,
) -> Result<BillDecisionReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed supplier bill decision receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    let status = req_text(data, "status").ok_or_else(bad)?;
    let want_status = if input.action == "approve" {
        "approved"
    } else {
        "returned"
    };
    let want_version = input.expected_version.checked_add(1).ok_or_else(bad)?;
    let voided_ok = input.action == "return"
        && match data.get("voidedInvoiceId") {
            None => true,
            Some(Value::String(value)) => {
                !value.is_empty() && value.len() <= 200 && !value.chars().any(char::is_control)
            }
            Some(_) => false,
        };
    if rid != id
        || version != want_version
        || status != want_status
        || !bill_receipt_shape_ok(data, voided_ok)
        || !absent_or_null(data, "receiptCount")
        || !absent_or_null(data, "matchingMode")
    {
        return Err(bad());
    }
    Ok(BillDecisionReceipt {
        id: rid,
        version,
        status,
    })
}

pub(crate) fn capture_body(input: &BillCaptureInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !(1..=50).contains(&input.receipts.len()) {
        return Err(invalid("Add between 1 and 50 goods receipts."));
    }
    let mut seen_receipts: Vec<&str> = Vec::with_capacity(input.receipts.len());
    let mut receipts = Vec::with_capacity(input.receipts.len());
    for receipt in &input.receipts {
        if !valid_match_id(&receipt.fulfillment_id) {
            return Err(invalid("Each goods receipt needs an id."));
        }
        if !(1..=MAX_SAFE).contains(&receipt.expected_version) {
            return Err(invalid(
                "Refresh each goods receipt before capturing the bill.",
            ));
        }
        if seen_receipts.contains(&receipt.fulfillment_id.as_str()) {
            return Err(invalid("Select each goods receipt once."));
        }
        seen_receipts.push(receipt.fulfillment_id.as_str());
        receipts.push(serde_json::json!({
            "fulfillmentId": receipt.fulfillment_id,
            "expectedVersion": receipt.expected_version,
        }));
    }
    let reference = input.reference.trim();
    if !(2..=160).contains(&reference.chars().count()) {
        return Err(invalid(
            "Invoice reference needs between 2 and 160 characters.",
        ));
    }
    if !valid_date(&input.invoice_date) || !valid_date(&input.due_date) {
        return Err(invalid("Choose valid invoice and due dates."));
    }
    let evidence =
        text_ok(&input.evidence).ok_or_else(|| invalid("Evidence needs at least 3 characters."))?;
    if !(1..=200).contains(&input.lines.len()) {
        return Err(invalid("Add between 1 and 200 bill lines."));
    }
    let mut seen_lines: Vec<&str> = Vec::with_capacity(input.lines.len());
    let mut lines = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        if !valid_match_id(&line.fulfillment_line_id) {
            return Err(invalid("Each line needs a receipt line."));
        }
        if seen_lines.contains(&line.fulfillment_line_id.as_str()) {
            return Err(invalid("Match each receipt line once."));
        }
        seen_lines.push(line.fulfillment_line_id.as_str());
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
        if !valid_price_shape(&line.price) {
            return Err(invalid(
                "Price must be a number with up to 2 decimal places.",
            ));
        }
        if !(0..=10_000).contains(&line.tax_bps) {
            return Err(invalid(
                "Tax rate must be between 0 and 10,000 basis points.",
            ));
        }
        lines.push(serde_json::json!({
            "fulfillmentLineId": line.fulfillment_line_id,
            "quantity": line.quantity,
            "price": line.price,
            "taxBps": line.tax_bps,
        }));
    }
    Ok(serde_json::json!({
        "receipts": receipts,
        "reference": reference,
        "invoiceDate": input.invoice_date,
        "dueDate": input.due_date,
        "evidence": evidence,
        "lines": lines,
    })
    .to_string())
}

pub(crate) fn capture_receipt_of(
    data: &Value,
    key: &str,
    input: &BillCaptureInput,
) -> Result<BillCaptureReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed supplier bill capture receipt".into());
    let rid = req_text(data, "id").ok_or_else(bad)?;
    let version = req_minor(data, "version").ok_or_else(bad)?;
    let receipt_count = req_minor(data, "receiptCount").ok_or_else(bad)?;
    if rid != format!("bill-match-{key}")
        || version != 1
        || receipt_count != input.receipts.len() as i64
        || !bill_receipt_shape_ok(data, false)
        || !absent_or_null(data, "status")
        || !absent_or_null(data, "matchingMode")
    {
        return Err(bad());
    }
    Ok(BillCaptureReceipt {
        id: rid,
        version,
        receipt_count,
    })
}

pub(crate) fn bill_invoice_body(detail: &BillDetail, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if detail.bill.state != "approved" {
        return Err(invalid(
            "Only an approved bill can be prepared as an AP invoice.",
        ));
    }
    if !detail.can_prepare {
        return Err(invalid(
            "AP preparation is assigned to the purchase-order invoicing owner.",
        ));
    }
    if !detail.quantity_matches {
        return Err(invalid(
            "Quantities must match the goods receipts before AP preparation.",
        ));
    }
    if detail.price_variance
        && detail
            .variance_account_id
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
    {
        return Err(invalid(
            "Choose the Company-approved expense account for purchase price variance.",
        ));
    }
    if detail.invoice_id.is_some() || detail.receipt_count < 1 {
        return Err(invalid("Refresh the bill before preparing its AP invoice."));
    }
    if !valid_match_id(&detail.bill.id)
        || !valid_match_id(&detail.order_id)
        || !valid_match_id(&detail.fulfillment_id)
    {
        return Err(invalid("Refresh the bill before preparing its AP invoice."));
    }
    if !(1..=MAX_SAFE).contains(&detail.version)
        || !(1..=MAX_SAFE).contains(&detail.fulfillment_version)
    {
        return Err(invalid("Refresh the bill before preparing its AP invoice."));
    }
    if !valid_date(&detail.invoice_date)
        || !valid_date(&detail.due_date)
        || detail.due_date < detail.invoice_date
    {
        return Err(invalid("The approved bill dates are invalid. Refresh the bill."));
    }
    Ok(serde_json::json!({
        "expectedVersion": detail.fulfillment_version,
        "date": detail.invoice_date,
        "dueDate": detail.due_date,
        "matchId": detail.bill.id,
        "matchVersion": detail.version,
    })
    .to_string())
}

pub(crate) fn bill_invoice_receipt_of(data: &Value, key: &str, order_id: &str) -> Result<BillInvoiceReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed supplier bill invoice receipt".into());
    let object = data.as_object().ok_or_else(bad)?;
    if object.len() != 2 {
        return Err(bad());
    }
    let rid = req_text(data, "id").ok_or_else(bad)?;
    if rid != order_id || !valid_match_id(&rid) {
        return Err(bad());
    }
    let invoice_id = req_text(data, "invoiceId").ok_or_else(bad)?;
    if invoice_id != format!("invoice-{key}") {
        return Err(SupplyError::Unavailable(
            "supplier bill invoice receipt id mismatch".into(),
        ));
    }
    Ok(BillInvoiceReceipt {
        id: rid,
        invoice_id,
    })
}

pub(crate) fn bill_handoff_of(
    raw: &Value,
) -> Option<(String, i64, String, String, Option<String>, i64, Option<String>)> {
    let fulfillment_id = req_text(raw, "fulfillment_id")?;
    let fulfillment_version = req_minor(raw, "fulfillment_version")?;
    let invoice_date = req_text(raw, "invoice_date")?;
    let due_date = req_text(raw, "due_date")?;
    let receipt_count = req_minor(raw, "receipt_count")?;
    if !valid_match_id(&fulfillment_id)
        || !(1..=MAX_SAFE).contains(&fulfillment_version)
        || !valid_date(&invoice_date)
        || !valid_date(&due_date)
        || due_date < invoice_date
        || !(0..=MAX_SAFE).contains(&receipt_count)
    {
        return None;
    }
    let invoice_id = match raw.get("invoice_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() && value.len() <= 200 => {
            Some(value.clone())
        }
        _ => return None,
    };
    let variance_account_id = match raw.get("variance_account_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if value.is_empty() => None,
        Some(Value::String(value)) if value.len() <= 200 => Some(value.clone()),
        _ => return None,
    };
    Some((
        fulfillment_id,
        fulfillment_version,
        invoice_date,
        due_date,
        invoice_id,
        receipt_count,
        variance_account_id,
    ))
}

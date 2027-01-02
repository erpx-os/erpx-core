use std::collections::BTreeSet;

use erpx_client::wire::escape;
use serde_json::Value;

use super::{
    MAX_SAFE_VERSION, SalesError, exact_keys, id_like, note_ok, num_req, opt_text, price_wire,
    qty_milli_text, text_req, valid_date,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doc {
    pub id: String,
    pub number: String,
    pub counterparty: String,
    pub total_minor: i64,
    pub currency: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocPage {
    pub items: Vec<Doc>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: String,
    pub product_id: String,
    pub tax_bps: i64,
    pub sku: String,
    pub description: String,
    pub quantity_milli: i64,
    pub fulfilled_milli: i64,
    pub price_minor: i64,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub ordinal: i64,
    pub item_type: String,
    pub unit: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detail {
    pub doc: Doc,
    pub party_id: String,
    pub warehouse_id: Option<String>,
    pub price_list_id: Option<String>,
    pub discount_reason: Option<String>,
    pub version: i64,
    pub order_date: String,
    pub due_date: String,
    pub note: String,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub discount_approval_required: bool,
    pub approved_by: Option<String>,
    pub discount_approved_by: Option<String>,
    pub discount_approved_at: Option<i64>,
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocLineIn {
    pub product_id: String,
    pub quantity_milli: i64,
    pub price_minor: i64,
    pub tax_bps: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocInput {
    pub kind: String,
    pub party_id: String,
    pub warehouse_id: Option<String>,
    pub order_date: String,
    pub due_date: String,
    pub note: String,
    pub price_list_id: Option<String>,
    pub discount_reason: Option<String>,
    pub lines: Vec<DocLineIn>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocReceipt {
    pub id: String,
    pub version: i64,
}

fn doc_of(row: &Value, kind: &str) -> Option<Doc> {
    if row.get("kind").and_then(Value::as_str) != Some(kind) {
        return None;
    }
    let subtotal = num_req(row, "subtotal_minor")?;
    let tax = num_req(row, "tax_minor")?;
    if subtotal < 0 || tax < 0 {
        return None;
    }
    let total = subtotal.checked_add(tax)?;
    if let Some(declared) = row.get("total_minor") {
        if declared.as_i64() != Some(total) {
            return None;
        }
    }
    text_req(row, &["party_id"])?;
    Some(Doc {
        id: text_req(row, &["id"])?,
        number: text_req(row, &["number"])?,
        counterparty: text_req(row, &["party_name"])?,
        total_minor: total,
        currency: text_req(row, &["currency"])?,
        state: text_req(row, &["state", "status"])?,
    })
}

fn line_of(row: &Value) -> Option<Line> {
    let quantity = num_req(row, "quantity_milli")?;
    let fulfilled = num_req(row, "fulfilled_milli")?;
    let price = num_req(row, "price_minor")?;
    let subtotal = num_req(row, "subtotal_minor")?;
    let tax = num_req(row, "tax_minor")?;
    let ordinal = num_req(row, "ordinal")?;
    let tax_bps = num_req(row, "tax_bps")?;
    if quantity <= 0
        || fulfilled < 0
        || fulfilled > quantity
        || price < 0
        || subtotal < 0
        || tax < 0
        || ordinal < 0
        || !(0..=10_000).contains(&tax_bps)
    {
        return None;
    }
    let item_type = text_req(row, &["item_type"])?;
    if item_type != "stock" && item_type != "service" {
        return None;
    }
    Some(Line {
        id: text_req(row, &["id"])?,
        product_id: text_req(row, &["product_id"])?,
        tax_bps,
        sku: row.get("sku").and_then(Value::as_str)?.to_owned(),
        description: row.get("description").and_then(Value::as_str)?.to_owned(),
        quantity_milli: quantity,
        fulfilled_milli: fulfilled,
        price_minor: price,
        subtotal_minor: subtotal,
        tax_minor: tax,
        ordinal,
        item_type,
        unit: row.get("unit").and_then(Value::as_str)?.to_owned(),
    })
}

pub(super) fn detail_of(
    data: &Value,
    kind: &str,
    id: &str,
    company: Option<&str>,
    branch: Option<&str>,
    department: Option<&str>,
) -> Result<Option<Detail>, SalesError> {
    let bad = || SalesError::Unavailable("malformed sales document detail".into());
    let row = data
        .get("order")
        .filter(|value| value.is_object())
        .ok_or_else(bad)?;
    let found = text_req(row, &["kind"]).ok_or_else(bad)?;
    if found != kind {
        return Ok(None);
    }
    let rows = data
        .get("lines")
        .and_then(Value::as_array)
        .filter(|rows| !rows.is_empty())
        .ok_or_else(bad)?;
    let doc = doc_of(row, kind).ok_or_else(bad)?;
    if doc.id != id {
        return Err(SalesError::Unavailable("sales document id mismatch".into()));
    }
    let scope_text = |key: &str| -> Result<Option<String>, SalesError> {
        match row.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.clone())),
            _ => Err(bad()),
        }
    };
    if let Some(want) = company {
        if scope_text("company_id")?.as_deref() != Some(want) {
            return Err(SalesError::Unavailable(
                "sales document company mismatch".into(),
            ));
        }
    }
    if let Some(want) = branch {
        if scope_text("branch_id")?.as_deref() != Some(want) {
            return Err(SalesError::Unavailable(
                "sales document branch mismatch".into(),
            ));
        }
    }
    if let Some(want) = department {
        if scope_text("department_id")?.as_deref() != Some(want) {
            return Err(SalesError::Unavailable(
                "sales document department mismatch".into(),
            ));
        }
    }
    let version = num_req(row, "version")
        .filter(|value| (1..=MAX_SAFE_VERSION).contains(value))
        .ok_or_else(bad)?;
    let party_id = text_req(row, &["party_id"]).ok_or_else(bad)?;
    let opt_field = |key: &str| -> Result<Option<String>, SalesError> {
        match row.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.clone())),
            _ => Err(bad()),
        }
    };
    let warehouse_id = opt_field("warehouse_id")?;
    let price_list_id = opt_field("price_list_id")?;
    let discount_reason = opt_field("discount_reason")?;
    let mut lines = Vec::with_capacity(rows.len());
    for item in rows {
        lines.push(line_of(item).ok_or_else(bad)?);
    }
    lines.sort_by_key(|line| line.ordinal);
    let mut seen: Vec<&str> = Vec::with_capacity(lines.len());
    let mut ordinals: BTreeSet<i64> = BTreeSet::new();
    let mut products: BTreeSet<&str> = BTreeSet::new();
    let mut subtotal: i64 = 0;
    let mut tax: i64 = 0;
    for line in &lines {
        if seen.contains(&line.id.as_str())
            || !ordinals.insert(line.ordinal)
            || !products.insert(line.product_id.as_str())
        {
            return Err(bad());
        }
        seen.push(&line.id);
        subtotal = subtotal.checked_add(line.subtotal_minor).ok_or_else(bad)?;
        tax = tax.checked_add(line.tax_minor).ok_or_else(bad)?;
    }
    let order_subtotal = num_req(row, "subtotal_minor").ok_or_else(bad)?;
    let order_tax = num_req(row, "tax_minor").ok_or_else(bad)?;
    if subtotal != order_subtotal || tax != order_tax {
        return Err(bad());
    }
    let stamp_text = |key: &str| -> Result<Option<String>, SalesError> {
        match row.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) if !text.is_empty() => Ok(Some(text.clone())),
            _ => Err(bad()),
        }
    };
    let approved_by = stamp_text("approved_by")?;
    let discount_approved_by = stamp_text("discount_approved_by")?;
    let discount_approved_at = match row.get("discount_approved_at") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_i64()
                .filter(|held| (0..=MAX_SAFE_VERSION).contains(held))
                .ok_or_else(bad)?,
        ),
    };
    Ok(Some(Detail {
        doc,
        party_id,
        warehouse_id,
        price_list_id,
        discount_reason,
        version,
        order_date: opt_text(row, "order_date").ok_or_else(bad)?,
        due_date: opt_text(row, "due_date").ok_or_else(bad)?,
        note: opt_text(row, "note").ok_or_else(bad)?,
        subtotal_minor: order_subtotal,
        tax_minor: order_tax,
        discount_approval_required: match row
            .get("discount_approval_required")
            .and_then(Value::as_i64)
        {
            Some(0) => false,
            Some(1) => true,
            _ => return Err(bad()),
        },
        approved_by,
        discount_approved_by,
        discount_approved_at,
        lines,
    }))
}

fn doc_id_text(value: &str, message: &str) -> Result<String, SalesError> {
    let value = value.trim();
    if !id_like(value) {
        return Err(SalesError::Invalid(message.into()));
    }
    Ok(value.to_owned())
}

pub(super) fn doc_body(input: &DocInput, expected: Option<i64>) -> Result<Value, SalesError> {
    let kind = input.kind.trim();
    if !matches!(kind, "quote" | "sales") {
        return Err(SalesError::Invalid(
            "Choose a quotation or a sales order.".into(),
        ));
    }
    let party_id = doc_id_text(&input.party_id, "Choose a customer for this document.")?;
    let warehouse_id = match &input.warehouse_id {
        Some(value) if !value.trim().is_empty() => Some(doc_id_text(
            value,
            "Choose a valid warehouse for this document.",
        )?),
        _ => None,
    };
    let order_date = input.order_date.trim();
    let due_date = input.due_date.trim();
    if !valid_date(order_date) || !valid_date(due_date) {
        return Err(SalesError::Invalid(
            "Use order and due dates (YYYY-MM-DD).".into(),
        ));
    }
    if due_date < order_date {
        return Err(SalesError::Invalid(
            "The due date must be on or after the order date.".into(),
        ));
    }
    let note = input.note.trim();
    if !note_ok(note, 2000) {
        return Err(SalesError::Invalid(
            "Keep the note to 2,000 characters.".into(),
        ));
    }
    let price_list_id = match &input.price_list_id {
        Some(value) if !value.trim().is_empty() => Some(doc_id_text(
            value,
            "Choose a valid price list for this document.",
        )?),
        _ => None,
    };
    let discount_reason = match &input.discount_reason {
        Some(value) if !value.trim().is_empty() => {
            let value = value.trim();
            if !note_ok(value, 1000) {
                return Err(SalesError::Invalid(
                    "Keep the discount reason to 1,000 characters.".into(),
                ));
            }
            Some(value.to_owned())
        }
        _ => None,
    };
    if input.lines.is_empty() || input.lines.len() > 20 {
        return Err(SalesError::Invalid(
            "Add 1 to 20 product lines to this document.".into(),
        ));
    }
    let mut seen: Vec<String> = Vec::with_capacity(input.lines.len());
    let mut lines = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        let product_id = doc_id_text(&line.product_id, "Every line needs a product.")?;
        if seen.iter().any(|held| held == &product_id) {
            return Err(SalesError::Invalid(
                "Each product may appear once on a document.".into(),
            ));
        }
        seen.push(product_id.clone());
        if line.quantity_milli <= 0 {
            return Err(SalesError::Invalid(
                "Every line quantity must be above zero.".into(),
            ));
        }
        if line.price_minor < 0 {
            return Err(SalesError::Invalid(
                "Line prices cannot be negative.".into(),
            ));
        }
        if !(0..=10_000).contains(&line.tax_bps) {
            return Err(SalesError::Invalid(
                "Use a tax rate from 0 to 10000 basis points.".into(),
            ));
        }
        lines.push(serde_json::json!({
            "productId": product_id,
            "quantity": qty_milli_text(line.quantity_milli),
            "price": price_wire(line.price_minor),
            "taxBps": line.tax_bps,
        }));
    }
    let mut body = serde_json::Map::new();
    body.insert("kind".into(), Value::String(kind.to_owned()));
    body.insert("partyId".into(), Value::String(party_id));
    if let Some(value) = warehouse_id {
        body.insert("warehouseId".into(), Value::String(value));
    }
    body.insert("orderDate".into(), Value::String(order_date.to_owned()));
    body.insert("dueDate".into(), Value::String(due_date.to_owned()));
    body.insert("note".into(), Value::String(note.to_owned()));
    if let Some(value) = price_list_id {
        body.insert("priceListId".into(), Value::String(value));
    }
    if let Some(value) = discount_reason {
        body.insert("discountReason".into(), Value::String(value));
    }
    body.insert("lines".into(), Value::Array(lines));
    if let Some(value) = expected {
        if !(1..=MAX_SAFE_VERSION).contains(&value) {
            return Err(SalesError::Invalid("expected version is required".into()));
        }
        body.insert("expectedVersion".into(), serde_json::json!(value));
    }
    Ok(Value::Object(body))
}

pub(super) fn doc_receipt_of(
    data: &Value,
    id: &str,
    version: i64,
) -> Result<DocReceipt, SalesError> {
    let bad = || SalesError::Unavailable("malformed document receipt".into());
    if !exact_keys(data, &["id", "version"]) {
        return Err(bad());
    }
    let rid = text_req(data, &["id"]).ok_or_else(bad)?;
    if rid != id {
        return Err(SalesError::Unavailable(
            "document receipt id mismatch".into(),
        ));
    }
    let held = num_req(data, "version").ok_or_else(bad)?;
    if held != version {
        return Err(SalesError::Unavailable(
            "document receipt version mismatch".into(),
        ));
    }
    Ok(DocReceipt {
        id: rid,
        version: held,
    })
}

pub(super) fn kind_suffix(kind: &str, cursor: Option<&str>) -> Result<String, SalesError> {
    if !matches!(kind, "quote" | "sales") {
        return Err(SalesError::Invalid("invalid sales document kind".into()));
    }
    let mut suffix = format!("/sales/documents?kind={}", escape(kind));
    if let Some(cursor) = cursor.filter(|value| !value.is_empty()) {
        suffix.push_str(&format!("&cursor={}", escape(cursor)));
    }
    Ok(suffix)
}

pub(super) fn filtered_suffix(
    kind: &str,
    cursor: Option<&str>,
    search: &str,
    status: Option<&str>,
) -> Result<String, SalesError> {
    if !matches!(kind, "quote" | "sales") {
        return Err(SalesError::Invalid("invalid sales document kind".into()));
    }
    let search = search.trim();
    if search.chars().count() > 200 || search.chars().any(char::is_control) {
        return Err(SalesError::Invalid(
            "Search must be 200 characters or fewer without control characters.".into(),
        ));
    }
    let status = status.map(str::trim).filter(|value| !value.is_empty());
    if let Some(value) = status {
        if !matches!(
            value,
            "draft"
                | "submitted"
                | "confirmed"
                | "partially_fulfilled"
                | "fulfilled"
                | "converted"
                | "cancelled"
        ) {
            return Err(SalesError::Invalid(
                "Choose an available sales document status.".into(),
            ));
        }
    }
    if let Some(value) = cursor {
        if value.len() > 4_096 {
            return Err(SalesError::Invalid(
                "Restart this sales document search to load results.".into(),
            ));
        }
    }
    let mut suffix = format!("/sales/documents?kind={}", escape(kind));
    if !search.is_empty() {
        suffix.push_str(&format!("&q={}", escape(search)));
    }
    if let Some(value) = status {
        suffix.push_str(&format!("&status={}", escape(value)));
    }
    if let Some(value) = cursor.filter(|value| !value.is_empty()) {
        suffix.push_str(&format!("&cursor={}", escape(value)));
    }
    Ok(suffix)
}

pub(super) fn page_of(data: &Value, kind: &str) -> Result<DocPage, SalesError> {
    let rows = data.get("items").and_then(Value::as_array).ok_or_else(|| {
        SalesError::Unavailable("missing items in sales documents response".into())
    })?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(
            doc_of(row, kind)
                .ok_or_else(|| SalesError::Unavailable("malformed sales document row".into()))?,
        );
    }
    Ok(DocPage {
        items,
        next_cursor: cursor_of(data)?,
    })
}

fn cursor_of(data: &Value) -> Result<Option<String>, SalesError> {
    for key in ["nextCursor", "next_cursor"] {
        if let Some(value) = data.get(key) {
            return match value {
                Value::Null => Ok(None),
                Value::String(text) => Ok(Some(text.clone())),
                _ => Err(SalesError::Unavailable(
                    "malformed nextCursor in sales documents response".into(),
                )),
            };
        }
    }
    Err(SalesError::Unavailable(
        "missing nextCursor in sales documents response".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doc_rejects_negative_money() {
        let row = |subtotal: i64, tax: i64| {
            serde_json::json!({
                "kind": "sales", "id": "o1", "number": "ORD-1", "party_id": "p1",
                "party_name": "Party A", "state": "draft", "currency": "THB",
                "subtotal_minor": subtotal, "tax_minor": tax,
            })
        };
        assert_eq!(
            doc_of(&row(0, 0), "sales").expect("zero doc").total_minor,
            0
        );
        assert_eq!(
            doc_of(&row(4000, 1000), "sales")
                .expect("positive doc")
                .total_minor,
            5000
        );
        assert_eq!(doc_of(&row(-1, 0), "sales"), None);
        assert_eq!(doc_of(&row(0, -1), "sales"), None);
        assert_eq!(doc_of(&row(-100, -100), "sales"), None);
    }

    #[test]
    fn detail_rejects_duplicate_ordinal_and_product() {
        let data = |ordinal2: i64, product2: &str| {
            serde_json::json!({
                "order": {
                    "id": "o1", "kind": "sales", "number": "ORD-1", "party_id": "p1",
                    "party_name": "Party A", "state": "confirmed", "currency": "THB",
                    "order_date": "2026-01-01", "due_date": "2026-01-15", "note": "",
                    "version": 3, "subtotal_minor": 3000, "tax_minor": 300,
                    "discount_approval_required": 0,
                },
                "lines": [
                    {
                        "id": "l1", "product_id": "prod1", "sku": "S1", "description": "One",
                        "quantity_milli": 1000, "fulfilled_milli": 0, "price_minor": 1000,
                        "subtotal_minor": 1000, "tax_minor": 100, "ordinal": 0,
                        "item_type": "stock", "unit": "pcs", "tax_bps": 1000,
                    },
                    {
                        "id": "l2", "product_id": product2, "sku": "S2", "description": "Two",
                        "quantity_milli": 1000, "fulfilled_milli": 0, "price_minor": 2000,
                        "subtotal_minor": 2000, "tax_minor": 200, "ordinal": ordinal2,
                        "item_type": "stock", "unit": "pcs", "tax_bps": 1000,
                    },
                ],
            })
        };
        let held = detail_of(&data(1, "prod2"), "sales", "o1", None, None, None)
            .expect("valid detail")
            .expect("some detail");
        assert_eq!(held.lines.len(), 2);
        for bad_data in [data(0, "prod2"), data(1, "prod1")] {
            let err = detail_of(&bad_data, "sales", "o1", None, None, None)
                .expect_err("duplicate must fail");
            assert!(
                matches!(err, SalesError::Unavailable(_)),
                "expected unavailable, got {err:?}"
            );
        }
    }

    #[test]
    fn detail_scope_binds_company_branch_and_department() {
        let data = |company: Value, branch: Value, department: Value| {
            serde_json::json!({
                "order": {
                    "id": "q1", "kind": "quote", "company_id": company,
                    "branch_id": branch, "department_id": department,
                    "number": "QT-1", "party_id": "p1", "party_name": "Party A",
                    "state": "draft", "currency": "THB",
                    "order_date": "2026-01-01", "due_date": "2026-01-15", "note": "",
                    "version": 2, "subtotal_minor": 1000, "tax_minor": 100,
                    "discount_approval_required": 0,
                },
                "lines": [{
                    "id": "l1", "product_id": "prod1", "sku": "S1", "description": "One",
                    "quantity_milli": 1000, "fulfilled_milli": 0, "price_minor": 1000,
                    "subtotal_minor": 1000, "tax_minor": 100, "ordinal": 0,
                    "item_type": "stock", "unit": "pcs", "tax_bps": 1000,
                }],
            })
        };
        let held = detail_of(
            &data(
                Value::String("co1".into()),
                Value::String("bkk".into()),
                Value::Null,
            ),
            "quote",
            "q1",
            Some("co1"),
            Some("bkk"),
            None,
        )
        .expect("matching scope")
        .expect("some detail");
        assert_eq!(held.doc.id, "q1");
        for (held_data, company, branch, department) in [
            (
                data(
                    Value::String("co2".into()),
                    Value::String("bkk".into()),
                    Value::Null,
                ),
                Some("co1"),
                Some("bkk"),
                None,
            ),
            (
                data(
                    Value::String("co1".into()),
                    Value::String("chiangmai".into()),
                    Value::Null,
                ),
                Some("co1"),
                Some("bkk"),
                None,
            ),
            (
                data(
                    Value::String("co1".into()),
                    Value::String("bkk".into()),
                    Value::String("ops".into()),
                ),
                Some("co1"),
                Some("bkk"),
                Some("sales"),
            ),
            (
                data(Value::Null, Value::String("bkk".into()), Value::Null),
                Some("co1"),
                Some("bkk"),
                None,
            ),
            (
                data(Value::String("co1".into()), Value::Null, Value::Null),
                Some("co1"),
                Some("bkk"),
                None,
            ),
            (
                data(
                    Value::String("co1".into()),
                    Value::String("bkk".into()),
                    Value::Null,
                ),
                Some("co1"),
                Some("bkk"),
                Some("sales"),
            ),
            (
                data(
                    serde_json::json!(7),
                    Value::String("bkk".into()),
                    Value::Null,
                ),
                Some("co1"),
                Some("bkk"),
                None,
            ),
        ] {
            let err = detail_of(&held_data, "quote", "q1", company, branch, department)
                .expect_err("scope mismatch must fail");
            assert!(
                matches!(err, SalesError::Unavailable(_)),
                "expected unavailable, got {err:?}"
            );
        }
        assert_eq!(
            detail_of(
                &data(
                    Value::String("co2".into()),
                    Value::String("bkk".into()),
                    Value::Null,
                ),
                "quote",
                "q1",
                Some("co1"),
                Some("bkk"),
                None,
            ),
            Err(SalesError::Unavailable(
                "sales document company mismatch".into()
            ))
        );
    }
}

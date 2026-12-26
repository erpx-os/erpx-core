//! Pure domain kind registry for native Commerce owner writes.
//!
//! Closed owner-owned kinds for the retired Commerce TS write literals. No IO,
//! no SQL and no fallback: the application executor and owner Postgres adapter
//! own the actual write.
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;

pub const OWNER_WRITE_OPERATION: &str = "commerce.owner-write.v1";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReceiptEnvelope {
    pub operation: String,
    pub record_id: String,
    pub request_hash: String,
    pub result: Value,
    pub authority: Value,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OwnerWrite {
    pub kind: &'static str,
    pub values: Vec<Value>,
    pub record_type: &'static str,
    pub record_id: String,
    pub receipt: Option<ReceiptEnvelope>,
}

/// Closed owner kind -> (SQL discriminator, arity, record type).
pub fn kind_spec(kind: &str) -> Option<(&'static str, usize, &'static str)> {
    Some(match kind {
        "settings.initialize" => ("settings_initialize", 12, "commerce_settings"),
        "billing-test.document" => ("billing_test_document", 8, "billing_test_finance_documents"),
        "billing-test.entry" => ("billing_test_entry", 6, "billing_test_finance_entries"),
        "billing-test.line" => ("billing_test_line", 8, "billing_test_finance_lines"),
        "billing-test.document-status" => (
            "billing_test_document_status",
            3,
            "billing_test_finance_documents",
        ),
        "supplier.fulfillment-version" => ("fulfillment_version", 1, "commerce_fulfillments"),
        "supplier.order-version" => ("order_version", 2, "commerce_orders"),
        "goods-carrying" => ("goods_carrying", 20, "commerce_invoice_goods_carrying"),
        "product.create" => ("product_create", 10, "commerce_products"),
        "product.update" => ("product_update", 9, "commerce_products"),
        "order.version-bump" => ("order_version_bump", 2, "commerce_orders"),
        "order.posted-revision" => ("order_posted_revision", 3, "commerce_orders"),
        "return.create" => ("return_create", 16, "commerce_orders"),
        "return.line" => ("return_line", 13, "commerce_orders"),
        "return.lot-allocation" => ("return_lot_allocation", 9, "commerce_orders"),
        "fulfillment.version-guarded" => ("fulfillment_version_guarded", 2, "commerce_orders"),
        "return.reject" => ("return_reject", 4, "commerce_orders"),
        "return.stock-move" => ("return_stock_move", 8, "commerce_orders"),
        "return.approve" => ("return_approve", 7, "commerce_orders"),
        "return.post" => ("return_post", 8, "commerce_orders"),
        "order.update-parties" => ("order_update_parties", 14, "commerce_orders"),
        "order.lines-delete" => ("order_lines_delete", 1, "commerce_orders"),
        "order.create" => ("order_create", 24, "commerce_orders"),
        "order.lines-create" => ("order_lines_create", 13, "commerce_orders"),
        "order.transition" => ("order_transition", 10, "commerce_orders"),
        "order.convert" => ("order_convert", 6, "commerce_orders"),
        "order.lines-convert" => ("order_lines_convert", 3, "commerce_orders"),
        "fulfillment.invoice-link" => ("fulfillment_invoice_link", 2, "commerce_orders"),
        "mfg-existing-posting-confirmation" => {
            ("mfg_existing_posting_confirmation", 10, "commerce_settings")
        }
        "supplier.fulfillment-links" => ("supplier_fulfillment_links", 2, "commerce_fulfillments"),
        "command.receipt" => ("command_receipt", 8, "command_receipt"),
        _ => return None,
    })
}

pub fn company_positions(kind: &str) -> &'static [usize] {
    match kind {
        "settings_initialize" | "mfg_existing_posting_confirmation" => &[0],
        "order_posted_revision" => &[2],
        "billing_test_document" => &[3],
        "goods_carrying" | "product_create" | "return_create" => &[1],
        "order_create" => &[1, 6],
        _ => &[],
    }
}

fn bounded_result(value: &Value, authority: bool) -> bool {
    value.to_string().chars().count() <= if authority { 16 * 1024 } else { 64 * 1024 }
}

fn receipt_envelope(
    raw: &Value,
    record_id: &str,
) -> Result<Option<ReceiptEnvelope>, BusinessError> {
    let present = |field: &str| !matches!(raw.get(field), None | Some(Value::Null));
    let fields = ["operation", "requestHash", "result", "authority"];
    if fields.iter().all(|field| !present(field)) {
        return Ok(None);
    }
    if fields.iter().any(|field| !present(field)) {
        return Err(invalid());
    }
    let operation = raw
        .get("operation")
        .and_then(Value::as_str)
        .filter(|value| {
            !value.is_empty()
                && value.chars().count() <= 180
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        })
        .ok_or_else(invalid)?
        .to_owned();
    if record_id.bytes().any(|byte| byte.is_ascii_control()) {
        return Err(invalid());
    }
    let record_id = record_id.to_owned();
    let request_hash = raw
        .get("requestHash")
        .and_then(Value::as_str)
        .filter(|value| {
            value.chars().count() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
        .ok_or_else(invalid)?
        .to_owned();
    let result = raw.get("result").cloned().ok_or_else(invalid)?;
    if !bounded_result(&result, false) {
        return Err(invalid());
    }
    let authority = raw.get("authority").cloned().ok_or_else(invalid)?;
    if !authority.is_object() || !bounded_result(&authority, true) {
        return Err(invalid());
    }
    Ok(Some(ReceiptEnvelope {
        operation,
        record_id,
        request_hash,
        result,
        authority,
    }))
}

pub fn parse_owner_write(raw: &Value) -> Result<OwnerWrite, BusinessError> {
    let kind = raw
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    let (key, arity, record_type) = kind_spec(kind).ok_or_else(invalid)?;
    let values = match raw.get("values") {
        Some(Value::Array(items)) => items.clone(),
        _ => return Err(invalid()),
    };
    if values.len() != arity
        || values
            .iter()
            .any(|v| matches!(v, Value::Object(_) | Value::Array(_)))
    {
        return Err(invalid());
    }
    let record_id = match raw.get("recordId") {
        Some(Value::String(value)) if !value.is_empty() && value.chars().count() <= 200 => {
            value.clone()
        }
        _ => return Err(invalid()),
    };
    let receipt = receipt_envelope(raw, &record_id)?;
    if kind == "command.receipt" && receipt.is_none() {
        return Err(invalid());
    }
    Ok(OwnerWrite {
        kind: key,
        values,
        record_type,
        record_id,
        receipt,
    })
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "COMMERCE_OWNER_WRITE_INVALID",
        "Review the Commerce owner write.",
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn closed_registry_and_arity() {
        assert!(kind_spec("settings.initialize").is_some());
        assert!(kind_spec("bogus").is_none());
        let good = json!({"kind":"supplier.order-version","recordId":"o","values":[1,"o"]});
        assert!(parse_owner_write(&good).is_ok());
        assert!(parse_owner_write(
            &json!({"kind":"supplier.order-version","recordId":"o","values":[1]})
        )
        .is_err());
        let posted = json!({"kind":"order.posted-revision","recordId":"j","values":[1,"j","c"]});
        assert!(parse_owner_write(&posted).is_ok());
        for field in ["operation", "requestHash", "result", "authority"] {
            let mut forged = good.clone();
            forged[field] = json!("forged");
            assert!(parse_owner_write(&forged).is_err(), "{field}");
        }
        assert!(parse_owner_write(
            &json!({"kind":"command.receipt","recordId":"c","values":[1,2,3,4,5,6,7,8]})
        )
        .is_err());
        let hash = "a".repeat(64);
        let receipt = json!({
            "kind":"command.receipt",
            "recordId":"c",
            "values":["commerce.products.create","c","unused","{}","{}","1","user-1","key-1"],
            "operation":"commerce.products.create",
            "requestHash":hash,
            "result":{"id":"c","status":"active","version":1},
            "authority":{"companyId":"acme"}
        });
        let parsed = parse_owner_write(&receipt).unwrap();
        assert_eq!(parsed.kind, "command_receipt");
        assert_eq!(
            parsed.receipt.as_ref().unwrap().operation,
            "commerce.products.create"
        );
        assert_eq!(parsed.receipt.as_ref().unwrap().request_hash, hash);
        let mut combined = good.clone();
        combined["operation"] = json!("commerce.orders.transition");
        combined["requestHash"] = json!(hash);
        combined["result"] = json!({"id":"o","status":"approved","version":2});
        combined["authority"] = json!({"companyId":"acme"});
        assert!(parse_owner_write(&combined).is_ok());
        for (field, value) in [
            ("operation", json!("bad operation")),
            ("requestHash", json!("xyz")),
            ("result", json!("x".repeat(64 * 1024 + 1))),
            ("authority", json!({"x":"y".repeat(16 * 1024 + 1)})),
            ("authority", json!(["array"])),
        ] {
            let mut bad = receipt.clone();
            bad[field] = value;
            assert!(parse_owner_write(&bad).is_err(), "{field}");
        }
        assert_eq!(company_positions("order_create"), &[1, 6]);
        assert_eq!(company_positions("order_posted_revision"), &[2]);
        assert!(company_positions("product_update").is_empty());
        assert!(parse_owner_write(
            &json!({"kind":"order.posted-revision","recordId":"j","values":[1,"j"]})
        )
        .is_err());
    }
}

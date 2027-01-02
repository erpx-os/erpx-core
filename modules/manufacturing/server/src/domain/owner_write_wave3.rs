//! Pure domain kind registry for the remaining native Manufacturing writes.
//!
//! Closed, owner-owned kinds for every TypeScript write literal retired in wave
//! 3. No IO, no SQL and no fallback: the application executor and owner Postgres
//! adapter own the actual write. The caller supplies only positional data
//! values; the statement text is selected here and in the adapter, never from
//! the request.
use erpx_platform_runtime_server::public::http_support::serde_json::Value;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub const OWNER_WRITE_OPERATION: &str = "manufacturing.owner-write.v1";

/// Ledger-only kind: the command's business writes already executed as their
/// own native kinds; this writes the caller's workflow-compatible receipt.
pub const CALLER_RECEIPT_KIND: &str = "manufacturing.command-receipt";

/// (SQL discriminator, exact arity, ledger record type).
pub fn kind_spec(kind: &str) -> Option<(&'static str, usize, &'static str)> {
    Some(match kind {
        "production.posting" => ("posting", 12, "manufacturing_order_postings"),
        "production.cost-movement" => ("cost_movement", 11, "manufacturing_cost_movements"),
        "order.create" => ("order_create", 11, "manufacturing_orders"),
        "order.release-event" => ("order_release_event", 5, "manufacturing_order_events"),
        "order.reservation" => (
            "order_reservation",
            8,
            "manufacturing_material_reservations",
        ),
        "order.output-report" => ("order_output_report", 5, "manufacturing_orders"),
        "order.operation-event" => ("order_operation_event", 9, "manufacturing_operation_events"),
        "order.transition" => ("order_transition", 3, "manufacturing_orders"),
        "order.event" => ("order_event", 9, "manufacturing_order_events"),
        _ => return None,
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OwnerWrite {
    pub kind: &'static str,
    pub values: Vec<Value>,
    pub record_type: &'static str,
    pub record_id: String,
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
            .any(|value| matches!(value, Value::Object(_) | Value::Array(_)))
    {
        return Err(invalid());
    }
    let record_id = match raw.get("recordId") {
        Some(Value::String(value)) if !value.is_empty() && value.chars().count() <= 200 => {
            value.clone()
        }
        _ => return Err(invalid()),
    };
    Ok(OwnerWrite {
        kind: key,
        values,
        record_type,
        record_id,
    })
}

/// Caller receipt envelope carried by [`CALLER_RECEIPT_KIND`]. The HTTP key is
/// the command id; these values preserve the exact replay identity.
#[derive(Clone, Debug)]
pub struct CallerReceipt {
    pub operation: String,
    pub record_id: String,
    pub request_hash: String,
    pub result: Value,
    pub authority: Value,
    pub assignment_id: String,
}

pub fn parse_caller_receipt(raw: &Value) -> Result<CallerReceipt, BusinessError> {
    let values = match raw.get("values") {
        Some(Value::Array(items)) if items.len() == 6 => items,
        _ => return Err(invalid()),
    };
    let text = |index: usize, max: usize| -> Result<String, BusinessError> {
        values
            .get(index)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty() && value.chars().count() <= max)
            .map(str::to_owned)
            .ok_or_else(invalid)
    };
    let operation = text(0, 180)?;
    if !operation
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
    {
        return Err(invalid());
    }
    let record_id = text(1, 200)?;
    if record_id.contains('\0') || record_id.bytes().any(|byte| byte.is_ascii_control()) {
        return Err(invalid());
    }
    let request_hash = text(2, 64)?;
    if request_hash.chars().count() != 64
        || !request_hash.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(invalid());
    }
    let result: Value = serde_json::from_str(&text(3, 64 * 1024)?).map_err(|_| invalid())?;
    let authority: Value = serde_json::from_str(&text(4, 16 * 1024)?).map_err(|_| invalid())?;
    if !authority.is_object() {
        return Err(invalid());
    }
    let assignment_id = text(5, 200)?;
    Ok(CallerReceipt {
        operation,
        record_id,
        request_hash,
        result,
        authority,
        assignment_id,
    })
}

pub fn company(raw: &Value) -> Result<String, BusinessError> {
    match raw.get("companyId") {
        Some(Value::String(value)) if !value.is_empty() && value.chars().count() <= 200 => {
            Ok(value.clone())
        }
        _ => Err(invalid()),
    }
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "MANUFACTURING_OWNER_WRITE_INVALID",
        "Review the Manufacturing owner write.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MANUFACTURING_OWNER_WRITE_UNAVAILABLE",
        "The native Manufacturing service is unavailable.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serde_json::json;

    #[test]
    fn closed_registry_and_exact_arities() {
        let cases = [
            ("production.posting", 12),
            ("production.cost-movement", 11),
            ("order.create", 11),
            ("order.release-event", 5),
            ("order.reservation", 8),
            ("order.output-report", 5),
            ("order.operation-event", 9),
            ("order.transition", 3),
            ("order.event", 9),
        ];
        for (kind, arity) in cases {
            let (_, spec_arity, _) =
                kind_spec(kind).unwrap_or_else(|| panic!("kind {kind} missing"));
            assert_eq!(spec_arity, arity, "arity mismatch for {kind}");
        }
        assert!(kind_spec("not_an_owner_write").is_none());
    }

    #[test]
    fn parse_requires_known_kind_and_exact_values() {
        let raw = json!({"kind":"order.transition","companyId":"c","recordId":"o","values":["planned",1,"o"]});
        let write = parse_owner_write(&raw).unwrap();
        assert_eq!(write.kind, "order_transition");
        assert_eq!(write.values.len(), 3);
        let short =
            json!({"kind":"order.transition","companyId":"c","recordId":"o","values":["planned"]});
        assert!(parse_owner_write(&short).is_err());
        assert!(company(&raw).is_ok());
    }

    #[test]
    fn identifier_bounds_count_unicode_scalars() {
        let thai_record = "ก".repeat(200);
        let raw = json!({"kind":"order.transition","companyId":"c","recordId":thai_record,"values":["planned",1,"o"]});
        assert!(parse_owner_write(&raw).is_ok());
        let over_record = "ก".repeat(201);
        let raw = json!({"kind":"order.transition","companyId":"c","recordId":over_record,"values":["planned",1,"o"]});
        assert!(parse_owner_write(&raw).is_err());
        let thai_company = json!({"companyId": "😀".repeat(200)});
        assert!(company(&thai_company).is_ok());
        let over_company = json!({"companyId": "😀".repeat(201)});
        assert!(company(&over_company).is_err());
    }
}

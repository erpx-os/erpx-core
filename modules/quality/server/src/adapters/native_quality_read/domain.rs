//! Pure bounds and failure mapping for the committed Quality read.
//!
//! No I/O and no SQL live here. The wire envelope is the same closed
//! `{kind, values}` shape the retired read-plan route accepted, but only the
//! committed kinds are admitted and the owner executes the statement.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

/// Maximum positional values accepted for one owner read.
pub const MAX_VALUES: usize = 64;
/// Maximum read kind length accepted for one owner read.
pub const MAX_KIND_LEN: usize = 120;
/// Maximum workspace slug accepted by the registered Holding route.
pub const MAX_SLUG_LEN: usize = 128;
/// Maximum Host header length accepted by the registered Holding route.
pub const MAX_HOST_LEN: usize = 512;

/// One admitted committed owner read.
#[derive(Clone, Debug, PartialEq)]
pub struct QualityReadQuery {
    pub kind: String,
    pub values: Vec<Value>,
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "QUALITY_NATIVE_READ_INVALID",
        "Use one bounded native Quality read.",
    )
}

pub fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

pub fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "QUALITY_NATIVE_READ_FORBIDDEN",
        "Use an authorized Quality assignment.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "QUALITY_NATIVE_READ_UNAVAILABLE",
        "The native Quality read service is unavailable.",
    )
}

/// `to_jsonb` bypasses the retired TypeScript adapter's INT8/NUMERIC parsers,
/// which reject a value that JavaScript cannot represent exactly. The owner
/// applies the same boundary before a JSON number can be rounded downstream.
pub fn numeric_overflow() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "DATABASE_NUMBER_OUT_OF_RANGE",
        "The request could not be completed.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "QUALITY_NATIVE_READ_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

pub fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= MAX_SLUG_LEN
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

pub fn valid_host(host: &str) -> bool {
    !host.is_empty() && host.chars().count() <= MAX_HOST_LEN && !host.chars().any(char::is_control)
}

/// Parse the bounded wire envelope. The kind and the bind count are checked
/// against the owner data registry before any I/O; an unknown kind or a wrong
/// bind count fails closed and never falls back to a different statement.
pub fn parse_query(value: &Value) -> Result<QualityReadQuery, BusinessError> {
    let object = value.as_object().ok_or_else(invalid)?;
    if object.len() != 2 {
        return Err(invalid());
    }
    let kind = object
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    if kind.is_empty() || kind.chars().count() > MAX_KIND_LEN {
        return Err(invalid());
    }
    let values = object
        .get("values")
        .and_then(Value::as_array)
        .ok_or_else(invalid)?;
    if values.is_empty() || values.len() > MAX_VALUES {
        return Err(invalid());
    }
    let statement =
        crate::adapters::native_quality_read_sql::data_statement(kind).ok_or_else(invalid)?;
    if values.len() != statement.bind_count {
        return Err(invalid());
    }
    if values.iter().any(|value| !scalar(value)) {
        return Err(invalid());
    }
    if !company_value(values) {
        return Err(invalid());
    }
    Ok(QualityReadQuery {
        kind: kind.to_owned(),
        values: values.clone(),
    })
}

fn company_value(values: &[Value]) -> bool {
    values.get(1).and_then(Value::as_str).is_some_and(|value| {
        !value.is_empty()
            && value.chars().count() <= 200
            && value.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
            })
    })
}

/// Only the scalar bind set the retired adapter accepted may cross the wire.
/// A nested value has no owner bind form and fails closed before any I/O.
fn scalar(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(_) | Value::String(_) => true,
        Value::Number(number) => number
            .as_f64()
            .is_some_and(|value| value.is_finite() && value.abs() <= 9_007_199_254_740_991.0),
        Value::Array(_) | Value::Object(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_quality_read_sql::{
        RD_ATTACHMENT_DESCRIPTOR, RD_CUSTOMER_RETURN_ACTIVE_SPEC,
        RD_CUSTOMER_RETURN_HOLD_INSERT, RD_CUSTOMER_RETURN_HOLD_NOTIFICATION,
        RD_CUSTOMER_RETURN_HOLD_SPEC_GUARD, RD_HOLD_EXISTS, RD_RECORD_SOURCE_RELEVANT_STAFF,
        RD_RECORD_SOURCE_RELEVANT_INBOX,
    };
    use serde_json::json;

    #[test]
    fn committed_kinds_are_admitted_with_their_exact_bind_count() {
        let query =
            parse_query(&json!({"kind": RD_HOLD_EXISTS, "values": ["hold-1", "company"]})).unwrap();
        assert_eq!(query.kind, RD_HOLD_EXISTS);
        assert_eq!(query.values, vec![json!("hold-1"), json!("company")]);
    }

    #[test]
    fn transaction_bound_and_unknown_kinds_fail_closed() {
        for kind in [
            RD_ATTACHMENT_DESCRIPTOR,
            RD_CUSTOMER_RETURN_ACTIVE_SPEC,
            RD_CUSTOMER_RETURN_HOLD_SPEC_GUARD,
            RD_CUSTOMER_RETURN_HOLD_INSERT,
            RD_CUSTOMER_RETURN_HOLD_NOTIFICATION,
            RD_RECORD_SOURCE_RELEVANT_STAFF,
            RD_RECORD_SOURCE_RELEVANT_INBOX,
            "quality_rd_attach_hold_cas",
            "unknown",
        ] {
            assert_eq!(
                parse_query(&json!({"kind": kind, "values": ["a"]}))
                    .unwrap_err()
                    .code,
                "QUALITY_NATIVE_READ_INVALID"
            );
        }
    }

    #[test]
    fn malformed_envelopes_fail_closed() {
        for value in [
            json!({"kind": RD_HOLD_EXISTS}),
            json!({"kind": RD_HOLD_EXISTS, "values": []}),
            json!({"kind": RD_HOLD_EXISTS, "values": ["a"]}),
            json!({"kind": RD_HOLD_EXISTS, "values": ["a", "b", "c"]}),
            json!({"kind": RD_HOLD_EXISTS, "values": ["a", ""]}),
            json!({"kind": RD_HOLD_EXISTS, "values": ["a", 1]}),
            json!({"kind": RD_HOLD_EXISTS, "values": "a"}),
            json!({"kind": 1, "values": ["a", "company"]}),
            json!({"kind": RD_HOLD_EXISTS, "values": ["a", "company"], "extra": true}),
            json!({"kind": RD_HOLD_EXISTS, "values": [{"a": 1}, "company"]}),
            json!({"kind": RD_HOLD_EXISTS, "values": [["a"], "company"]}),
        ] {
            assert_eq!(
                parse_query(&value).unwrap_err().code,
                "QUALITY_NATIVE_READ_INVALID"
            );
        }
    }

    #[test]
    fn failure_codes_match_the_native_transport_contract() {
        assert_eq!(missing().code, "NOT_FOUND");
        assert_eq!(missing().kind, FailureKind::NotFound);
        assert_eq!(forbidden().code, "QUALITY_NATIVE_READ_FORBIDDEN");
        assert_eq!(forbidden().kind, FailureKind::Forbidden);
        assert_eq!(unavailable().kind, FailureKind::Unavailable);
        assert_eq!(numeric_overflow().code, "DATABASE_NUMBER_OUT_OF_RANGE");
        assert_eq!(numeric_overflow().kind, FailureKind::Unavailable);
    }

    #[test]
    fn registered_target_bounds_are_exact() {
        assert!(valid_slug("acme"));
        assert!(valid_slug("north-star_1"));
        assert!(!valid_slug("Acme"));
        assert!(!valid_slug(""));
        assert!(!valid_slug(&"a".repeat(MAX_SLUG_LEN + 1)));
        assert!(valid_host("acme.example.test"));
        assert!(!valid_host("acme.example.test\n"));
        assert!(valid_host(&"ก".repeat(MAX_HOST_LEN)));
        assert!(valid_host(&"😀".repeat(MAX_HOST_LEN)));
        assert!(!valid_host(&"ก".repeat(MAX_HOST_LEN + 1)));
    }
}

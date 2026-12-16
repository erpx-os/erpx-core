//! Pure validation and identity rules for the native media-publication command
//! routes. No SQL, no transport: the same bounds the Next handlers enforce on
//! their Zod schemas and Idempotency-Key header live here.

use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

/// JS string length (UTF-16 code units), matching Zod `.max()` and the TS
/// service `.length` checks; astral characters count twice.
fn js_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn bounded(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&js_len(value))
}

/// Zod `z.number().int()` plus the TS service `Number.isSafeInteger` gate:
/// integral JSON numbers spelled `1.0`/`1e2` pass, fractions and magnitudes
/// past `2^53 - 1` fail.
fn js_int(value: &Value) -> Option<i64> {
    let number = value.as_number()?;
    if let Some(integer) = number.as_i64() {
        return (integer.unsigned_abs() <= 9_007_199_254_740_991).then_some(integer);
    }
    if let Some(unsigned) = number.as_u64() {
        return i64::try_from(unsigned)
            .ok()
            .filter(|integer| *integer <= 9_007_199_254_740_991);
    }
    let float = number.as_f64()?;
    if !float.is_finite() || float.fract() != 0.0 || float.abs() > 9_007_199_254_740_991.0 {
        return None;
    }
    Some(float as i64)
}

/// JS `String.prototype.trim` set (WhiteSpace + LineTerminator).
fn js_trim(value: &str) -> &str {
    value.trim_matches(|character: char| {
        matches!(
            character,
            '\u{0009}'..='\u{000d}'
                | '\u{0020}'
                | '\u{00a0}'
                | '\u{1680}'
                | '\u{2000}'..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
        )
    })
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderItem {
    pub id: String,
    pub ordinal: i64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderInput {
    pub target_type: String,
    pub target_id: String,
    pub expected_version: i64,
    pub items: Vec<OrderItem>,
}

/// Exact Zod-equivalent body shape for POST /media-publications/order.
pub fn parse_order(value: &Value) -> Result<OrderInput, BusinessError> {
    let object = value
        .as_object()
        .ok_or_else(|| invalid("VALIDATION_FAILED", "Invalid publication order."))?;
    let mut ordered = serde_json::Map::new();
    for (key, item) in object {
        ordered.insert(key.clone(), item.clone());
    }
    let target_type = ordered
        .get("targetType")
        .and_then(Value::as_str)
        .filter(|v| bounded(v, 1, 80))
        .ok_or_else(|| invalid("VALIDATION_FAILED", "Invalid publication order."))?;
    let target_id = ordered
        .get("targetId")
        .and_then(Value::as_str)
        .filter(|v| bounded(v, 1, 180))
        .ok_or_else(|| invalid("VALIDATION_FAILED", "Invalid publication order."))?;
    let expected_version = ordered
        .get("expectedVersion")
        .and_then(js_int)
        .filter(|v| *v > 0)
        .ok_or_else(|| invalid("VALIDATION_FAILED", "Invalid publication order."))?;
    let values = ordered
        .get("items")
        .and_then(Value::as_array)
        .filter(|items| (1..=100).contains(&items.len()))
        .ok_or_else(|| invalid("VALIDATION_FAILED", "Invalid publication order."))?;
    let mut items = Vec::with_capacity(values.len());
    for item in values {
        let object = item
            .as_object()
            .ok_or_else(|| invalid("VALIDATION_FAILED", "Invalid publication order."))?;
        let id = object
            .get("id")
            .and_then(Value::as_str)
            .filter(|v| bounded(v, 1, 180))
            .ok_or_else(|| invalid("VALIDATION_FAILED", "Invalid publication order."))?;
        let ordinal = object
            .get("ordinal")
            .and_then(js_int)
            .filter(|v| (0..=10_000).contains(v))
            .ok_or_else(|| invalid("VALIDATION_FAILED", "Invalid publication order."))?;
        items.push(OrderItem {
            id: id.to_owned(),
            ordinal,
        });
    }
    let mut ids = items
        .iter()
        .map(|item| item.id.as_str())
        .collect::<Vec<_>>();
    ids.sort_unstable();
    if ids.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(invalid("VALIDATION_FAILED", "Invalid publication order."));
    }
    Ok(OrderInput {
        target_type: target_type.to_owned(),
        target_id: target_id.to_owned(),
        expected_version,
        items,
    })
}

/// Exact Zod-equivalent body for POST /media-publications/{id}/revoke.
/// The TS service re-checks the JS-trimmed reason at 3..=1000 UTF-16 units.
pub fn parse_reason(value: &Value) -> Result<String, BusinessError> {
    let reason = value
        .as_object()
        .and_then(|object| object.get("reason"))
        .and_then(Value::as_str)
        .filter(|value| (3..=1000).contains(&js_len(js_trim(value))))
        .ok_or_else(|| invalid("VALIDATION_FAILED", "A revocation reason is required."))?;
    Ok(js_trim(reason).to_owned())
}

fn digest(parts: [&str; 3]) -> String {
    let mut input = String::with_capacity(parts.iter().map(|part| part.len()).sum::<usize>() + 2);
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            input.push('\0');
        }
        input.push_str(part);
    }
    hex::encode(Sha256::digest(input.as_bytes()))
}

/// Identical to the retired `stableId("publication-order", actor, key)`.
pub fn order_event_id(company: &str, user: &str, key: &str) -> String {
    format!("publication-order-{}", &digest([company, user, key])[..32])
}

/// Identical to the retired `publication-approval-${hash(company,id,key)}`.
pub fn approval_event_id(company: &str, id: &str, key: &str) -> String {
    format!("publication-approval-{}", &digest([company, id, key])[..32])
}

/// Identical to the retired `publication-revoke-${hash(company,id,key)}`.
pub fn revocation_event_id(company: &str, id: &str, key: &str) -> String {
    format!("publication-revoke-{}", &digest([company, id, key])[..32])
}

/// `safeJson` of the canonical request: items sorted by id, object keys sorted
/// by serde_json's map. The hash is the idempotency replay witness.
pub fn request_hash(input: &OrderInput) -> String {
    let mut items = input.items.clone();
    items.sort_by(|left, right| left.id.cmp(&right.id));
    let canonical = OrderInput {
        target_type: input.target_type.clone(),
        target_id: input.target_id.clone(),
        expected_version: input.expected_version,
        items,
    };
    // TS `safeJson` escapes `<` after `JSON.stringify`; mirror it so the
    // replay hash matches events written by the retained TS service.
    let json = serde_json::to_string(&canonical)
        .unwrap_or_default()
        .replace('<', "\\u003c");
    hex::encode(Sha256::digest(json.as_bytes()))
}

pub fn can_review(permissions: &[String]) -> bool {
    permissions
        .iter()
        .any(|value| value == "records.review" || value == "commerce.approve")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_accepts_exact_shape_and_sorts_for_replay() {
        let raw = serde_json::json!({
            "targetType": "holding_brand",
            "targetId": "brand-1",
            "expectedVersion": 3,
            "items": [{"id":"b","ordinal":1},{"id":"a","ordinal":0}]
        });
        let parsed = parse_order(&raw).unwrap();
        assert_eq!(parsed.target_id, "brand-1");
        assert_eq!(
            request_hash(&parsed),
            request_hash(&OrderInput {
                target_type: "holding_brand".into(),
                target_id: "brand-1".into(),
                expected_version: 3,
                items: vec![
                    OrderItem {
                        id: "a".into(),
                        ordinal: 0
                    },
                    OrderItem {
                        id: "b".into(),
                        ordinal: 1
                    },
                ],
            })
        );
    }

    #[test]
    fn order_rejects_duplicate_ids_and_out_of_range_values() {
        let duplicate = serde_json::json!({
            "targetType": "holding_brand", "targetId": "brand-1", "expectedVersion": 1,
            "items": [{"id":"a","ordinal":0},{"id":"a","ordinal":1}]
        });
        assert!(parse_order(&duplicate).is_err());
        let negative = serde_json::json!({
            "targetType": "holding_brand", "targetId": "brand-1", "expectedVersion": 0,
            "items": [{"id":"a","ordinal":-1}]
        });
        assert!(parse_order(&negative).is_err());
    }

    #[test]
    fn reason_is_trimmed_and_bounded() {
        assert_eq!(
            parse_reason(&serde_json::json!({"reason":"  needs review  "})).unwrap(),
            "needs review"
        );
        assert!(parse_reason(&serde_json::json!({"reason":"no"})).is_err());
    }

    #[test]
    fn order_accepts_integral_floats_like_zod() {
        let raw = serde_json::json!({
            "targetType": "holding_brand", "targetId": "brand-1", "expectedVersion": 1.0,
            "items": [{"id":"a","ordinal":2.0}]
        });
        let parsed = parse_order(&raw).unwrap();
        assert_eq!(parsed.expected_version, 1);
        assert_eq!(parsed.items[0].ordinal, 2);
    }

    #[test]
    fn order_rejects_fractional_and_unsafe_integers() {
        let fractional = serde_json::json!({
            "targetType": "holding_brand", "targetId": "brand-1", "expectedVersion": 1.5,
            "items": [{"id":"a","ordinal":0}]
        });
        assert!(parse_order(&fractional).is_err());
        // 2^53 is an i64 but not a JS safe integer.
        let unsafe_ordinal = serde_json::json!({
            "targetType": "holding_brand", "targetId": "brand-1", "expectedVersion": 1,
            "items": [{"id":"a","ordinal":9007199254740992_i64}]
        });
        assert!(parse_order(&unsafe_ordinal).is_err());
    }

    #[test]
    fn lengths_count_utf16_units_like_js() {
        // One astral character is two JS units: still below the reason minimum.
        assert!(parse_reason(&serde_json::json!({"reason":"\u{1f600}"})).is_err());
        assert_eq!(
            parse_reason(&serde_json::json!({"reason":"\u{1f600}x"})).unwrap(),
            "\u{1f600}x"
        );
        let long_reason = "\u{1f600}".repeat(501);
        assert!(parse_reason(&serde_json::json!({"reason": long_reason})).is_err());
        // 91 astral characters are 182 JS units, over the 180 targetId bound.
        let long_target = serde_json::json!({
            "targetType": "holding_brand", "targetId": "\u{1f600}".repeat(91),
            "expectedVersion": 1, "items": [{"id":"a","ordinal":0}]
        });
        assert!(parse_order(&long_target).is_err());
    }

    #[test]
    fn request_hash_escapes_less_than_like_safe_json() {
        let input = OrderInput {
            target_type: "product".into(),
            target_id: "a<b".into(),
            expected_version: 1,
            items: vec![OrderItem {
                id: "a".into(),
                ordinal: 0,
            }],
        };
        let expected_json = "{\"targetType\":\"product\",\"targetId\":\"a\\u003cb\",\"expectedVersion\":1,\"items\":[{\"id\":\"a\",\"ordinal\":0}]}";
        assert_eq!(
            request_hash(&input),
            hex::encode(Sha256::digest(expected_json.as_bytes()))
        );
    }

    #[test]
    fn event_ids_are_stable_and_distinct() {
        assert_eq!(order_event_id("c", "u", "k"), order_event_id("c", "u", "k"));
        assert_ne!(
            approval_event_id("c", "i", "k"),
            revocation_event_id("c", "i", "k")
        );
        assert!(can_review(&["records.review".into()]));
        assert!(!can_review(&["work.read".into()]));
    }
}

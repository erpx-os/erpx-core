//! Pure root dispatch for `POST /api/v1/holdings/{holdingSlug}/production`.
//!
//! Ports the branch order of the retained route
//! (`production/route.ts`): Planning entities first, then the Manufacturing
//! specification, then the native order actions, then the accounting
//! entity, and finally the retained order command. Path construction mirrors
//! the route exactly, including its `typeof id === "string"` collection
//! fallbacks and its unchecked `encodeURIComponent` coercions. Session,
//! purchased admission and the forwarded transports stay composition ports;
//! this module only classifies the parsed body.
use serde_json::Value;

/// Where one root request dispatches, in retained route order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RootDispatch {
    /// Planning entity; forward to the native Planning command transport.
    Planning(String),
    /// Specification entity; same transport, Manufacturing path.
    Specification(String),
    /// `issue`/`pass-qc`/`cancel`/`scrap`; same transport, order path.
    NativeOrder(String),
    /// Accounting entity; the wave-3 accounting-profile transport.
    /// `Some` is the retained `{review: id}` kind (raw, transport encodes).
    Accounting(Option<String>),
    /// Retained order command (`reserve`, `report`, `fail-qc`, `rework`,
    /// `complete-operation`); parsed by `parse_order_command` next.
    Order,
}

fn text<'a>(body: &'a Value, key: &str) -> Option<&'a str> {
    body.get(key).and_then(Value::as_str)
}

/// JS `encodeURIComponent` input coercion for the unchecked route reads
/// (`i.id` / `i.action`): missing reads as `undefined`, `null` as `"null"`,
/// numbers and booleans use their JS string form, arrays join with commas,
/// objects render `[object Object]`.
fn js_string(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => match value {
            None => "undefined".to_owned(),
            _ => "null".to_owned(),
        },
        Some(Value::String(text)) => text.clone(),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| js_string(Some(item)))
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".to_owned(),
    }
}

/// JS `encodeURIComponent`: unreserved bytes pass through, every other
/// UTF-8 byte becomes uppercase `%XX`.
pub fn encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn enc(value: Option<&Value>) -> String {
    encode_component(&js_string(value))
}

/// Classify one parsed root body exactly as the retained route branches.
/// A non-object body matches no entity or action and falls to the order
/// command, whose parser rejects it.
pub fn classify(body: &Value) -> RootDispatch {
    let entity = text(body, "entity");
    let id = body.get("id");
    match entity {
        Some("resource")
        | Some("resource-calendar")
        | Some("scenario")
        | Some("recommendation") => {
            let path = match entity {
                Some("resource") if id.and_then(Value::as_str).is_some() => {
                    format!("/planning/resources/{}", enc(id))
                }
                Some("resource") => "/planning/resources".to_owned(),
                Some("resource-calendar") => {
                    format!("/planning/resources/{}/calendar", enc(id))
                }
                Some("scenario") if id.and_then(Value::as_str).is_some() => {
                    format!("/planning/scenarios/{}", enc(id))
                }
                Some("scenario") => "/planning/scenarios".to_owned(),
                _ => format!("/planning/recommendations/{}", enc(id)),
            };
            return RootDispatch::Planning(path);
        }
        _ => {}
    }
    if entity == Some("specification") {
        let path = if id.and_then(Value::as_str).is_some() {
            format!("/manufacturing/specifications/{}", enc(id))
        } else {
            "/manufacturing/specifications".to_owned()
        };
        return RootDispatch::Specification(path);
    }
    if matches!(
        text(body, "action"),
        Some("issue" | "pass-qc" | "cancel" | "scrap")
    ) {
        return RootDispatch::NativeOrder(format!(
            "/manufacturing/orders/{}/{}",
            enc(id),
            enc(body.get("action"))
        ));
    }
    if entity == Some("accounting") {
        return RootDispatch::Accounting(id.and_then(Value::as_str).map(ToOwned::to_owned));
    }
    RootDispatch::Order
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn planning_paths_mirror_the_route() {
        assert_eq!(
            classify(&json!({"entity": "resource"})),
            RootDispatch::Planning("/planning/resources".into())
        );
        assert_eq!(
            classify(&json!({"entity": "resource", "id": "res 1/x"})),
            RootDispatch::Planning("/planning/resources/res%201%2Fx".into())
        );
        // Non-string id takes the collection path, exactly as `typeof`.
        assert_eq!(
            classify(&json!({"entity": "resource", "id": 7})),
            RootDispatch::Planning("/planning/resources".into())
        );
        assert_eq!(
            classify(&json!({"entity": "scenario", "id": "sc-1"})),
            RootDispatch::Planning("/planning/scenarios/sc-1".into())
        );
        assert_eq!(
            classify(&json!({"entity": "scenario"})),
            RootDispatch::Planning("/planning/scenarios".into())
        );
        assert_eq!(
            classify(&json!({"entity": "recommendation", "id": "rec-1"})),
            RootDispatch::Planning("/planning/recommendations/rec-1".into())
        );
    }

    #[test]
    fn unchecked_ids_coerce_like_encode_uri_component_calls() {
        // resource-calendar and recommendation read `i.id` unchecked.
        assert_eq!(
            classify(&json!({"entity": "resource-calendar"})),
            RootDispatch::Planning("/planning/resources/undefined/calendar".into())
        );
        assert_eq!(
            classify(&json!({"entity": "resource-calendar", "id": null})),
            RootDispatch::Planning("/planning/resources/null/calendar".into())
        );
        assert_eq!(
            classify(&json!({"entity": "recommendation", "id": 42})),
            RootDispatch::Planning("/planning/recommendations/42".into())
        );
    }

    #[test]
    fn specification_and_native_order_paths_mirror_the_route() {
        assert_eq!(
            classify(&json!({"entity": "specification"})),
            RootDispatch::Specification("/manufacturing/specifications".into())
        );
        assert_eq!(
            classify(&json!({"entity": "specification", "id": "spec-1"})),
            RootDispatch::Specification("/manufacturing/specifications/spec-1".into())
        );
        for action in ["issue", "pass-qc", "cancel", "scrap"] {
            assert_eq!(
                classify(&json!({"id": "order-1", "action": action})),
                RootDispatch::NativeOrder(format!("/manufacturing/orders/order-1/{action}"))
            );
        }
        assert_eq!(
            classify(&json!({"action": "scrap"})),
            RootDispatch::NativeOrder("/manufacturing/orders/undefined/scrap".into())
        );
    }

    #[test]
    fn accounting_kind_mirrors_the_route() {
        assert_eq!(
            classify(&json!({"entity": "accounting"})),
            RootDispatch::Accounting(None)
        );
        assert_eq!(
            classify(&json!({"entity": "accounting", "id": 7})),
            RootDispatch::Accounting(None)
        );
        assert_eq!(
            classify(&json!({"entity": "accounting", "id": "prof-1"})),
            RootDispatch::Accounting(Some("prof-1".into()))
        );
    }

    #[test]
    fn branch_precedence_matches_the_route_order() {
        // Planning and specification win over a native action; the native
        // action wins over the accounting entity.
        assert_eq!(
            classify(&json!({"entity": "resource", "action": "issue"})),
            RootDispatch::Planning("/planning/resources".into())
        );
        assert_eq!(
            classify(&json!({"entity": "specification", "action": "issue"})),
            RootDispatch::Specification("/manufacturing/specifications".into())
        );
        assert_eq!(
            classify(&json!({"entity": "accounting", "id": "o-1", "action": "issue"})),
            RootDispatch::NativeOrder("/manufacturing/orders/o-1/issue".into())
        );
        // Retained order actions and unknown shapes fall through.
        for body in [
            json!({"id": "o-1", "action": "reserve"}),
            json!({"id": "o-1", "action": "report"}),
            json!({"id": "o-1", "action": "fail-qc"}),
            json!({"id": "o-1", "action": "complete-operation"}),
            json!({"entity": "unknown"}),
            json!(["not", "an", "object"]),
            json!("text"),
        ] {
            assert_eq!(classify(&body), RootDispatch::Order, "{body}");
        }
    }

    #[test]
    fn encode_component_uses_encode_uri_component_unreserved_set() {
        assert_eq!(encode_component("AZaz09-_.!~*'()"), "AZaz09-_.!~*'()");
        assert_eq!(encode_component("a b/c?d#e"), "a%20b%2Fc%3Fd%23e");
        assert_eq!(encode_component("é"), "%C3%A9");
    }
}

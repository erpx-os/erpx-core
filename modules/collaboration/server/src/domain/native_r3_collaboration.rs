//! Pure route decisions for
//! `GET|POST /api/v1/holdings/{holdingSlug}/collaboration`.
//!
//! Deletion-bound port of the retained TS handler
//! (`products/apps/ui/src/routes/.../collaboration/route.ts`) and the
//! pure helpers it calls: `matchesCollaborationReceipt` (collaboration
//! UI read model), the lane-15 field-command client projection
//! (`nativeFieldCollaborationCommand`) and the route transport rules
//! (origin-if-present, Idempotency-Key presence, strict origin on the
//! Field branch, 65536-byte command bound). Field-model validation
//! and read-model merge already live in
//! `adapters::collaboration_work_http` and are reused, not ported
//! again. CSV byte rendering stays in
//! `domain::collaboration_work::CollaborationExportData`; this module
//! owns only the download presentation check (format + digest).
use crate::domain::collaboration_work::{CollaborationExportData, sha256_hex};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value};

/// TS `boundedCommandBody` bound, in bytes.
pub const COMMAND_BODY_LIMIT: usize = 65_536;
/// Lane-15 client serialized-projection bound, in bytes.
const PROJECTION_LIMIT: usize = 16 * 1024;
const MAX_SAFE_INT: i64 = 9_007_199_254_740_991;

pub fn workspace_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_COLLABORATION_RESPONSE_INVALID",
        "Collaboration workspace unavailable.",
    )
}

pub fn field_response_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_FIELD_COLLABORATION_RESPONSE_INVALID",
        "Field collaboration is unavailable.",
    )
}

pub fn field_export_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_FIELD_EXPORT_UNAVAILABLE",
        "A complete native collaboration export is not available.",
    )
}

pub fn export_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_COLLABORATION_EXPORT_UNAVAILABLE",
        "A native collaboration export is not available.",
    )
}

pub fn lane15_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_COLLABORATION_LANE15_UNAVAILABLE",
        "The native field-command routing read is unavailable.",
    )
}

fn lane15_input_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_COLLABORATION_LANE15_INPUT_INVALID",
        "The native field-command routing read is unavailable.",
    )
}

/// Body over the TS bound: `422 VALIDATION_FAILED`, ts message.
pub fn command_too_large() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "The command exceeds its bounded input.",
    )
}

/// Route POST first origin rule: only a present mismatched origin fails.
pub fn origin_forbidden(origin: Option<&str>, expected: &str) -> bool {
    matches!(origin, Some(value) if value != expected)
}

/// Field-branch origin rule: the TS strict re-check, absent also fails.
pub fn strict_origin_forbidden(origin: Option<&str>, expected: &str) -> bool {
    origin != Some(expected)
}

/// Route POST key rule: presence only (no charset gate at the edge).
pub fn command_key_value(key: Option<&str>) -> Result<String, BusinessError> {
    key.filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| {
            BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
        })
}

fn js_safe_int(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => {
            if let Some(int) = number.as_i64() {
                (-MAX_SAFE_INT..=MAX_SAFE_INT).contains(&int).then_some(int)
            } else if let Some(uint) = number.as_u64() {
                (uint <= MAX_SAFE_INT as u64).then_some(uint as i64)
            } else if let Some(float) = number.as_f64() {
                (float.is_finite()
                    && float.fract() == 0.0
                    && (-(MAX_SAFE_INT as f64)..=(MAX_SAFE_INT as f64)).contains(&float))
                .then_some(float as i64)
                .filter(|int| *int as f64 == float)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Exact port of `matchesCollaborationReceipt`: the Field command reply
/// must be the receipt the original body + key deterministically imply.
pub fn matches_collaboration_receipt(body: &str, key: &str, value: &Value) -> bool {
    let Value::Object(receipt) = value else {
        return false;
    };
    let Ok(input) = serde_json::from_str::<Value>(body) else {
        return false;
    };
    let Value::Object(input) = input else {
        return false;
    };
    let relation = input.get("entity") == Some(&Value::String("relation".into()));
    let changed = input.contains_key("id");
    let action = input.get("action").and_then(Value::as_str);
    let (expected_id, version, status) = if changed {
        let Some(id) = input
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        else {
            return false;
        };
        let Some(expected) = input.get("expectedVersion").and_then(js_safe_int) else {
            return false;
        };
        if expected < 1 {
            return false;
        }
        let Some(version) = expected.checked_add(1) else {
            return false;
        };
        if !(0..=MAX_SAFE_INT).contains(&version) {
            return false;
        }
        let status = if relation && action == Some("remove") {
            "removed"
        } else if !relation && action == Some("complete") {
            "completed"
        } else if !relation && action == Some("cancel") {
            "cancelled"
        } else if !relation && action == Some("reassign") {
            "open"
        } else {
            return false;
        };
        (id.to_owned(), version, status)
    } else if relation {
        (format!("record-relation-{key}"), 1, "active")
    } else {
        (format!("action-card-{key}"), 1, "open")
    };
    receipt.get("id") == Some(&Value::String(expected_id))
        && receipt.get("version").and_then(js_safe_int) == Some(version)
        && receipt.get("status") == Some(&Value::String(status.into()))
}

/// Lane-15 client projection of one command input. `Ok(None)` mirrors
/// the client returning `false` for a non-object input (legacy owner
/// decides); invalid id/type facts fail closed like the client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldCommandProjection {
    pub entity: String,
    pub id: Option<String>,
    pub source_type: Option<String>,
    pub target_type: Option<String>,
}

fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-'))
}

fn short_text(value: &Value) -> bool {
    value.as_str().is_some_and(|text| text.len() <= 64)
}

pub fn field_command_projection(
    input: &Value,
    company_id: &str,
) -> Result<Option<FieldCommandProjection>, BusinessError> {
    let Value::Object(fields) = input else {
        return Ok(None);
    };
    let entity = if fields.get("entity") == Some(&Value::String("relation".into())) {
        "relation"
    } else {
        "card"
    };
    let mut body = Map::new();
    body.insert("entity".into(), Value::String(entity.into()));
    body.insert("companyId".into(), Value::String(company_id.into()));
    // JS client: only a string id takes the id branch; any other id
    // value falls through to the supplied-type checks.
    let (id, source_type, target_type) = if let Some(id) = fields.get("id").and_then(Value::as_str)
    {
        if !identifier(id) {
            return Err(lane15_input_invalid());
        }
        body.insert("id".into(), Value::String(id.into()));
        (Some(id.to_owned()), None, None)
    } else {
        let mut source = None;
        let mut target = None;
        if let Some(value) = fields.get("sourceType") {
            if !short_text(value) {
                return Err(lane15_input_invalid());
            }
            source = value.as_str().map(str::to_owned);
            if let Some(text) = &source {
                body.insert("sourceType".into(), Value::String(text.clone()));
            }
        }
        if let Some(value) = fields.get("targetType") {
            if !short_text(value) {
                return Err(lane15_input_invalid());
            }
            target = value.as_str().map(str::to_owned);
            if let Some(text) = &target {
                body.insert("targetType".into(), Value::String(text.clone()));
            }
        }
        (None, source, target)
    };
    if serde_json::to_string(&Value::Object(body)).map_or(usize::MAX, |text| text.len())
        > PROJECTION_LIMIT
    {
        return Err(lane15_input_invalid());
    }
    Ok(Some(FieldCommandProjection {
        entity: entity.into(),
        id,
        source_type,
        target_type,
    }))
}

/// Lane-15 reply shape: `{data:{fieldOwned:boolean}}`, exactly one key.
pub fn valid_field_command_reply(payload: &Value) -> Option<bool> {
    let data = payload.get("data")?;
    let Value::Object(fields) = data else {
        return None;
    };
    if fields.len() != 1 {
        return None;
    }
    fields.get("fieldOwned").and_then(Value::as_bool)
}

/// Legacy operation derivation from the raw input, mirroring the
/// retained upstream decode selection.
pub fn command_operation(raw: &Value) -> Result<(String, Option<String>), BusinessError> {
    let invalid = || {
        BusinessError::invalid(
            "COLLABORATION_INPUT_INVALID",
            "Choose a collaboration command.",
        )
    };
    let entity = raw
        .get("entity")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    match entity {
        "relation" => {
            if raw.get("action").and_then(Value::as_str) == Some("remove") {
                let id = raw
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| {
                        BusinessError::invalid(
                            "COLLABORATION_INPUT_INVALID",
                            "Choose a relation to remove.",
                        )
                    })?;
                Ok(("collaboration.relation.remove".into(), Some(id.into())))
            } else {
                Ok(("collaboration.relation.create".into(), None))
            }
        }
        "card" => {
            // Retained derivation messages: card-action failures say
            // "Choose a card action." (landed `command_operation`).
            let card_invalid =
                || BusinessError::invalid("COLLABORATION_INPUT_INVALID", "Choose a card action.");
            match raw.get("id").and_then(Value::as_str) {
                None => Ok(("collaboration.action.create".into(), None)),
                Some(id) if !id.is_empty() => {
                    let action = raw
                        .get("action")
                        .and_then(Value::as_str)
                        .filter(|action| matches!(*action, "complete" | "reassign" | "cancel"))
                        .ok_or_else(card_invalid)?;
                    Ok((format!("collaboration.action.{action}"), Some(id.into())))
                }
                Some(_) => Err(card_invalid()),
            }
        }
        _ => Err(invalid()),
    }
}

/// CSV download presentation: the committed export content itself and
/// its SHA-256 as the ETag value, exactly as the retained TS route
/// emitted it (`ETag: result.sha256`, unquoted). Any format/digest
/// mismatch fails closed.
pub fn export_download(data: &CollaborationExportData) -> Result<(String, String), BusinessError> {
    if data.format != "csv" || sha256_hex(&data.content) != data.sha256 {
        return Err(export_unavailable());
    }
    Ok((data.content.clone(), data.sha256.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn receipt_binds_create_remove_and_card_actions() {
        let created = json!({"entity":"card","sourceType":"support_ticket"});
        assert!(matches_collaboration_receipt(
            &created.to_string(),
            "key-1",
            &json!({"id":"action-card-key-1","version":1,"status":"open"})
        ));
        assert!(!matches_collaboration_receipt(
            &created.to_string(),
            "key-1",
            &json!({"id":"action-card-key-1","version":1,"status":"active"})
        ));
        let removed =
            json!({"entity":"relation","id":"rel-1","action":"remove","expectedVersion":2});
        assert!(matches_collaboration_receipt(
            &removed.to_string(),
            "key-1",
            &json!({"id":"rel-1","version":3,"status":"removed"})
        ));
        let completed =
            json!({"entity":"card","id":"card-1","action":"complete","expectedVersion":1});
        assert!(matches_collaboration_receipt(
            &completed.to_string(),
            "key-1",
            &json!({"id":"card-1","version":2,"status":"completed"})
        ));
        assert!(!matches_collaboration_receipt(
            &completed.to_string(),
            "key-1",
            &json!({"id":"card-1","version":2,"status":"open"})
        ));
        assert!(!matches_collaboration_receipt(
            "not json",
            "key-1",
            &json!({})
        ));
    }

    #[test]
    fn projection_mirrors_the_lane15_client() {
        let by_id = field_command_projection(&json!({"entity":"card","id":"card-1"}), "co-1")
            .unwrap()
            .unwrap();
        assert_eq!(by_id.entity, "card");
        assert_eq!(by_id.id.as_deref(), Some("card-1"));
        let typed = field_command_projection(
            &json!({"entity":"relation","sourceType":"support_ticket"}),
            "co-1",
        )
        .unwrap()
        .unwrap();
        assert_eq!(typed.entity, "relation");
        assert_eq!(typed.source_type.as_deref(), Some("support_ticket"));
        assert!(
            field_command_projection(&json!([1, 2]), "co-1")
                .unwrap()
                .is_none()
        );
        let bad = field_command_projection(&json!({"id":"bad id!"}), "co-1");
        assert_eq!(
            bad.unwrap_err().code,
            "NATIVE_COLLABORATION_LANE15_INPUT_INVALID"
        );
        let null_type = field_command_projection(&json!({"sourceType":null}), "co-1");
        assert_eq!(
            null_type.unwrap_err().code,
            "NATIVE_COLLABORATION_LANE15_INPUT_INVALID"
        );
    }

    #[test]
    fn reply_and_operation_and_download_are_exact() {
        assert_eq!(
            valid_field_command_reply(&json!({"data":{"fieldOwned":true}})),
            Some(true)
        );
        assert_eq!(
            valid_field_command_reply(&json!({"data":{"fieldOwned":true,"x":1}})),
            None
        );
        assert_eq!(
            command_operation(&json!({"entity":"card"})).unwrap(),
            ("collaboration.action.create".into(), None)
        );
        assert_eq!(
            command_operation(&json!({"entity":"relation","action":"remove","id":"r1"})).unwrap(),
            ("collaboration.relation.remove".into(), Some("r1".into()))
        );
        // Retained derivation messages (landed `command_operation`):
        // card-action failures keep their card-specific message.
        let card_action = command_operation(&json!({"entity":"card","id":"c1"})).unwrap_err();
        assert_eq!(card_action.code, "COLLABORATION_INPUT_INVALID");
        assert_eq!(card_action.message, "Choose a card action.");
        let empty_id = command_operation(&json!({"entity":"card","id":""})).unwrap_err();
        assert_eq!(empty_id.message, "Choose a card action.");
        let no_entity = command_operation(&json!({"id":"c1"})).unwrap_err();
        assert_eq!(no_entity.message, "Choose a collaboration command.");
        let remove_no_id =
            command_operation(&json!({"entity":"relation","action":"remove"})).unwrap_err();
        assert_eq!(remove_no_id.message, "Choose a relation to remove.");
        let data = CollaborationExportData::new("collaboration-export-1", &[], &[]);
        let (content, etag) = export_download(&data).unwrap();
        assert_eq!(content, data.content);
        assert_eq!(etag, data.sha256);
        let mut tampered = data.clone();
        tampered.content.push('x');
        assert_eq!(
            export_download(&tampered).unwrap_err().code,
            "NATIVE_COLLABORATION_EXPORT_UNAVAILABLE"
        );
    }

    #[test]
    fn origin_and_key_rules_match_the_route() {
        assert!(!origin_forbidden(None, "https://h.test"));
        assert!(origin_forbidden(Some("https://x.test"), "https://h.test"));
        assert!(!origin_forbidden(Some("https://h.test"), "https://h.test"));
        assert!(strict_origin_forbidden(None, "https://h.test"));
        assert_eq!(command_key_value(Some("k")).unwrap(), "k");
        assert_eq!(
            command_key_value(Some("")).unwrap_err().code,
            "COMMAND_KEY_REQUIRED"
        );
        assert_eq!(
            command_key_value(None).unwrap_err().code,
            "COMMAND_KEY_REQUIRED"
        );
    }
}

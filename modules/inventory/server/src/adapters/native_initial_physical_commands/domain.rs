//! Pure contract for the native initial-physical stock-count
//! command tail.
//!
//! Owns the public paths and the retained TS body schemas of the
//! stock-counts catch-all (`route.ts` POST initial-physical
//! branches): the strict action schema (strict `countActionSchema`
//! from `domain/counts.ts`) for transitions and
//! `initialPhysicalStockCountFlowSchema` for Flow assignment. No
//! SQL, I/O or authority here; the command commit, Finance
//! posting-source guard and flow machinery stay composition-side.

use crate::domain::service_initial_physical_count::js_trim;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

/// Public native Flow-assignment route (same path as the GET Flow
/// read in `native_initial_physical_reads`; POST only here).
pub const FLOW_ASSIGN_PATH: &str =
    "/api/v1/holdings/{holding_slug}/stock-counts/initial-physical/{count_id}/flow";

/// Public native record-transition route.
pub const ACTION_PATH: &str =
    "/api/v1/holdings/{holding_slug}/stock-counts/initial-physical/{count_id}/{action}";

/// Retained schema failure for the strict action body (422).
pub fn action_input_invalid() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid input.")
}

/// Retained schema failure for the Flow-assignment body (422).
pub fn flow_assign_invalid() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid input.")
}

/// Retained TS route failure for an unknown action segment (404).
pub fn action_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Initial physical stock count action not found.",
    )
}

/// Retained posting-source guard failure (`post` only, 409).
pub fn posting_source_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INITIAL_PHYSICAL_STOCK_SOURCE_CHANGED",
        "Posting must retain the original captured Count chart, inventory, variance and currency.",
    )
}

/// Retained final finance-image guard failure (`post` only, 409).
pub fn finance_image_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INITIAL_PHYSICAL_STOCK_SOURCE_CHANGED",
        "The original Count posting references changed.",
    )
}

/// Retained unit-completion source guard failure (409).
pub fn source_changed_before_completion() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INITIAL_PHYSICAL_STOCK_SOURCE_CHANGED",
        "The original Count source changed before completion.",
    )
}

/// Retained scoped-count read miss inside the command unit (404).
pub fn scoped_count_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "COUNT_NOT_FOUND",
        "Stock count not found in your workspace.",
    )
}

/// Retained seed-envelope refusal for the chained generic create (422).
pub fn seed_proof_invalid() -> BusinessError {
    BusinessError::invalid(
        "COUNT_SEED_PROOF_INVALID",
        "Use the captured first-Count source proof.",
    )
}

/// Retained chained-create receipt refusal (502-class, fail-closed).
pub fn seed_receipt_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_INVENTORY_COUNT_RESPONSE_INVALID",
        "The stock Count command is unavailable.",
    )
}

/// Fail-closed command backend error while composition binds nothing.
pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_INITIAL_PHYSICAL_COMMAND_UNAVAILABLE",
        "The native initial physical stock count command is unavailable.",
    )
}

/// Validated transition body (`initialPhysicalStockCountActionSchema`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CountActionInput {
    pub expected_version: i64,
    pub attachment_set_ids: Vec<String>,
    pub reason: Option<String>,
}

/// Validated Flow-assignment body (`initialPhysicalStockCountFlowSchema`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FlowAssignInput {
    pub step_key: String,
    pub user_id: String,
    pub expected_version: i64,
    pub record_version: i64,
    pub reason: String,
    pub save_default: bool,
}

fn keys_subset(object: &serde_json::Map<String, Value>, allowed: &[&str]) -> bool {
    object.keys().all(|key| allowed.contains(&key.as_str()))
}

fn int_value(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_u64().and_then(|n| i64::try_from(n).ok()))
        .filter(|_n| value.as_f64().is_some_and(|f| f.fract() == 0.0))
}

fn bounded_text(value: &Value, min: usize, max: usize) -> Option<String> {
    let text = value.as_str()?;
    let count = text.chars().count();
    (min..=max).contains(&count).then(|| text.to_owned())
}

fn trimmed_reason(value: &Value) -> Option<String> {
    let text = js_trim(value.as_str()?);
    let count = text.chars().count();
    (3..=2000).contains(&count).then(|| text.to_owned())
}

/// Validate the strict transition body: `expectedVersion` positive
/// integer, `attachmentSetIds` up to 10 non-empty strings (default
/// empty), optional trimmed `reason` of 3..2000 chars, no other keys.
pub fn parse_count_action_input(value: &Value) -> Result<CountActionInput, BusinessError> {
    let object = value.as_object().ok_or_else(action_input_invalid)?;
    if !keys_subset(object, &["expectedVersion", "attachmentSetIds", "reason"]) {
        return Err(action_input_invalid());
    }
    let expected_version = object
        .get("expectedVersion")
        .and_then(int_value)
        .filter(|version| *version > 0)
        .ok_or_else(action_input_invalid)?;
    let attachment_set_ids = match object.get("attachmentSetIds") {
        None => Vec::new(),
        Some(Value::Array(items)) if items.len() <= 10 => items
            .iter()
            .map(|item| {
                item.as_str()
                    .filter(|text| !text.is_empty())
                    .map(str::to_owned)
                    .ok_or_else(action_input_invalid)
            })
            .collect::<Result<Vec<_>, _>>()?,
        _ => return Err(action_input_invalid()),
    };
    let reason = match object.get("reason") {
        None => None,
        Some(raw) => Some(trimmed_reason(raw).ok_or_else(action_input_invalid)?),
    };
    Ok(CountActionInput {
        expected_version,
        attachment_set_ids,
        reason,
    })
}

/// Validate the Flow-assignment body: `stepKey` 1..100, `userId`
/// 1..180, `expectedVersion` integer >= 0, `recordVersion` positive
/// integer, trimmed `reason` of 3..2000 chars, `saveDefault` absent
/// or literal `false`, no other keys.
pub fn parse_flow_assign_input(value: &Value) -> Result<FlowAssignInput, BusinessError> {
    let object = value.as_object().ok_or_else(flow_assign_invalid)?;
    if !keys_subset(
        object,
        &[
            "stepKey",
            "userId",
            "expectedVersion",
            "recordVersion",
            "reason",
            "saveDefault",
        ],
    ) {
        return Err(flow_assign_invalid());
    }
    let step_key = object
        .get("stepKey")
        .and_then(|raw| bounded_text(raw, 1, 100))
        .ok_or_else(flow_assign_invalid)?;
    let user_id = object
        .get("userId")
        .and_then(|raw| bounded_text(raw, 1, 180))
        .ok_or_else(flow_assign_invalid)?;
    let expected_version = object
        .get("expectedVersion")
        .and_then(int_value)
        .filter(|version| *version >= 0)
        .ok_or_else(flow_assign_invalid)?;
    let record_version = object
        .get("recordVersion")
        .and_then(int_value)
        .filter(|version| *version > 0)
        .ok_or_else(flow_assign_invalid)?;
    let reason = object
        .get("reason")
        .and_then(trimmed_reason)
        .ok_or_else(flow_assign_invalid)?;
    let save_default = match object.get("saveDefault") {
        None => false,
        Some(Value::Bool(false)) => false,
        _ => return Err(flow_assign_invalid()),
    };
    Ok(FlowAssignInput {
        step_key,
        user_id,
        expected_version,
        record_version,
        reason,
        save_default,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn action_input_defaults_attachments_and_trims_reason() {
        let parsed = parse_count_action_input(&json!({
            "expectedVersion": 3,
            "reason": "  ready to post  ",
        }))
        .expect("valid action input");
        assert_eq!(parsed.expected_version, 3);
        assert!(parsed.attachment_set_ids.is_empty());
        assert_eq!(parsed.reason.as_deref(), Some("ready to post"));

        let parsed = parse_count_action_input(&json!({
            "expectedVersion": 1,
            "attachmentSetIds": ["set-1"],
        }))
        .expect("valid action input with attachments");
        assert_eq!(parsed.attachment_set_ids, ["set-1"]);
        assert_eq!(parsed.reason, None);
    }

    #[test]
    fn action_input_rejects_retained_schema_violations() {
        for body in [
            json!({"expectedVersion": 0}),
            json!({"expectedVersion": -1}),
            json!({"expectedVersion": 1.5}),
            json!({"expectedVersion": "1"}),
            json!({"reason": "no version"}),
            json!({"expectedVersion": 1, "attachmentSetIds": [""]}),
            json!({"expectedVersion": 1, "attachmentSetIds": "set-1"}),
            json!({"expectedVersion": 1, "reason": "ab"}),
            json!({"expectedVersion": 1, "reason": "   "}),
            json!({"expectedVersion": 1, "unexpected": true}),
            json!(["not", "an", "object"]),
        ] {
            let error = parse_count_action_input(&body).expect_err("schema rejects");
            assert_eq!(error.code, "VALIDATION_FAILED", "{body}");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
        let eleven = json!({
            "expectedVersion": 1,
            "attachmentSetIds": (0..11).map(|n| format!("set-{n}")).collect::<Vec<_>>(),
        });
        assert!(parse_count_action_input(&eleven).is_err());
    }

    #[test]
    fn flow_assign_input_accepts_zero_expected_version_and_default_false() {
        let parsed = parse_flow_assign_input(&json!({
            "stepKey": "approve",
            "userId": "user-1",
            "expectedVersion": 0,
            "recordVersion": 2,
            "reason": "  hand to approver  ",
        }))
        .expect("valid flow input");
        assert_eq!(parsed.expected_version, 0);
        assert_eq!(parsed.record_version, 2);
        assert_eq!(parsed.reason, "hand to approver");
        assert!(!parsed.save_default);
    }

    #[test]
    fn flow_assign_input_rejects_retained_schema_violations() {
        let base = |patch: serde_json::Map<String, Value>| {
            let mut object = json!({
                "stepKey": "approve",
                "userId": "user-1",
                "expectedVersion": 0,
                "recordVersion": 2,
                "reason": "hand to approver",
            })
            .as_object()
            .expect("object")
            .clone();
            object.extend(patch);
            Value::Object(object)
        };
        for body in [
            base(
                json!({"saveDefault": true})
                    .as_object()
                    .expect("object")
                    .clone(),
            ),
            base(
                json!({"expectedVersion": -1})
                    .as_object()
                    .expect("object")
                    .clone(),
            ),
            base(
                json!({"recordVersion": 0})
                    .as_object()
                    .expect("object")
                    .clone(),
            ),
            base(json!({"stepKey": ""}).as_object().expect("object").clone()),
            base(json!({"reason": "ab"}).as_object().expect("object").clone()),
            base(
                json!({"unexpected": 1})
                    .as_object()
                    .expect("object")
                    .clone(),
            ),
        ] {
            let error = parse_flow_assign_input(&body).expect_err("schema rejects");
            assert_eq!(error.code, "VALIDATION_FAILED", "{body}");
        }
        let missing = json!({
            "stepKey": "approve", "userId": "user-1",
            "expectedVersion": 0, "reason": "hand to approver",
        });
        assert!(parse_flow_assign_input(&missing).is_err());
    }

    #[test]
    fn retained_command_guard_codes_are_exact() {
        let cases = [
            (
                posting_source_changed(),
                "INITIAL_PHYSICAL_STOCK_SOURCE_CHANGED",
                "Posting must retain the original captured Count chart, inventory, variance and currency.",
                FailureKind::Conflict,
            ),
            (
                finance_image_changed(),
                "INITIAL_PHYSICAL_STOCK_SOURCE_CHANGED",
                "The original Count posting references changed.",
                FailureKind::Conflict,
            ),
            (
                source_changed_before_completion(),
                "INITIAL_PHYSICAL_STOCK_SOURCE_CHANGED",
                "The original Count source changed before completion.",
                FailureKind::Conflict,
            ),
            (
                scoped_count_unavailable(),
                "COUNT_NOT_FOUND",
                "Stock count not found in your workspace.",
                FailureKind::NotFound,
            ),
            (
                seed_proof_invalid(),
                "COUNT_SEED_PROOF_INVALID",
                "Use the captured first-Count source proof.",
                FailureKind::InvalidInput,
            ),
            (
                seed_receipt_unavailable(),
                "NATIVE_INVENTORY_COUNT_RESPONSE_INVALID",
                "The stock Count command is unavailable.",
                FailureKind::Unavailable,
            ),
            (
                unavailable(),
                "INVENTORY_INITIAL_PHYSICAL_COMMAND_UNAVAILABLE",
                "The native initial physical stock count command is unavailable.",
                FailureKind::Unavailable,
            ),
        ];
        for (error, code, message, kind) in cases {
            assert_eq!(error.code, code);
            assert_eq!(error.message, message);
            assert_eq!(error.kind, kind);
        }
    }

    #[test]
    fn unknown_action_segment_is_retained_route_404() {
        let error = action_not_found();
        assert_eq!(error.code, "NOT_FOUND");
        assert_eq!(
            error.message,
            "Initial physical stock count action not found."
        );
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(
            ACTION_PATH,
            "/api/v1/holdings/{holding_slug}/stock-counts/initial-physical/{count_id}/{action}"
        );
        assert_eq!(
            FLOW_ASSIGN_PATH,
            "/api/v1/holdings/{holding_slug}/stock-counts/initial-physical/{count_id}/flow"
        );
    }
}

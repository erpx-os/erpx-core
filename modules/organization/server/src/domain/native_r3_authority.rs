//! Pure domain contract of the authority catch-all handler
//! (`GET|POST /api/v1/holdings/{holdingSlug}/authority/{...path}`).
//!
//! Field-for-field successor of the retained TS route classification and of
//! `domain/department-decisions.ts`: the GET handler ignores the catch-all
//! path entirely, the POST handler serves only the three single-segment
//! operations and answers every other path with `404 NOT_FOUND`. The
//! department-override input schema and the overtime override action are
//! transcribed from the retained Zod schema, unknown keys stripped.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

/// The operations the retained catch-all route serves. `flows/preview` is
/// deliberately absent: the catch-all answers it `404`; the dedicated
/// preview handler owns that path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CatchAllOperation {
    /// GET on any catch-all path (the handler never reads the segments).
    Overview,
    /// POST `/authority/appointments`.
    Appointments,
    /// POST `/authority/flows`.
    Flows,
    /// POST `/authority/decisions`.
    Decisions,
}

/// Exact classification of the retained route: GET ignores `segments`;
/// POST matches only the three length-one paths. `None` is the retained
/// `404 NOT_FOUND` "Authority operation not found." branch.
pub fn classify_catch_all(method: &str, segments: &[&str]) -> Option<CatchAllOperation> {
    match method {
        "GET" => Some(CatchAllOperation::Overview),
        "POST" => match segments {
            ["appointments"] => Some(CatchAllOperation::Appointments),
            ["flows"] => Some(CatchAllOperation::Flows),
            ["decisions"] => Some(CatchAllOperation::Decisions),
            _ => None,
        },
        _ => None,
    }
}

/// Cache header per operation: only the GET overview sets it.
pub fn cache_control(operation: CatchAllOperation) -> Option<&'static str> {
    match operation {
        CatchAllOperation::Overview => Some("private, no-store"),
        _ => None,
    }
}

pub fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

pub fn idempotency_key_required() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "IDEMPOTENCY_KEY_REQUIRED",
        "Idempotency-Key is required.",
    )
}

pub fn operation_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Authority operation not found.",
    )
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Provide a complete department override request.",
    )
}

fn bounded_id(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?;
    (1..=180).contains(&text.chars().count()).then(|| text.to_owned())
}

/// Validated `departmentOverrideInput` (unknown keys stripped, as retained).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DepartmentOverrideInput {
    pub kind: String,
    pub id: String,
    pub expected_version: i64,
    pub outcome: String,
    pub reason: String,
}

pub fn parse_department_override(raw: &Value) -> Result<DepartmentOverrideInput, BusinessError> {
    let object = raw.as_object().ok_or_else(invalid)?;
    let kind = match object.get("kind").and_then(Value::as_str) {
        Some(kind @ ("expense" | "leave" | "overtime" | "request")) => kind.to_owned(),
        _ => return Err(invalid()),
    };
    let id = bounded_id(object.get("id")).ok_or_else(invalid)?;
    let expected_version = match object.get("expectedVersion") {
        Some(Value::Number(number)) => match number.as_i64() {
            Some(version) if version > 0 => version,
            _ => return Err(invalid()),
        },
        _ => return Err(invalid()),
    };
    let outcome = match object.get("outcome").and_then(Value::as_str) {
        Some(outcome @ ("approve" | "reject")) => outcome.to_owned(),
        _ => return Err(invalid()),
    };
    let reason = object
        .get("reason")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| (3..=2048).contains(&text.chars().count()))
        .ok_or_else(invalid)?
        .to_owned();
    Ok(DepartmentOverrideInput {
        kind,
        id,
        expected_version,
        outcome,
        reason,
    })
}

/// `overtimeOverrideAction` of the retained domain: a prior overtime
/// receipt operation wins verbatim; otherwise reject/return and
/// authorize/verify follow the pending-authorization state.
pub fn overtime_override_action(
    outcome: &str,
    state: Option<&str>,
    operation: Option<&str>,
) -> String {
    if let Some(operation) = operation.filter(|value| value.starts_with("overtime.")) {
        return operation["overtime.".len()..].to_owned();
    }
    if outcome == "reject" {
        if state == Some("pending_authorization") {
            "reject".to_owned()
        } else {
            "return".to_owned()
        }
    } else if state == Some("pending_authorization") {
        "authorize".to_owned()
    } else {
        "verify".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn get_ignores_every_catch_all_path() {
        for segments in [&[][..], &["appointments"][..], &["flows", "preview"][..], &["x"][..]] {
            assert_eq!(
                classify_catch_all("GET", segments),
                Some(CatchAllOperation::Overview)
            );
        }
    }

    #[test]
    fn post_serves_only_the_three_single_segment_operations() {
        assert_eq!(
            classify_catch_all("POST", &["appointments"]),
            Some(CatchAllOperation::Appointments)
        );
        assert_eq!(
            classify_catch_all("POST", &["flows"]),
            Some(CatchAllOperation::Flows)
        );
        assert_eq!(
            classify_catch_all("POST", &["decisions"]),
            Some(CatchAllOperation::Decisions)
        );
        assert_eq!(classify_catch_all("POST", &[]), None);
        assert_eq!(classify_catch_all("POST", &["flows", "preview"]), None);
        assert_eq!(classify_catch_all("POST", &["unknown"]), None);
        assert_eq!(classify_catch_all("PUT", &["flows"]), None);
        assert_eq!(classify_catch_all("DELETE", &[]), None);
    }

    #[test]
    fn only_overview_carries_the_cache_header() {
        assert_eq!(
            cache_control(CatchAllOperation::Overview),
            Some("private, no-store")
        );
        assert_eq!(cache_control(CatchAllOperation::Decisions), None);
    }

    #[test]
    fn override_input_matches_the_retained_zod_schema() {
        let parsed = parse_department_override(&json!({
            "kind":"expense","id":"e1","expectedVersion":2,
            "outcome":"approve","reason":"  urgent  ","extra":1
        }))
        .unwrap();
        assert_eq!(parsed.reason, "urgent");
        for raw in [
            json!({"kind":"other","id":"e1","expectedVersion":1,"outcome":"approve","reason":"why ok"}),
            json!({"kind":"leave","id":"","expectedVersion":1,"outcome":"approve","reason":"why ok"}),
            json!({"kind":"leave","id":"l1","expectedVersion":0,"outcome":"approve","reason":"why ok"}),
            json!({"kind":"leave","id":"l1","expectedVersion":1.5,"outcome":"approve","reason":"why ok"}),
            json!({"kind":"leave","id":"l1","expectedVersion":1,"outcome":"hold","reason":"why ok"}),
            json!({"kind":"leave","id":"l1","expectedVersion":1,"outcome":"approve","reason":"no"}),
        ] {
            assert!(parse_department_override(&raw).is_err(), "{raw}");
        }
    }

    #[test]
    fn overtime_action_matches_the_retained_core() {
        assert_eq!(overtime_override_action("approve", None, Some("overtime.verify")), "verify");
        assert_eq!(overtime_override_action("reject", Some("pending_authorization"), None), "reject");
        assert_eq!(overtime_override_action("reject", Some("pending"), None), "return");
        assert_eq!(overtime_override_action("approve", Some("pending_authorization"), None), "authorize");
        assert_eq!(overtime_override_action("approve", None, None), "verify");
        assert_eq!(overtime_override_action("approve", None, Some("other.op")), "verify");
    }
}

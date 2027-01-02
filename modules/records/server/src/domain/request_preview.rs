//! Portable Records request-preview policy.
//!
//! Ports the retained TypeScript application assembly
//! (`application/request-preview.ts`, `namedRoute`): each approval-route
//! step is labelled from its stage (or authority) with underscores turned
//! to spaces, the named person's legal name is resolved by composition
//! (empty step list skips that read), unknown people fall back to
//! "Eligible reviewer", a blocked route contributes one blocker, and the
//! setup path points at the actor's own profile. No I/O here; the legal
//! names read lives in `adapters::request_preview`.

use crate::domain::record_search::valid_id;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Contract marker for the native Records request-preview assembly.
pub const CONTRACT_VERSION: &str = "records.request-preview.v1";
/// Fallback person label when no legal name was read for a step.
pub const ELIGIBLE_REVIEWER: &str = "Eligible reviewer";

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, code, message)
}

pub fn request_invalid() -> BusinessError {
    invalid(
        "RECORDS_REQUEST_PREVIEW_REQUEST_INVALID",
        "Choose a valid request-preview scope.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_RECORDS_REQUEST_PREVIEW_UNAVAILABLE",
        "The native Records request preview is unavailable.",
    )
}

/// One approval-route step fact (`ApprovalRoute["steps"][number]`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RouteStepFacts {
    pub user_id: String,
    pub authority: String,
    pub stage: Option<String>,
}

/// Approval route facts (`ApprovalRoute`): steps plus blocked reason.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ApprovalRouteFacts {
    pub steps: Vec<RouteStepFacts>,
    pub blocked_reason: Option<String>,
}

/// One legal-name fact read for a route step user.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NamedPerson {
    pub user_id: String,
    pub legal_name: String,
}

/// User ids to resolve legal names for, in retained step order.
///
/// Mirrors `route.steps.map(s => s.userId)`: no de-duplication, so a
/// repeated approver is bound repeatedly, exactly as retained.
pub fn route_user_ids(route: &ApprovalRouteFacts) -> Vec<String> {
    route.steps.iter().map(|step| step.user_id.clone()).collect()
}

fn validate_route(route: &ApprovalRouteFacts) -> Result<(), BusinessError> {
    for step in &route.steps {
        if !valid_id(&step.user_id)
            || step.authority.is_empty()
            || step.authority.chars().count() > 128
            || step.authority.bytes().any(|byte| byte.is_ascii_control())
            || step.stage.as_deref().is_some_and(|stage| {
                stage.chars().count() > 128 || stage.bytes().any(|byte| byte.is_ascii_control())
            })
        {
            return Err(request_invalid());
        }
    }
    Ok(())
}

/// `encodeURIComponent`, as used by the retained setup path.
pub fn encode_uri_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*'
            | b'\'' | b'(' | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Assemble the retained `RequestPreview` payload from the route facts
/// and the legal names composition read. `people` is ignored (and may be
/// empty) when the route has no steps, mirroring the retained read guard.
pub fn assemble_named_route(
    company_id: &str,
    actor_user_id: &str,
    route: &ApprovalRouteFacts,
    people: &[NamedPerson],
) -> Result<Value, BusinessError> {
    if !valid_id(company_id) || !valid_id(actor_user_id) {
        return Err(request_invalid());
    }
    validate_route(route)?;
    let names: BTreeMap<&str, &str> = people
        .iter()
        .map(|person| (person.user_id.as_str(), person.legal_name.as_str()))
        .collect();
    let steps: Vec<Value> = route
        .steps
        .iter()
        .map(|step| {
            let label = step
                .stage
                .as_deref()
                .unwrap_or(step.authority.as_str())
                .replace('_', " ");
            let person = names
                .get(step.user_id.as_str())
                .copied()
                .unwrap_or(ELIGIBLE_REVIEWER);
            json!({"label": label, "person": person})
        })
        .collect();
    let blockers: Vec<Value> = route
        .blocked_reason
        .as_deref()
        .filter(|reason| !reason.is_empty())
        .map(|reason| json!(reason))
        .into_iter()
        .collect();
    Ok(json!({
        "steps": steps,
        "blockers": blockers,
        "setupPath": format!("/profiles/{}", encode_uri_component(actor_user_id)),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(user_id: &str, authority: &str, stage: Option<&str>) -> RouteStepFacts {
        RouteStepFacts {
            user_id: user_id.into(),
            authority: authority.into(),
            stage: stage.map(str::to_owned),
        }
    }

    #[test]
    fn stage_wins_over_authority_and_underscores_become_spaces() {
        let route = ApprovalRouteFacts {
            steps: vec![
                step("u1", "named", Some("department_approval")),
                step("u2", "hr_admin", None),
            ],
            blocked_reason: None,
        };
        let wire = assemble_named_route(
            "c1",
            "actor1",
            &route,
            &[NamedPerson {
                user_id: "u1".into(),
                legal_name: "Ada Lovelace".into(),
            }],
        )
        .unwrap();
        assert_eq!(
            wire["steps"][0],
            json!({"label": "department approval", "person": "Ada Lovelace"})
        );
        assert_eq!(
            wire["steps"][1],
            json!({"label": "hr admin", "person": "Eligible reviewer"})
        );
        assert_eq!(wire["blockers"], json!([]));
        assert_eq!(wire["setupPath"], "/profiles/actor1");
    }

    #[test]
    fn blocked_route_contributes_one_blocker_and_ids_keep_step_order() {
        let route = ApprovalRouteFacts {
            steps: vec![step("u2", "named", None), step("u2", "named", None)],
            blocked_reason: Some("No approver available.".into()),
        };
        assert_eq!(route_user_ids(&route), vec!["u2".to_owned(), "u2".to_owned()]);
        let wire = assemble_named_route("c1", "actor1", &route, &[]).unwrap();
        assert_eq!(wire["blockers"], json!(["No approver available."]));
        assert_eq!(wire["steps"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn empty_route_needs_no_people() {
        let route = ApprovalRouteFacts {
            steps: vec![],
            blocked_reason: None,
        };
        let wire = assemble_named_route("c1", "actor1", &route, &[]).unwrap();
        assert_eq!(wire["steps"], json!([]));
        assert_eq!(wire["setupPath"], "/profiles/actor1");
    }

    #[test]
    fn setup_path_uses_encode_uri_component() {
        assert_eq!(encode_uri_component("u/1 x?"), "u%2F1%20x%3F");
        assert_eq!(encode_uri_component("a-b_c.d!~*'()"), "a-b_c.d!~*'()");
        assert_eq!(encode_uri_component("é"), "%C3%A9");
        let route = ApprovalRouteFacts {
            steps: vec![],
            blocked_reason: None,
        };
        let wire = assemble_named_route("c1", "u/1 x", &route, &[]).unwrap();
        assert_eq!(wire["setupPath"], "/profiles/u%2F1%20x");
    }

    #[test]
    fn invalid_scope_or_step_is_rejected() {
        let route = ApprovalRouteFacts {
            steps: vec![step("u1", "named", None)],
            blocked_reason: None,
        };
        assert_eq!(
            assemble_named_route("", "actor1", &route, &[]).unwrap_err().code,
            "RECORDS_REQUEST_PREVIEW_REQUEST_INVALID"
        );
        assert_eq!(
            assemble_named_route("c1", "", &route, &[]).unwrap_err().code,
            "RECORDS_REQUEST_PREVIEW_REQUEST_INVALID"
        );
        let bad = ApprovalRouteFacts {
            steps: vec![step("", "named", None)],
            blocked_reason: None,
        };
        assert!(assemble_named_route("c1", "actor1", &bad, &[]).is_err());
        let no_authority = ApprovalRouteFacts {
            steps: vec![step("u1", "", None)],
            blocked_reason: None,
        };
        assert!(assemble_named_route("c1", "actor1", &no_authority, &[]).is_err());
        let at_limit = ApprovalRouteFacts {
            steps: vec![step("u1", &"ก".repeat(128), Some(&"😀".repeat(128)))],
            blocked_reason: None,
        };
        assert!(assemble_named_route("c1", "actor1", &at_limit, &[]).is_ok());
        let over_limit = ApprovalRouteFacts {
            steps: vec![step("u1", &"😀".repeat(129), None)],
            blocked_reason: None,
        };
        assert!(assemble_named_route("c1", "actor1", &over_limit, &[]).is_err());
    }
}

//! Portable Records request-page options policy.
//!
//! Ports the retained TypeScript application shaping
//! (`application/request-page.ts`): the Records slice of the work-intake
//! read serves `purchase_request` and `service_request` kinds with the
//! organization node options and the Commerce company currency. When the
//! actor works in the service workspace, the staff branch/department
//! replace the selected scope. Node and currency reads stay with their
//! owners (organization and commerce composition ports); no SQL here.

use crate::domain::record_search::valid_id;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};

/// Contract marker for the native Records request-page options read.
pub const CONTRACT_VERSION: &str = "records.request-page.v1";
/// Intake kinds this Records slice serves.
pub const KINDS: [&str; 2] = ["purchase_request", "service_request"];

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, code, message)
}

pub fn request_invalid() -> BusinessError {
    invalid(
        "RECORDS_REQUEST_PAGE_REQUEST_INVALID",
        "Choose a valid request scope.",
    )
}

/// Mirrors the retained intake route rejection for unsupported kinds.
pub fn intake_kind_invalid() -> BusinessError {
    invalid("INTAKE_KIND", "Choose a supported request type.")
}

pub fn configuration_invalid() -> BusinessError {
    invalid(
        "NATIVE_RECORDS_REQUEST_PAGE_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_RECORDS_REQUEST_PAGE_UNAVAILABLE",
        "The native Records request-page options read is unavailable.",
    )
}

/// The current, composition-resolved actor facts the options read needs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RequestPageActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl RequestPageActor {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_id(&self.company_id)
            || !valid_id(&self.user_id)
            || !valid_id(&self.assignment_id)
            || self
                .branch_id
                .as_deref()
                .is_some_and(|value| !valid_id(value))
            || self
                .department_id
                .as_deref()
                .is_some_and(|value| !valid_id(value))
        {
            return Err(request_invalid());
        }
        Ok(())
    }
}

/// Owner facts assembled by composition: organization nodes, the Commerce
/// currency, and the staff branch/department when the actor is in the
/// service workspace (`Some` replaces the selected scope, as retained).
#[derive(Clone, Debug, PartialEq)]
pub struct RequestPageFacts {
    pub actor: RequestPageActor,
    pub nodes: Vec<Value>,
    pub currency: Option<String>,
    pub service_scope: Option<(Option<String>, Option<String>)>,
}

/// Reject any intake kind this Records slice does not serve.
pub fn validate_kind(kind: &str) -> Result<(), BusinessError> {
    if KINDS.contains(&kind) {
        Ok(())
    } else {
        Err(intake_kind_invalid())
    }
}

/// Shape the retained `{kind, options}` payload. `currency` falls back to
/// the empty string exactly as the TypeScript reader did.
pub fn options_wire(kind: &str, facts: &RequestPageFacts) -> Result<Value, BusinessError> {
    validate_kind(kind)?;
    facts.actor.validate()?;
    let (branch_id, department_id) = match &facts.service_scope {
        Some((branch, department)) => (branch.clone(), department.clone()),
        None => (
            facts.actor.branch_id.clone(),
            facts.actor.department_id.clone(),
        ),
    };
    Ok(json!({
        "kind": kind,
        "options": {
            "nodes": facts.nodes,
            "branchId": branch_id,
            "departmentId": department_id,
            "companyId": facts.actor.company_id,
            "userId": facts.actor.user_id,
            "assignmentId": facts.actor.assignment_id,
            "currency": facts.currency.clone().unwrap_or_default(),
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> RequestPageFacts {
        RequestPageFacts {
            actor: RequestPageActor {
                company_id: "c1".into(),
                user_id: "u1".into(),
                assignment_id: "a1".into(),
                branch_id: Some("b-selected".into()),
                department_id: Some("d-selected".into()),
            },
            nodes: vec![
                json!({"id": "n1", "kind": "branch", "display_name": "HQ", "branch_id": null}),
            ],
            currency: None,
            service_scope: None,
        }
    }

    #[test]
    fn options_keep_selected_scope_and_default_currency() {
        let wire = options_wire("purchase_request", &facts()).unwrap();
        assert_eq!(wire["kind"], "purchase_request");
        assert_eq!(wire["options"]["branchId"], "b-selected");
        assert_eq!(wire["options"]["departmentId"], "d-selected");
        assert_eq!(wire["options"]["currency"], "");
        assert_eq!(wire["options"]["nodes"][0]["display_name"], "HQ");
        assert_eq!(wire["options"]["companyId"], "c1");
    }

    #[test]
    fn service_workspace_scope_replaces_selected_scope() {
        let mut input = facts();
        input.currency = Some("THB".into());
        input.service_scope = Some((Some("b-staff".into()), None));
        let wire = options_wire("service_request", &input).unwrap();
        assert_eq!(wire["options"]["branchId"], "b-staff");
        assert_eq!(wire["options"]["departmentId"], Value::Null);
        assert_eq!(wire["options"]["currency"], "THB");
    }

    #[test]
    fn unsupported_kinds_are_rejected() {
        for kind in ["", "expense", "leave", "Purchase_Request"] {
            assert_eq!(
                options_wire(kind, &facts()).unwrap_err().code,
                "INTAKE_KIND",
                "{kind}"
            );
        }
        assert!(validate_kind("service_request").is_ok());
    }
}

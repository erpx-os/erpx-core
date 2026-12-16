//! Pure actor/scope facts for the native employee-request
//! `requestAccess` port (`application/employee-requests.ts`
//! `requestAccess` over its ports).
//!
//! This module owns only the owner-local pure half: the actor
//! projection the retained visibility checks read, the
//! same-person/workspace/workflow-permission predicates, and the
//! transport shapes the binding-side sub-ports exchange. The
//! database-bound sub-decisions (department-step eligibility,
//! staff-step override, service membership/ownership, team
//! handlers, spending/resource routes) stay behind the injected
//! ports in `application::request_access` — Records does not
//! reimplement the Organization, Support, People Payroll,
//! Workflow or Identity SQL those ports read.
use serde_json::Value;

/// The actor facts `requestAccess` and its ports read, projected by
/// the binding from its authorized work context.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EmployeeRequestAccessActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    /// Retained `iam.personUserIds` aliases (including the actor's
    /// own user id), exactly as `samePerson` consumes them.
    pub person_user_ids: Vec<String>,
    pub role: String,
    pub assignment_id: String,
    pub permissions: Vec<String>,
}

impl EmployeeRequestAccessActor {
    /// Retained `samePerson(actor, candidate)`: equality with the
    /// actor's user id or any alias; a missing candidate is never
    /// the same person.
    pub fn same_person(&self, candidate: Option<&str>) -> bool {
        candidate.is_some_and(|candidate| {
            self.user_id == candidate
                || self.person_user_ids.iter().any(|id| id == candidate)
        })
    }
}

/// The retained record scope (`RecordScope`) the service sub-ports
/// read, projected from the request facts.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RequestAccessScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// The retained superior-override context
/// (`canOverrideEmployeeRequest`): the request's scope and parties
/// plus the current step's assignee.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StaffStepOverrideContext {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub requester_user_id: String,
    pub preparer_user_id: Option<String>,
    pub assigned_user_id: String,
}

/// The retained superior-override actor projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StaffStepOverrideActor {
    pub company_id: String,
    pub user_id: String,
    pub role: String,
    pub assignment_id: String,
}

/// One retained service-team handler (`ServiceHandler`): the fields
/// the visibility derivations consume.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RequestAccessHandlerFact {
    pub user_id: String,
    pub responsibility: String,
    pub name: String,
}

/// One resource-route step fact (`ApprovalRoute` step subset): the
/// fields the retained pool/approver derivations consume.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RequestAccessRouteStepFact {
    pub candidate_user_ids: Vec<String>,
    pub required_role: Option<String>,
    pub department_policy_version_present: bool,
}

/// The retained resource-route fact (`resourceRequestRoute` result
/// subset).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RequestAccessRouteFact {
    pub steps: Vec<RequestAccessRouteStepFact>,
    pub blocked_reason: Option<String>,
}

/// Retained `requestOwn`: the actor is the requester or the creator
/// (same-person, aliases included).
pub fn request_own(
    actor: &EmployeeRequestAccessActor,
    requester_user_id: &str,
    created_by: &str,
) -> bool {
    actor.same_person(Some(requester_user_id)) || actor.same_person(Some(created_by))
}

/// Retained `inServiceWorkspace`: same company, and the actor's
/// branch/department (when scoped) match the record's.
pub fn in_service_workspace(
    actor: &EmployeeRequestAccessActor,
    scope: &RequestAccessScope,
) -> bool {
    actor.company_id == scope.company_id
        && actor
            .branch_id
            .as_deref()
            .is_none_or(|branch| Some(branch) == scope.branch_id.as_deref())
        && actor
            .department_id
            .as_deref()
            .is_none_or(|department| Some(department) == scope.department_id.as_deref())
}

/// Retained `hasWorkflowPermission`: the actor holds
/// `workflow.{requiredRole}`.
pub fn has_workflow_permission(actor: &EmployeeRequestAccessActor, role: &str) -> bool {
    let permission = format!("workflow.{role}");
    actor.permissions.iter().any(|held| held == &permission)
}

/// JavaScript truthiness of a saved-route snapshot member: missing,
/// `null`, `false`, numeric zero and the empty string are falsy.
pub fn truthy_member(snapshot: &Value, key: &str) -> bool {
    match snapshot.get(key) {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|value| value != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(_) => true,
    }
}

/// Whether the snapshot object carries the member at all (the
/// retained `!== undefined` check: `null` counts as present).
pub fn member_present(snapshot: &Value, key: &str) -> bool {
    matches!(snapshot, Value::Object(map) if map.contains_key(key))
}

//! Pure Files policy for portal/collaboration attachment targets.
//!
//! Rust port of the TypeScript internal policies in
//! `domain/attachments/portal-collaboration-policy.ts` (registry data) and
//! `application/attachments/portal-collaboration-policy.ts` (decisions).
//! This layer is transport- and persistence-independent: the caller first
//! fetches the owner facts through the application ports (see
//! `crate::application::portal_collaboration_policy`), then applies one of
//! the decision functions here. No owner SQL lives in this module.
//!
//! The actor booleans are the caller's *current* effective permission
//! intersection (TypeScript `hasPermission`), supplied by composition from
//! the retained assignment. They are never request claims.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Attachment operation, mirroring the TypeScript `AttachmentOperation`
/// union. Every non-`read` operation follows the TypeScript write branch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    Read,
    Write,
    Bind,
    Publish,
    Withdraw,
    Revoke,
    RevokeHistory,
}

impl Operation {
    pub fn is_read(self) -> bool {
        matches!(self, Self::Read)
    }

    /// Wire spelling used by the TypeScript policy surface.
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "read" => Some(Self::Read),
            "write" => Some(Self::Write),
            "bind" => Some(Self::Bind),
            "publish" => Some(Self::Publish),
            "withdraw" => Some(Self::Withdraw),
            "revoke" => Some(Self::Revoke),
            "revoke-history" => Some(Self::RevokeHistory),
            _ => None,
        }
    }
}

/// One of the three Files-owned portal/collaboration target types. Any other
/// target type is not handled here and the caller falls through to the next
/// internal policy (TypeScript returns `null`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PortalTargetKind {
    CustomerAccessBinding,
    SupportIncident,
    SocialPost,
}

/// Pure target routing for `customer_access_binding`, `support_incident`
/// and `social_post`.
pub fn target_kind(target_type: &str) -> Option<PortalTargetKind> {
    match target_type {
        "customer_access_binding" => Some(PortalTargetKind::CustomerAccessBinding),
        "support_incident" => Some(PortalTargetKind::SupportIncident),
        "social_post" => Some(PortalTargetKind::SocialPost),
        _ => None,
    }
}

/// The TypeScript version-guard chain resolves all three target types
/// (customer authority, then support, then collaboration). Composition
/// routes to the owning version port selected by [`target_kind`].
pub fn owns_version_guard(target_type: &str) -> bool {
    target_kind(target_type).is_some()
}

/// The retained version step is the collaboration (`social_post`) step only;
/// every other target produces no step.
pub fn owns_version_step(target_type: &str) -> bool {
    matches!(target_kind(target_type), Some(PortalTargetKind::SocialPost))
}

/// Current selected-work actor facts the policy needs. `branch_id` /
/// `department_id` are the selected work scope (`None` or empty means no
/// selector, matching TypeScript truthiness).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalCollaborationActor {
    pub user_id: String,
    pub email: String,
    pub company_id: String,
    pub role: String,
    pub assignment_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    /// Current effective `commerce.read`.
    pub commerce_read: bool,
    /// Current effective `support.read`.
    pub support_read: bool,
    /// Current effective `support.manage`.
    pub support_manage: bool,
    /// Current effective `support.work`.
    pub support_work: bool,
}

/// Customer Authority binding row (TypeScript `PortalBindingRow`), already
/// proven visible to this actor by the owner facts port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalBindingFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
}

/// Support incident row projected to the facts this policy reads. The owner
/// port retains the `support.read` + purchase witness before returning it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportIncidentFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub owner_id: String,
    pub status: String,
    /// Raw eligibility counter; the TypeScript rule is `Number(...) > 0`.
    pub reviewer_eligible: i64,
    /// Raw eligibility counter; the TypeScript rule is `Number(...) > 0`.
    pub owner_eligible: i64,
    pub version: i64,
}

/// Collaboration post row projected to the facts this policy reads. The
/// owner port (`readablePost`) has already proven the actor may read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SocialPostFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub author_id: String,
    /// Raw post purpose (`handover`, `update`, ...), not the file purpose.
    pub purpose: String,
    pub version: i64,
}

/// Files target scope returned on allow (TypeScript `AttachmentTargetScope`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalCollaborationScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

/// Minimal registered-policy projection (TypeScript
/// `portalCollaborationAttachmentPolicies`): media limits, byte caps and
/// retention stay in the Files attachment registry, which owns them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PortalCollaborationPolicy {
    pub target_type: &'static str,
    pub purpose_key: &'static str,
    pub component_kind: &'static str,
    pub classification: &'static str,
    pub portal_upload: bool,
}

const POLICIES: [PortalCollaborationPolicy; 4] = [
    PortalCollaborationPolicy {
        target_type: "customer_access_binding",
        purpose_key: "customer_support_evidence",
        component_kind: "action",
        classification: "confidential",
        portal_upload: true,
    },
    PortalCollaborationPolicy {
        target_type: "support_incident",
        purpose_key: "incident_evidence",
        component_kind: "action",
        classification: "restricted",
        portal_upload: false,
    },
    PortalCollaborationPolicy {
        target_type: "social_post",
        purpose_key: "thread_file",
        component_kind: "record",
        classification: "internal",
        portal_upload: false,
    },
    PortalCollaborationPolicy {
        target_type: "social_post",
        purpose_key: "handover_file",
        component_kind: "record",
        classification: "confidential",
        portal_upload: false,
    },
];

pub fn portal_collaboration_policies() -> &'static [PortalCollaborationPolicy] {
    &POLICIES
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

fn portal_write_forbidden() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "PORTAL_ATTACHMENT_FORBIDDEN",
        "Only the verified customer may add evidence to this request.",
    )
}

fn portal_role_forbidden() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "PORTAL_ATTACHMENT_FORBIDDEN",
        "This customer evidence is unavailable to the current role.",
    )
}

fn portal_not_found() -> BusinessError {
    err(
        FailureKind::NotFound,
        "PORTAL_ATTACHMENT_TARGET_NOT_FOUND",
        "Customer evidence is unavailable.",
    )
}

fn portal_scope_not_found() -> BusinessError {
    err(
        FailureKind::NotFound,
        "PORTAL_ATTACHMENT_TARGET_NOT_FOUND",
        "Customer evidence is unavailable in this selected work scope.",
    )
}

fn incident_forbidden() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "INCIDENT_ATTACHMENT_FORBIDDEN",
        "Incident files are limited to the current owner and eligible Support managers.",
    )
}

fn incident_locked() -> BusinessError {
    err(
        FailureKind::Conflict,
        "INCIDENT_ATTACHMENT_LOCKED",
        "Incident evidence is frozen after mitigation is proposed.",
    )
}

fn social_purpose() -> BusinessError {
    err(
        FailureKind::InvalidInput,
        "SOCIAL_ATTACHMENT_PURPOSE",
        "Choose the file purpose that matches this conversation.",
    )
}

fn social_author_required() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "SOCIAL_ATTACHMENT_AUTHOR_REQUIRED",
        "Only the conversation author may add a file revision.",
    )
}

/// Verified external customer for this binding: role `external_customer`
/// whose assignment is exactly `customer-portal:{target_id}`.
pub fn is_external_customer(actor: &PortalCollaborationActor, target_id: &str) -> bool {
    actor.role == "external_customer"
        && actor.assignment_id.strip_prefix("customer-portal:") == Some(target_id)
}

/// Pre-fetch portal checks, in TypeScript order. Returns the external flag
/// so the caller builds the matching owner query. Staff reads still require
/// `commerce.read` or `support.read`; staff writes are always rejected here
/// (only the verified customer may add evidence).
pub fn portal_binding_precheck(
    actor: &PortalCollaborationActor,
    target_id: &str,
    operation: Operation,
) -> Result<bool, BusinessError> {
    let external = is_external_customer(actor, target_id);
    if !external && !operation.is_read() {
        return Err(portal_write_forbidden());
    }
    if !external && !actor.commerce_read && !actor.support_read {
        return Err(portal_role_forbidden());
    }
    Ok(external)
}

fn selected(selector: Option<&str>) -> Option<&str> {
    selector.filter(|value| !value.is_empty())
}

/// Customer evidence scope. `row` is the owner facts result (`None` when
/// the binding is unavailable to this actor). The branch/department
/// selected-scope check applies to staff only; the external customer's
/// binding identity was already proven by the owner query.
pub fn portal_binding_scope(
    actor: &PortalCollaborationActor,
    target_id: &str,
    operation: Operation,
    row: Option<&PortalBindingFacts>,
) -> Result<PortalCollaborationScope, BusinessError> {
    let external = portal_binding_precheck(actor, target_id, operation)?;
    let row = row.ok_or_else(portal_not_found)?;
    if !external {
        if selected(actor.branch_id.as_deref())
            .is_some_and(|branch| Some(branch) != row.branch_id.as_deref())
            || selected(actor.department_id.as_deref())
                .is_some_and(|department| Some(department) != row.department_id.as_deref())
        {
            return Err(portal_scope_not_found());
        }
    }
    Ok(PortalCollaborationScope {
        company_id: row.company_id.clone(),
        branch_id: row.branch_id.clone(),
        department_id: row.department_id.clone(),
        version: row.version,
        editable: external && !operation.is_read(),
    })
}

/// Support incident evidence scope: an eligible Support manager
/// (`support.manage` with reviewer eligibility) or the eligible current
/// owner (`support.work`, owner identity, owner eligibility). Writes freeze
/// once the incident leaves `open`/`investigating`.
pub fn support_incident_scope(
    actor: &PortalCollaborationActor,
    operation: Operation,
    row: &SupportIncidentFacts,
) -> Result<PortalCollaborationScope, BusinessError> {
    let manager = actor.support_manage && row.reviewer_eligible > 0;
    let assigned = actor.support_work && row.owner_id == actor.user_id && row.owner_eligible > 0;
    if !manager && !assigned {
        return Err(incident_forbidden());
    }
    if !operation.is_read() && !matches!(row.status.as_str(), "open" | "investigating") {
        return Err(incident_locked());
    }
    Ok(PortalCollaborationScope {
        company_id: row.company_id.clone(),
        branch_id: row.branch_id.clone(),
        department_id: row.department_id.clone(),
        version: row.version,
        editable: !operation.is_read(),
    })
}

/// File purpose a post expects: `handover` posts take `handover_file`,
/// every other conversation takes `thread_file`.
pub fn expected_social_purpose(post_purpose: &str) -> &'static str {
    if post_purpose == "handover" {
        "handover_file"
    } else {
        "thread_file"
    }
}

/// Social post file scope. The purpose check runs before the author check,
/// exactly as in TypeScript; only the conversation author may write.
pub fn social_post_scope(
    actor: &PortalCollaborationActor,
    purpose_key: &str,
    operation: Operation,
    row: &SocialPostFacts,
) -> Result<PortalCollaborationScope, BusinessError> {
    if purpose_key != expected_social_purpose(&row.purpose) {
        return Err(social_purpose());
    }
    if !operation.is_read() && row.author_id != actor.user_id {
        return Err(social_author_required());
    }
    Ok(PortalCollaborationScope {
        company_id: row.company_id.clone(),
        branch_id: row.branch_id.clone(),
        department_id: row.department_id.clone(),
        version: row.version,
        editable: !operation.is_read(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn staff() -> PortalCollaborationActor {
        PortalCollaborationActor {
            user_id: "staff-1".into(),
            email: "Staff@Example.com".into(),
            company_id: "company".into(),
            role: "support_agent".into(),
            assignment_id: "grant-1".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            commerce_read: false,
            support_read: true,
            support_manage: false,
            support_work: false,
        }
    }

    fn external(target_id: &str) -> PortalCollaborationActor {
        PortalCollaborationActor {
            user_id: "customer-1".into(),
            email: "Customer@Example.com".into(),
            company_id: "company".into(),
            role: "external_customer".into(),
            assignment_id: format!("customer-portal:{target_id}"),
            branch_id: None,
            department_id: None,
            commerce_read: false,
            support_read: false,
            support_manage: false,
            support_work: false,
        }
    }

    fn binding() -> PortalBindingFacts {
        PortalBindingFacts {
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            version: 4,
        }
    }

    fn incident() -> SupportIncidentFacts {
        SupportIncidentFacts {
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            owner_id: "staff-1".into(),
            status: "open".into(),
            reviewer_eligible: 0,
            owner_eligible: 1,
            version: 2,
        }
    }

    fn post(purpose: &str) -> SocialPostFacts {
        SocialPostFacts {
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            author_id: "staff-1".into(),
            purpose: purpose.into(),
            version: 7,
        }
    }

    fn assert_err(error: BusinessError, kind: FailureKind, code: &str, message: &str) {
        assert_eq!(error.kind, kind);
        assert_eq!(error.code, code);
        assert_eq!(error.message, message);
    }

    #[test]
    fn routing_covers_only_the_three_portal_targets() {
        assert_eq!(
            target_kind("customer_access_binding"),
            Some(PortalTargetKind::CustomerAccessBinding)
        );
        assert_eq!(
            target_kind("support_incident"),
            Some(PortalTargetKind::SupportIncident)
        );
        assert_eq!(
            target_kind("social_post"),
            Some(PortalTargetKind::SocialPost)
        );
        assert_eq!(target_kind("support_ticket"), None);
        assert_eq!(target_kind(""), None);

        for target in ["customer_access_binding", "support_incident", "social_post"] {
            assert!(owns_version_guard(target), "{target}");
        }
        assert!(!owns_version_guard("support_ticket"));
        assert!(owns_version_step("social_post"));
        assert!(!owns_version_step("support_incident"));
        assert!(!owns_version_step("customer_access_binding"));
        assert!(!owns_version_step("support_ticket"));
    }

    #[test]
    fn operation_wire_spellings_match_typescript() {
        assert_eq!(Operation::from_wire("read"), Some(Operation::Read));
        assert_eq!(Operation::from_wire("bind"), Some(Operation::Bind));
        assert_eq!(
            Operation::from_wire("revoke-history"),
            Some(Operation::RevokeHistory)
        );
        assert_eq!(Operation::from_wire("delete"), None);
        assert!(Operation::Read.is_read());
        assert!(!Operation::Write.is_read());
        assert!(!Operation::RevokeHistory.is_read());
    }

    #[test]
    fn registered_policies_match_typescript_registry() {
        let actual = portal_collaboration_policies()
            .iter()
            .map(|p| {
                (
                    p.target_type,
                    p.purpose_key,
                    p.component_kind,
                    p.classification,
                    p.portal_upload,
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            actual,
            vec![
                (
                    "customer_access_binding",
                    "customer_support_evidence",
                    "action",
                    "confidential",
                    true
                ),
                (
                    "support_incident",
                    "incident_evidence",
                    "action",
                    "restricted",
                    false
                ),
                ("social_post", "thread_file", "record", "internal", false),
                (
                    "social_post",
                    "handover_file",
                    "record",
                    "confidential",
                    false
                ),
            ]
        );
    }

    #[test]
    fn external_customer_writes_and_reads_without_staff_permission() {
        let actor = external("binding-1");
        let row = binding();
        let write =
            portal_binding_scope(&actor, "binding-1", Operation::Write, Some(&row)).unwrap();
        assert!(write.editable);
        assert_eq!(write.company_id, "company");
        assert_eq!(write.branch_id.as_deref(), Some("branch"));
        assert_eq!(write.version, 4);

        let read = portal_binding_scope(&actor, "binding-1", Operation::Read, Some(&row)).unwrap();
        assert!(!read.editable);
    }

    #[test]
    fn external_identity_requires_exact_assignment_for_this_target() {
        let row = binding();
        let mut actor = external("binding-1");
        actor.assignment_id = "customer-portal:binding-2".into();
        assert_err(
            portal_binding_scope(&actor, "binding-1", Operation::Write, Some(&row)).unwrap_err(),
            FailureKind::Forbidden,
            "PORTAL_ATTACHMENT_FORBIDDEN",
            "Only the verified customer may add evidence to this request.",
        );

        let mut actor = external("binding-1");
        actor.role = "support_agent".into();
        assert!(!is_external_customer(&actor, "binding-1"));
    }

    #[test]
    fn staff_read_allowed_with_either_permission_but_never_write() {
        let row = binding();
        let mut actor = staff();
        actor.support_read = false;
        actor.commerce_read = true;
        let read = portal_binding_scope(&actor, "binding-1", Operation::Read, Some(&row)).unwrap();
        assert!(!read.editable);

        actor.commerce_read = false;
        assert_err(
            portal_binding_scope(&actor, "binding-1", Operation::Read, Some(&row)).unwrap_err(),
            FailureKind::Forbidden,
            "PORTAL_ATTACHMENT_FORBIDDEN",
            "This customer evidence is unavailable to the current role.",
        );

        let mut writer = staff();
        writer.commerce_read = true;
        writer.support_read = true;
        assert_err(
            portal_binding_scope(&writer, "binding-1", Operation::Bind, Some(&row)).unwrap_err(),
            FailureKind::Forbidden,
            "PORTAL_ATTACHMENT_FORBIDDEN",
            "Only the verified customer may add evidence to this request.",
        );
    }

    #[test]
    fn portal_missing_row_and_selected_scope_mismatch_are_not_found() {
        let actor = staff();
        assert_err(
            portal_binding_scope(&actor, "binding-1", Operation::Read, None).unwrap_err(),
            FailureKind::NotFound,
            "PORTAL_ATTACHMENT_TARGET_NOT_FOUND",
            "Customer evidence is unavailable.",
        );

        let mut wrong_branch = staff();
        wrong_branch.branch_id = Some("other-branch".into());
        assert_err(
            portal_binding_scope(
                &wrong_branch,
                "binding-1",
                Operation::Read,
                Some(&binding()),
            )
            .unwrap_err(),
            FailureKind::NotFound,
            "PORTAL_ATTACHMENT_TARGET_NOT_FOUND",
            "Customer evidence is unavailable in this selected work scope.",
        );

        let mut wrong_department = staff();
        wrong_department.department_id = Some("other-dept".into());
        assert_err(
            portal_binding_scope(
                &wrong_department,
                "binding-1",
                Operation::Read,
                Some(&binding()),
            )
            .unwrap_err(),
            FailureKind::NotFound,
            "PORTAL_ATTACHMENT_TARGET_NOT_FOUND",
            "Customer evidence is unavailable in this selected work scope.",
        );

        // No selector (or an empty, JS-falsy selector) imposes no scope.
        let mut unscoped = staff();
        unscoped.branch_id = Some(String::new());
        unscoped.department_id = None;
        assert!(
            portal_binding_scope(&unscoped, "binding-1", Operation::Read, Some(&binding())).is_ok()
        );

        // The external customer is exempt from the staff selected-scope check.
        let mut customer = external("binding-1");
        customer.branch_id = Some("elsewhere".into());
        assert!(
            portal_binding_scope(&customer, "binding-1", Operation::Read, Some(&binding())).is_ok()
        );
    }

    #[test]
    fn incident_allows_eligible_manager_or_assigned_owner_only() {
        let row = incident();
        let denied = (
            FailureKind::Forbidden,
            "INCIDENT_ATTACHMENT_FORBIDDEN",
            "Incident files are limited to the current owner and eligible Support managers.",
        );

        let mut owner = staff();
        owner.support_work = true;
        let scope = support_incident_scope(&owner, Operation::Write, &row).unwrap();
        assert!(scope.editable);
        assert_eq!(scope.version, 2);

        let mut manager = staff();
        manager.support_manage = true;
        manager.user_id = "manager-1".into();
        let mut eligible = incident();
        eligible.reviewer_eligible = 1;
        eligible.owner_id = "someone-else".into();
        assert!(support_incident_scope(&manager, Operation::Write, &eligible).is_ok());

        // Manager without reviewer eligibility, and owner without work
        // eligibility, both fail closed.
        assert_err(
            support_incident_scope(&manager, Operation::Write, &row).unwrap_err(),
            denied.0,
            denied.1,
            denied.2,
        );
        let mut ineligible = incident();
        ineligible.owner_eligible = 0;
        assert_err(
            support_incident_scope(&owner, Operation::Read, &ineligible).unwrap_err(),
            denied.0,
            denied.1,
            denied.2,
        );

        let mut stranger = staff();
        stranger.support_work = true;
        stranger.user_id = "other-user".into();
        assert_err(
            support_incident_scope(&stranger, Operation::Read, &row).unwrap_err(),
            denied.0,
            denied.1,
            denied.2,
        );
    }

    #[test]
    fn incident_writes_freeze_after_mitigation_but_reads_continue() {
        let mut owner = staff();
        owner.support_work = true;

        let mut investigating = incident();
        investigating.status = "investigating".into();
        assert!(support_incident_scope(&owner, Operation::Bind, &investigating).is_ok());

        let mut proposed = incident();
        proposed.status = "mitigation_proposed".into();
        assert_err(
            support_incident_scope(&owner, Operation::Write, &proposed).unwrap_err(),
            FailureKind::Conflict,
            "INCIDENT_ATTACHMENT_LOCKED",
            "Incident evidence is frozen after mitigation is proposed.",
        );
        let read = support_incident_scope(&owner, Operation::Read, &proposed).unwrap();
        assert!(!read.editable);
    }

    #[test]
    fn social_purpose_must_match_conversation_kind() {
        let actor = staff();
        assert_eq!(expected_social_purpose("handover"), "handover_file");
        assert_eq!(expected_social_purpose("update"), "thread_file");
        assert_eq!(expected_social_purpose("announcement"), "thread_file");

        let handover = post("handover");
        assert!(social_post_scope(&actor, "handover_file", Operation::Write, &handover).is_ok());
        assert_err(
            social_post_scope(&actor, "thread_file", Operation::Write, &handover).unwrap_err(),
            FailureKind::InvalidInput,
            "SOCIAL_ATTACHMENT_PURPOSE",
            "Choose the file purpose that matches this conversation.",
        );

        let thread = post("update");
        let scope = social_post_scope(&actor, "thread_file", Operation::Bind, &thread).unwrap();
        assert!(scope.editable);
        assert_eq!(scope.version, 7);
        assert_err(
            social_post_scope(&actor, "handover_file", Operation::Read, &thread).unwrap_err(),
            FailureKind::InvalidInput,
            "SOCIAL_ATTACHMENT_PURPOSE",
            "Choose the file purpose that matches this conversation.",
        );
    }

    #[test]
    fn social_writes_require_the_author_and_purpose_is_checked_first() {
        let thread = post("update");
        let mut other = staff();
        other.user_id = "reader-1".into();

        // Any reader may read with the right purpose; only the author writes.
        let read = social_post_scope(&other, "thread_file", Operation::Read, &thread).unwrap();
        assert!(!read.editable);
        assert_err(
            social_post_scope(&other, "thread_file", Operation::Write, &thread).unwrap_err(),
            FailureKind::Forbidden,
            "SOCIAL_ATTACHMENT_AUTHOR_REQUIRED",
            "Only the conversation author may add a file revision.",
        );

        // Purpose mismatch wins over the author check (TypeScript order).
        assert_err(
            social_post_scope(&other, "handover_file", Operation::Write, &thread).unwrap_err(),
            FailureKind::InvalidInput,
            "SOCIAL_ATTACHMENT_PURPOSE",
            "Choose the file purpose that matches this conversation.",
        );
    }
}

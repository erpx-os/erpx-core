//! Pure Files policy for Project attachment targets.
//!
//! Rust port of the Project branch in the TypeScript dispatcher
//! `application/attachments/policy.ts` (`project`): the owner row is
//! read first (owner-or-member visibility lives in that read), then
//! the purpose-selected permission (`records.read` for reads,
//! otherwise `records.write`) is combined with row presence — a
//! missing row is `404` and a present row without the permission is
//! `403` under the same code — then the current-owner write rule,
//! then the lifecycle-frozen write rule. This layer is transport-
//! and persistence-independent: the caller fetches the owner facts
//! through the application port (see
//! `crate::application::project_policy`), then applies
//! `project_scope`. No owner SQL lives in this module. The Project
//! version guard/step stays composition's responsibility.
//!
//! The actor permission list is the caller's *current* effective
//! intersection (TypeScript `hasPermission`), supplied by composition
//! from the retained assignment. It is never a request claim. Failure
//! codes and messages are exact; the `FailureKind` mapping is
//! 403 -> Forbidden, 404 -> NotFound, 409 -> Conflict.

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

/// The single Project target type the TypeScript branch routes here.
/// Any other target type is not handled here and the caller falls
/// through to the next branch (TypeScript returns `null` from the
/// internal policies and never enters this branch).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectTargetKind {
    Project,
}

impl ProjectTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        match self {
            Self::Project => "project",
        }
    }
}

/// Pure target routing for the Project branch.
pub fn target_kind(target_type: &str) -> Option<ProjectTargetKind> {
    match target_type {
        "project" => Some(ProjectTargetKind::Project),
        _ => None,
    }
}

/// Current selected-work actor facts the Project branch needs.
/// `permissions` is the current effective list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectActor {
    pub user_id: String,
    pub company_id: String,
    pub permissions: Vec<String>,
}

impl ProjectActor {
    /// Current effective permission check (TypeScript `hasPermission`).
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

/// Owner target row projected to the facts the branch reads
/// (TypeScript `readProject` result). The owner port returns `None`
/// when the project is not found in the actor's Company or is not
/// visible to the actor (neither same-person owner nor member).
/// `is_owner` is the raw counter the owner read computes
/// (`iam_same_person(owner, actor)`); `lifecycle_status` is the raw
/// project lifecycle spelling.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub is_owner: i64,
    pub lifecycle_status: String,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`): the row's exact company/branch/
/// department/version, editable on every non-read operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

/// The permission the branch requires (TypeScript write-permission
/// selection). Purpose-independent: `project_document` /
/// `deliverable` / `handoff` follow the same selection.
pub fn project_required_permission(read: bool) -> &'static str {
    if read {
        "records.read"
    } else {
        "records.write"
    }
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

/// Project branch decision, in TypeScript order: row presence and
/// permission combine into one step (missing row `404`, present row
/// without the required permission `403`, same code/message); writes
/// then require the current owner, then an `active` lifecycle. The
/// owner rule runs before the frozen rule, exactly as in TypeScript.
pub fn project_scope(
    actor: &ProjectActor,
    operation: Operation,
    row: Option<&ProjectFacts>,
) -> Result<ProjectScope, BusinessError> {
    let permitted = actor.has_permission(&project_required_permission(operation.is_read()));
    let Some(row) = row else {
        return Err(err(
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "Project not found or unavailable.",
        ));
    };
    if !permitted {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "Project not found or unavailable.",
        ));
    }
    if !operation.is_read() && row.is_owner <= 0 {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_PROJECT_OWNER_REQUIRED",
            "Only the current project owner can manage project documents.",
        ));
    }
    if !operation.is_read() && row.lifecycle_status != "active" {
        return Err(err(
            FailureKind::Conflict,
            "PROJECT_STRUCTURE_FROZEN",
            "Reopen the project before changing its documents.",
        ));
    }
    Ok(ProjectScope {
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

    fn actor(permissions: &[&str]) -> ProjectActor {
        ProjectActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    fn facts(owner: i64, lifecycle: &str) -> ProjectFacts {
        ProjectFacts {
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            version: 6,
            is_owner: owner,
            lifecycle_status: lifecycle.into(),
        }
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
        assert!(!Operation::Bind.is_read());
    }

    #[test]
    fn only_the_project_target_type_routes_here() {
        assert_eq!(target_kind("project"), Some(ProjectTargetKind::Project));
        assert_eq!(ProjectTargetKind::Project.target_type(), "project");
        // Adjacent families must fall through, never widen here.
        assert_eq!(target_kind("crm_account"), None);
        assert_eq!(target_kind("marketing_campaign"), None);
        assert_eq!(target_kind("task"), None);
    }

    #[test]
    fn required_permission_selects_by_operation_only() {
        assert_eq!(project_required_permission(true), "records.read");
        assert_eq!(project_required_permission(false), "records.write");
    }

    #[test]
    fn missing_row_is_not_found_with_or_without_permission() {
        for permissions in [&[][..], &["records.read"][..]] {
            let error =
                project_scope(&actor(permissions), Operation::Read, None).unwrap_err();
            assert_eq!(error.kind, FailureKind::NotFound);
            assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
            assert_eq!(error.message, "Project not found or unavailable.");
        }
    }

    #[test]
    fn present_row_without_required_permission_is_forbidden_same_code() {
        let error = project_scope(
            &actor(&["records.write"]),
            Operation::Read,
            Some(&facts(1, "active")),
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(error.message, "Project not found or unavailable.");
    }

    #[test]
    fn read_allows_any_permitted_member_and_carries_exact_scope() {
        // A non-owner member reads even a frozen project: both write
        // rules are write-only, exactly as in TypeScript.
        let scope = project_scope(
            &actor(&["records.read"]),
            Operation::Read,
            Some(&facts(0, "archived")),
        )
        .unwrap();
        assert_eq!(scope.company_id, "company");
        assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(scope.department_id.as_deref(), Some("dept-1"));
        assert_eq!(scope.version, 6);
        assert!(!scope.editable);
    }

    #[test]
    fn write_requires_the_current_owner_before_the_frozen_rule() {
        let error = project_scope(
            &actor(&["records.write"]),
            Operation::Write,
            Some(&facts(0, "archived")),
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "ATTACHMENT_PROJECT_OWNER_REQUIRED");
        assert_eq!(
            error.message,
            "Only the current project owner can manage project documents."
        );
    }

    #[test]
    fn owner_write_to_frozen_project_is_conflict() {
        for op in [Operation::Write, Operation::Bind, Operation::Publish] {
            let error =
                project_scope(&actor(&["records.write"]), op, Some(&facts(1, "draft")))
                    .unwrap_err();
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "PROJECT_STRUCTURE_FROZEN");
            assert_eq!(
                error.message,
                "Reopen the project before changing its documents."
            );
        }
    }

    #[test]
    fn owner_write_to_active_project_allows() {
        let scope = project_scope(
            &actor(&["records.write"]),
            Operation::Write,
            Some(&facts(1, "active")),
        )
        .unwrap();
        assert!(scope.editable);
        assert_eq!(scope.version, 6);
    }

    #[test]
    fn version_is_carried_exactly() {
        // The Rust scope carries the exact bigint; the JavaScript
        // `Number(row.version)` rounding above 2^53-1 is deliberately
        // not reproduced, exactly as in the Quality branch.
        let mut row = facts(1, "active");
        row.version = i64::MAX;
        let scope =
            project_scope(&actor(&["records.read"]), Operation::Read, Some(&row)).unwrap();
        assert_eq!(scope.version, i64::MAX);
    }
}

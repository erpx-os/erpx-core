//! Pure projection of an already authorized selected Finance context.
//! This constructs wire metadata, never an independent authorization grant.
use erpx_finance_server::public::FinanceActor;
use erpx_identity_access_server::public::{
    command_metadata::project_command_iam,
    effective_authority::AuthorizedWorkContext,
    work_context::{WorkAssignmentFact, WorkScopeKind, WorkspaceLineageFact, assignment_applies},
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, UserId};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandField, CommandJson, WorkAuthority,
};
fn bound(
    assignment: &WorkAssignmentFact,
    workspace: &WorkspaceLineageFact,
    user: &UserId,
) -> bool {
    !assignment.revoked
        && assignment.user_id == *user
        && assignment_applies(assignment, workspace)
}
pub(crate) fn finance_actor(current: &AuthorizedWorkContext) -> FinanceActor {
    FinanceActor {
        holding_id: current.holding_id().clone(),
        company_id: current.selection().assignment().company_id.clone(),
        user_id: current.user_id().clone(),
        assignment_id: current.selection().assignment().id.clone(),
    }
}
/// Shared Workflow wire projection, not an independently constructed grant.
pub(crate) fn command_actor(
    current: &AuthorizedWorkContext,
) -> Result<CommandActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    if !bound(assignment, workspace, current.user_id()) {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "WORK_ROLE_UNAVAILABLE",
            "Your selected work context changed. Review the current workspace and role.",
        ));
    }
    Ok(CommandActor {
        user_id: current.user_id().clone(),
        assignment_id: assignment.id.clone(),
        role: assignment.role.clone(),
        company_id: assignment.company_id.clone(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|id| CommandField::Value(id.as_str().into()))
            .unwrap_or(CommandField::Null),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| CommandField::Value(id.as_str().into()))
            .unwrap_or(CommandField::Null),
        authority: CommandField::Value(WorkAuthority {
            session_id: current.session_id().as_str().into(),
            revision: selected.revision(),
            assignment_version: assignment.version,
        }),
        iam: CommandField::Value(CommandJson::from_serializable(&project_command_iam(
            current,
        )?)?),
        assignment_scope_kind: match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        }
        .into(),
        assignment_scope_node_id: assignment
            .scope_node_id
            .as_ref()
            .map(|id| id.as_str().into()),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, RecordId};

    fn pair() -> (WorkAssignmentFact, WorkspaceLineageFact) {
        (
            WorkAssignmentFact {
                id: AssignmentId::new("grant").unwrap(),
                user_id: UserId::new("user").unwrap(),
                company_id: CompanyId::new("company").unwrap(),
                role: "finance_preparer".into(),
                modules: vec!["finance".into()],
                scope_kind: WorkScopeKind::Branch,
                scope_node_id: Some(RecordId::new("branch").unwrap()),
                version: 3,
                valid_from: 0,
                valid_until: 2_000,
                revoked: false,
            },
            WorkspaceLineageFact {
                company_id: CompanyId::new("company").unwrap(),
                branch_id: Some(RecordId::new("branch").unwrap()),
                department_id: None,
                branch_slug: Some("north".into()),
                department_slug: None,
            },
        )
    }

    #[test]
    fn bound_requires_matching_user_company_scope_and_active_assignment() {
        let user = UserId::new("user").unwrap();
        let (assignment, workspace) = pair();
        assert!(bound(&assignment, &workspace, &user));
        let mut foreign = assignment.clone();
        foreign.company_id = CompanyId::new("foreign").unwrap();
        assert!(!bound(&foreign, &workspace, &user));
        let mut other_user = assignment.clone();
        other_user.user_id = UserId::new("other").unwrap();
        assert!(!bound(&other_user, &workspace, &user));
        let mut revoked = assignment.clone();
        revoked.revoked = true;
        assert!(!bound(&revoked, &workspace, &user));
        let mut wrong_branch = assignment;
        wrong_branch.scope_node_id = Some(RecordId::new("south").unwrap());
        assert!(!bound(&wrong_branch, &workspace, &user));
    }
}

//! Pure comparison for an already selected synchronous command.
use crate::{
    application::command_metadata::project, domain::effective_authority::AuthorizedWorkContext,
};
use erpx_platform_shared_server::public::BusinessError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServicePartsAuthorityPurpose {
    Read,
    Write,
}
pub(crate) fn required_permission(
    context: &AuthorizedWorkContext,
    purpose: ServicePartsAuthorityPurpose,
) -> Result<&'static str, BusinessError> {
    context.require_permission("finance.read")?;
    match purpose {
        ServicePartsAuthorityPurpose::Write => {
            context.require_permission("finance.write")?;
            Ok("finance.write")
        }
        ServicePartsAuthorityPurpose::Read if context.has_permission("finance.write") => {
            Ok("finance.write")
        }
        ServicePartsAuthorityPurpose::Read => {
            context.require_permission("finance.approve")?;
            Ok("finance.approve")
        }
    }
}
pub(crate) fn same_selected_command(
    a: &AuthorizedWorkContext,
    b: &AuthorizedWorkContext,
) -> Result<bool, BusinessError> {
    let x = a.selection();
    let y = b.selection();
    let p = x.assignment();
    let q = y.assignment();
    let w = x.workspace();
    let z = y.workspace();
    Ok(a.holding_id() == b.holding_id()
        && a.user_id() == b.user_id()
        && a.session_id() == b.session_id()
        && w.company_id == z.company_id
        && w.branch_id == z.branch_id
        && w.department_id == z.department_id
        && w.branch_slug == z.branch_slug
        && w.department_slug == z.department_slug
        && p.id == q.id
        && p.user_id == q.user_id
        && p.company_id == q.company_id
        && p.role == q.role
        && p.modules == q.modules
        && p.scope_kind == q.scope_kind
        && p.scope_node_id == q.scope_node_id
        && p.version == q.version
        && p.valid_from == q.valid_from
        && p.valid_until == q.valid_until
        && p.revoked == q.revoked
        && x.revision() == y.revision()
        && x.role_revision() == y.role_revision()
        && x.expires_at() == y.expires_at()
        && a.expires_at() == b.expires_at()
        && a.modules() == b.modules()
        && a.person_id() == b.person_id()
        && a.principal_id() == b.principal_id()
        && a.person_user_ids == b.person_user_ids
        && a.permissions == b.permissions
        && project(a, None)? == project(b, None)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        effective_authority::CommandIamMetadata,
        permission_catalog::PermissionEdition,
        work_context::{CurrentWorkSelection, WorkAssignmentFact, WorkScopeKind, WorkspaceLineageFact},
    };
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, RecordId, UserId};
    use std::collections::BTreeSet;

    const NOW: i64 = 1_800_000_000_000;

    fn ctx() -> AuthorizedWorkContext {
        let user = UserId::new("user-1").unwrap();
        AuthorizedWorkContext {
            prepared_holding_token: None,
            admitted_access: crate::domain::effective_authority::WorkAuthorizationRequest {
                permission: "finance.write".into(),
                module: None,
                destination: "services/field-service".into(),
                api: true,
            },
            selected_unit: None,
            selected_request: None,
            #[cfg(feature = "directory-ldaps")]
            directory_administration: None,
            holding_id: HoldingId::new("holding-1").unwrap(),
            user_id: user.clone(),
            session_id: RecordId::new("session-1").unwrap(),
            selection: CurrentWorkSelection {
                workspace: WorkspaceLineageFact {
                    company_id: CompanyId::new("company-1").unwrap(),
                    branch_id: None,
                    department_id: None,
                    branch_slug: None,
                    department_slug: None,
                },
                assignment: WorkAssignmentFact {
                    id: AssignmentId::new("assignment-1").unwrap(),
                    user_id: user.clone(),
                    company_id: CompanyId::new("company-1").unwrap(),
                    role: "finance".into(),
                    modules: vec!["finance".into()],
                    scope_kind: WorkScopeKind::Holding,
                    scope_node_id: None,
                    version: 2,
                    valid_from: 0,
                    valid_until: NOW + 3_600_000,
                    revoked: false,
                },
                revision: 5,
                role_revision: 2,
                expires_at: NOW + 60_000,
            },
            beta: false,
            edition: PermissionEdition::Community,
            permissions: BTreeSet::from(["finance.read".to_owned(), "finance.write".to_owned()]),
            grantable_permissions: vec![],
            modules: vec!["finance".to_owned()],
            person_user_ids: BTreeSet::from([user.clone()]),
            person_id: Some(RecordId::new("person-1").unwrap()),
            principal_id: "principal-1".into(),
            identity_version: 3,
            hr_appointment_version: Some(2),
            emergency_until: None,
            expires_at: NOW + 60_000,
            command_iam: CommandIamMetadata {
                person_user_ids: vec![user],
                emergency_until: None,
                role_revision: 2,
                identity_version: 3,
                permissions: vec!["finance.read".into(), "finance.write".into()],
                hr_appointment_version: Some(2),
                grantable_permissions: vec![],
                principal_id: "principal-1".into(),
                person_id: Some(RecordId::new("person-1").unwrap()),
                fresh_until: None,
            },
        }
    }

    #[test]
    fn identical_selection_and_receipt_match() {
        assert_eq!(same_selected_command(&ctx(), &ctx()).unwrap(), true);
    }

    #[test]
    fn mismatched_actor_alias_set_is_rejected() {
        let mut drifted = ctx();
        drifted
            .person_user_ids
            .insert(UserId::new("user-9").unwrap());
        assert_eq!(same_selected_command(&ctx(), &drifted).unwrap(), false);
    }

    #[test]
    fn mismatched_actor_identity_is_rejected() {
        for mutate in [
            (|c: &mut AuthorizedWorkContext| c.principal_id = "principal-2".into())
                as fn(&mut AuthorizedWorkContext),
            (|c| c.person_id = None),
            (|c| {
                c.permissions.insert("finance.approve".into());
            }),
        ] {
            let mut drifted = ctx();
            mutate(&mut drifted);
            assert_eq!(same_selected_command(&ctx(), &drifted).unwrap(), false);
        }
    }
}

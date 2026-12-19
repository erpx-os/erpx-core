use crate::domain::work_context::{
    CurrentWorkSelection, WorkContextRequest, WorkContextSnapshot, assignment_applies,
    context_error,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind, HoldingId};
use std::{future::Future, pin::Pin};
pub type WorkContextFuture<'a, T, E = BusinessError> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;
pub trait CurrentWorkContextPort: Send {
    type Error: From<BusinessError> + Send;
    fn holding_id(&self) -> &HoldingId;
    fn snapshot<'a>(
        &'a mut self,
        request: &'a WorkContextRequest,
        now: i64,
    ) -> WorkContextFuture<'a, WorkContextSnapshot, Self::Error>;
}
/// No fallback assignment, role selection, external refresh or cached authority is used.
/// This proves the selected grant only; it does not produce an authorized business actor.
pub async fn inspect_current_work_selection<P: CurrentWorkContextPort + ?Sized>(
    port: &mut P,
    clock: &(dyn Clock + Sync),
    request: &WorkContextRequest,
) -> Result<CurrentWorkSelection, P::Error> {
    let now = clock.now().get();
    if request.session_expires_at <= now {
        return Err(BusinessError::new(
            FailureKind::Unauthenticated,
            "SESSION_EXPIRED",
            "Sign in again.",
        )
        .into());
    }
    if port.holding_id() != &request.holding_id {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "WORKSPACE_NOT_FOUND",
            "Workspace not found.",
        )
        .into());
    }
    let facts = port.snapshot(request, now).await?;
    validate_current_selection(request, facts, now).map_err(Into::into)
}
fn validate_current_selection(
    request: &WorkContextRequest,
    facts: WorkContextSnapshot,
    now: i64,
) -> Result<CurrentWorkSelection, BusinessError> {
    if facts.session_revoked {
        return Err(BusinessError::new(
            FailureKind::Unauthenticated,
            "SESSION_REVOKED",
            "Sign in again to access this company.",
        ));
    }
    if facts.directory_stale {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "DIRECTORY_ACCESS_UNAVAILABLE",
            "Your directory access needs a successful refresh.",
        ));
    }
    let workspace = facts.workspace.ok_or_else(|| {
        BusinessError::new(
            FailureKind::NotFound,
            "WORKSPACE_NOT_FOUND",
            "Workspace not found.",
        )
    })?;
    if workspace.company_id != request.company_id
        || workspace.branch_slug != request.branch_slug
        || workspace.department_slug != request.department_slug
    {
        return Err(context_error("WORK_CONTEXT_CHANGED"));
    }
    let selection = facts
        .selection
        .ok_or_else(|| context_error("WORK_ROLE_REQUIRED"))?;
    let assignment = facts
        .assignment
        .ok_or_else(|| context_error("WORK_ROLE_UNAVAILABLE"))?;
    if selection.session_id != request.session_id
        || selection.user_id != request.user_id
        || selection.company_id != request.company_id
        || selection.assignment_id.as_ref() != Some(&assignment.id)
        || selection.assignment_version != Some(assignment.version)
        || selection.expires_at <= now
        || assignment.user_id != request.user_id
        || assignment.version <= 0
        || selection.revision < 0
        || assignment.revoked
        || assignment.valid_from > now
        || assignment.valid_until <= now
        || !facts.principal_active
        || !facts.assignment_active
        || !assignment_applies(&assignment, &workspace)
    {
        return Err(context_error("WORK_ROLE_UNAVAILABLE"));
    }
    if request.mutation && request.expected.is_none() {
        return Err(context_error("WORK_CONTEXT_CHANGED"));
    }
    if request.expected.as_ref().is_some_and(|expected| {
        expected.revision != selection.revision
            || expected.assignment_id != assignment.id
            || expected.assignment_version != assignment.version
    }) {
        return Err(context_error("WORK_CONTEXT_CHANGED"));
    }
    let role = facts.role.ok_or_else(|| {
        BusinessError::new(
            FailureKind::Forbidden,
            "ROLE_UNAVAILABLE",
            "This role is unavailable.",
        )
    })?;
    if !role.active
        || role.id != assignment.role
        || role.revision <= 0
        || role.company_id != "*" && role.company_id != request.company_id.as_str()
        || !role.scopes.contains(&assignment.scope_kind)
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ROLE_UNAVAILABLE",
            "This role is unavailable.",
        ));
    }
    Ok(CurrentWorkSelection {
        expires_at: request
            .session_expires_at
            .min(selection.expires_at)
            .min(assignment.valid_until),
        workspace,
        assignment,
        revision: selection.revision,
        role_revision: role.revision,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::work_context::{
        ActiveSelectionFact, ExpectedWorkSelection, PublishedRoleFact, WorkAssignmentFact,
        WorkScopeKind, WorkspaceLineageFact,
    };
    use erpx_platform_shared_server::public::{
        AssignmentId, CompanyId, RecordId, TimestampMillis, UserId,
    };

    struct FixedClock;
    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(1_000)
        }
    }

    fn request() -> WorkContextRequest {
        WorkContextRequest {
            holding_id: HoldingId::new("h001").unwrap(),
            company_id: CompanyId::new("company").unwrap(),
            branch_slug: Some("north".into()),
            department_slug: Some("engineering".into()),
            session_id: RecordId::new("session").unwrap(),
            user_id: UserId::new("user").unwrap(),
            session_expires_at: 2_000,
            expected: Some(ExpectedWorkSelection {
                revision: 7,
                assignment_id: AssignmentId::new("grant").unwrap(),
                assignment_version: 3,
            }),
            mutation: true,
        }
    }

    fn snapshot(scope_kind: WorkScopeKind, scope_node_id: Option<&str>) -> WorkContextSnapshot {
        let request = request();
        WorkContextSnapshot {
            workspace: Some(WorkspaceLineageFact {
                company_id: request.company_id.clone(),
                branch_id: Some(RecordId::new("branch").unwrap()),
                department_id: Some(RecordId::new("department").unwrap()),
                branch_slug: request.branch_slug.clone(),
                department_slug: request.department_slug.clone(),
            }),
            selection: Some(ActiveSelectionFact {
                session_id: request.session_id.clone(),
                user_id: request.user_id.clone(),
                company_id: request.company_id.clone(),
                assignment_id: Some(AssignmentId::new("grant").unwrap()),
                assignment_version: Some(3),
                revision: 7,
                expires_at: 2_000,
            }),
            assignment: Some(WorkAssignmentFact {
                id: AssignmentId::new("grant").unwrap(),
                user_id: request.user_id.clone(),
                company_id: request.company_id.clone(),
                role: "finance_preparer".into(),
                modules: vec!["finance".into()],
                scope_kind,
                scope_node_id: scope_node_id.map(|id| RecordId::new(id).unwrap()),
                version: 3,
                valid_from: 0,
                valid_until: 2_000,
                revoked: false,
            }),
            role: Some(PublishedRoleFact {
                id: "finance_preparer".into(),
                company_id: "*".into(),
                revision: 2,
                active: true,
                scopes: vec![
                    WorkScopeKind::Holding,
                    WorkScopeKind::Branch,
                    WorkScopeKind::Department,
                ],
            }),
            session_revoked: false,
            directory_stale: false,
            principal_active: true,
            assignment_active: true,
        }
    }

    struct Port {
        holding: HoldingId,
        facts: WorkContextSnapshot,
        calls: usize,
    }
    impl Port {
        fn new(facts: WorkContextSnapshot) -> Self {
            Self {
                holding: request().holding_id,
                facts,
                calls: 0,
            }
        }
    }
    impl CurrentWorkContextPort for Port {
        type Error = BusinessError;
        fn holding_id(&self) -> &HoldingId {
            &self.holding
        }
        fn snapshot<'a>(
            &'a mut self,
            _: &'a WorkContextRequest,
            _: i64,
        ) -> WorkContextFuture<'a, WorkContextSnapshot> {
            self.calls += 1;
            Box::pin(async move { Ok(self.facts.clone()) })
        }
    }

    fn company_only(request: &mut WorkContextRequest, port: &mut Port) {
        request.branch_slug = None;
        request.department_slug = None;
        let workspace = port.facts.workspace.as_mut().unwrap();
        workspace.branch_id = None;
        workspace.department_id = None;
        workspace.branch_slug = None;
        workspace.department_slug = None;
    }

    #[tokio::test]
    async fn branch_scoped_login_requires_its_branch_node() {
        let mut exact = Port::new(snapshot(WorkScopeKind::Branch, Some("branch")));
        let result = inspect_current_work_selection(&mut exact, &FixedClock, &request())
            .await
            .unwrap();
        assert_eq!(result.assignment().scope_kind, WorkScopeKind::Branch);
        assert_eq!(result.expires_at(), 2_000);
        for node in [None, Some("other-branch")] {
            let mut port = Port::new(snapshot(WorkScopeKind::Branch, node));
            let error = inspect_current_work_selection(&mut port, &FixedClock, &request())
                .await
                .unwrap_err();
            assert_eq!(error.code, "WORK_ROLE_UNAVAILABLE");
        }
        let mut request = request();
        let mut port = Port::new(snapshot(WorkScopeKind::Branch, Some("branch")));
        company_only(&mut request, &mut port);
        let error = inspect_current_work_selection(&mut port, &FixedClock, &request)
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORK_ROLE_UNAVAILABLE");
    }

    #[tokio::test]
    async fn holding_scoped_login_applies_across_the_organization() {
        let mut branched = Port::new(snapshot(WorkScopeKind::Holding, None));
        let result = inspect_current_work_selection(&mut branched, &FixedClock, &request())
            .await
            .unwrap();
        assert_eq!(result.assignment().scope_kind, WorkScopeKind::Holding);
        let mut company_request = request();
        let mut company = Port::new(snapshot(WorkScopeKind::Holding, None));
        company_only(&mut company_request, &mut company);
        assert!(
            inspect_current_work_selection(&mut company, &FixedClock, &company_request)
                .await
                .is_ok()
        );
        let mut foreign = Port::new(snapshot(WorkScopeKind::Holding, None));
        foreign.facts.assignment.as_mut().unwrap().company_id = CompanyId::new("foreign").unwrap();
        let error = inspect_current_work_selection(&mut foreign, &FixedClock, &request())
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORK_ROLE_UNAVAILABLE");
    }

    #[tokio::test]
    async fn expired_selection_or_assignment_never_passes_at_login_time_checks() {
        for field in 0..6 {
            let mut port = Port::new(snapshot(WorkScopeKind::Branch, Some("branch")));
            match field {
                0 => port.facts.selection.as_mut().unwrap().expires_at = 1_000,
                1 => port.facts.selection.as_mut().unwrap().expires_at = 999,
                2 => port.facts.assignment.as_mut().unwrap().valid_until = 1_000,
                3 => port.facts.assignment.as_mut().unwrap().valid_until = 999,
                4 => port.facts.assignment.as_mut().unwrap().valid_from = 1_001,
                _ => port.facts.assignment.as_mut().unwrap().valid_from = 1_000,
            };
            let result = inspect_current_work_selection(&mut port, &FixedClock, &request()).await;
            if field == 5 {
                assert!(result.is_ok());
            } else {
                assert_eq!(result.unwrap_err().code, "WORK_ROLE_UNAVAILABLE");
            }
        }
    }

    #[tokio::test]
    async fn mutation_requires_current_expected_stamps() {
        let mut current = Port::new(snapshot(WorkScopeKind::Branch, Some("branch")));
        assert!(
            inspect_current_work_selection(&mut current, &FixedClock, &request())
                .await
                .is_ok()
        );
        let mut missing = request();
        missing.expected = None;
        let mut stale_revision = request();
        stale_revision.expected.as_mut().unwrap().revision = 6;
        let mut stale_assignment = request();
        stale_assignment.expected.as_mut().unwrap().assignment_id =
            AssignmentId::new("other-grant").unwrap();
        let mut stale_version = request();
        stale_version.expected.as_mut().unwrap().assignment_version = 2;
        for candidate in [missing, stale_revision, stale_assignment, stale_version] {
            let mut port = Port::new(snapshot(WorkScopeKind::Branch, Some("branch")));
            let error = inspect_current_work_selection(&mut port, &FixedClock, &candidate)
                .await
                .unwrap_err();
            assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
    }

    #[tokio::test]
    async fn expired_login_session_is_refused_without_a_snapshot() {
        for session_expires_at in [999, 1_000] {
            let mut request = request();
            request.session_expires_at = session_expires_at;
            let mut port = Port::new(snapshot(WorkScopeKind::Branch, Some("branch")));
            let error = inspect_current_work_selection(&mut port, &FixedClock, &request)
                .await
                .unwrap_err();
            assert_eq!(error.code, "SESSION_EXPIRED");
            assert_eq!(error.kind, FailureKind::Unauthenticated);
            assert_eq!(port.calls, 0);
        }
    }
}

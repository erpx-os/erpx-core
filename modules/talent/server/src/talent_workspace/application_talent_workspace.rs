//! Talent workspace use case.
//!
//! Native successor of the retained TypeScript `createTalentWorkspace`
//! (`application/talent.ts`) over the `talent_rd_workspace_*` list
//! reads and the `talent_rd_recruiter_references` people read. The
//! retained composition authorized the actor, ran the four reads and
//! returned `{ requisitions, candidates, applications, people,
//! actorId, canReview: true }`; this use case preserves that shape
//! and its denial behaviour exactly: unlike the work queue, an
//! authorization denial or an owner-read refusal propagates as an
//! error — the retained workspace had no catch that degraded to
//! empty lists — while a stale context and any other failure
//! propagate the same way. Every row is validated before the
//! workspace reaches the caller.
//!
//! Visibility is the retained `access` gate: `records.read` plus
//! `records.review` on the selected context (the candidate-data
//! reviewer gate), re-decided here from the actor's permissions.
//! Row scope (Company, and branch/department when the actor is
//! scoped) is bound by the repository from the same actor, exactly
//! as the retained adapter bound `[companyId, branchId, branchId,
//! departmentId, departmentId]` / `[companyId]`.
//!
//! Two retained `talentWorkspace` wrapper gates are binding concerns,
//! not re-decided here, mirroring the `talent_work` public surface:
//! the `talent` module gate (the actor carries permissions and
//! scope, not modules) and the four-capability purchased-history
//! list gate (`withTalentPurchasedRead` over `recruit.positions`,
//! `recruit.candidates`, `recruit.applications`, `recruit.offers`,
//! plus the `canWrite`/`purchases` additions from
//! `talentPurchaseControls`). No registered plan expresses that
//! list gate — `talent_rd_workspace_record_read` guards one record —
//! so the binding must apply its purchased-history check before
//! invoking this read and surface denial as an error, never rows.

use crate::requisition::domain_requisition::{RequisitionRow, TalentActor};
use crate::talent_workspace::domain_talent_workspace::{
    TalentWorkspace, WorkspaceApplicationRow, WorkspaceCandidateRow, WorkspacePersonRow,
};
use erpx_platform_shared_server::public::BusinessError;
use std::future::Future;
use std::pin::Pin;

pub type TalentWorkspaceFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner port for the four workspace list reads. Implementations
/// execute the registered plans on the caller's unit with the
/// actor's Company/branch/department scope and return the visible
/// rows in each plan's order (`updated_at DESC`; people by name).
/// `people` binds the same `now_ms` instant twice, as the retained
/// adapter bound `Date.now()` twice for the assignment/principal
/// activity witnesses.
pub trait TalentWorkspaceRead: Send + Sync {
    fn requisitions<'a>(
        &'a mut self,
        actor: &'a TalentActor,
    ) -> TalentWorkspaceFuture<'a, Vec<RequisitionRow>>;
    fn candidates<'a>(
        &'a mut self,
        actor: &'a TalentActor,
    ) -> TalentWorkspaceFuture<'a, Vec<WorkspaceCandidateRow>>;
    fn applications<'a>(
        &'a mut self,
        actor: &'a TalentActor,
    ) -> TalentWorkspaceFuture<'a, Vec<WorkspaceApplicationRow>>;
    fn people<'a>(
        &'a mut self,
        actor: &'a TalentActor,
        now_ms: i64,
    ) -> TalentWorkspaceFuture<'a, Vec<WorkspacePersonRow>>;
}

/// The retained `createTalentWorkspace` composition: authorize, then
/// read the four scoped lists and assemble the workspace. Denial and
/// every read failure propagate; every row is validated before the
/// workspace reaches the caller.
pub async fn talent_workspace<R: TalentWorkspaceRead>(
    repository: &mut R,
    actor: &TalentActor,
    now: i64,
) -> Result<TalentWorkspace, BusinessError> {
    actor.require_read(now)?;
    let requisitions = repository.requisitions(actor).await?;
    let candidates = repository.candidates(actor).await?;
    let applications = repository.applications(actor).await?;
    let people = repository.people(actor, now).await?;
    let workspace = TalentWorkspace::assemble(
        actor.user_id.as_str(),
        requisitions,
        candidates,
        applications,
        people,
    );
    workspace.validate_source()?;
    Ok(workspace)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::requisition::domain_requisition::RequisitionRow;
    use crate::talent_workspace::domain_talent_workspace::source_invalid;
    use erpx_platform_shared_server::public::{
        AssignmentId, CompanyId, FailureKind, HoldingId, RecordId, UserId,
    };
    use std::sync::Mutex;

    const NOW: i64 = 1_800_000_000_000;

    fn actor(permissions: &[&str]) -> TalentActor {
        TalentActor {
            user_id: UserId::new("recruiter").unwrap(),
            holding_id: HoldingId::new("h001").unwrap(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: Some(RecordId::new("branch-1").unwrap()),
            department_id: None,
            assignment_id: AssignmentId::new("assignment-recruiter").unwrap(),
            role: Some("people_manager".into()),
            authority_revision: Some(3),
            assignment_version: Some(2),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            expires_at: NOW + 60_000,
        }
    }

    fn requisition() -> RequisitionRow {
        RequisitionRow {
            id: "req-1".into(),
            company_id: "company".into(),
            branch_id: "branch-1".into(),
            department_id: None,
            job_title: "Service specialist".into(),
            openings: 2,
            target_start_date: "2030-01-15".into(),
            description: "Cover the front desk.".into(),
            status: "open".into(),
            created_by: "recruiter".into(),
            reviewed_by: None,
            version: 1,
            created_at: 100,
            updated_at: 200,
        }
    }

    fn candidate() -> WorkspaceCandidateRow {
        WorkspaceCandidateRow {
            id: "cand-1".into(),
            legal_name: "Anong Candidate".into(),
            email: "anong@example.test".into(),
            phone: None,
            retention_until: "2030-06-30".into(),
            status: "active".into(),
            version: 1,
            updated_at: 200,
        }
    }

    fn application() -> WorkspaceApplicationRow {
        WorkspaceApplicationRow {
            id: "app-1".into(),
            company_id: "company".into(),
            requisition_id: "req-1".into(),
            requisition_version: 1,
            candidate_id: "cand-1".into(),
            status: "applied".into(),
            owner_id: "recruiter".into(),
            created_by: "recruiter".into(),
            version: 1,
            created_at: 100,
            updated_at: 300,
            job_title: "Service specialist".into(),
            candidate_name: "Anong Candidate".into(),
            candidate_status: "active".into(),
            owner_eligible: true,
            interview_starts_at: None,
            interview_ends_at: None,
        }
    }

    fn person() -> WorkspacePersonRow {
        WorkspacePersonRow {
            id: "recruiter".into(),
            name: "R Bandar".into(),
        }
    }

    struct Fake {
        calls: Mutex<Vec<&'static str>>,
        seen_now: Mutex<Option<i64>>,
        fail: Option<BusinessError>,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                seen_now: Mutex::new(None),
                fail: None,
            }
        }
        fn failing(error: BusinessError) -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                seen_now: Mutex::new(None),
                fail: Some(error),
            }
        }
        fn step(&self, name: &'static str) -> Result<(), BusinessError> {
            self.calls.lock().unwrap().push(name);
            match &self.fail {
                Some(error) => Err(BusinessError::new(
                    error.kind,
                    error.code.clone(),
                    error.message.clone(),
                )),
                None => Ok(()),
            }
        }
    }

    impl TalentWorkspaceRead for Fake {
        fn requisitions<'a>(
            &'a mut self,
            _actor: &'a TalentActor,
        ) -> TalentWorkspaceFuture<'a, Vec<RequisitionRow>> {
            let step = self.step("requisitions");
            Box::pin(async move {
                step?;
                Ok(vec![requisition()])
            })
        }
        fn candidates<'a>(
            &'a mut self,
            _actor: &'a TalentActor,
        ) -> TalentWorkspaceFuture<'a, Vec<WorkspaceCandidateRow>> {
            let step = self.step("candidates");
            Box::pin(async move {
                step?;
                Ok(vec![candidate()])
            })
        }
        fn applications<'a>(
            &'a mut self,
            _actor: &'a TalentActor,
        ) -> TalentWorkspaceFuture<'a, Vec<WorkspaceApplicationRow>> {
            let step = self.step("applications");
            Box::pin(async move {
                step?;
                Ok(vec![application()])
            })
        }
        fn people<'a>(
            &'a mut self,
            _actor: &'a TalentActor,
            now_ms: i64,
        ) -> TalentWorkspaceFuture<'a, Vec<WorkspacePersonRow>> {
            *self.seen_now.lock().unwrap() = Some(now_ms);
            let step = self.step("people");
            Box::pin(async move {
                step?;
                Ok(vec![person()])
            })
        }
    }

    #[tokio::test]
    async fn authorized_actor_returns_the_retained_workspace_shape() {
        let mut fake = Fake::new();
        let who = actor(&["records.read", "records.review"]);
        let workspace = talent_workspace(&mut fake, &who, NOW).await.unwrap();
        assert_eq!(workspace.actor_id, "recruiter");
        assert!(workspace.can_review);
        assert_eq!(workspace.requisitions, vec![requisition()]);
        assert_eq!(workspace.candidates, vec![candidate()]);
        assert_eq!(workspace.applications, vec![application()]);
        assert_eq!(workspace.people, vec![person()]);
        assert_eq!(
            *fake.calls.lock().unwrap(),
            vec!["requisitions", "candidates", "applications", "people"]
        );
        assert_eq!(*fake.seen_now.lock().unwrap(), Some(NOW));
    }

    #[tokio::test]
    async fn denial_propagates_without_reading() {
        let mut fake = Fake::new();
        let claimant = actor(&["records.read"]);
        let error = talent_workspace(&mut fake, &claimant, NOW)
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "TALENT_PRIVACY_FORBIDDEN");
        assert!(fake.calls.lock().unwrap().is_empty());

        let mut fake = Fake::new();
        let mut stale = actor(&["records.read", "records.review"]);
        stale.expires_at = NOW;
        let error = talent_workspace(&mut fake, &stale, NOW).await.unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert!(fake.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn read_failures_propagate() {
        let failure = BusinessError::new(
            FailureKind::Unavailable,
            "TALENT_WORKSPACE_SOURCE_INVALID",
            "The Talent workspace source is not available.",
        );
        let mut fake = Fake::failing(failure.clone());
        let who = actor(&["records.read", "records.review"]);
        assert_eq!(talent_workspace(&mut fake, &who, NOW).await, Err(failure));
    }

    #[tokio::test]
    async fn malformed_rows_fail_closed() {
        struct Bad;
        impl TalentWorkspaceRead for Bad {
            fn requisitions<'a>(
                &'a mut self,
                _actor: &'a TalentActor,
            ) -> TalentWorkspaceFuture<'a, Vec<RequisitionRow>> {
                Box::pin(async move { Ok(Vec::new()) })
            }
            fn candidates<'a>(
                &'a mut self,
                _actor: &'a TalentActor,
            ) -> TalentWorkspaceFuture<'a, Vec<WorkspaceCandidateRow>> {
                Box::pin(async move {
                    let mut row = candidate();
                    row.status = "pending".into();
                    Ok(vec![row])
                })
            }
            fn applications<'a>(
                &'a mut self,
                _actor: &'a TalentActor,
            ) -> TalentWorkspaceFuture<'a, Vec<WorkspaceApplicationRow>> {
                Box::pin(async move { Ok(Vec::new()) })
            }
            fn people<'a>(
                &'a mut self,
                _actor: &'a TalentActor,
                _now_ms: i64,
            ) -> TalentWorkspaceFuture<'a, Vec<WorkspacePersonRow>> {
                Box::pin(async move { Ok(Vec::new()) })
            }
        }

        let mut bad = Bad;
        let who = actor(&["records.read", "records.review"]);
        assert_eq!(
            talent_workspace(&mut bad, &who, NOW).await,
            Err(source_invalid())
        );
    }
}

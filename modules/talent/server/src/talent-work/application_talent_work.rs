//! Talent work-queue use case.
//!
//! Native successor of the retained TypeScript `createTalentWork`
//! (`application/talent.ts`) over the `talent_rd_work_applications`
//! owner read. The retained composition caught every authorization
//! failure and returned an empty queue, and the retained `talentWork`
//! adapter mapped 403/404 owner refusals to an empty queue; this use
//! case preserves that binding convention: a `Forbidden`/`NotFound`
//! refusal — from the actor's permissions or from the owner read —
//! arrives as an empty row list, never as an error. Any other failure
//! (stale context, unavailable source, malformed row) propagates so
//! the Work Projection snapshot can degrade or fail by its own policy.
//!
//! Visibility is the retained `access` gate: `records.read` plus
//! `records.review` on the selected context (the candidate-data
//! reviewer gate). The `talent` module gate of the retained adapter is
//! a Work Projection binding concern — it inspects the caller's
//! module list before this read is invoked — because [`TalentActor`]
//! carries permissions and scope, not modules. Row scope (Company,
//! and branch/department when the actor is scoped) is bound by the
//! repository from the same actor; ownership only changes the
//! presented queue/relationship, never row visibility.

use crate::requisition::domain_requisition::TalentActor;
use crate::talent_work::domain_talent_work::TalentWorkRow;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::future::Future;
use std::pin::Pin;

pub type TalentWorkFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner port for the open-application work rows. Implementations
/// execute the registered `talent_rd_work_applications` plan on the
/// caller's unit with the actor's Company/branch/department scope;
/// they return the visible rows in the plan's order (updated_at DESC).
pub trait TalentWorkRead: Send + Sync {
    fn work_rows<'a>(
        &'a mut self,
        actor: &'a TalentActor,
    ) -> TalentWorkFuture<'a, Vec<TalentWorkRow>>;
}

fn is_owner_refusal(error: &BusinessError) -> bool {
    matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound)
}

/// The retained `createTalentWork` composition: authorize, then map
/// the scoped open-application rows. Authorization denial and owner
/// 403/404 refusals return an empty queue; every row is validated
/// before it reaches the caller.
pub async fn talent_work<R: TalentWorkRead>(
    repository: &mut R,
    actor: &TalentActor,
    now: i64,
) -> Result<Vec<TalentWorkRow>, BusinessError> {
    if let Err(error) = actor.require_read(now) {
        if is_owner_refusal(&error) {
            return Ok(Vec::new());
        }
        return Err(error);
    }
    let rows = match repository.work_rows(actor).await {
        Ok(rows) => rows,
        Err(error) if is_owner_refusal(&error) => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    for row in &rows {
        row.validate_source()?;
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::requisition::domain_requisition::TalentActor;
    use crate::talent_work::domain_talent_work::source_invalid;
    use erpx_platform_shared_server::public::{
        AssignmentId, CompanyId, HoldingId, RecordId, UserId,
    };
    use std::sync::Mutex;

    const NOW: i64 = 1_800_000_000_000;

    fn actor(permissions: &[&str], branch: Option<&str>) -> TalentActor {
        TalentActor {
            user_id: UserId::new("recruiter").unwrap(),
            holding_id: HoldingId::new("h001").unwrap(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: branch.map(|value| RecordId::new(value).unwrap()),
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

    fn row() -> TalentWorkRow {
        TalentWorkRow {
            id: "app-1".into(),
            candidate_name: "Anong Candidate".into(),
            job_title: "Service specialist".into(),
            status: "applied".into(),
            owner_id: "recruiter".into(),
            owner_eligible: true,
            updated_at: 100,
        }
    }

    struct Fake {
        result: Result<Vec<TalentWorkRow>, BusinessError>,
        calls: Mutex<usize>,
        seen_branch: Mutex<Option<Option<String>>>,
    }

    impl Fake {
        fn new(result: Result<Vec<TalentWorkRow>, BusinessError>) -> Self {
            Self {
                result,
                calls: Mutex::new(0),
                seen_branch: Mutex::new(None),
            }
        }
    }

    impl TalentWorkRead for Fake {
        fn work_rows<'a>(
            &'a mut self,
            actor: &'a TalentActor,
        ) -> TalentWorkFuture<'a, Vec<TalentWorkRow>> {
            *self.calls.lock().unwrap() += 1;
            *self.seen_branch.lock().unwrap() = Some(
                actor
                    .branch_id
                    .as_ref()
                    .map(|value| value.as_str().to_owned()),
            );
            let result = std::mem::replace(&mut self.result, Ok(Vec::new()));
            Box::pin(async move { result })
        }
    }

    #[tokio::test]
    async fn authorized_actor_returns_scoped_rows() {
        let mut fake = Fake::new(Ok(vec![row()]));
        let who = actor(&["records.read", "records.review"], Some("branch-1"));
        let rows = talent_work(&mut fake, &who, NOW).await.unwrap();
        assert_eq!(rows, vec![row()]);
        assert_eq!(*fake.calls.lock().unwrap(), 1);
        assert_eq!(
            *fake.seen_branch.lock().unwrap(),
            Some(Some("branch-1".to_owned()))
        );
    }

    #[tokio::test]
    async fn privacy_denial_returns_empty_without_reading() {
        let mut fake = Fake::new(Ok(vec![row()]));
        let claimant = actor(&["records.read"], Some("branch-1"));
        assert!(
            talent_work(&mut fake, &claimant, NOW)
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(*fake.calls.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn owner_refusal_maps_to_empty_and_other_failures_propagate() {
        let mut fake = Fake::new(Err(BusinessError::new(
            FailureKind::Forbidden,
            "TALENT_PRIVACY_FORBIDDEN",
            "Candidate data requires Talent reviewer access.",
        )));
        let who = actor(&["records.read", "records.review"], None);
        assert!(talent_work(&mut fake, &who, NOW).await.unwrap().is_empty());

        let mut fake = Fake::new(Err(BusinessError::new(
            FailureKind::Unavailable,
            "TALENT_WORK_SOURCE_INVALID",
            "The Talent work source is not available.",
        )));
        assert_eq!(
            talent_work(&mut fake, &who, NOW).await,
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "TALENT_WORK_SOURCE_INVALID",
                "The Talent work source is not available.",
            ))
        );
    }

    #[tokio::test]
    async fn malformed_rows_fail_closed() {
        let mut bad = row();
        bad.status = "accepted".into();
        let mut fake = Fake::new(Ok(vec![bad]));
        let who = actor(&["records.read", "records.review"], None);
        assert_eq!(
            talent_work(&mut fake, &who, NOW).await,
            Err(source_invalid())
        );
    }
}

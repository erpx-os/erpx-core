//! Native Benefits election work-queue use case.
//!
//! Native successor of the retained TypeScript `benefitWork` over the
//! native workspace: the actor policy (`records.read`, the `benefits`
//! module, work-context freshness), the `people.benefits` history
//! entitlement, the current worker resolution, the reviewer/self election
//! scope and the People legal-name projection are exactly the workspace
//! read's; the rows are then validated and pre-filtered
//! (`released`/`cancelled` excluded) by the domain.
//!
//! The retained adapter caught every 403/404 workspace refusal and
//! returned an empty queue; this use case preserves that owner convention:
//! a `Forbidden`/`NotFound` refusal — from the actor policy, the history
//! entitlement, the People ports or the owner read — arrives as empty
//! rows, never as an error. Any other failure (stale context, unavailable
//! or malformed source) propagates so the Work Projection snapshot can
//! degrade or fail by its own policy.
//!
//! Purchase facts stay binding-supplied through the existing
//! [`BenefitsEntitlementPort`]: this owner never reads Commercial tables.
//! The returned [`BenefitWorkRows`] carries the workspace purchase
//! settle-existing fact (`None` when enforcement is disabled or the read
//! was denied before the entitlement was resolved) for the caller's
//! retained redaction; the `!beta`/module job gates of the Work
//! Projection snapshot remain binding concerns inspected before this read
//! is invoked.
use crate::application::workspace::{BenefitsEntitlementPort, BenefitsFuture, BenefitsPeoplePort};
use crate::domain::benefit_work::{
    apply_work_employee_names, settle_existing_of, validate_dependent_work_rows,
    validate_work_rows, BenefitDependentWorkRows, BenefitWorkDependentRow, BenefitWorkElectionRow,
    BenefitWorkRows,
};
use crate::domain::workspace::{BenefitsActor, DEPENDENT_LIMIT, ELECTION_LIMIT};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use std::collections::BTreeSet;

/// Owner port for the workspace election work rows. Implementations read
/// only Benefits election rows (plus the joined plan name) on the caller's
/// retained serializable Holding transaction, in workspace order
/// (`updated_at DESC, id`), Company-scoped and either reviewer-scoped
/// (`person_id` is `None`) or bound to the actor's current worker Person.
/// People names and package entitlement arrive through their own ports.
pub trait BenefitsWorkRepository: Send {
    fn work_elections<'a>(
        &'a mut self,
        company: &'a CompanyId,
        person_id: Option<&'a str>,
        reviewer: bool,
        limit: usize,
    ) -> BenefitsFuture<'a, Vec<BenefitWorkElectionRow>, BusinessError>;
}

/// Owner port for the dependent work rows. Implementations read only
/// Benefits dependent rows on the caller's retained serializable
/// Holding transaction, in workspace order (`updated_at DESC, id`),
/// Company-scoped and bound to one Person. Unlike elections there is
/// no reviewer widening: the retained workspace dependent read was
/// always the current worker's own dependents, for reviewers too.
pub trait BenefitsDependentWorkRepository: Send {
    fn work_dependents<'a>(
        &'a mut self,
        company: &'a CompanyId,
        person_id: &'a str,
        limit: usize,
    ) -> BenefitsFuture<'a, Vec<BenefitWorkDependentRow>, BusinessError>;
}

fn is_owner_refusal(error: &BusinessError) -> bool {
    matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound)
}

/// The retained `benefitWork` composition over the workspace elections.
pub async fn benefit_work<R, P, E>(
    actor: &BenefitsActor,
    repository: &mut R,
    people: &mut P,
    entitlement: &mut E,
    now: TimestampMillis,
) -> Result<BenefitWorkRows, BusinessError>
where
    R: BenefitsWorkRepository,
    P: BenefitsPeoplePort,
    E: BenefitsEntitlementPort,
    P::Error: Into<BusinessError>,
    E::Error: Into<BusinessError>,
{
    if let Err(error) = actor.require_workspace(now) {
        if is_owner_refusal(&error) {
            return Ok(BenefitWorkRows::empty(None));
        }
        return Err(error);
    }
    let entitlement = match entitlement.entitlement(actor.company_id.as_str()).await {
        Ok(entitlement) => entitlement,
        Err(error) => {
            let error: BusinessError = error.into();
            if is_owner_refusal(&error) {
                return Ok(BenefitWorkRows::empty(None));
            }
            return Err(error);
        }
    };
    let settle_existing = settle_existing_of(entitlement.purchase().as_ref());
    if let Err(error) = entitlement.require_history() {
        if is_owner_refusal(&error) {
            return Ok(BenefitWorkRows::empty(settle_existing));
        }
        return Err(error);
    }
    let worker = match people.worker(&actor.company_id, &actor.user_id).await {
        Ok(worker) => worker,
        Err(error) => {
            let error: BusinessError = error.into();
            if is_owner_refusal(&error) {
                return Ok(BenefitWorkRows::empty(settle_existing));
            }
            return Err(error);
        }
    };
    if let Some(worker) = &worker {
        worker.validate()?;
    }
    let reviewer = actor.can_review();
    let mut rows = match repository
        .work_elections(
            &actor.company_id,
            if reviewer {
                None
            } else {
                worker.as_ref().map(|value| value.person_id.as_str())
            },
            reviewer,
            ELECTION_LIMIT + 1,
        )
        .await
    {
        Ok(rows) => rows,
        Err(error) if is_owner_refusal(&error) => {
            return Ok(BenefitWorkRows::empty(settle_existing));
        }
        Err(error) => return Err(error),
    };
    let person_ids = rows
        .iter()
        .map(|row| row.election.person_id.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    if !person_ids.is_empty() {
        let names = match people.employee_names(&actor.company_id, &person_ids).await {
            Ok(names) => names,
            Err(error) => {
                let error: BusinessError = error.into();
                if is_owner_refusal(&error) {
                    return Ok(BenefitWorkRows::empty(settle_existing));
                }
                return Err(error);
            }
        };
        apply_work_employee_names(&mut rows, names)?;
    }
    let rows = validate_work_rows(actor, worker.as_ref(), reviewer, rows)?;
    Ok(BenefitWorkRows {
        rows,
        settle_existing,
    })
}

/// The retained workspace dependents read as a bounded work port: the
/// same actor policy, history entitlement and current-worker resolution
/// as [`benefit_work`], but the rows are always the worker's own
/// dependents (no reviewer widening, no status filter, no People name
/// projection — dependent rows carry their own names). Owner
/// 403/404 refusals arrive as empty rows exactly as in [`benefit_work`];
/// a missing worker is empty without reading, mirroring the workspace
/// dependents leg.
pub async fn benefit_dependents_work<R, P, E>(
    actor: &BenefitsActor,
    repository: &mut R,
    people: &mut P,
    entitlement: &mut E,
    now: TimestampMillis,
) -> Result<BenefitDependentWorkRows, BusinessError>
where
    R: BenefitsDependentWorkRepository,
    P: BenefitsPeoplePort,
    E: BenefitsEntitlementPort,
    P::Error: Into<BusinessError>,
    E::Error: Into<BusinessError>,
{
    if let Err(error) = actor.require_workspace(now) {
        if is_owner_refusal(&error) {
            return Ok(BenefitDependentWorkRows::empty(None));
        }
        return Err(error);
    }
    let entitlement = match entitlement.entitlement(actor.company_id.as_str()).await {
        Ok(entitlement) => entitlement,
        Err(error) => {
            let error: BusinessError = error.into();
            if is_owner_refusal(&error) {
                return Ok(BenefitDependentWorkRows::empty(None));
            }
            return Err(error);
        }
    };
    let settle_existing = settle_existing_of(entitlement.purchase().as_ref());
    if let Err(error) = entitlement.require_history() {
        if is_owner_refusal(&error) {
            return Ok(BenefitDependentWorkRows::empty(settle_existing));
        }
        return Err(error);
    }
    let worker = match people.worker(&actor.company_id, &actor.user_id).await {
        Ok(worker) => worker,
        Err(error) => {
            let error: BusinessError = error.into();
            if is_owner_refusal(&error) {
                return Ok(BenefitDependentWorkRows::empty(settle_existing));
            }
            return Err(error);
        }
    };
    if let Some(worker) = &worker {
        worker.validate()?;
    }
    let Some(worker) = &worker else {
        return Ok(BenefitDependentWorkRows::empty(settle_existing));
    };
    let rows = match repository
        .work_dependents(
            &actor.company_id,
            worker.person_id.as_str(),
            DEPENDENT_LIMIT + 1,
        )
        .await
    {
        Ok(rows) => rows,
        Err(error) if is_owner_refusal(&error) => {
            return Ok(BenefitDependentWorkRows::empty(settle_existing));
        }
        Err(error) => return Err(error),
    };
    let rows = validate_dependent_work_rows(actor, Some(worker), rows)?;
    Ok(BenefitDependentWorkRows {
        rows,
        settle_existing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::workspace::BenefitsFuture;
    use crate::domain::workspace::{BenefitElectionRow, BenefitsEntitlement, BenefitsWorker};
    use erpx_platform_shared_server::public::CompanyId;
    use std::sync::Mutex;

    const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

    fn actor(permissions: &[&str], modules: &[&str]) -> BenefitsActor {
        BenefitsActor {
            user_id: "owner".into(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: Some(
                erpx_platform_shared_server::public::RecordId::new("branch-1").unwrap(),
            ),
            department_id: None,
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            modules: modules.iter().map(|value| (*value).to_owned()).collect(),
            work_context: "a".repeat(64),
            expires_at: NOW.get() + 60_000,
        }
    }

    fn reviewer() -> BenefitsActor {
        actor(&["records.read", "benefits.review"], &["benefits"])
    }

    fn worker() -> BenefitsWorker {
        BenefitsWorker {
            person_id: "person-owner".into(),
            engagement_id: "engagement-owner".into(),
        }
    }

    fn election(
        id: &str,
        person_id: &str,
        status: &str,
        updated_at: i64,
    ) -> BenefitWorkElectionRow {
        BenefitWorkElectionRow {
            election: BenefitElectionRow {
                id: id.into(),
                company_id: "company".into(),
                person_id: person_id.into(),
                engagement_id: "engagement-owner".into(),
                plan_id: "plan-family".into(),
                plan_name: "Family medical plan".into(),
                employee_name: String::new(),
                plan_version: 1,
                window_id: "window-annual".into(),
                window_version: 1,
                coverage_type: "family".into(),
                currency: "THB".into(),
                employee_deduction_minor: 12_550,
                employer_cost_minor: 30_000,
                effective_from: "2027-01-01".into(),
                effective_to: Some("2027-12-31".into()),
                status: status.into(),
                version: 1,
                created_at: 10,
                updated_at,
            },
            acknowledged_by: None,
        }
    }

    struct FakeRepo {
        result: Result<Vec<BenefitWorkElectionRow>, BusinessError>,
        calls: Mutex<usize>,
        seen: Mutex<Option<(Option<String>, bool, usize)>>,
    }

    impl FakeRepo {
        fn new(result: Result<Vec<BenefitWorkElectionRow>, BusinessError>) -> Self {
            Self {
                result,
                calls: Mutex::new(0),
                seen: Mutex::new(None),
            }
        }
    }

    impl BenefitsWorkRepository for FakeRepo {
        fn work_elections<'a>(
            &'a mut self,
            _company: &'a CompanyId,
            person_id: Option<&'a str>,
            reviewer: bool,
            limit: usize,
        ) -> BenefitsFuture<'a, Vec<BenefitWorkElectionRow>, BusinessError> {
            *self.calls.lock().unwrap() += 1;
            *self.seen.lock().unwrap() = Some((person_id.map(str::to_owned), reviewer, limit));
            let result = std::mem::replace(&mut self.result, Ok(Vec::new()));
            Box::pin(async move { result })
        }
    }

    struct FakePeople {
        worker: Option<BenefitsWorker>,
        names: Vec<(String, String)>,
        calls: Mutex<usize>,
    }

    impl FakePeople {
        fn standard() -> Self {
            Self {
                worker: Some(worker()),
                names: vec![
                    ("person-owner".into(), "Synthetic Owner".into()),
                    ("person-other".into(), "Synthetic Other".into()),
                ],
                calls: Mutex::new(0),
            }
        }
    }

    impl BenefitsPeoplePort for FakePeople {
        type Error = BusinessError;

        fn worker<'a>(
            &'a mut self,
            _: &'a CompanyId,
            _: &'a str,
        ) -> BenefitsFuture<'a, Option<BenefitsWorker>, Self::Error> {
            Box::pin(async move { Ok(self.worker.clone()) })
        }

        fn employee_names<'a>(
            &'a mut self,
            _: &'a CompanyId,
            person_ids: &'a [String],
        ) -> BenefitsFuture<'a, Vec<(String, String)>, Self::Error> {
            *self.calls.lock().unwrap() += 1;
            let names = self
                .names
                .iter()
                .filter(|(id, _)| person_ids.iter().any(|wanted| wanted == id))
                .cloned()
                .collect();
            Box::pin(async move { Ok(names) })
        }
    }

    struct FakeEntitlement {
        result: Result<BenefitsEntitlement, BusinessError>,
        calls: Mutex<usize>,
    }

    impl FakeEntitlement {
        fn allowed() -> Self {
            Self {
                result: Ok(BenefitsEntitlement {
                    enforced: true,
                    history_allowed: true,
                    new_work: true,
                    settle_existing: false,
                    revision: "7".into(),
                }),
                calls: Mutex::new(0),
            }
        }
    }

    impl BenefitsEntitlementPort for FakeEntitlement {
        type Error = BusinessError;

        fn entitlement<'a>(
            &'a mut self,
            _: &'a str,
        ) -> BenefitsFuture<'a, BenefitsEntitlement, Self::Error> {
            *self.calls.lock().unwrap() += 1;
            let result = std::mem::replace(
                &mut self.result,
                Ok(BenefitsEntitlement {
                    enforced: false,
                    history_allowed: true,
                    new_work: true,
                    settle_existing: true,
                    revision: String::new(),
                }),
            );
            Box::pin(async move { result })
        }
    }

    #[tokio::test]
    async fn reviewer_allow_returns_active_rows_with_names_and_settle_fact() {
        let mut repo = FakeRepo::new(Ok(vec![
            election("election-other", "person-other", "submitted", 50),
            election("election-owner", "person-owner", "elected", 40),
            election("election-released", "person-owner", "released", 30),
            election("election-cancelled", "person-owner", "cancelled", 20),
        ]));
        repo.result.as_mut().unwrap()[0].acknowledged_by = Some("someone-else".into());
        let mut people = FakePeople::standard();
        let mut entitlement = FakeEntitlement::allowed();
        let work = benefit_work(&reviewer(), &mut repo, &mut people, &mut entitlement, NOW)
            .await
            .unwrap();
        assert_eq!(
            repo.seen.lock().unwrap().clone(),
            Some((None, true, ELECTION_LIMIT + 1))
        );
        assert_eq!(work.settle_existing, Some(false));
        assert_eq!(
            work.rows
                .iter()
                .map(|row| row.election.id.as_str())
                .collect::<Vec<_>>(),
            vec!["election-other", "election-owner"]
        );
        assert_eq!(work.rows[0].election.employee_name, "Synthetic Other");
        assert_eq!(
            work.rows[0].acknowledged_by.as_deref(),
            Some("someone-else")
        );
        assert_eq!(work.rows[0].election.plan_name, "Family medical plan");
    }

    #[tokio::test]
    async fn employee_scope_is_bound_to_the_current_worker_person() {
        let mut repo = FakeRepo::new(Ok(vec![election(
            "election-owner",
            "person-owner",
            "elected",
            40,
        )]));
        let mut people = FakePeople::standard();
        let mut entitlement = FakeEntitlement::allowed();
        let employee = actor(&["records.read"], &["benefits"]);
        let work = benefit_work(&employee, &mut repo, &mut people, &mut entitlement, NOW)
            .await
            .unwrap();
        assert_eq!(
            repo.seen.lock().unwrap().clone(),
            Some((Some("person-owner".into()), false, ELECTION_LIMIT + 1))
        );
        assert_eq!(work.rows.len(), 1);
    }

    #[tokio::test]
    async fn permission_or_module_denial_is_empty_without_reading() {
        for who in [
            actor(&[], &["benefits"]),
            actor(&["records.read"], &["people"]),
            actor(&["records.write"], &["benefits"]),
        ] {
            let mut repo = FakeRepo::new(Ok(vec![election("e1", "person-owner", "elected", 1)]));
            let mut people = FakePeople::standard();
            let mut entitlement = FakeEntitlement::allowed();
            let work = benefit_work(&who, &mut repo, &mut people, &mut entitlement, NOW)
                .await
                .unwrap();
            assert!(work.rows.is_empty());
            assert_eq!(work.settle_existing, None);
            assert_eq!(*repo.calls.lock().unwrap(), 0);
            assert_eq!(*entitlement.calls.lock().unwrap(), 0);
        }
    }

    #[tokio::test]
    async fn history_and_entitlement_refusal_are_empty_without_reading() {
        let mut repo = FakeRepo::new(Ok(vec![election("e1", "person-owner", "elected", 1)]));
        let mut people = FakePeople::standard();
        let mut entitlement = FakeEntitlement {
            result: Ok(BenefitsEntitlement {
                enforced: true,
                history_allowed: false,
                new_work: false,
                settle_existing: false,
                revision: "9".into(),
            }),
            calls: Mutex::new(0),
        };
        let work = benefit_work(&reviewer(), &mut repo, &mut people, &mut entitlement, NOW)
            .await
            .unwrap();
        assert!(work.rows.is_empty());
        assert_eq!(work.settle_existing, Some(false));
        assert_eq!(*repo.calls.lock().unwrap(), 0);

        let mut repo = FakeRepo::new(Ok(Vec::new()));
        let mut people = FakePeople::standard();
        let mut entitlement = FakeEntitlement {
            result: Err(BusinessError::new(
                FailureKind::Forbidden,
                "PACKAGE_REQUIRED",
                "denied",
            )),
            calls: Mutex::new(0),
        };
        let work = benefit_work(&reviewer(), &mut repo, &mut people, &mut entitlement, NOW)
            .await
            .unwrap();
        assert!(work.rows.is_empty());
        assert_eq!(work.settle_existing, None);
        assert_eq!(*repo.calls.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn owner_refusal_maps_to_empty_other_failures_and_stale_context_propagate() {
        for refusal in [
            BusinessError::new(FailureKind::Forbidden, "X_FORBIDDEN", "denied"),
            BusinessError::new(FailureKind::NotFound, "X_NOT_FOUND", "missing"),
        ] {
            let mut repo = FakeRepo::new(Err(refusal));
            let mut people = FakePeople::standard();
            let mut entitlement = FakeEntitlement::allowed();
            let work = benefit_work(&reviewer(), &mut repo, &mut people, &mut entitlement, NOW)
                .await
                .unwrap();
            assert!(work.rows.is_empty());
            assert_eq!(work.settle_existing, Some(false));
        }

        let down = BusinessError::new(
            FailureKind::Unavailable,
            "BENEFITS_SOURCE_INVALID",
            "The current Benefits source is invalid.",
        );
        let mut repo = FakeRepo::new(Err(down.clone()));
        let mut people = FakePeople::standard();
        let mut entitlement = FakeEntitlement::allowed();
        assert_eq!(
            benefit_work(&reviewer(), &mut repo, &mut people, &mut entitlement, NOW).await,
            Err(down)
        );

        let mut stale = reviewer();
        stale.expires_at = NOW.get();
        let mut repo = FakeRepo::new(Ok(Vec::new()));
        let mut people = FakePeople::standard();
        let mut entitlement = FakeEntitlement::allowed();
        let error = benefit_work(&stale, &mut repo, &mut people, &mut entitlement, NOW)
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(*repo.calls.lock().unwrap(), 0);
        assert_eq!(*entitlement.calls.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn empty_scope_and_missing_worker_are_empty_not_errors() {
        let mut repo = FakeRepo::new(Ok(Vec::new()));
        let mut people = FakePeople::standard();
        let mut entitlement = FakeEntitlement::allowed();
        let work = benefit_work(&reviewer(), &mut repo, &mut people, &mut entitlement, NOW)
            .await
            .unwrap();
        assert!(work.rows.is_empty());
        assert_eq!(*people.calls.lock().unwrap(), 0);

        let mut repo = FakeRepo::new(Ok(Vec::new()));
        let mut people = FakePeople {
            worker: None,
            names: Vec::new(),
            calls: Mutex::new(0),
        };
        let mut entitlement = FakeEntitlement::allowed();
        let employee = actor(&["records.read"], &["benefits"]);
        let work = benefit_work(&employee, &mut repo, &mut people, &mut entitlement, NOW)
            .await
            .unwrap();
        assert!(work.rows.is_empty());
        assert_eq!(
            repo.seen.lock().unwrap().clone(),
            Some((None, false, ELECTION_LIMIT + 1))
        );
    }

    fn dependent_row(
        id: &str,
        person_id: &str,
        status: &str,
        updated_at: i64,
    ) -> BenefitWorkDependentRow {
        BenefitWorkDependentRow {
            dependent: crate::domain::workspace::BenefitDependentRow {
                id: id.into(),
                company_id: "company".into(),
                person_id: person_id.into(),
                name: "Synthetic Child".into(),
                relationship: "child".into(),
                birth_date: "2018-01-01".into(),
                status: status.into(),
                version: 1,
                created_by: "someone-else".into(),
                reviewed_by: None,
                created_at: 10,
                updated_at,
            },
        }
    }

    struct FakeDependentRepo {
        result: Result<Vec<BenefitWorkDependentRow>, BusinessError>,
        calls: Mutex<usize>,
        seen: Mutex<Option<(String, usize)>>,
    }

    impl FakeDependentRepo {
        fn new(result: Result<Vec<BenefitWorkDependentRow>, BusinessError>) -> Self {
            Self {
                result,
                calls: Mutex::new(0),
                seen: Mutex::new(None),
            }
        }
    }

    impl BenefitsDependentWorkRepository for FakeDependentRepo {
        fn work_dependents<'a>(
            &'a mut self,
            _company: &'a CompanyId,
            person_id: &'a str,
            limit: usize,
        ) -> BenefitsFuture<'a, Vec<BenefitWorkDependentRow>, BusinessError> {
            *self.calls.lock().unwrap() += 1;
            *self.seen.lock().unwrap() = Some((person_id.to_owned(), limit));
            let result = std::mem::replace(&mut self.result, Ok(Vec::new()));
            Box::pin(async move { result })
        }
    }

    #[tokio::test]
    async fn dependent_work_is_always_bound_to_the_current_worker_person() {
        for who in [reviewer(), actor(&["records.read"], &["benefits"])] {
            let mut repo = FakeDependentRepo::new(Ok(vec![
                dependent_row("dependent-pending", "person-owner", "pending", 50),
                dependent_row("dependent-verified", "person-owner", "verified", 40),
                dependent_row("dependent-removed", "person-owner", "removed", 30),
            ]));
            let mut people = FakePeople::standard();
            let mut entitlement = FakeEntitlement::allowed();
            let work = benefit_dependents_work(&who, &mut repo, &mut people, &mut entitlement, NOW)
                .await
                .unwrap();
            assert_eq!(
                repo.seen.lock().unwrap().clone(),
                Some(("person-owner".to_owned(), DEPENDENT_LIMIT + 1))
            );
            assert_eq!(work.settle_existing, Some(false));
            assert_eq!(
                work.rows
                    .iter()
                    .map(|row| row.dependent.status.as_str())
                    .collect::<Vec<_>>(),
                vec!["pending", "verified", "removed"]
            );
            assert_eq!(
                crate::domain::benefit_work::dependent_actor_person_id(&work.rows),
                Some("person-owner")
            );
            // Dependent rows carry their own names: no People name read.
            assert_eq!(*people.calls.lock().unwrap(), 0);
        }
    }

    #[tokio::test]
    async fn dependent_work_denials_are_empty_without_reading() {
        for who in [
            actor(&[], &["benefits"]),
            actor(&["records.read"], &["people"]),
        ] {
            let mut repo =
                FakeDependentRepo::new(Ok(vec![dependent_row("d1", "person-owner", "pending", 1)]));
            let mut people = FakePeople::standard();
            let mut entitlement = FakeEntitlement::allowed();
            let work = benefit_dependents_work(&who, &mut repo, &mut people, &mut entitlement, NOW)
                .await
                .unwrap();
            assert!(work.rows.is_empty());
            assert_eq!(work.settle_existing, None);
            assert_eq!(*repo.calls.lock().unwrap(), 0);
            assert_eq!(*entitlement.calls.lock().unwrap(), 0);
        }

        // History denied: empty, settle fact retained, no owner read.
        let mut repo =
            FakeDependentRepo::new(Ok(vec![dependent_row("d1", "person-owner", "pending", 1)]));
        let mut people = FakePeople::standard();
        let mut entitlement = FakeEntitlement {
            result: Ok(BenefitsEntitlement {
                enforced: true,
                history_allowed: false,
                new_work: false,
                settle_existing: false,
                revision: "9".into(),
            }),
            calls: Mutex::new(0),
        };
        let work =
            benefit_dependents_work(&reviewer(), &mut repo, &mut people, &mut entitlement, NOW)
                .await
                .unwrap();
        assert!(work.rows.is_empty());
        assert_eq!(work.settle_existing, Some(false));
        assert_eq!(*repo.calls.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn dependent_work_missing_worker_and_owner_refusals_are_empty() {
        // Missing worker: empty without reading (workspace behaviour).
        let mut repo =
            FakeDependentRepo::new(Ok(vec![dependent_row("d1", "person-owner", "pending", 1)]));
        let mut people = FakePeople {
            worker: None,
            names: Vec::new(),
            calls: Mutex::new(0),
        };
        let mut entitlement = FakeEntitlement::allowed();
        let employee = actor(&["records.read"], &["benefits"]);
        let work =
            benefit_dependents_work(&employee, &mut repo, &mut people, &mut entitlement, NOW)
                .await
                .unwrap();
        assert!(work.rows.is_empty());
        assert_eq!(work.settle_existing, Some(false));
        assert_eq!(*repo.calls.lock().unwrap(), 0);

        // Owner refusal from the read: empty, settle fact retained.
        for refusal in [
            BusinessError::new(FailureKind::Forbidden, "X_FORBIDDEN", "denied"),
            BusinessError::new(FailureKind::NotFound, "X_NOT_FOUND", "missing"),
        ] {
            let mut repo = FakeDependentRepo::new(Err(refusal));
            let mut people = FakePeople::standard();
            let mut entitlement = FakeEntitlement::allowed();
            let work =
                benefit_dependents_work(&reviewer(), &mut repo, &mut people, &mut entitlement, NOW)
                    .await
                    .unwrap();
            assert!(work.rows.is_empty());
            assert_eq!(work.settle_existing, Some(false));
        }

        // Non-refusal failures and stale context propagate.
        let down = BusinessError::new(
            FailureKind::Unavailable,
            "BENEFITS_SOURCE_INVALID",
            "The current Benefits source is invalid.",
        );
        let mut repo = FakeDependentRepo::new(Err(down.clone()));
        let mut people = FakePeople::standard();
        let mut entitlement = FakeEntitlement::allowed();
        assert_eq!(
            benefit_dependents_work(&reviewer(), &mut repo, &mut people, &mut entitlement, NOW)
                .await,
            Err(down)
        );

        let mut stale = reviewer();
        stale.expires_at = NOW.get();
        let mut repo = FakeDependentRepo::new(Ok(Vec::new()));
        let mut people = FakePeople::standard();
        let mut entitlement = FakeEntitlement::allowed();
        let error = benefit_dependents_work(&stale, &mut repo, &mut people, &mut entitlement, NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(*repo.calls.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn dependent_work_other_person_row_fails_closed() {
        let mut repo = FakeDependentRepo::new(Ok(vec![dependent_row(
            "d-other",
            "person-other",
            "pending",
            10,
        )]));
        let mut people = FakePeople::standard();
        let mut entitlement = FakeEntitlement::allowed();
        let error =
            benefit_dependents_work(&reviewer(), &mut repo, &mut people, &mut entitlement, NOW)
                .await
                .unwrap_err();
        assert_eq!(error.code, "BENEFITS_SOURCE_INVALID");
    }

    #[tokio::test]
    async fn malformed_rows_fail_closed_even_when_terminal() {
        let mut bad = election("election-bad", "person-owner", "elected", 10);
        bad.election.status = "draft".into();
        let mut repo = FakeRepo::new(Ok(vec![bad]));
        let mut people = FakePeople::standard();
        let mut entitlement = FakeEntitlement::allowed();
        let error = benefit_work(&reviewer(), &mut repo, &mut people, &mut entitlement, NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "BENEFITS_SOURCE_INVALID");
    }
}

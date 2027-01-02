//! Native Benefits enrollment workspace read use case.
//!
//! Repository SQL stays on the caller's retained serializable Holding
//! transaction. Package history and People worker/name facts arrive through
//! public owner ports supplied by composition; this owner never reads another
//! owner's tables. The application enforces the current actor policy, current
//! package history entitlement, worker scope and every bounded
//! plan/window/dependent/enrollment row before presentation.
use crate::domain::workspace::{
    BenefitDependentRow, BenefitElectionDetail, BenefitElectionDetailSource,
    BenefitElectionEventRow, BenefitElectionRow, BenefitPayrollInputRow, BenefitPlanRow,
    BenefitWindowRow, BenefitsActor, BenefitsEntitlement, BenefitsWorker, BenefitsWorkspace,
    DEPENDENT_LIMIT, DETAIL_HISTORY_LIMIT, ELECTION_LIMIT, PLAN_LIMIT, WINDOW_LIMIT,
    apply_detail_employee_name, apply_employee_names, dependent_missing, detail_missing,
    plan_missing, validate_detail, validate_workspace, window_missing,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, TimestampMillis};
use std::collections::BTreeSet;
use std::future::Future;

pub type BenefitsFuture<'a, T, E> =
    std::pin::Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait BenefitsWorkspaceRepository: Send {
    type Error: From<BusinessError> + Send;

    fn plans<'a>(
        &'a mut self,
        company: &'a CompanyId,
        limit: usize,
    ) -> BenefitsFuture<'a, Vec<BenefitPlanRow>, Self::Error>;

    fn windows<'a>(
        &'a mut self,
        company: &'a CompanyId,
        limit: usize,
    ) -> BenefitsFuture<'a, Vec<BenefitWindowRow>, Self::Error>;

    fn dependents<'a>(
        &'a mut self,
        company: &'a CompanyId,
        person_id: &'a str,
        limit: usize,
    ) -> BenefitsFuture<'a, Vec<BenefitDependentRow>, Self::Error>;

    fn elections<'a>(
        &'a mut self,
        company: &'a CompanyId,
        person_id: Option<&'a str>,
        reviewer: bool,
        limit: usize,
    ) -> BenefitsFuture<'a, Vec<BenefitElectionRow>, Self::Error>;
}

/// Election detail reads for the retained employee/reviewer record page.
/// Implementations read only Benefits rows; People names arrive through
/// [`BenefitsPeoplePort`] in the caller's unit.
pub trait BenefitsDetailRepository: Send {
    type Error: From<BusinessError> + Send;

    fn election_detail<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
        person_id: Option<&'a str>,
        reviewer: bool,
    ) -> BenefitsFuture<'a, Option<BenefitElectionDetailSource>, Self::Error>;

    fn election_history<'a>(
        &'a mut self,
        company: &'a CompanyId,
        election_id: &'a str,
        limit: usize,
    ) -> BenefitsFuture<'a, Vec<BenefitElectionEventRow>, Self::Error>;

    fn payroll_input<'a>(
        &'a mut self,
        company: &'a CompanyId,
        election_id: &'a str,
    ) -> BenefitsFuture<'a, Option<BenefitPayrollInputRow>, Self::Error>;
}

pub trait BenefitsRecordRepository: Send {
    type Error: From<BusinessError> + Send;

    fn plan_by_id<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
    ) -> BenefitsFuture<'a, Option<BenefitPlanRow>, Self::Error>;

    fn window_by_id<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
    ) -> BenefitsFuture<'a, Option<BenefitWindowRow>, Self::Error>;

    fn dependent_by_id<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
        person_id: &'a str,
    ) -> BenefitsFuture<'a, Option<BenefitDependentRow>, Self::Error>;
}

/// Current People/Payroll facts. The worker lookup is the retained active
/// person/engagement resolution; names are the retained legal-name projection.
pub trait BenefitsPeoplePort: Send {
    type Error: From<BusinessError> + Send;

    fn worker<'a>(
        &'a mut self,
        company: &'a CompanyId,
        user_id: &'a str,
    ) -> BenefitsFuture<'a, Option<BenefitsWorker>, Self::Error>;

    fn employee_names<'a>(
        &'a mut self,
        company: &'a CompanyId,
        person_ids: &'a [String],
    ) -> BenefitsFuture<'a, Vec<(String, String)>, Self::Error>;
}

/// Current Commercial package boundary. Disabled enforcement is the retained
/// policy; when enforced the current `people.benefits` history entitlement is
/// required before any worker or owner row is read.
pub trait BenefitsEntitlementPort: Send {
    type Error: Send;

    fn entitlement<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> BenefitsFuture<'a, BenefitsEntitlement, Self::Error>;
}

pub async fn benefits_workspace<R, P, E>(
    actor: &BenefitsActor,
    personal: bool,
    repository: &mut R,
    people: &mut P,
    entitlement: &mut E,
    now: TimestampMillis,
) -> Result<BenefitsWorkspace, R::Error>
where
    R: BenefitsWorkspaceRepository,
    P: BenefitsPeoplePort,
    E: BenefitsEntitlementPort,
    R::Error: From<P::Error> + From<E::Error>,
{
    actor.require_workspace(now)?;
    let entitlement = entitlement
        .entitlement(actor.company_id.as_str())
        .await
        .map_err(R::Error::from)?;
    entitlement.require_history()?;
    let worker = people
        .worker(&actor.company_id, &actor.user_id)
        .await
        .map_err(R::Error::from)?;
    if let Some(worker) = &worker {
        worker.validate()?;
    }
    let reviewer = !personal && actor.can_review();
    let plans = repository.plans(&actor.company_id, PLAN_LIMIT + 1).await?;
    let windows = repository
        .windows(&actor.company_id, WINDOW_LIMIT + 1)
        .await?;
    let dependents = match worker.as_ref() {
        Some(worker) => {
            repository
                .dependents(&actor.company_id, &worker.person_id, DEPENDENT_LIMIT + 1)
                .await?
        }
        None => Vec::new(),
    };
    let mut elections = repository
        .elections(
            &actor.company_id,
            if reviewer {
                None
            } else {
                worker.as_ref().map(|value| value.person_id.as_str())
            },
            reviewer,
            ELECTION_LIMIT + 1,
        )
        .await?;
    let person_ids = elections
        .iter()
        .map(|row| row.person_id.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    if !person_ids.is_empty() {
        let names = people
            .employee_names(&actor.company_id, &person_ids)
            .await
            .map_err(R::Error::from)?;
        apply_employee_names(&mut elections, names)?;
    }
    let mut workspace = validate_workspace(
        actor,
        worker.as_ref(),
        reviewer,
        plans,
        windows,
        dependents,
        elections,
    )?;
    workspace.purchase = entitlement.purchase();
    Ok(workspace)
}

/// Read one current Company election detail with its immutable event history
/// and released payroll input. Reviewer scope reads any Company election; an
/// employee reads only their own. Package history admission, current worker
/// facts and the exact People legal-name projection are rechecked in this unit.
pub async fn benefits_election_detail<R, P, E>(
    actor: &BenefitsActor,
    id: &str,
    repository: &mut R,
    people: &mut P,
    entitlement: &mut E,
    now: TimestampMillis,
) -> Result<BenefitElectionDetail, R::Error>
where
    R: BenefitsDetailRepository,
    P: BenefitsPeoplePort,
    E: BenefitsEntitlementPort,
    R::Error: From<P::Error> + From<E::Error>,
{
    actor.require_workspace(now)?;
    entitlement
        .entitlement(actor.company_id.as_str())
        .await
        .map_err(R::Error::from)?
        .require_history()?;
    let worker = people
        .worker(&actor.company_id, &actor.user_id)
        .await
        .map_err(R::Error::from)?;
    if let Some(worker) = &worker {
        worker.validate()?;
    }
    let reviewer = actor.can_review();
    let Some(mut source) = repository
        .election_detail(
            &actor.company_id,
            id,
            worker.as_ref().map(|value| value.person_id.as_str()),
            reviewer,
        )
        .await?
    else {
        return Err(R::Error::from(detail_missing()));
    };
    let person_ids = vec![source.election.person_id.clone()];
    let names = people
        .employee_names(&actor.company_id, &person_ids)
        .await
        .map_err(R::Error::from)?;
    apply_detail_employee_name(&mut source, names)?;
    let history = repository
        .election_history(&actor.company_id, id, DETAIL_HISTORY_LIMIT + 1)
        .await?;
    let payroll = repository.payroll_input(&actor.company_id, id).await?;
    validate_detail(actor, worker.as_ref(), reviewer, source, history, payroll)
        .map_err(R::Error::from)
}

async fn record_worker<P, E>(
    actor: &BenefitsActor,
    people: &mut P,
) -> Result<Option<BenefitsWorker>, E>
where
    P: BenefitsPeoplePort,
    E: From<P::Error> + From<BusinessError>,
{
    let worker = people
        .worker(&actor.company_id, &actor.user_id)
        .await
        .map_err(E::from)?;
    if let Some(worker) = &worker {
        worker.validate()?;
    }
    Ok(worker)
}

pub async fn benefits_plan_detail<R, P, E>(
    actor: &BenefitsActor,
    id: &str,
    repository: &mut R,
    people: &mut P,
    entitlement: &mut E,
    now: TimestampMillis,
) -> Result<BenefitPlanRow, R::Error>
where
    R: BenefitsRecordRepository,
    P: BenefitsPeoplePort,
    E: BenefitsEntitlementPort,
    R::Error: From<P::Error> + From<E::Error>,
{
    actor.require_workspace(now)?;
    entitlement
        .entitlement(actor.company_id.as_str())
        .await
        .map_err(R::Error::from)?
        .require_history()?;
    record_worker::<P, R::Error>(actor, people).await?;
    let row = repository
        .plan_by_id(&actor.company_id, id)
        .await?
        .ok_or_else(|| R::Error::from(plan_missing()))?;
    row.validate(actor).map_err(R::Error::from)?;
    Ok(row)
}

pub async fn benefits_window_detail<R, P, E>(
    actor: &BenefitsActor,
    id: &str,
    repository: &mut R,
    people: &mut P,
    entitlement: &mut E,
    now: TimestampMillis,
) -> Result<BenefitWindowRow, R::Error>
where
    R: BenefitsRecordRepository,
    P: BenefitsPeoplePort,
    E: BenefitsEntitlementPort,
    R::Error: From<P::Error> + From<E::Error>,
{
    actor.require_workspace(now)?;
    entitlement
        .entitlement(actor.company_id.as_str())
        .await
        .map_err(R::Error::from)?
        .require_history()?;
    record_worker::<P, R::Error>(actor, people).await?;
    let row = repository
        .window_by_id(&actor.company_id, id)
        .await?
        .ok_or_else(|| R::Error::from(window_missing()))?;
    row.validate(actor).map_err(R::Error::from)?;
    Ok(row)
}

pub async fn benefits_dependent_detail<R, P, E>(
    actor: &BenefitsActor,
    id: &str,
    repository: &mut R,
    people: &mut P,
    entitlement: &mut E,
    now: TimestampMillis,
) -> Result<BenefitDependentRow, R::Error>
where
    R: BenefitsRecordRepository,
    P: BenefitsPeoplePort,
    E: BenefitsEntitlementPort,
    R::Error: From<P::Error> + From<E::Error>,
{
    actor.require_workspace(now)?;
    entitlement
        .entitlement(actor.company_id.as_str())
        .await
        .map_err(R::Error::from)?
        .require_history()?;
    let worker = record_worker::<P, R::Error>(actor, people).await?;
    let Some(worker) = worker else {
        return Err(R::Error::from(dependent_missing()));
    };
    let row = repository
        .dependent_by_id(&actor.company_id, id, &worker.person_id)
        .await?
        .ok_or_else(|| R::Error::from(dependent_missing()))?;
    row.validate(actor, Some(&worker)).map_err(R::Error::from)?;
    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;

    const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

    fn actor() -> BenefitsActor {
        BenefitsActor {
            user_id: "owner".into(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: None,
            department_id: None,
            permissions: vec!["records.read".into()],
            modules: vec!["benefits".into()],
            work_context: "a".repeat(64),
            expires_at: NOW.get() + 60_000,
        }
    }

    fn worker() -> BenefitsWorker {
        BenefitsWorker {
            person_id: "person-owner".into(),
            engagement_id: "engagement-owner".into(),
        }
    }

    fn plan_row() -> BenefitPlanRow {
        BenefitPlanRow {
            id: "plan-outside-window".into(),
            company_id: "company".into(),
            name: "Family medical plan".into(),
            provider: "Synthetic provider".into(),
            coverage_type: "family".into(),
            currency: "THB".into(),
            employee_deduction_minor: 12_550,
            employer_cost_minor: 30_000,
            effective_from: "2026-01-01".into(),
            effective_to: Some("2026-12-31".into()),
            status: "published".into(),
            version: 7,
            created_by: "owner".into(),
            reviewed_by: Some("reviewer".into()),
            created_at: 10,
            updated_at: 20,
            required_eligibility_code: Some("PROBATION_COMPLETE".into()),
        }
    }

    fn window_row() -> BenefitWindowRow {
        BenefitWindowRow {
            id: "window-outside-window".into(),
            company_id: "company".into(),
            name: "Annual enrollment".into(),
            opens_on: "2026-11-01".into(),
            closes_on: "2026-11-30".into(),
            effective_on: "2027-01-01".into(),
            status: "open".into(),
            version: 3,
            created_by: "owner".into(),
            reviewed_by: Some("reviewer".into()),
            created_at: 10,
            updated_at: 20,
        }
    }

    fn dependent_row(person_id: &str) -> BenefitDependentRow {
        BenefitDependentRow {
            id: "dependent-outside-window".into(),
            company_id: "company".into(),
            person_id: person_id.into(),
            name: "Synthetic dependent".into(),
            relationship: "child".into(),
            birth_date: "2018-01-01".into(),
            status: "verified".into(),
            version: 2,
            created_by: "owner".into(),
            reviewed_by: Some("reviewer".into()),
            created_at: 10,
            updated_at: 20,
        }
    }

    struct Records {
        plan: Option<BenefitPlanRow>,
        window: Option<BenefitWindowRow>,
        dependent: Option<BenefitDependentRow>,
        calls: usize,
    }

    impl BenefitsRecordRepository for Records {
        type Error = BusinessError;

        fn plan_by_id<'a>(
            &'a mut self,
            company: &'a CompanyId,
            id: &'a str,
        ) -> BenefitsFuture<'a, Option<BenefitPlanRow>, Self::Error> {
            self.calls += 1;
            let found = self
                .plan
                .clone()
                .filter(|row| row.id == id && row.company_id == company.as_str());
            Box::pin(async move { Ok(found) })
        }

        fn window_by_id<'a>(
            &'a mut self,
            company: &'a CompanyId,
            id: &'a str,
        ) -> BenefitsFuture<'a, Option<BenefitWindowRow>, Self::Error> {
            self.calls += 1;
            let found = self
                .window
                .clone()
                .filter(|row| row.id == id && row.company_id == company.as_str());
            Box::pin(async move { Ok(found) })
        }

        fn dependent_by_id<'a>(
            &'a mut self,
            company: &'a CompanyId,
            id: &'a str,
            person_id: &'a str,
        ) -> BenefitsFuture<'a, Option<BenefitDependentRow>, Self::Error> {
            self.calls += 1;
            let found = self.dependent.clone().filter(|row| {
                row.id == id && row.company_id == company.as_str() && row.person_id == person_id
            });
            Box::pin(async move { Ok(found) })
        }
    }

    struct People {
        worker: Option<BenefitsWorker>,
        calls: usize,
    }

    impl BenefitsPeoplePort for People {
        type Error = BusinessError;

        fn worker<'a>(
            &'a mut self,
            _company: &'a CompanyId,
            _user_id: &'a str,
        ) -> BenefitsFuture<'a, Option<BenefitsWorker>, Self::Error> {
            self.calls += 1;
            let worker = self.worker.clone();
            Box::pin(async move { Ok(worker) })
        }

        fn employee_names<'a>(
            &'a mut self,
            _company: &'a CompanyId,
            _person_ids: &'a [String],
        ) -> BenefitsFuture<'a, Vec<(String, String)>, Self::Error> {
            Box::pin(async move { Ok(Vec::new()) })
        }
    }

    struct Entitlement;

    impl BenefitsEntitlementPort for Entitlement {
        type Error = BusinessError;

        fn entitlement<'a>(
            &'a mut self,
            _company_id: &'a str,
        ) -> BenefitsFuture<'a, BenefitsEntitlement, Self::Error> {
            Box::pin(async move {
                Ok(BenefitsEntitlement {
                    enforced: false,
                    history_allowed: false,
                    new_work: false,
                    settle_existing: false,
                    revision: String::new(),
                })
            })
        }
    }

    fn people(worker: Option<BenefitsWorker>) -> People {
        People { worker, calls: 0 }
    }

    #[tokio::test]
    async fn plan_detail_returns_full_record_by_id() {
        let expected = plan_row();
        let mut repo = Records {
            plan: Some(expected.clone()),
            window: None,
            dependent: None,
            calls: 0,
        };
        let mut people = people(Some(worker()));
        let row = benefits_plan_detail(
            &actor(),
            "plan-outside-window",
            &mut repo,
            &mut people,
            &mut Entitlement,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(row, expected);
        assert_eq!(repo.calls, 1);
    }

    #[tokio::test]
    async fn window_detail_returns_full_record_by_id() {
        let expected = window_row();
        let mut repo = Records {
            plan: None,
            window: Some(expected.clone()),
            dependent: None,
            calls: 0,
        };
        let mut people = people(Some(worker()));
        let row = benefits_window_detail(
            &actor(),
            "window-outside-window",
            &mut repo,
            &mut people,
            &mut Entitlement,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(row, expected);
        assert_eq!(repo.calls, 1);
    }

    #[tokio::test]
    async fn dependent_detail_returns_full_record_for_current_worker() {
        let expected = dependent_row("person-owner");
        let mut repo = Records {
            plan: None,
            window: None,
            dependent: Some(expected.clone()),
            calls: 0,
        };
        let mut people = people(Some(worker()));
        let row = benefits_dependent_detail(
            &actor(),
            "dependent-outside-window",
            &mut repo,
            &mut people,
            &mut Entitlement,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(row, expected);
        assert_eq!(repo.calls, 1);
    }

    #[tokio::test]
    async fn record_detail_not_found_when_scoped_read_misses() {
        let mut foreign = plan_row();
        foreign.company_id = "other-company".into();
        let mut repo = Records {
            plan: Some(foreign),
            window: None,
            dependent: Some(dependent_row("person-other")),
            calls: 0,
        };
        let mut people = people(Some(worker()));
        let error = benefits_plan_detail(
            &actor(),
            "plan-outside-window",
            &mut repo,
            &mut people,
            &mut Entitlement,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "BENEFIT_PLAN_NOT_FOUND");
        let error = benefits_window_detail(
            &actor(),
            "window-outside-window",
            &mut repo,
            &mut people,
            &mut Entitlement,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "BENEFIT_WINDOW_NOT_FOUND");
        let error = benefits_dependent_detail(
            &actor(),
            "dependent-outside-window",
            &mut repo,
            &mut people,
            &mut Entitlement,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "BENEFIT_DEPENDENT_NOT_FOUND");
    }

    #[tokio::test]
    async fn dependent_detail_without_worker_is_not_found_without_reading() {
        let mut repo = Records {
            plan: None,
            window: None,
            dependent: Some(dependent_row("person-owner")),
            calls: 0,
        };
        let mut people = people(None);
        let error = benefits_dependent_detail(
            &actor(),
            "dependent-outside-window",
            &mut repo,
            &mut people,
            &mut Entitlement,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "BENEFIT_DEPENDENT_NOT_FOUND");
        assert_eq!(repo.calls, 0);
    }

    #[tokio::test]
    async fn record_detail_requires_read_before_any_read() {
        let mut denied = actor();
        denied.permissions = vec!["records.write".into()];
        let mut repo = Records {
            plan: Some(plan_row()),
            window: None,
            dependent: None,
            calls: 0,
        };
        let mut people = people(Some(worker()));
        let error = benefits_plan_detail(
            &denied,
            "plan-outside-window",
            &mut repo,
            &mut people,
            &mut Entitlement,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "BENEFITS_PERMISSION_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(repo.calls, 0);
        assert_eq!(people.calls, 0);
    }
}

use crate::domain::branch_offline::{
    FieldConflict, InboxPlan, OfflinePolicy, QueuedWork, RevokedField, WorkOutcome, WorkStatus,
    inbox_plan, plan_queued_work, reconcile_queued_work,
};
use erpx_platform_shared_server::public::BusinessError;
use std::future::Future;
use std::pin::Pin;

pub type BranchOfflineFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait BranchWorkQueue {
    type Error: From<BusinessError>;

    fn enqueue<'a>(
        &'a mut self,
        work: &'a QueuedWork,
    ) -> BranchOfflineFuture<'a, bool, Self::Error>;

    fn record_outcome<'a>(
        &'a mut self,
        outcome: &'a WorkOutcome,
    ) -> BranchOfflineFuture<'a, (), Self::Error>;

    fn outcome<'a>(
        &'a mut self,
        work_id: &'a str,
    ) -> BranchOfflineFuture<'a, Option<WorkOutcome>, Self::Error>;
}

pub trait BranchWorkQueueRead {
    type Error: From<BusinessError>;

    fn load_queued<'a>(
        &'a mut self,
        branch_id: &'a str,
    ) -> BranchOfflineFuture<'a, Vec<QueuedWork>, Self::Error>;
}

pub trait HeadOfficePolicyRead {
    type Error: From<BusinessError>;

    fn current<'a>(
        &'a mut self,
        branch_id: &'a str,
    ) -> BranchOfflineFuture<'a, Vec<OfflinePolicy>, Self::Error>;

    fn revoked<'a>(
        &'a mut self,
        branch_id: &'a str,
    ) -> BranchOfflineFuture<'a, Vec<RevokedField>, Self::Error>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InboxPlanEntry {
    pub work_id: String,
    pub status: WorkStatus,
    pub plan: InboxPlan,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReconcileReport {
    pub branch_id: String,
    pub reconciled_at: i64,
    pub outcomes: Vec<WorkOutcome>,
    pub inbox_plans: Vec<InboxPlanEntry>,
}

pub async fn queue_work<Q: BranchWorkQueue>(
    queue: &mut Q,
    work: &QueuedWork,
) -> Result<bool, Q::Error> {
    plan_queued_work(work)?;
    queue.enqueue(work).await
}

pub async fn queued_work<R: BranchWorkQueueRead>(
    read: &mut R,
    branch_id: &str,
) -> Result<Vec<QueuedWork>, R::Error> {
    let mut queued = read.load_queued(branch_id).await?;
    queued.retain(|work| work.branch_id == branch_id);
    queued.sort_by(|left, right| {
        left.queued_at
            .cmp(&right.queued_at)
            .then_with(|| left.work_id.cmp(&right.work_id))
    });
    Ok(queued)
}

pub async fn reconcile_branch_work<Q, R, P>(
    queue: &mut Q,
    read: &mut R,
    policies: &mut P,
    branch_id: &str,
    now: i64,
) -> Result<ReconcileReport, Q::Error>
where
    Q: BranchWorkQueue,
    R: BranchWorkQueueRead<Error = Q::Error>,
    P: HeadOfficePolicyRead<Error = Q::Error>,
{
    let queued = queued_work(read, branch_id).await?;
    let current = policies.current(branch_id).await?;
    let revoked = policies.revoked(branch_id).await?;
    let mut outcomes = Vec::with_capacity(queued.len());
    let mut inbox_plans = Vec::with_capacity(queued.len());
    for work in &queued {
        if let Some(existing) = queue.outcome(&work.work_id).await? {
            inbox_plans.push(InboxPlanEntry {
                work_id: existing.work_id.clone(),
                status: existing.status,
                plan: inbox_plan(&existing),
            });
            outcomes.push(existing);
            continue;
        }
        let outcome = match reconcile_queued_work(work, &current, &revoked, now) {
            Ok(outcome) => outcome,
            Err(error) => WorkOutcome {
                work_id: work.work_id.clone(),
                status: WorkStatus::Conflicted,
                applied: Vec::new(),
                conflicts: vec![FieldConflict {
                    field_id: String::new(),
                    error,
                }],
            },
        };
        queue.record_outcome(&outcome).await?;
        inbox_plans.push(InboxPlanEntry {
            work_id: outcome.work_id.clone(),
            status: outcome.status,
            plan: inbox_plan(&outcome),
        });
        outcomes.push(outcome);
    }
    Ok(ReconcileReport {
        branch_id: branch_id.to_owned(),
        reconciled_at: now,
        outcomes,
        inbox_plans,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::branch_offline_simulation::SimulationBranchOffline;
    use crate::domain::branch_offline::{FieldMode, FieldWrite};

    fn policy(field_id: &str, min: i64, max: i64, version: i64, revision: &str) -> OfflinePolicy {
        OfflinePolicy {
            field_id: field_id.to_owned(),
            mode: FieldMode::Ranged { min, max },
            can_write: true,
            grant_revision: revision.to_owned(),
            version,
            fresh_until: Some(10_000),
        }
    }

    fn snapshot() -> Vec<OfflinePolicy> {
        vec![
            policy("amount", 2_000, 3_000, 1, "rev-1"),
            policy("contact", 0, 9_999, 1, "rev-1"),
        ]
    }

    fn work(id: &str, queued_at: i64, fields: Vec<FieldWrite>) -> QueuedWork {
        let policies = snapshot()
            .into_iter()
            .filter(|entry| fields.iter().any(|field| field.field_id == entry.field_id))
            .collect();
        QueuedWork {
            work_id: id.to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: "branch-1".to_owned(),
            fields,
            policies,
            queued_at,
        }
    }

    fn write(field_id: &str, value: i64) -> FieldWrite {
        FieldWrite {
            field_id: field_id.to_owned(),
            value,
        }
    }

    #[tokio::test]
    async fn offline_scenario_reconciles_without_resurrecting_revoked_fields() {
        let sim = SimulationBranchOffline::new(snapshot(), Vec::new());
        let mut queue = sim.queue_port();
        let mut read = sim.queue_read_port();
        let mut head_office = sim.policy_port();
        let narrowed = work(
            "work-a",
            100,
            vec![write("amount", 2_100), write("contact", 5)],
        );
        let admitted = work("work-b", 110, vec![write("amount", 2_400)]);
        let revoked = work("work-c", 120, vec![write("contact", 7)]);
        for queued in [&narrowed, &admitted, &revoked] {
            assert!(queue_work(&mut queue, queued).await.unwrap());
        }
        assert!(!queue_work(&mut queue, &admitted).await.unwrap());
        let changed = work("work-b", 110, vec![write("amount", 2_500)]);
        assert_eq!(
            queue_work(&mut queue, &changed).await.unwrap_err().code,
            "IDEMPOTENCY_CONFLICT"
        );
        sim.change_head_office_policies(
            vec![
                policy("amount", 2_300, 3_000, 2, "rev-2"),
                policy("contact", 0, 9_999, 2, "rev-2"),
            ],
            vec![RevokedField {
                field_id: "contact".to_owned(),
                revoked_at: 200,
            }],
        );
        let queued = queued_work(&mut read, "branch-1").await.unwrap();
        assert_eq!(queued.len(), 3);
        assert_eq!(queued[0].policies[0].version, 1);
        assert_eq!(queued[0].policies[0].grant_revision, "rev-1");
        let report =
            reconcile_branch_work(&mut queue, &mut read, &mut head_office, "branch-1", 500)
                .await
                .unwrap();
        assert_eq!(report.branch_id, "branch-1");
        assert_eq!(report.reconciled_at, 500);
        assert_eq!(report.outcomes.len(), 3);
        assert_eq!(report.outcomes[0].work_id, "work-a");
        assert_eq!(report.outcomes[0].status, WorkStatus::Conflicted);
        assert!(report.outcomes[0].applied.is_empty());
        assert_eq!(report.outcomes[0].conflicts.len(), 2);
        assert_eq!(
            report.outcomes[0].conflicts[0].error.code,
            "FIELD_SHARING_VALUE_OUT_OF_RANGE"
        );
        assert_eq!(
            report.outcomes[0].conflicts[1].error.code,
            "FIELD_SHARING_REVOKED"
        );
        assert_eq!(report.outcomes[1].status, WorkStatus::Reconciled);
        assert_eq!(report.outcomes[1].applied[0].policy_version, 2);
        assert_eq!(report.outcomes[1].applied[0].grant_revision, "rev-2");
        assert_eq!(report.outcomes[2].status, WorkStatus::Conflicted);
        assert!(report.outcomes[2].applied.is_empty());
        assert_eq!(
            report.outcomes[2].conflicts[0].error.code,
            "FIELD_SHARING_REVOKED"
        );
        assert_eq!(sim.outcome("work-a"), Some(report.outcomes[0].clone()));
        assert_eq!(sim.outcome("work-b"), Some(report.outcomes[1].clone()));
        assert_eq!(sim.outcome("work-c"), Some(report.outcomes[2].clone()));
        assert_eq!(report.inbox_plans.len(), 3);
        assert_eq!(report.inbox_plans[0].work_id, "work-a");
        assert_eq!(report.inbox_plans[0].status, WorkStatus::Conflicted);
        assert_eq!(report.inbox_plans[0].plan, InboxPlan::OpenCase);
        assert_eq!(report.inbox_plans[1].work_id, "work-b");
        assert_eq!(report.inbox_plans[1].status, WorkStatus::Reconciled);
        assert_eq!(report.inbox_plans[1].plan, InboxPlan::NoCase);
        assert_eq!(report.inbox_plans[2].work_id, "work-c");
        assert_eq!(report.inbox_plans[2].status, WorkStatus::Conflicted);
        assert_eq!(report.inbox_plans[2].plan, InboxPlan::OpenCase);
    }

    #[tokio::test]
    async fn queue_rejects_known_out_of_range_and_query_is_branch_scoped() {
        let sim = SimulationBranchOffline::new(snapshot(), Vec::new());
        let mut queue = sim.queue_port();
        let mut read = sim.queue_read_port();
        let denied = work("work-x", 100, vec![write("amount", 3_500)]);
        assert_eq!(
            queue_work(&mut queue, &denied).await.unwrap_err().code,
            "FIELD_SHARING_VALUE_OUT_OF_RANGE"
        );
        assert!(queued_work(&mut read, "branch-1").await.unwrap().is_empty());
        let mut other = work("work-y", 90, vec![write("amount", 2_100)]);
        other.branch_id = "branch-2".to_owned();
        assert!(queue_work(&mut queue, &other).await.unwrap());
        assert!(queued_work(&mut read, "branch-1").await.unwrap().is_empty());
        assert_eq!(queued_work(&mut read, "branch-2").await.unwrap().len(), 1);
    }

    struct Reread {
        work: QueuedWork,
    }

    impl BranchWorkQueueRead for Reread {
        type Error = BusinessError;

        fn load_queued<'a>(
            &'a mut self,
            _branch_id: &'a str,
        ) -> BranchOfflineFuture<'a, Vec<QueuedWork>, Self::Error> {
            Box::pin(async move { Ok(vec![self.work.clone()]) })
        }
    }

    #[tokio::test]
    async fn reconcile_replay_after_outcome_does_not_redrive() {
        let sim = SimulationBranchOffline::new(snapshot(), Vec::new());
        let mut queue = sim.queue_port();
        let mut read = sim.queue_read_port();
        let mut head_office = sim.policy_port();
        let queued = work("work-a", 100, vec![write("amount", 2_100)]);
        assert!(queue_work(&mut queue, &queued).await.unwrap());
        let first =
            reconcile_branch_work(&mut queue, &mut read, &mut head_office, "branch-1", 500)
                .await
                .unwrap();
        assert_eq!(first.outcomes.len(), 1);
        assert_eq!(first.outcomes[0].status, WorkStatus::Reconciled);
        let stored = sim.outcome("work-a").unwrap();
        assert_eq!(stored, first.outcomes[0]);
        let mut locked = policy("amount", 0, 9_999, 2, "rev-2");
        locked.mode = FieldMode::Locked;
        sim.change_head_office_policies(vec![locked], Vec::new());
        let second =
            reconcile_branch_work(&mut queue, &mut read, &mut head_office, "branch-1", 600)
                .await
                .unwrap();
        assert!(second.outcomes.is_empty());
        assert_eq!(sim.outcome("work-a"), Some(stored));
        assert!(queued_work(&mut read, "branch-1").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn outcome_guard_returns_stored_outcome_without_redriving() {
        let sim = SimulationBranchOffline::new(snapshot(), Vec::new());
        let mut queue = sim.queue_port();
        let mut head_office = sim.policy_port();
        let queued = work("work-a", 100, vec![write("amount", 2_100)]);
        assert!(queue_work(&mut queue, &queued).await.unwrap());
        let mut reread = Reread { work: queued.clone() };
        let first =
            reconcile_branch_work(&mut queue, &mut reread, &mut head_office, "branch-1", 500)
                .await
                .unwrap();
        assert_eq!(first.outcomes[0].status, WorkStatus::Reconciled);
        let stored = sim.outcome("work-a").unwrap();
        let mut locked = policy("amount", 0, 9_999, 2, "rev-2");
        locked.mode = FieldMode::Locked;
        sim.change_head_office_policies(vec![locked], Vec::new());
        let second =
            reconcile_branch_work(&mut queue, &mut reread, &mut head_office, "branch-1", 600)
                .await
                .unwrap();
        assert_eq!(second.outcomes, vec![stored.clone()]);
        assert_eq!(second.inbox_plans.len(), 1);
        assert_eq!(second.inbox_plans[0].work_id, "work-a");
        assert_eq!(second.inbox_plans[0].status, WorkStatus::Reconciled);
        assert_eq!(second.inbox_plans[0].plan, InboxPlan::NoCase);
        assert_eq!(sim.outcome("work-a"), Some(stored));
    }
}

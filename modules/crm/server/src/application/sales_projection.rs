//! Native CRM sales-projection read use cases.
//!
//! SQL stays in the owner Postgres adapter; the caller's retained
//! serializable Holding transaction is used by composition, which also
//! supplies the current actor, selected scope and the `sales.crm`
//! purchase-enforcement facts. These applications enforce the live
//! actor and Company match, select the purchase tier exactly as the
//! retired TypeScript adapter did, and validate every owner row before
//! presentation. They never write a lead, opportunity or customer.
use crate::domain::sales_projection::{
    SalesOpenOpportunities, SalesOpenOpportunityRow, SalesOpportunityCountRow,
    SalesOpportunityCounts, SalesProjectionActor, SalesProjectionTier, request_invalid,
    validate_sales_open_opportunities, validate_sales_open_opportunity_rows,
    validate_sales_opportunity_count_rows, validate_sales_opportunity_counts,
};
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use std::future::Future;
use std::pin::Pin;

pub type SalesProjectionFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

/// Owner read port. The tier crosses the port as data (mirroring the
/// `enforced` parameter of the workspace-detail repository port and
/// the calendar lead-facts port): the application selects it from the
/// actor, the adapter only binds it.
pub trait SalesProjectionRepository: Send {
    type Error: From<BusinessError> + Send;

    fn opportunity_counts<'a>(
        &'a mut self,
        actor: &'a SalesProjectionActor,
        facts: &'a SalesOpportunityCounts,
        tier: SalesProjectionTier,
    ) -> SalesProjectionFuture<'a, Vec<SalesOpportunityCountRow>, Self::Error>;

    fn open_opportunities<'a>(
        &'a mut self,
        actor: &'a SalesProjectionActor,
        facts: &'a SalesOpenOpportunities,
        tier: SalesProjectionTier,
    ) -> SalesProjectionFuture<'a, Vec<SalesOpenOpportunityRow>, Self::Error>;
}

/// Execute one bounded opportunity-counts read and return the exact
/// retired TypeScript rows.
pub async fn crm_sales_opportunity_counts<R>(
    actor: &SalesProjectionActor,
    facts: &SalesOpportunityCounts,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<Vec<SalesOpportunityCountRow>, R::Error>
where
    R: SalesProjectionRepository,
{
    actor.require_live(now)?;
    validate_sales_opportunity_counts(facts)?;
    if facts.company_id != actor.company_id.as_str() {
        return Err(request_invalid().into());
    }
    let tier = actor.tier();
    let rows = repository.opportunity_counts(actor, facts, tier).await?;
    validate_sales_opportunity_count_rows(facts, rows).map_err(R::Error::from)
}

/// Execute one bounded open-opportunities read and return the exact
/// retired TypeScript rows.
pub async fn crm_sales_open_opportunities<R>(
    actor: &SalesProjectionActor,
    facts: &SalesOpenOpportunities,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<Vec<SalesOpenOpportunityRow>, R::Error>
where
    R: SalesProjectionRepository,
{
    actor.require_live(now)?;
    validate_sales_open_opportunities(facts)?;
    if facts.company_id != actor.company_id.as_str() {
        return Err(request_invalid().into());
    }
    let tier = actor.tier();
    let rows = repository.open_opportunities(actor, facts, tier).await?;
    validate_sales_open_opportunity_rows(rows).map_err(R::Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::CompanyId;

    struct Fake {
        counts: Vec<SalesOpportunityCountRow>,
        opens: Vec<SalesOpenOpportunityRow>,
        calls: usize,
        tier: Option<SalesProjectionTier>,
    }

    impl SalesProjectionRepository for Fake {
        type Error = BusinessError;

        fn opportunity_counts<'a>(
            &'a mut self,
            _actor: &'a SalesProjectionActor,
            _facts: &'a SalesOpportunityCounts,
            tier: SalesProjectionTier,
        ) -> SalesProjectionFuture<'a, Vec<SalesOpportunityCountRow>, Self::Error> {
            self.calls += 1;
            self.tier = Some(tier);
            Box::pin(async move { Ok(self.counts.clone()) })
        }

        fn open_opportunities<'a>(
            &'a mut self,
            _actor: &'a SalesProjectionActor,
            _facts: &'a SalesOpenOpportunities,
            tier: SalesProjectionTier,
        ) -> SalesProjectionFuture<'a, Vec<SalesOpenOpportunityRow>, Self::Error> {
            self.calls += 1;
            self.tier = Some(tier);
            Box::pin(async move { Ok(self.opens.clone()) })
        }
    }

    fn actor(purchase_enforced: bool, permissions: &[&str]) -> SalesProjectionActor {
        SalesProjectionActor {
            user_id: "user-1".to_owned(),
            company_id: CompanyId::new("company").expect("company"),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            purchase_enforced,
            assignment_id: "assignment-1".to_owned(),
            role: "sales_manager".to_owned(),
            expires_at: 500,
        }
    }

    fn counts() -> SalesOpportunityCounts {
        SalesOpportunityCounts {
            company_id: "company".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: None,
            customer_ids: "customer-1".to_owned(),
        }
    }

    fn open() -> SalesOpenOpportunities {
        SalesOpenOpportunities {
            company_id: "company".to_owned(),
            branch_id: None,
            department_id: None,
            customer_id: "customer-1".to_owned(),
        }
    }

    fn fake() -> Fake {
        Fake {
            counts: vec![SalesOpportunityCountRow {
                customer_id: "customer-1".to_owned(),
                count: 1,
            }],
            opens: vec![SalesOpenOpportunityRow {
                id: "lead-1".to_owned(),
                title: "Deal".to_owned(),
                due_date: "2026-01-15".to_owned(),
                stage: "discovery".to_owned(),
                close_date: "2026-02-01".to_owned(),
                expected_minor: 100,
                currency: "THB".to_owned(),
            }],
            calls: 0,
            tier: None,
        }
    }

    fn run<T, E>(future: impl Future<Output = Result<T, E>>) -> Result<T, E> {
        let waker = std::task::Waker::noop();
        let mut context = std::task::Context::from_waker(waker);
        let mut future = Box::pin(future);
        match future.as_mut().poll(&mut context) {
            std::task::Poll::Ready(result) => result,
            std::task::Poll::Pending => panic!("fixture future must be ready"),
        }
    }

    #[test]
    fn use_cases_pass_each_purchase_tier_to_the_port_once() {
        for (enforced, permissions, expected) in [
            (false, &[][..], SalesProjectionTier::Unenforced),
            (true, &["commerce.read"][..], SalesProjectionTier::Scoped),
            (true, &[][..], SalesProjectionTier::Denied),
        ] {
            let mut repo = fake();
            let rows = run(crm_sales_opportunity_counts(
                &actor(enforced, permissions),
                &counts(),
                &mut repo,
                TimestampMillis::new(100),
            ))
            .expect("counts use case");
            assert_eq!(repo.calls, 1);
            assert_eq!(repo.tier, Some(expected));
            assert_eq!(rows.len(), 1);
            let mut repo = fake();
            let rows = run(crm_sales_open_opportunities(
                &actor(enforced, permissions),
                &open(),
                &mut repo,
                TimestampMillis::new(100),
            ))
            .expect("open use case");
            assert_eq!(repo.calls, 1);
            assert_eq!(repo.tier, Some(expected));
            assert_eq!(rows.len(), 1);
        }
    }

    #[test]
    fn use_cases_fail_closed_before_touching_the_repository() {
        let mut repo = fake();
        assert!(
            run(crm_sales_opportunity_counts(
                &actor(true, &["commerce.read"]),
                &counts(),
                &mut repo,
                TimestampMillis::new(500),
            ))
            .is_err()
        );
        assert_eq!(repo.calls, 0);
        let mut foreign = counts();
        foreign.company_id = "other-company".to_owned();
        assert!(
            run(crm_sales_opportunity_counts(
                &actor(true, &["commerce.read"]),
                &foreign,
                &mut repo,
                TimestampMillis::new(100),
            ))
            .is_err()
        );
        assert_eq!(repo.calls, 0);
        let mut foreign_open = open();
        foreign_open.company_id = "other-company".to_owned();
        assert!(
            run(crm_sales_open_opportunities(
                &actor(true, &["commerce.read"]),
                &foreign_open,
                &mut repo,
                TimestampMillis::new(100),
            ))
            .is_err()
        );
        assert_eq!(repo.calls, 0);
    }
}

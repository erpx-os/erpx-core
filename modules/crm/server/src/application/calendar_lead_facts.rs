//! Native CRM calendar lead-facts read use case.
//!
//! SQL stays in the owner Postgres adapter; the caller's retained
//! serializable Holding transaction is used by composition, which also
//! supplies the current actor, selected scope and the `sales.crm`
//! purchase-enforcement facts. This application enforces the live actor
//! and Company match, selects the purchase tier exactly as the retired
//! TypeScript adapter did, and validates every owner row before
//! presentation. It never writes a lead, opportunity or case event.
use crate::domain::calendar_lead_facts::{
    CalendarLeadFacts, CalendarLeadFactsActor, CalendarLeadFactsRow, CalendarLeadFactsTier,
    request_invalid, validate_calendar_lead_facts, validate_calendar_lead_facts_rows,
};
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use std::future::Future;
use std::pin::Pin;

pub type CalendarLeadFactsFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

/// Owner read port. The tier crosses the port as data (mirroring the
/// `enforced` parameter of the workspace-detail repository port): the
/// application selects it from the actor, the adapter only binds it.
pub trait CalendarLeadFactsRepository: Send {
    type Error: From<BusinessError> + Send;

    fn lead_facts<'a>(
        &'a mut self,
        actor: &'a CalendarLeadFactsActor,
        facts: &'a CalendarLeadFacts,
        tier: CalendarLeadFactsTier,
    ) -> CalendarLeadFactsFuture<'a, Vec<CalendarLeadFactsRow>, Self::Error>;
}

/// Execute one bounded calendar lead-facts read and return the exact
/// retired TypeScript rows.
pub async fn crm_calendar_lead_facts<R>(
    actor: &CalendarLeadFactsActor,
    facts: &CalendarLeadFacts,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<Vec<CalendarLeadFactsRow>, R::Error>
where
    R: CalendarLeadFactsRepository,
{
    actor.require_live(now)?;
    validate_calendar_lead_facts(facts)?;
    if facts.company_id != actor.company_id.as_str() {
        return Err(request_invalid().into());
    }
    let tier = actor.tier();
    let rows = repository.lead_facts(actor, facts, tier).await?;
    validate_calendar_lead_facts_rows(facts, rows).map_err(R::Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::calendar_lead_facts::CalendarLeadFactsMode;
    use erpx_platform_shared_server::public::CompanyId;

    struct Fake {
        rows: Vec<CalendarLeadFactsRow>,
        calls: usize,
        tier: Option<CalendarLeadFactsTier>,
    }

    impl CalendarLeadFactsRepository for Fake {
        type Error = BusinessError;

        fn lead_facts<'a>(
            &'a mut self,
            _actor: &'a CalendarLeadFactsActor,
            _facts: &'a CalendarLeadFacts,
            tier: CalendarLeadFactsTier,
        ) -> CalendarLeadFactsFuture<'a, Vec<CalendarLeadFactsRow>, Self::Error> {
            self.calls += 1;
            self.tier = Some(tier);
            Box::pin(async move { Ok(self.rows.clone()) })
        }
    }

    fn actor(purchase_enforced: bool, permissions: &[&str]) -> CalendarLeadFactsActor {
        CalendarLeadFactsActor {
            user_id: "user-1".to_owned(),
            company_id: CompanyId::new("company").expect("company"),
            permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
            purchase_enforced,
            assignment_id: "assignment-1".to_owned(),
            role: "sales_manager".to_owned(),
            expires_at: 500,
        }
    }

    fn facts() -> CalendarLeadFacts {
        CalendarLeadFacts {
            company_id: "company".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: None,
            scope_ids: "[\"company\"]".to_owned(),
            from: "2026-01-01".to_owned(),
            to: "2026-02-01".to_owned(),
            mode: CalendarLeadFactsMode::Team,
            user_id: "user-1".to_owned(),
            person_id: None,
            search: "lead".to_owned(),
            limit: 50,
        }
    }

    fn row() -> CalendarLeadFactsRow {
        CalendarLeadFactsRow {
            id: "lead-1".to_owned(),
            title: "Lead".to_owned(),
            due_date: "2026-01-15".to_owned(),
            status: "open".to_owned(),
            version: 1,
            branch_id: "branch-1".to_owned(),
            department_id: None,
            owner_name: None,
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
    fn use_case_passes_each_purchase_tier_to_the_port_once() {
        for (enforced, permissions, expected) in [
            (false, &[][..], CalendarLeadFactsTier::Unenforced),
            (true, &["commerce.read"][..], CalendarLeadFactsTier::Scoped),
            (true, &[][..], CalendarLeadFactsTier::Denied),
        ] {
            let mut repo = Fake {
                rows: vec![row()],
                calls: 0,
                tier: None,
            };
            let rows = run(crm_calendar_lead_facts(
                &actor(enforced, permissions),
                &facts(),
                &mut repo,
                TimestampMillis::new(100),
            ))
            .expect("use case");
            assert_eq!(repo.calls, 1);
            assert_eq!(repo.tier, Some(expected));
            assert_eq!(rows.len(), 1);
        }
    }

    #[test]
    fn use_case_fails_closed_before_touching_the_repository() {
        let mut repo = Fake {
            rows: vec![row()],
            calls: 0,
            tier: None,
        };
        assert!(run(crm_calendar_lead_facts(
            &actor(true, &["commerce.read"]),
            &facts(),
            &mut repo,
            TimestampMillis::new(500),
        ))
        .is_err());
        assert_eq!(repo.calls, 0);
        let mut foreign = facts();
        foreign.company_id = "other-company".to_owned();
        assert!(run(crm_calendar_lead_facts(
            &actor(true, &["commerce.read"]),
            &foreign,
            &mut repo,
            TimestampMillis::new(100),
        ))
        .is_err());
        assert_eq!(repo.calls, 0);
    }
}

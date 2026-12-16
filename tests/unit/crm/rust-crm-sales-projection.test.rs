//! Behavioral parity test for the native CRM sales-projection reads.
//!
//! The crate manifest has `autotests = false`; the lead must register this file
//! as a `[[test]]` target named `crm_sales_projection` before `cargo test`
//! picks it up. No build was run by the worker (BUILD FREEZE).
use erpx_crm_server::public::sales_projection::{
    COUNTS_DENIED_SQL, COUNTS_SCOPED_SQL, COUNTS_SQL, OPEN_DENIED_SQL, OPEN_SCOPED_SQL, OPEN_SQL,
    SalesOpenOpportunities, SalesOpenOpportunityRow, SalesOpportunityCountRow,
    SalesOpportunityCounts, SalesProjectionActor, SalesProjectionFuture, SalesProjectionRepository,
    SalesProjectionTier, crm_sales_open_opportunities, crm_sales_opportunity_counts,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, TimestampMillis};
use std::future::Future;
use std::pin::Pin;

struct Fixture {
    counts: Vec<SalesOpportunityCountRow>,
    opens: Vec<SalesOpenOpportunityRow>,
    calls: usize,
    tier: Option<SalesProjectionTier>,
}

impl SalesProjectionRepository for Fixture {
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

fn make_fixture() -> Fixture {
    Fixture {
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
fn purchase_tier_selects_the_retired_statement_once() {
    for (enforced, permissions, expected) in [
        (false, &[][..], SalesProjectionTier::Unenforced),
        (
            false,
            &["commerce.read"][..],
            SalesProjectionTier::Unenforced,
        ),
        (true, &["commerce.read"][..], SalesProjectionTier::Scoped),
        (true, &[][..], SalesProjectionTier::Denied),
    ] {
        let mut fixture = make_fixture();
        let rows = run(crm_sales_opportunity_counts(
            &actor(enforced, permissions),
            &counts(),
            &mut fixture,
            TimestampMillis::new(100),
        ))
        .expect("counts use case");
        assert_eq!(fixture.calls, 1);
        assert_eq!(fixture.tier, Some(expected));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].customer_id, "customer-1");
        let mut fixture = make_fixture();
        let rows = run(crm_sales_open_opportunities(
            &actor(enforced, permissions),
            &open(),
            &mut fixture,
            TimestampMillis::new(100),
        ))
        .expect("open use case");
        assert_eq!(fixture.calls, 1);
        assert_eq!(fixture.tier, Some(expected));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "lead-1");
    }
}

#[test]
fn expired_context_fails_closed_before_the_repository() {
    let mut fixture = make_fixture();
    assert!(
        run(crm_sales_opportunity_counts(
            &actor(true, &["commerce.read"]),
            &counts(),
            &mut fixture,
            TimestampMillis::new(500),
        ))
        .is_err()
    );
    assert_eq!(fixture.calls, 0);
    assert!(
        run(crm_sales_open_opportunities(
            &actor(true, &["commerce.read"]),
            &open(),
            &mut fixture,
            TimestampMillis::new(500),
        ))
        .is_err()
    );
    assert_eq!(fixture.calls, 0);
}

#[test]
fn statements_keep_the_retired_binds_and_tier_split() {
    assert_eq!(COUNTS_SQL.matches('$').count(), 6);
    assert_eq!(COUNTS_SCOPED_SQL.matches('$').count(), 9);
    assert_eq!(COUNTS_DENIED_SQL.matches('$').count(), 9);
    assert!(COUNTS_SQL.ends_with("GROUP BY v.customer_id"));
    assert_eq!(OPEN_SQL.matches('$').count(), 6);
    assert_eq!(OPEN_SCOPED_SQL.matches('$').count(), 9);
    assert_eq!(OPEN_DENIED_SQL.matches('$').count(), 9);
    assert!(OPEN_SQL.ends_with("ORDER BY v.close_date,l.id LIMIT 30"));
    assert_eq!(
        COUNTS_SCOPED_SQL.replacen("AND TRUE AND EXISTS", "AND FALSE AND EXISTS", 1),
        COUNTS_DENIED_SQL
    );
    assert_eq!(
        OPEN_SCOPED_SQL.replacen("AND TRUE AND EXISTS", "AND FALSE AND EXISTS", 1),
        OPEN_DENIED_SQL
    );
}

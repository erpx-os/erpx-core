//! Behavioral parity test for the native CRM calendar lead-facts read.
//!
//! The crate manifest has `autotests = false`; the lead must register this file
//! as a `[[test]]` target named `crm_calendar_lead_facts` before `cargo test`
//! picks it up. No build was run by the worker (BUILD FREEZE).
use erpx_crm_server::public::calendar_lead_facts::{
    CalendarLeadFacts, CalendarLeadFactsActor, CalendarLeadFactsFuture, CalendarLeadFactsMode,
    CalendarLeadFactsRepository, CalendarLeadFactsRow, CalendarLeadFactsTier,
    LEAD_FACTS_DENIED_SQL, LEAD_FACTS_SCOPED_SQL, LEAD_FACTS_SQL, crm_calendar_lead_facts,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, TimestampMillis};
use std::future::Future;
use std::pin::Pin;

struct Fixture {
    rows: Vec<CalendarLeadFactsRow>,
    calls: usize,
    tier: Option<CalendarLeadFactsTier>,
}

impl CalendarLeadFactsRepository for Fixture {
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

fn facts() -> CalendarLeadFacts {
    CalendarLeadFacts {
        company_id: "company".to_owned(),
        branch_id: Some("branch-1".to_owned()),
        department_id: None,
        scope_ids: "[\"company\"]".to_owned(),
        from: "2026-01-01".to_owned(),
        to: "2026-02-01".to_owned(),
        mode: CalendarLeadFactsMode::Mine,
        user_id: "user-1".to_owned(),
        person_id: None,
        search: String::new(),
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
        owner_name: Some("Owner".to_owned()),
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
        (false, &[][..], CalendarLeadFactsTier::Unenforced),
        (
            false,
            &["commerce.read"][..],
            CalendarLeadFactsTier::Unenforced,
        ),
        (true, &["commerce.read"][..], CalendarLeadFactsTier::Scoped),
        (true, &[][..], CalendarLeadFactsTier::Denied),
    ] {
        let mut fixture = Fixture {
            rows: vec![row()],
            calls: 0,
            tier: None,
        };
        let rows = run(crm_calendar_lead_facts(
            &actor(enforced, permissions),
            &facts(),
            &mut fixture,
            TimestampMillis::new(100),
        ))
        .expect("use case");
        assert_eq!(fixture.calls, 1);
        assert_eq!(fixture.tier, Some(expected));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "lead-1");
    }
}

#[test]
fn expired_context_fails_closed_before_the_repository() {
    let mut fixture = Fixture {
        rows: vec![row()],
        calls: 0,
        tier: None,
    };
    assert!(
        run(crm_calendar_lead_facts(
            &actor(true, &["commerce.read"]),
            &facts(),
            &mut fixture,
            TimestampMillis::new(500),
        ))
        .is_err()
    );
    assert_eq!(fixture.calls, 0);
}

#[test]
fn statements_keep_the_retired_binds_and_tier_split() {
    assert_eq!(LEAD_FACTS_SQL.matches('$').count(), 16);
    assert_eq!(LEAD_FACTS_SCOPED_SQL.matches('$').count(), 19);
    assert_eq!(LEAD_FACTS_DENIED_SQL.matches('$').count(), 19);
    assert!(LEAD_FACTS_SQL.ends_with("AND TRUE ORDER BY due_date,l.id LIMIT $16"));
    assert!(LEAD_FACTS_SCOPED_SQL.contains("l.company_id AND TRUE AND EXISTS"));
    assert!(LEAD_FACTS_DENIED_SQL.contains("l.company_id AND FALSE AND EXISTS"));
    assert_eq!(
        LEAD_FACTS_SCOPED_SQL.replacen("AND TRUE AND EXISTS", "AND FALSE AND EXISTS", 1),
        LEAD_FACTS_DENIED_SQL
    );
}

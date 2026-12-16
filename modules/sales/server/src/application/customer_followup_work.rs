//! Customer follow-up work-queue use case.
//!
//! Native successor of the retained TypeScript `customerFollowupWork`
//! (`adapters/followups.ts`) over the follow-up `list` read, plus the
//! enforced-purchase filter (`filterFollowupPurchasedWork`). The
//! retained guard returns an empty queue for actors without
//! `commerce.read`; this use case preserves it exactly and never reads
//! in that case. Purchase access is read first, as retained: without
//! any capability history the source contributes nothing, and only
//! then are the scoped rows read. The production `crm` module gate and
//! the `!beta` job skip stay Work Projection binding concerns (they
//! gate the job before this port is called), as does assembling the
//! [`FollowupActor`] with its current assignment, role and permissions.

use crate::domain::customer_followup_work::{
    CustomerFollowupPurchaseFilterFact, CustomerFollowupWorkPurchases, CustomerFollowupWorkRow,
    purchase_visible, source_invalid_work,
};
use crate::domain::followups::FollowupActor;
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;

pub type CustomerFollowupWorkFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// One presented follow-up work item: the validated owner row and the
/// exact presentation the retained mapping (plus, when enforced, the
/// purchase filter) derives for the actor.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CustomerFollowupWorkItem {
    pub row: CustomerFollowupWorkRow,
    pub presentation: crate::domain::customer_followup_work::CustomerFollowupWorkPresentation,
}

/// Owner port for the customer follow-up work read.
///
/// Implementations execute the registered `sales_rd_followup_list_*`
/// plans on the caller's unit with the actor's Company/branch/
/// department scope, read the `sales.quotes`/`sales.orders` purchase
/// facts (with the current-assignment authority re-check) when
/// enforcement is not disabled, and — for the enforced filter — the
/// registered `sales_rd_followup_filter_*` plan over the row ids.
/// `mode` on the adapter and on [`customer_followup_work`] must agree.
pub trait CustomerFollowupWorkRead: Send {
    fn purchase_accesses<'a>(
        &'a mut self,
        actor: &'a FollowupActor,
        now: TimestampMillis,
    ) -> CustomerFollowupWorkFuture<'a, Option<CustomerFollowupWorkPurchases>>;

    fn work_rows<'a>(
        &'a mut self,
        actor: &'a FollowupActor,
    ) -> CustomerFollowupWorkFuture<'a, Vec<CustomerFollowupWorkRow>>;

    fn purchase_filter<'a>(
        &'a mut self,
        actor: &'a FollowupActor,
        ids: &'a [String],
    ) -> CustomerFollowupWorkFuture<'a, Vec<CustomerFollowupPurchaseFilterFact>>;
}

fn is_owner_refusal(error: &BusinessError) -> bool {
    matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound)
}

/// The retained `customerFollowupWork` composition, in retained order:
/// `commerce.read` denial and owner 403/404 refusals (including the
/// purchase-authority re-check) return an empty queue and never read
/// rows; a purchase without history contributes nothing; every row is
/// validated before presentation. Under enforcement the filter read
/// is applied exactly as retained — rows it does not return drop,
/// the rest keep or redact per [`CustomerFollowupWorkRow::filtered_presentation`].
/// Every other failure propagates.
pub async fn customer_followup_work<R: CustomerFollowupWorkRead>(
    repository: &mut R,
    actor: &FollowupActor,
    mode: PackageEnforcementMode,
    now: TimestampMillis,
) -> Result<Vec<CustomerFollowupWorkItem>, BusinessError> {
    if !actor.can("commerce.read") {
        return Ok(Vec::new());
    }
    let purchases = match repository.purchase_accesses(actor, now).await {
        Ok(purchases) => purchases,
        Err(error) if is_owner_refusal(&error) => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    if !purchase_visible(purchases.as_ref()) {
        return Ok(Vec::new());
    }
    if mode == PackageEnforcementMode::Enforced && purchases.is_none() {
        return Err(source_invalid_work());
    }
    let rows = match repository.work_rows(actor).await {
        Ok(rows) => rows,
        Err(error) if is_owner_refusal(&error) => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    for row in &rows {
        row.validate_source()?;
    }
    let can_sell = actor.can("commerce.sales");
    if mode != PackageEnforcementMode::Enforced {
        return Ok(rows
            .into_iter()
            .map(|row| {
                let presentation = row.presentation(&actor.user_id, can_sell);
                CustomerFollowupWorkItem { row, presentation }
            })
            .collect());
    }
    let purchases = purchases.expect("enforced purchases checked above");
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<String> = rows.iter().map(|row| row.id.clone()).collect();
    let facts = match repository.purchase_filter(actor, &ids).await {
        Ok(facts) => facts,
        Err(error) if is_owner_refusal(&error) => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    for fact in &facts {
        fact.validate_source()?;
    }
    let mut by_id: HashMap<&str, &CustomerFollowupPurchaseFilterFact> = HashMap::new();
    for fact in &facts {
        by_id.insert(fact.id.as_str(), fact);
    }
    let mut out = Vec::new();
    for row in rows {
        if let Some(fact) = by_id.get(row.id.as_str()) {
            let presentation =
                row.filtered_presentation(&actor.user_id, can_sell, fact, &purchases);
            out.push(CustomerFollowupWorkItem { row, presentation });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::customer_followup_work::{
        FollowupCapabilityPurchase, OWNER_INELIGIBLE_BLOCKER,
    };
    use std::sync::Mutex;

    const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

    fn actor(permissions: &[&str]) -> FollowupActor {
        FollowupActor {
            user_id: "owner".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            assignment_id: "assignment-owner".into(),
            role: "sales_manager".into(),
            session_id: None,
            assignment_version: None,
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    fn seller() -> FollowupActor {
        actor(&["commerce.read", "commerce.sales"])
    }

    fn row(id: &str, status: &str, owner: &str, eligible: bool) -> CustomerFollowupWorkRow {
        CustomerFollowupWorkRow {
            id: id.into(),
            customer_name: "Anong Customer".into(),
            next_action: "Call customer".into(),
            status: status.into(),
            updated_at: 100,
            due_date: "2026-09-22".into(),
            owner_id: owner.into(),
            owner_name: Some("Olga Owner".into()),
            owner_eligible: eligible,
            created_by: "creator".into(),
        }
    }

    fn cap(settle_existing: bool, history: bool) -> FollowupCapabilityPurchase {
        FollowupCapabilityPurchase {
            new_work: true,
            settle_existing,
            history,
        }
    }

    fn purchases(
        quotes: FollowupCapabilityPurchase,
        orders: FollowupCapabilityPurchase,
    ) -> CustomerFollowupWorkPurchases {
        CustomerFollowupWorkPurchases { quotes, orders }
    }

    fn fact(id: &str, order_kind: &str, can_act: bool) -> CustomerFollowupPurchaseFilterFact {
        CustomerFollowupPurchaseFilterFact {
            id: id.into(),
            order_kind: order_kind.into(),
            can_act,
        }
    }

    /// Std-only executor (the fake futures are ready on first poll).
    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        use std::task::{Context, Poll, Waker};
        let mut future = Box::pin(future);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    struct Fake {
        accesses: Result<Option<CustomerFollowupWorkPurchases>, BusinessError>,
        rows: Result<Vec<CustomerFollowupWorkRow>, BusinessError>,
        filter: Result<Vec<CustomerFollowupPurchaseFilterFact>, BusinessError>,
        calls: Mutex<(usize, usize, usize)>,
        filter_ids: Mutex<Vec<String>>,
    }

    impl Fake {
        fn new(
            accesses: Result<Option<CustomerFollowupWorkPurchases>, BusinessError>,
            rows: Result<Vec<CustomerFollowupWorkRow>, BusinessError>,
            filter: Result<Vec<CustomerFollowupPurchaseFilterFact>, BusinessError>,
        ) -> Self {
            Self {
                accesses,
                rows,
                filter,
                calls: Mutex::new((0, 0, 0)),
                filter_ids: Mutex::new(Vec::new()),
            }
        }

        fn disabled(rows: Vec<CustomerFollowupWorkRow>) -> Self {
            Self::new(Ok(None), Ok(rows), Ok(Vec::new()))
        }
    }

    impl CustomerFollowupWorkRead for Fake {
        fn purchase_accesses<'a>(
            &'a mut self,
            _actor: &'a FollowupActor,
            _now: TimestampMillis,
        ) -> CustomerFollowupWorkFuture<'a, Option<CustomerFollowupWorkPurchases>> {
            self.calls.lock().unwrap().0 += 1;
            let result = std::mem::replace(&mut self.accesses, Ok(None));
            Box::pin(async move { result })
        }

        fn work_rows<'a>(
            &'a mut self,
            _actor: &'a FollowupActor,
        ) -> CustomerFollowupWorkFuture<'a, Vec<CustomerFollowupWorkRow>> {
            self.calls.lock().unwrap().1 += 1;
            let result = std::mem::replace(&mut self.rows, Ok(Vec::new()));
            Box::pin(async move { result })
        }

        fn purchase_filter<'a>(
            &'a mut self,
            _actor: &'a FollowupActor,
            ids: &'a [String],
        ) -> CustomerFollowupWorkFuture<'a, Vec<CustomerFollowupPurchaseFilterFact>> {
            self.calls.lock().unwrap().2 += 1;
            self.filter_ids.lock().unwrap().extend(ids.iter().cloned());
            let result = std::mem::replace(&mut self.filter, Ok(Vec::new()));
            Box::pin(async move { result })
        }
    }

    #[test]
    fn authorized_actor_returns_presented_rows_without_filter() {
        let own = row("followup-1", "open", "owner", true);
        let stuck = row("followup-2", "open", "owner", false);
        let mut fake = Fake::disabled(vec![own, stuck]);
        let items = block_on(customer_followup_work(
            &mut fake,
            &seller(),
            PackageEnforcementMode::Disabled,
            NOW,
        ))
        .unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].presentation.queue, "todo");
        assert!(items[0].presentation.can_act);
        assert_eq!(items[0].presentation.relationships, vec!["assigned"]);
        assert_eq!(items[1].presentation.queue, "waiting");
        assert_eq!(
            items[1].presentation.blocker,
            Some(OWNER_INELIGIBLE_BLOCKER)
        );
        assert_eq!(*fake.calls.lock().unwrap(), (1, 1, 0));
    }

    #[test]
    fn deny_without_commerce_read_is_empty_and_never_reads() {
        let mut fake = Fake::disabled(vec![row("followup-1", "open", "owner", true)]);
        let clerk = actor(&["commerce.sales"]);
        assert!(
            block_on(customer_followup_work(
                &mut fake,
                &clerk,
                PackageEnforcementMode::Disabled,
                NOW,
            ))
            .unwrap()
            .is_empty()
        );
        assert_eq!(*fake.calls.lock().unwrap(), (0, 0, 0));
    }

    #[test]
    fn purchase_without_history_hides_source_before_row_read() {
        let none = purchases(cap(true, false), cap(true, false));
        let mut fake = Fake::fake_with_accesses(Some(none));
        assert!(
            block_on(customer_followup_work(
                &mut fake,
                &seller(),
                PackageEnforcementMode::Enforced,
                NOW,
            ))
            .unwrap()
            .is_empty()
        );
        // Accesses read once; rows and filter never read.
        assert_eq!(*fake.calls.lock().unwrap(), (1, 0, 0));
    }

    impl Fake {
        fn fake_with_accesses(accesses: Option<CustomerFollowupWorkPurchases>) -> Self {
            Self::new(
                Ok(accesses),
                Ok(vec![row("followup-1", "open", "owner", true)]),
                Ok(Vec::new()),
            )
        }
    }

    #[test]
    fn empty_scope_is_empty_and_skips_enforced_filter() {
        let active = purchases(cap(true, true), cap(true, true));
        let mut fake = Fake::fake_with_accesses(Some(active));
        fake.rows = Ok(Vec::new());
        assert!(
            block_on(customer_followup_work(
                &mut fake,
                &seller(),
                PackageEnforcementMode::Enforced,
                NOW,
            ))
            .unwrap()
            .is_empty()
        );
        assert_eq!(*fake.calls.lock().unwrap(), (1, 1, 0));
    }

    #[test]
    fn enforced_filter_keeps_granted_drops_unlisted_and_redacts_refused() {
        let buys = purchases(cap(true, true), cap(false, true));
        let mut fake = Fake::new(
            Ok(Some(buys)),
            Ok(vec![
                row("followup-1", "open", "owner", true),
                row("followup-2", "open", "owner", true),
                row("followup-3", "open", "owner", true),
            ]),
            Ok(vec![
                fact("followup-1", "quote", true),
                fact("followup-2", "sales", true),
            ]),
        );
        let items = block_on(customer_followup_work(
            &mut fake,
            &seller(),
            PackageEnforcementMode::Enforced,
            NOW,
        ))
        .unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].row.id, "followup-1");
        assert_eq!(items[0].presentation.queue, "todo");
        assert!(items[0].presentation.can_act);
        assert_eq!(items[0].presentation.action_kind, None);
        assert_eq!(items[1].row.id, "followup-2");
        assert!(!items[1].presentation.can_act);
        assert_eq!(items[1].presentation.action_kind, Some("work"));
        assert_eq!(items[1].presentation.queue, "waiting");
        assert_eq!(
            items[1].presentation.next_action,
            "Review retained customer follow-up"
        );
        assert!(items[1].presentation.relationships.is_empty());
        assert_eq!(*fake.calls.lock().unwrap(), (1, 1, 1));
        assert_eq!(
            fake.filter_ids.lock().unwrap().as_slice(),
            &[
                "followup-1".to_owned(),
                "followup-2".to_owned(),
                "followup-3".to_owned()
            ]
        );
    }

    #[test]
    fn owner_refusals_map_to_empty_other_failures_propagate() {
        for refusal in [
            BusinessError::new(FailureKind::Forbidden, "FOLLOWUP_ACCESS_CHANGED", "denied"),
            BusinessError::new(
                FailureKind::NotFound,
                "CUSTOMER_FOLLOWUP_NOT_FOUND",
                "missing",
            ),
        ] {
            let mut fake = Fake::new(
                Err(refusal),
                Ok(vec![row("f-1", "open", "owner", true)]),
                Ok(Vec::new()),
            );
            assert!(
                block_on(customer_followup_work(
                    &mut fake,
                    &seller(),
                    PackageEnforcementMode::Shadow,
                    NOW,
                ))
                .unwrap()
                .is_empty()
            );
        }
        let mut fake = Fake::new(Ok(None), Err(source_invalid_work()), Ok(Vec::new()));
        assert_eq!(
            block_on(customer_followup_work(
                &mut fake,
                &seller(),
                PackageEnforcementMode::Disabled,
                NOW,
            )),
            Err(source_invalid_work())
        );
        // Enforced mode without purchase facts fails closed, before rows.
        let mut fake = Fake::disabled(vec![row("f-1", "open", "owner", true)]);
        assert_eq!(
            block_on(customer_followup_work(
                &mut fake,
                &seller(),
                PackageEnforcementMode::Enforced,
                NOW,
            )),
            Err(source_invalid_work())
        );
        assert_eq!(*fake.calls.lock().unwrap(), (1, 0, 0));
    }

    #[test]
    fn malformed_rows_and_filter_facts_fail_closed() {
        let mut fake = Fake::disabled(vec![row("f-1", "pending", "owner", true)]);
        assert_eq!(
            block_on(customer_followup_work(
                &mut fake,
                &seller(),
                PackageEnforcementMode::Disabled,
                NOW,
            )),
            Err(source_invalid_work())
        );
        let buys = purchases(cap(true, true), cap(true, true));
        let mut fake = Fake::new(
            Ok(Some(buys)),
            Ok(vec![row("f-1", "open", "owner", true)]),
            Ok(vec![fact("f-1", "invoice", true)]),
        );
        assert_eq!(
            block_on(customer_followup_work(
                &mut fake,
                &seller(),
                PackageEnforcementMode::Enforced,
                NOW,
            )),
            Err(source_invalid_work())
        );
    }
}

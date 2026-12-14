//! CRM work-queue use case.
//!
//! Native successor of the retained TypeScript `crmWork` composition
//! (`adapters/leads.ts` over `application/leads.ts` `work()`), minus
//! the two binding-side purchase stages that need composition-owned
//! execution: the per-record `filterCRMPurchasedWork` visibility read
//! (binding executes the registered analytics work-filter plans on
//! the caller's unit and applies
//! [`crate::domain::crm_work::filter_crm_work_entries`]). What stays
//! owner-side is the retained order of the remaining stages: a caller
//! without `commerce.read` gets an empty queue without reading; a
//! `sales.crm` purchase without history hides the whole source
//! before any row is read; lead rows come from the scoped records
//! read (filtered variant whenever enforcement is on), activity rows
//! from the landed activity-workspace port; the settle-existing
//! drain rewrites `canAct`/`todo` queues. The `!beta` job skip and
//! the production `crm` module gate remain Work Projection binding
//! concerns; there is no owner-side module gate in the retained
//! `crmWork` beyond the WP job construction.
use crate::domain::activities_native::ActivityActor;
use crate::domain::activity_workspace::CrmActivityRow;
use crate::domain::crm_work::{
    CrmLeadWorkRow, CrmSalesPurchase, CrmWorkEntry, crm_work_entries, drain_crm_work_entries,
    filter_crm_work_entries, purchase_visible,
};
use erpx_platform_shared_server::public::BusinessError;
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

pub type CrmWorkFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner port for the two CRM work sources. Implementations execute
/// the registered lead-records plan (unfiltered in disabled
/// enforcement, filtered otherwise; Company/branch/department binds
/// from the actor, no single-record id) and the landed activity
/// work-rows read on the caller's unit, returning rows in plan order.
pub trait CrmWorkRead: Send {
    fn lead_rows<'a>(
        &'a mut self,
        actor: &'a ActivityActor,
        filtered: bool,
    ) -> CrmWorkFuture<'a, Vec<CrmLeadWorkRow>>;
    fn activity_rows<'a>(
        &'a mut self,
        actor: &'a ActivityActor,
    ) -> CrmWorkFuture<'a, Vec<CrmActivityRow>>;
}

/// The retained `crmWork` composition (pre-filter stages). Denial and
/// the history gate return an empty queue without reading; every lead
/// row is validated before it reaches the caller.
pub async fn crm_work<R: CrmWorkRead>(
    repository: &mut R,
    actor: &ActivityActor,
    purchase: Option<&CrmSalesPurchase>,
) -> Result<Vec<CrmWorkEntry>, BusinessError> {
    if !actor.has_read {
        return Ok(Vec::new());
    }
    if !purchase_visible(purchase) {
        return Ok(Vec::new());
    }
    let leads = repository.lead_rows(actor, purchase.is_some()).await?;
    for row in &leads {
        row.validate_source()?;
    }
    let activities = repository.activity_rows(actor).await?;
    let mut entries = crm_work_entries(&leads, &activities, actor);
    drain_crm_work_entries(&mut entries, purchase);
    Ok(entries)
}

/// Composition port for the retained `crmSourceAccess` resolution:
/// `None` means package enforcement is disabled, `Some` carries the
/// `sales.crm` purchase facts. The commerce purchase boundary is not
/// a CRM dependency, so composition supplies the real port; the
/// fail-closed default below hides the whole source.
pub trait CrmWorkPurchasePort: Send {
    fn purchase<'a>(
        &'a mut self,
        actor: &'a ActivityActor,
    ) -> CrmWorkFuture<'a, Option<CrmSalesPurchase>>;
}

/// Fail-closed purchase port: no purchase facts, so the history gate
/// returns an empty queue without reading. Mounting this default can
/// never leak work.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DenyingCrmWorkPurchase;

impl CrmWorkPurchasePort for DenyingCrmWorkPurchase {
    fn purchase<'a>(
        &'a mut self,
        _actor: &'a ActivityActor,
    ) -> CrmWorkFuture<'a, Option<CrmSalesPurchase>> {
        Box::pin(async {
            Ok(Some(CrmSalesPurchase {
                new_work: false,
                settle_existing: false,
                history: false,
            }))
        })
    }
}

/// Current-authority facts the retained work-filter plan binds beyond
/// the selected actor: the caller's assignment/role and its
/// `pms.read` fact (selects the plan variant). `user_id`, company,
/// branch and department scope come from the [`ActivityActor`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CrmWorkFilterContext {
    pub assignment_id: String,
    pub role: String,
    pub can_pms_read: bool,
}

/// Composition port for the retained `filterCRMPurchasedWork`
/// visibility read. Returns the plan rows keyed by
/// `(kind_token, id)` with kind tokens `"lead"`/`"activity"` and the
/// plan's per-record `can_act`. Only called in enforced mode with at
/// least one entry; `ids` are the distinct entry ids in first-seen
/// order (the retained `[...new Set(ids)]`).
pub trait CrmWorkFilterPort: Send {
    fn visible<'a>(
        &'a mut self,
        actor: &'a ActivityActor,
        filter: &'a CrmWorkFilterContext,
        ids: &'a [String],
    ) -> CrmWorkFuture<'a, BTreeMap<(String, String), bool>>;
}

/// Fail-closed filter port: no visible rows, so the filter stage
/// drops every entry. Mounting this default in enforced mode can
/// never leak work.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DenyingCrmWorkFilter;

impl CrmWorkFilterPort for DenyingCrmWorkFilter {
    fn visible<'a>(
        &'a mut self,
        _actor: &'a ActivityActor,
        _filter: &'a CrmWorkFilterContext,
        _ids: &'a [String],
    ) -> CrmWorkFuture<'a, BTreeMap<(String, String), bool>> {
        Box::pin(async { Ok(BTreeMap::new()) })
    }
}

/// Full retained `crmWork` composition, in order: a caller without
/// `commerce.read` gets an empty queue before the purchase is even
/// resolved; the purchase port resolves `sales.crm` (`None` =
/// enforcement disabled); [`crm_work`] applies the history gate,
/// reads, mapping and settle-existing drain; finally, in enforced
/// mode only and only with entries to filter, the filter port reads
/// the per-record visibility map and
/// [`filter_crm_work_entries`] drops/rewrites. In disabled mode the
/// filter port is never consulted, exactly as the retained adapter
/// returns items unchanged.
pub async fn crm_work_purchased<R, P, F>(
    repository: &mut R,
    purchase_port: &mut P,
    filter_port: &mut F,
    actor: &ActivityActor,
    filter: &CrmWorkFilterContext,
) -> Result<Vec<CrmWorkEntry>, BusinessError>
where
    R: CrmWorkRead,
    P: CrmWorkPurchasePort,
    F: CrmWorkFilterPort,
{
    if !actor.has_read {
        return Ok(Vec::new());
    }
    let purchase = purchase_port.purchase(actor).await?;
    let entries = crm_work(repository, actor, purchase.as_ref()).await?;
    let Some(purchase) = purchase else {
        return Ok(entries);
    };
    if entries.is_empty() {
        return Ok(entries);
    }
    let mut ids: Vec<String> = Vec::new();
    for entry in &entries {
        if !ids.contains(&entry.id) {
            ids.push(entry.id.clone());
        }
    }
    let visible = filter_port.visible(actor, filter, &ids).await?;
    Ok(filter_crm_work_entries(
        entries,
        &visible,
        purchase.settle_existing,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::crm_work::source_invalid;
    use std::sync::Mutex;

    fn actor(has_read: bool) -> ActivityActor {
        ActivityActor {
            user_id: "owner".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            can_sales: true,
            can_manage: false,
            has_read,
            same_person_ids: vec![],
        }
    }

    fn lead() -> CrmLeadWorkRow {
        CrmLeadWorkRow {
            id: "lead-1".into(),
            opportunity_id: None,
            title: "Deal".into(),
            brief: "Brief".into(),
            status: "open".into(),
            stage: None,
            owner_id: "owner".into(),
            owner_name: None,
            owner_eligible: 1,
            created_by: "owner".into(),
            updated_at: 100,
            close_date: None,
            due_date: "2026-12-01".into(),
        }
    }

    fn activity() -> CrmActivityRow {
        CrmActivityRow {
            id: "act-1".into(),
            company_id: "company".into(),
            lead_id: "lead-1".into(),
            activity_type: "call".into(),
            subject: "Call".into(),
            details: "Discuss".into(),
            owner_id: "owner".into(),
            due_date: "2026-11-20".into(),
            status: "open".into(),
            outcome: None,
            version: 1,
            created_by: "owner".into(),
            created_at: 1,
            updated_at: 2,
            lead_title: "Deal".into(),
            lead_status: "open".into(),
            lead_stage: None,
            branch_id: "branch".into(),
            department_id: None,
            owner_name: None,
            owner_eligible: 1,
        }
    }

    struct Fake {
        leads: Result<Vec<CrmLeadWorkRow>, BusinessError>,
        activities: Result<Vec<CrmActivityRow>, BusinessError>,
        lead_calls: Mutex<usize>,
        activity_calls: Mutex<usize>,
        seen_filtered: Mutex<Option<bool>>,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                leads: Ok(vec![lead()]),
                activities: Ok(vec![activity()]),
                lead_calls: Mutex::new(0),
                activity_calls: Mutex::new(0),
                seen_filtered: Mutex::new(None),
            }
        }
    }

    impl CrmWorkRead for Fake {
        fn lead_rows<'a>(
            &'a mut self,
            _actor: &'a ActivityActor,
            filtered: bool,
        ) -> CrmWorkFuture<'a, Vec<CrmLeadWorkRow>> {
            *self.lead_calls.lock().unwrap() += 1;
            *self.seen_filtered.lock().unwrap() = Some(filtered);
            let result = std::mem::replace(&mut self.leads, Ok(Vec::new()));
            Box::pin(async move { result })
        }

        fn activity_rows<'a>(
            &'a mut self,
            _actor: &'a ActivityActor,
        ) -> CrmWorkFuture<'a, Vec<CrmActivityRow>> {
            *self.activity_calls.lock().unwrap() += 1;
            let result = std::mem::replace(&mut self.activities, Ok(Vec::new()));
            Box::pin(async move { result })
        }
    }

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

    #[test]
    fn authorized_actor_returns_lead_then_activity_entries() {
        let mut fake = Fake::new();
        let entries = block_on(crm_work(&mut fake, &actor(true), None)).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].kind, "crm_lead");
        assert_eq!(entries[0].can_act, Some(true));
        assert_eq!(entries[1].kind, "crm_activity");
        assert_eq!(entries[1].can_act, None);
        assert_eq!(*fake.seen_filtered.lock().unwrap(), Some(false));
    }

    #[test]
    fn denial_and_history_gate_never_read() {
        let mut fake = Fake::new();
        assert!(
            block_on(crm_work(&mut fake, &actor(false), None))
                .unwrap()
                .is_empty()
        );
        let historyless = CrmSalesPurchase {
            new_work: true,
            settle_existing: true,
            history: false,
        };
        assert!(
            block_on(crm_work(&mut fake, &actor(true), Some(&historyless)))
                .unwrap()
                .is_empty()
        );
        assert_eq!(*fake.lead_calls.lock().unwrap(), 0);
        assert_eq!(*fake.activity_calls.lock().unwrap(), 0);
    }

    #[test]
    fn purchase_selects_filtered_reads_and_drains_entries() {
        let mut fake = Fake::new();
        let draining = CrmSalesPurchase {
            new_work: false,
            settle_existing: false,
            history: true,
        };
        let entries = block_on(crm_work(&mut fake, &actor(true), Some(&draining))).unwrap();
        assert_eq!(*fake.seen_filtered.lock().unwrap(), Some(true));
        assert_eq!(entries[0].can_act, Some(false));
        assert_eq!(entries[0].queue, "waiting");
        assert_eq!(entries[1].can_act, Some(false));
        assert_eq!(entries[1].queue, "waiting");
    }

    #[test]
    fn repository_failures_propagate() {
        let mut fake = Fake::new();
        fake.leads = Err(source_invalid());
        assert_eq!(
            block_on(crm_work(&mut fake, &actor(true), None)),
            Err(source_invalid())
        );
        assert_eq!(*fake.activity_calls.lock().unwrap(), 0);
    }

    #[test]
    fn activity_failure_and_invalid_lead_row_short_circuit() {
        let mut fake = Fake::new();
        fake.activities = Err(source_invalid());
        assert_eq!(
            block_on(crm_work(&mut fake, &actor(true), None)),
            Err(source_invalid())
        );
        assert_eq!(*fake.lead_calls.lock().unwrap(), 1);

        let mut fake = Fake::new();
        fake.leads = Ok(vec![CrmLeadWorkRow {
            status: "closed".into(),
            ..lead()
        }]);
        assert_eq!(
            block_on(crm_work(&mut fake, &actor(true), None)),
            Err(source_invalid())
        );
        assert_eq!(*fake.activity_calls.lock().unwrap(), 0);
    }

    struct FixedPurchase {
        result: Result<Option<CrmSalesPurchase>, BusinessError>,
        calls: Mutex<usize>,
    }

    impl FixedPurchase {
        fn new(result: Result<Option<CrmSalesPurchase>, BusinessError>) -> Self {
            Self {
                result,
                calls: Mutex::new(0),
            }
        }
    }

    impl CrmWorkPurchasePort for FixedPurchase {
        fn purchase<'a>(
            &'a mut self,
            _actor: &'a ActivityActor,
        ) -> CrmWorkFuture<'a, Option<CrmSalesPurchase>> {
            *self.calls.lock().unwrap() += 1;
            let result = std::mem::replace(&mut self.result, Ok(None));
            Box::pin(async move { result })
        }
    }

    struct FixedFilter {
        visible: Result<BTreeMap<(String, String), bool>, BusinessError>,
        calls: Mutex<usize>,
        seen_ids: Mutex<Vec<String>>,
    }

    impl FixedFilter {
        fn new(visible: BTreeMap<(String, String), bool>) -> Self {
            Self {
                visible: Ok(visible),
                calls: Mutex::new(0),
                seen_ids: Mutex::new(Vec::new()),
            }
        }
    }

    impl CrmWorkFilterPort for FixedFilter {
        fn visible<'a>(
            &'a mut self,
            _actor: &'a ActivityActor,
            _filter: &'a CrmWorkFilterContext,
            ids: &'a [String],
        ) -> CrmWorkFuture<'a, BTreeMap<(String, String), bool>> {
            *self.calls.lock().unwrap() += 1;
            *self.seen_ids.lock().unwrap() = ids.to_vec();
            let result = std::mem::replace(&mut self.visible, Ok(BTreeMap::new()));
            Box::pin(async move { result })
        }
    }

    fn filter_context() -> CrmWorkFilterContext {
        CrmWorkFilterContext {
            assignment_id: "assignment".into(),
            role: "sales".into(),
            can_pms_read: false,
        }
    }

    #[test]
    fn denial_skips_purchase_reads_and_filter() {
        let mut fake = Fake::new();
        let mut purchase = FixedPurchase::new(Ok(None));
        let mut filter = FixedFilter::new(BTreeMap::new());
        let entries = block_on(crm_work_purchased(
            &mut fake,
            &mut purchase,
            &mut filter,
            &actor(false),
            &filter_context(),
        ))
        .unwrap();
        assert!(entries.is_empty());
        assert_eq!(*purchase.calls.lock().unwrap(), 0);
        assert_eq!(*fake.lead_calls.lock().unwrap(), 0);
        assert_eq!(*filter.calls.lock().unwrap(), 0);
    }

    #[test]
    fn disabled_mode_skips_the_filter_stage() {
        let mut fake = Fake::new();
        let mut purchase = FixedPurchase::new(Ok(None));
        let mut filter = FixedFilter::new(BTreeMap::new());
        let entries = block_on(crm_work_purchased(
            &mut fake,
            &mut purchase,
            &mut filter,
            &actor(true),
            &filter_context(),
        ))
        .unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].can_act, None);
        assert_eq!(*filter.calls.lock().unwrap(), 0);
    }

    #[test]
    fn enforced_mode_drains_then_filters_with_deduped_ids() {
        let mut fake = Fake::new();
        let draining = CrmSalesPurchase {
            new_work: false,
            settle_existing: false,
            history: true,
        };
        let mut purchase = FixedPurchase::new(Ok(Some(draining)));
        let visible: BTreeMap<(String, String), bool> =
            [(("lead".to_owned(), "lead-1".to_owned()), true)]
                .into_iter()
                .collect();
        let mut filter = FixedFilter::new(visible);
        let entries = block_on(crm_work_purchased(
            &mut fake,
            &mut purchase,
            &mut filter,
            &actor(true),
            &filter_context(),
        ))
        .unwrap();
        // Activity row is invisible and drops; the lead row survives
        // rewritten because settle-existing is not purchased.
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].kind, "crm_lead");
        assert_eq!(entries[0].can_act, Some(false));
        assert_eq!(entries[0].action_kind, Some("work"));
        assert_eq!(
            *filter.seen_ids.lock().unwrap(),
            vec!["lead-1".to_owned(), "act-1".to_owned()]
        );
    }

    #[test]
    fn fail_closed_defaults_hide_everything() {
        let mut fake = Fake::new();
        let mut purchase = DenyingCrmWorkPurchase;
        let mut filter = DenyingCrmWorkFilter;
        let entries = block_on(crm_work_purchased(
            &mut fake,
            &mut purchase,
            &mut filter,
            &actor(true),
            &filter_context(),
        ))
        .unwrap();
        assert!(entries.is_empty());
        assert_eq!(*fake.lead_calls.lock().unwrap(), 0);

        // Enforced purchase with the denying filter drops all rows.
        let mut fake = Fake::new();
        let mut purchase = FixedPurchase::new(Ok(Some(CrmSalesPurchase {
            new_work: true,
            settle_existing: true,
            history: true,
        })));
        let entries = block_on(crm_work_purchased(
            &mut fake,
            &mut purchase,
            &mut filter,
            &actor(true),
            &filter_context(),
        ))
        .unwrap();
        assert!(entries.is_empty());
    }

    #[test]
    fn purchase_and_filter_failures_propagate() {
        let mut fake = Fake::new();
        let mut purchase = FixedPurchase::new(Err(source_invalid()));
        let mut filter = FixedFilter::new(BTreeMap::new());
        assert_eq!(
            block_on(crm_work_purchased(
                &mut fake,
                &mut purchase,
                &mut filter,
                &actor(true),
                &filter_context(),
            )),
            Err(source_invalid())
        );
        assert_eq!(*fake.lead_calls.lock().unwrap(), 0);

        let mut fake = Fake::new();
        let mut purchase = FixedPurchase::new(Ok(Some(CrmSalesPurchase {
            new_work: true,
            settle_existing: true,
            history: true,
        })));
        let mut filter = FixedFilter::new(BTreeMap::new());
        filter.visible = Err(source_invalid());
        assert_eq!(
            block_on(crm_work_purchased(
                &mut fake,
                &mut purchase,
                &mut filter,
                &actor(true),
                &filter_context(),
            )),
            Err(source_invalid())
        );
    }
}

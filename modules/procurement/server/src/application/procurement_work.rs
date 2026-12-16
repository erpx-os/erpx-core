//! Procurement work-queue use cases.
//!
//! Native successor of the retained TypeScript `rfqWork` and
//! `supplierPromiseWork` application mappings over the owner
//! work-row reads. Both retained adapters returned an empty queue
//! when the actor lacked `commerce.read`, and the retained Work
//! Projection snapshot suppressed 403/404 source failures instead
//! of failing the whole page; these use cases preserve that
//! binding convention: a `Forbidden`/`NotFound` refusal — from the
//! actor's permissions/module or from the owner read — arrives as
//! an empty row list, never as an error. Any other failure (stale
//! context, unavailable source, malformed row) propagates so the
//! Work Projection snapshot can degrade or fail by its own policy.
//!
//! Visibility is the retained read gate on the selected context:
//! `commerce.read` plus the `procurement` module (the
//! [`ProcurementWorkActor::require_read`] policy shared by the
//! Procurement reads; the missing-`commerce.read` half is checked
//! first and returns empty without reading, exactly like the
//! retained adapters). The `!beta` job skips, the production
//! `procurement` module map and the per-source `supply.purchasing`
//! purchase facts remain binding concerns — supply the purchase to
//! the rows' `purchase_can_act`/`purchase_queue` helpers and skip
//! the source entirely when `purchase_visible` is false. Row scope
//! (Company, and branch/department when the actor is scoped) is
//! bound by the repository from the same actor.

use crate::domain::procurement_work::{ProcurementWorkActor, RfqWorkRow, SupplierPromiseWorkRow};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use std::future::Future;
use std::pin::Pin;

pub type ProcurementWorkFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner port for the RFQ work rows. Implementations execute the
/// registered `RD_RFQ_WORK_ROWS` plan on the caller's unit with the
/// actor's scope; they return the visible rows in the plan's order
/// (`needed_date`).
pub trait RfqWorkRead: Send + Sync {
    fn rfq_rows<'a>(
        &'a mut self,
        actor: &'a ProcurementWorkActor,
    ) -> ProcurementWorkFuture<'a, Vec<RfqWorkRow>>;
}

/// Owner port for the supplier-promise work rows. Implementations
/// execute the registered `RD_PROMISE_WORK_ROWS` plan on the
/// caller's unit with the actor's scope; they return the visible
/// rows in the plan's order (`due_date, id`).
pub trait SupplierPromiseWorkRead: Send + Sync {
    fn promise_rows<'a>(
        &'a mut self,
        actor: &'a ProcurementWorkActor,
    ) -> ProcurementWorkFuture<'a, Vec<SupplierPromiseWorkRow>>;
}

fn is_owner_refusal(error: &BusinessError) -> bool {
    matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound)
}

/// `Ok(true)` proceeds to the owner read; `Ok(false)` is an empty
/// queue (missing `commerce.read`, or a module refusal). A stale
/// context propagates.
fn authorized(actor: &ProcurementWorkActor, now: TimestampMillis) -> Result<bool, BusinessError> {
    if !actor.can_read() {
        return Ok(false);
    }
    match actor.require_read(now) {
        Ok(()) => Ok(true),
        Err(error) if is_owner_refusal(&error) => Ok(false),
        Err(error) => Err(error),
    }
}

/// The retained `rfqWork` composition: authorize, then return the
/// scoped RFQ work rows. Denial and owner 403/404 refusals return
/// an empty queue; every row is validated before it reaches the
/// caller.
pub async fn rfq_work<R: RfqWorkRead>(
    repository: &mut R,
    actor: &ProcurementWorkActor,
    now: TimestampMillis,
) -> Result<Vec<RfqWorkRow>, BusinessError> {
    if !authorized(actor, now)? {
        return Ok(Vec::new());
    }
    let rows = match repository.rfq_rows(actor).await {
        Ok(rows) => rows,
        Err(error) if is_owner_refusal(&error) => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    for row in &rows {
        row.validate_source()?;
    }
    Ok(rows)
}

/// The retained `supplierPromiseWork` composition: authorize, then
/// return the scoped supplier-promise work rows. Denial and owner
/// 403/404 refusals return an empty queue; every row is validated
/// before it reaches the caller.
pub async fn supplier_promise_work<R: SupplierPromiseWorkRead>(
    repository: &mut R,
    actor: &ProcurementWorkActor,
    now: TimestampMillis,
) -> Result<Vec<SupplierPromiseWorkRow>, BusinessError> {
    if !authorized(actor, now)? {
        return Ok(Vec::new());
    }
    let rows = match repository.promise_rows(actor).await {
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
    use crate::domain::procurement_work::{RfqWorkRow, SupplierPromiseWorkRow, source_invalid};
    use erpx_platform_shared_server::public::{CompanyId, RecordId};
    use std::sync::Mutex;

    const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

    fn actor(
        permissions: &[&str],
        modules: &[&str],
        branch: Option<&str>,
        department: Option<&str>,
    ) -> ProcurementWorkActor {
        ProcurementWorkActor {
            user_id: "manager".into(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: branch.map(|value| RecordId::new(value).unwrap()),
            department_id: department.map(|value| RecordId::new(value).unwrap()),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            modules: modules.iter().map(|value| (*value).to_owned()).collect(),
            same_person_ids: Vec::new(),
            expires_at: NOW.get() + 60_000,
        }
    }

    fn reader(branch: Option<&str>, department: Option<&str>) -> ProcurementWorkActor {
        actor(
            &["commerce.read", "commerce.purchase"],
            &["procurement"],
            branch,
            department,
        )
    }

    fn rfq() -> RfqWorkRow {
        RfqWorkRow {
            id: "rfq-1".into(),
            title: "Steel brackets".into(),
            demand_evidence: "Production needs brackets".into(),
            status: "collecting".into(),
            updated_at: 100,
            needed_date: "2026-09-06".into(),
            created_by: Some("owner".into()),
            submitted_by: None,
            offer_recorder: None,
            source_ready: true,
            eligible_count: 1,
        }
    }

    fn promise() -> SupplierPromiseWorkRow {
        SupplierPromiseWorkRow {
            id: "order-1".into(),
            number: "PO-100".into(),
            updated_at: 200,
            due_date: "2026-09-05".into(),
            followup_date: "2026-09-08".into(),
            outstanding_milli: 6_000,
            promised_milli: 4_000,
            candidates: 1,
        }
    }

    struct Fake {
        rfq_result: Result<Vec<RfqWorkRow>, BusinessError>,
        promise_result: Result<Vec<SupplierPromiseWorkRow>, BusinessError>,
        rfq_calls: Mutex<usize>,
        promise_calls: Mutex<usize>,
        seen_scope: Mutex<Vec<(String, Option<String>, Option<String>)>>,
    }

    impl Fake {
        fn new(
            rfq_result: Result<Vec<RfqWorkRow>, BusinessError>,
            promise_result: Result<Vec<SupplierPromiseWorkRow>, BusinessError>,
        ) -> Self {
            Self {
                rfq_result,
                promise_result,
                rfq_calls: Mutex::new(0),
                promise_calls: Mutex::new(0),
                seen_scope: Mutex::new(Vec::new()),
            }
        }

        fn scope(&self, actor: &ProcurementWorkActor) {
            self.seen_scope.lock().unwrap().push((
                actor.company_id.as_str().to_owned(),
                actor
                    .branch_id
                    .as_ref()
                    .map(|value| value.as_str().to_owned()),
                actor
                    .department_id
                    .as_ref()
                    .map(|value| value.as_str().to_owned()),
            ));
        }
    }

    impl RfqWorkRead for Fake {
        fn rfq_rows<'a>(
            &'a mut self,
            actor: &'a ProcurementWorkActor,
        ) -> ProcurementWorkFuture<'a, Vec<RfqWorkRow>> {
            *self.rfq_calls.lock().unwrap() += 1;
            self.scope(actor);
            let result = std::mem::replace(&mut self.rfq_result, Ok(Vec::new()));
            Box::pin(async move { result })
        }
    }

    impl SupplierPromiseWorkRead for Fake {
        fn promise_rows<'a>(
            &'a mut self,
            actor: &'a ProcurementWorkActor,
        ) -> ProcurementWorkFuture<'a, Vec<SupplierPromiseWorkRow>> {
            *self.promise_calls.lock().unwrap() += 1;
            self.scope(actor);
            let result = std::mem::replace(&mut self.promise_result, Ok(Vec::new()));
            Box::pin(async move { result })
        }
    }

    #[tokio::test]
    async fn authorized_actors_return_scoped_rows_for_both_sources() {
        let who = reader(Some("branch-1"), Some("dept-1"));
        let mut fake = Fake::new(Ok(vec![rfq()]), Ok(vec![promise()]));
        assert_eq!(rfq_work(&mut fake, &who, NOW).await.unwrap(), vec![rfq()]);
        assert_eq!(
            supplier_promise_work(&mut fake, &who, NOW).await.unwrap(),
            vec![promise()]
        );
        assert_eq!(*fake.rfq_calls.lock().unwrap(), 1);
        assert_eq!(*fake.promise_calls.lock().unwrap(), 1);
        assert_eq!(
            fake.seen_scope.lock().unwrap().as_slice(),
            &[
                (
                    "company".to_owned(),
                    Some("branch-1".to_owned()),
                    Some("dept-1".to_owned())
                ),
                (
                    "company".to_owned(),
                    Some("branch-1".to_owned()),
                    Some("dept-1".to_owned())
                ),
            ]
        );
    }

    #[tokio::test]
    async fn unscoped_actor_passes_the_null_scope() {
        let mut fake = Fake::new(Ok(vec![rfq()]), Ok(vec![promise()]));
        let who = reader(None, None);
        assert_eq!(rfq_work(&mut fake, &who, NOW).await.unwrap().len(), 1);
        assert_eq!(
            supplier_promise_work(&mut fake, &who, NOW)
                .await
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            fake.seen_scope.lock().unwrap().as_slice(),
            &[
                ("company".to_owned(), None, None),
                ("company".to_owned(), None, None),
            ]
        );
    }

    #[tokio::test]
    async fn denied_actors_return_empty_without_reading() {
        let mut fake = Fake::new(Ok(vec![rfq()]), Ok(vec![promise()]));
        for who in [
            // No commerce.read: the retained early empty return.
            actor(&["commerce.purchase"], &["procurement"], None, None),
            // No procurement module: owner refusal, still no read.
            actor(&["commerce.read"], &["finance"], None, None),
            actor(&[], &[], Some("branch-1"), Some("dept-1")),
        ] {
            assert!(rfq_work(&mut fake, &who, NOW).await.unwrap().is_empty());
            assert!(
                supplier_promise_work(&mut fake, &who, NOW)
                    .await
                    .unwrap()
                    .is_empty()
            );
        }
        assert_eq!(*fake.rfq_calls.lock().unwrap(), 0);
        assert_eq!(*fake.promise_calls.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn stale_context_propagates_instead_of_emptying() {
        let mut who = reader(None, None);
        who.expires_at = NOW.get();
        let mut fake = Fake::new(Ok(vec![rfq()]), Ok(vec![promise()]));
        for error in [
            rfq_work(&mut fake, &who, NOW).await.unwrap_err(),
            supplier_promise_work(&mut fake, &who, NOW)
                .await
                .unwrap_err(),
        ] {
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        }
        assert_eq!(*fake.rfq_calls.lock().unwrap(), 0);
        assert_eq!(*fake.promise_calls.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn owner_refusals_map_to_empty_and_other_failures_propagate() {
        let who = reader(None, None);
        for refusal in [
            BusinessError::new(
                FailureKind::Forbidden,
                "PROCUREMENT_ACCESS_CHANGED",
                "The original purchasing assignment is no longer current.",
            ),
            BusinessError::new(
                FailureKind::NotFound,
                "PROCUREMENT_SOURCE_NOT_FOUND",
                "The original purchasing source was not found in this workspace.",
            ),
        ] {
            let mut fake = Fake::new(Err(refusal.clone()), Err(refusal.clone()));
            assert!(rfq_work(&mut fake, &who, NOW).await.unwrap().is_empty());
            assert!(
                supplier_promise_work(&mut fake, &who, NOW)
                    .await
                    .unwrap()
                    .is_empty()
            );
        }

        let down = source_invalid();
        let mut fake = Fake::new(Err(down.clone()), Err(down.clone()));
        assert_eq!(rfq_work(&mut fake, &who, NOW).await, Err(down.clone()));
        assert_eq!(supplier_promise_work(&mut fake, &who, NOW).await, Err(down));
    }

    #[tokio::test]
    async fn empty_source_is_empty_and_malformed_rows_fail_closed() {
        let who = reader(None, None);
        let mut fake = Fake::new(Ok(Vec::new()), Ok(Vec::new()));
        assert!(rfq_work(&mut fake, &who, NOW).await.unwrap().is_empty());
        assert!(
            supplier_promise_work(&mut fake, &who, NOW)
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(*fake.rfq_calls.lock().unwrap(), 1);
        assert_eq!(*fake.promise_calls.lock().unwrap(), 1);

        let mut bad_rfq = rfq();
        bad_rfq.status = "ordered".into();
        let mut fake = Fake::new(Ok(vec![bad_rfq]), Ok(Vec::new()));
        assert_eq!(rfq_work(&mut fake, &who, NOW).await, Err(source_invalid()));

        let mut bad_promise = promise();
        bad_promise.due_date = "2026-13-01".into();
        let mut fake = Fake::new(Ok(Vec::new()), Ok(vec![bad_promise]));
        assert_eq!(
            supplier_promise_work(&mut fake, &who, NOW).await,
            Err(source_invalid())
        );
    }
}

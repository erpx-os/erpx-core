//! Manufacturing work-queue use case.
//!
//! Native successor of the retained TypeScript `manufacturingWork`
//! application mapping (`application/production.ts`) over the
//! `open-orders` owner read. The retained adapter returned an empty
//! queue when the actor's modules did not include `manufacturing`,
//! and the retained Work Projection snapshot suppressed 403/404
//! source failures instead of failing the whole page; this use case
//! preserves that binding convention: a `Forbidden`/`NotFound`
//! refusal — from the actor's permissions/module or from the owner
//! read — arrives as an empty row list, never as an error. Any other
//! failure (stale context, unavailable source, malformed row)
//! propagates so the Work Projection snapshot can degrade or fail by
//! its own policy.
//!
//! Visibility is the retained read gate on the selected context:
//! `records.read` plus the `manufacturing` module (the
//! [`BomActor::require_read`] policy shared by the Manufacturing
//! reads). The retained application mapping itself checked only the
//! module before reading; the `records.read` half arrives through
//! the purchase path (`manufacturingWorkspacePurchases` ->
//! `current(.., "records.read", "manufacturing")` throws 403, which
//! the snapshot suppresses) and through the selected WorkContext the
//! Work Projection binding supplies. The `!beta` job gate and the
//! per-record purchase facts remain binding concerns — supply the
//! purchase to [`ManufacturingWorkRow::purchase_can_act`] and skip
//! or filter by [`purchase_visible`] stage-by-stage. Row scope
//! (Company, and branch when the actor is scoped) is bound by the
//! repository from the same actor; department never scopes orders.

use crate::domain::bom::BomActor;
use crate::domain::manufacturing_work::{ManufacturingWorkRow, purchase_visible};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use std::future::Future;
use std::pin::Pin;

pub type ManufacturingWorkFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner port for the open-order work rows. Implementations execute
/// the registered `open-orders` plan on the caller's unit with the
/// actor's Company/branch scope; they return the visible rows in the
/// plan's order (`updated_at DESC`).
pub trait ManufacturingWorkRead: Send + Sync {
    fn work_rows<'a>(
        &'a mut self,
        actor: &'a BomActor,
    ) -> ManufacturingWorkFuture<'a, Vec<ManufacturingWorkRow>>;
}

fn is_owner_refusal(error: &BusinessError) -> bool {
    matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound)
}

/// The retained `manufacturingWork` composition: authorize, then map
/// the scoped open-order rows. Authorization denial and owner
/// 403/404 refusals return an empty queue; every row is validated
/// before it reaches the caller.
pub async fn manufacturing_work<R: ManufacturingWorkRead>(
    repository: &mut R,
    actor: &BomActor,
    now: TimestampMillis,
) -> Result<Vec<ManufacturingWorkRow>, BusinessError> {
    if let Err(error) = actor.require_read(now) {
        if is_owner_refusal(&error) {
            return Ok(Vec::new());
        }
        return Err(error);
    }
    let rows = match repository.work_rows(actor).await {
        Ok(rows) => rows,
        Err(error) if is_owner_refusal(&error) => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    for row in &rows {
        row.validate_source()?;
    }
    Ok(rows)
}

/// Retained workspace purchase stage, as a filter over already-read
/// rows: with a `manufacturing.execution` purchase whose history is
/// gone the retained adapter contributed no items at all. Bindings
/// that resolve purchases before reading should instead skip the
/// read entirely when this is false.
pub fn filter_purchase_visible(
    rows: Vec<ManufacturingWorkRow>,
    purchase: Option<&crate::domain::manufacturing_work::ManufacturingOrderPurchase>,
) -> Vec<ManufacturingWorkRow> {
    if purchase_visible(purchase) {
        rows
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::manufacturing_work::ManufacturingOrderPurchase;
    use erpx_platform_shared_server::public::{CompanyId, RecordId};
    use std::sync::Mutex;

    const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

    fn actor(permissions: &[&str], modules: &[&str], branch: Option<&str>) -> BomActor {
        BomActor {
            user_id: "operator".into(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: branch.map(|value| RecordId::new(value).unwrap()),
            department_id: None,
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            modules: modules.iter().map(|value| (*value).to_owned()).collect(),
            expires_at: NOW.get() + 60_000,
        }
    }

    fn allowed(branch: Option<&str>) -> BomActor {
        actor(&["records.read"], &["manufacturing"], branch)
    }

    fn row() -> ManufacturingWorkRow {
        ManufacturingWorkRow {
            id: "order-1".into(),
            specification_name: "Bounded assembly".into(),
            planned_quantity_milli: 10_000,
            status: "planned".into(),
            updated_at: 100,
        }
    }

    struct Fake {
        result: Result<Vec<ManufacturingWorkRow>, BusinessError>,
        calls: Mutex<usize>,
        seen_branch: Mutex<Option<Option<String>>>,
    }

    impl Fake {
        fn new(result: Result<Vec<ManufacturingWorkRow>, BusinessError>) -> Self {
            Self {
                result,
                calls: Mutex::new(0),
                seen_branch: Mutex::new(None),
            }
        }
    }

    impl ManufacturingWorkRead for Fake {
        fn work_rows<'a>(
            &'a mut self,
            actor: &'a BomActor,
        ) -> ManufacturingWorkFuture<'a, Vec<ManufacturingWorkRow>> {
            *self.calls.lock().unwrap() += 1;
            *self.seen_branch.lock().unwrap() = Some(
                actor
                    .branch_id
                    .as_ref()
                    .map(|value| value.as_str().to_owned()),
            );
            let result = std::mem::replace(&mut self.result, Ok(Vec::new()));
            Box::pin(async move { result })
        }
    }

    #[tokio::test]
    async fn authorized_actor_returns_scoped_rows() {
        let mut fake = Fake::new(Ok(vec![row()]));
        let who = allowed(Some("branch-1"));
        let rows = manufacturing_work(&mut fake, &who, NOW).await.unwrap();
        assert_eq!(rows, vec![row()]);
        assert_eq!(*fake.calls.lock().unwrap(), 1);
        assert_eq!(
            *fake.seen_branch.lock().unwrap(),
            Some(Some("branch-1".to_owned()))
        );
    }

    #[tokio::test]
    async fn unscoped_actor_passes_the_null_branch_scope() {
        let mut fake = Fake::new(Ok(vec![row()]));
        let who = allowed(None);
        assert_eq!(
            manufacturing_work(&mut fake, &who, NOW)
                .await
                .unwrap()
                .len(),
            1
        );
        assert_eq!(*fake.seen_branch.lock().unwrap(), Some(None));
    }

    #[tokio::test]
    async fn permission_or_module_denial_returns_empty_without_reading() {
        for who in [
            actor(&[], &["manufacturing"], Some("branch-1")),
            actor(&["records.read"], &["planning"], Some("branch-1")),
            actor(&["records.write"], &["manufacturing"], None),
        ] {
            let mut fake = Fake::new(Ok(vec![row()]));
            assert!(
                manufacturing_work(&mut fake, &who, NOW)
                    .await
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(*fake.calls.lock().unwrap(), 0);
        }
    }

    #[tokio::test]
    async fn stale_context_propagates_instead_of_emptying() {
        let mut fake = Fake::new(Ok(vec![row()]));
        let mut who = allowed(None);
        who.expires_at = NOW.get();
        let error = manufacturing_work(&mut fake, &who, NOW).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(*fake.calls.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn owner_refusal_maps_to_empty_and_other_failures_propagate() {
        let who = allowed(None);
        let mut fake = Fake::new(Err(BusinessError::new(
            FailureKind::Forbidden,
            "MANUFACTURING_ACCESS_CHANGED",
            "The original production assignment is no longer current.",
        )));
        assert!(
            manufacturing_work(&mut fake, &who, NOW)
                .await
                .unwrap()
                .is_empty()
        );

        let mut fake = Fake::new(Err(BusinessError::new(
            FailureKind::NotFound,
            "PRODUCTION_SOURCE_NOT_FOUND",
            "The original production source is unavailable in this workspace.",
        )));
        assert!(
            manufacturing_work(&mut fake, &who, NOW)
                .await
                .unwrap()
                .is_empty()
        );

        let down = crate::domain::manufacturing_work::source_invalid();
        let mut fake = Fake::new(Err(down.clone()));
        assert_eq!(manufacturing_work(&mut fake, &who, NOW).await, Err(down));
    }

    #[tokio::test]
    async fn malformed_rows_fail_closed() {
        let mut bad = row();
        bad.status = "completed".into();
        let mut fake = Fake::new(Ok(vec![bad]));
        assert_eq!(
            manufacturing_work(&mut fake, &allowed(None), NOW).await,
            Err(crate::domain::manufacturing_work::source_invalid())
        );
    }

    #[test]
    fn workspace_history_gate_collapses_the_source() {
        let gone = ManufacturingOrderPurchase {
            new_work: true,
            settle_existing: true,
            history: false,
        };
        assert!(filter_purchase_visible(vec![row()], Some(&gone)).is_empty());
        assert_eq!(filter_purchase_visible(vec![row()], None), vec![row()]);
        let draining = ManufacturingOrderPurchase {
            history: true,
            ..gone
        };
        assert_eq!(
            filter_purchase_visible(vec![row()], Some(&draining)),
            vec![row()]
        );
    }
}

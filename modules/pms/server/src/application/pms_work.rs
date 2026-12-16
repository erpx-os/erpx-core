//! PMS operational work use case.
//!
//! Native successor of the retained TypeScript `pmsWork` composition
//! (`application/pms.ts` over `pmsOperationalWork`): the retained gate
//! returns an empty queue for actors without `pms.read` (or the
//! `finance.read` + `pms.reports` pair), for department-scoped
//! contexts and for beta contexts; this use case preserves it exactly
//! and never reads in those cases. Owner 403/404 refusals likewise
//! arrive as an empty queue; every other failure propagates.
//!
//! Row scope is bound by the repository from the same actor through
//! the closed `PMS_RD_HOME_TASKS` plan: Company, branch when scoped
//! (no branch sees every branch), the eight permission flags and the
//! readable-source assignment EXISTS. The production module gate
//! (`Hotel operations: ['pms']`) and the `!beta` job skip stay Work
//! Snapshot binding concerns; beta is also denied owner-side above.
//! The `pms.front-desk` purchase history gate and settle-existing
//! drain overlay stay binding concerns — supply the purchase to
//! [`PmsWorkItem::purchase_can_act`]/[`PmsWorkItem::purchase_queue`]
//! and skip this source entirely when [`purchase_visible`] is false.
//! POS room-charge reversal rows appended by the retained adapter are
//! a separate native port and remain a binding concern.

use crate::domain::pms_work::{PmsWorkActor, PmsWorkRow};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::future::Future;
use std::pin::Pin;

pub type PmsWorkFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner port for the operational task rows. Implementations execute
/// the registered `pms_rd_home_tasks` plan on the caller's unit with
/// the actor's Company/branch scope and permission flags.
pub trait PmsWorkRead: Send {
    fn work_rows<'a>(&'a mut self, actor: &'a PmsWorkActor) -> PmsWorkFuture<'a, Vec<PmsWorkRow>>;
}

fn is_owner_refusal(error: &BusinessError) -> bool {
    matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound)
}

/// The retained `pmsWork` composition: authorize, then return the
/// scoped operational rows. Denial and owner 403/404 refusals return
/// an empty queue; every row is validated before it reaches the caller.
pub async fn pms_work<R: PmsWorkRead>(
    repository: &mut R,
    actor: &PmsWorkActor,
) -> Result<Vec<PmsWorkRow>, BusinessError> {
    if !actor.work_allowed() {
        return Ok(Vec::new());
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::pms_work::source_invalid_work;
    use serde_json::json;
    use std::sync::Mutex;

    fn actor(permissions: &[&str]) -> PmsWorkActor {
        PmsWorkActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            beta: false,
            assignment_id: Some("grant-1".into()),
            permissions: permissions.iter().map(|v| (*v).to_owned()).collect(),
        }
    }

    fn row() -> PmsWorkRow {
        PmsWorkRow {
            id: "rec-1".into(),
            property_id: "prop-1".into(),
            kind: "task".into(),
            data: json!({"state": "dirty"}),
            version: 1,
            updated_at: 100,
            company_id: "company".into(),
            branch_id: "branch-1".into(),
            property_name: "Riverside".into(),
            business_date: "2026-11-04".into(),
            label: "housekeeping".into(),
            urgent: false,
            actionable: true,
            room_number: None,
            page_key: "1".into(),
        }
    }

    /// The crate declares tokio only as a dev-dependency, which unit
    /// tests may use; the fake future is ready on first poll regardless.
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
        result: Result<Vec<PmsWorkRow>, BusinessError>,
        calls: Mutex<usize>,
        scopes: Mutex<Vec<(String, Option<String>, Option<String>)>>,
    }

    impl Fake {
        fn new(result: Result<Vec<PmsWorkRow>, BusinessError>) -> Self {
            Self {
                result,
                calls: Mutex::new(0),
                scopes: Mutex::new(Vec::new()),
            }
        }
    }

    impl PmsWorkRead for Fake {
        fn work_rows<'a>(
            &'a mut self,
            actor: &'a PmsWorkActor,
        ) -> PmsWorkFuture<'a, Vec<PmsWorkRow>> {
            *self.calls.lock().unwrap() += 1;
            self.scopes.lock().unwrap().push((
                actor.company_id.clone(),
                actor.branch_id.clone(),
                actor.assignment_id.clone(),
            ));
            let result = std::mem::replace(&mut self.result, Ok(Vec::new()));
            Box::pin(async move { result })
        }
    }

    #[test]
    fn authorized_actor_returns_scoped_rows() {
        let mut fake = Fake::new(Ok(vec![row()]));
        let who = actor(&["pms.read"]);
        let rows = block_on(pms_work(&mut fake, &who)).unwrap();
        assert_eq!(rows, vec![row()]);
        assert_eq!(*fake.calls.lock().unwrap(), 1);
        assert_eq!(
            fake.scopes.lock().unwrap().as_slice(),
            &[(
                "company".to_owned(),
                Some("branch-1".to_owned()),
                Some("grant-1".to_owned())
            )]
        );
        // The finance pair authorizes the same read.
        let mut fake = Fake::new(Ok(vec![row()]));
        let finance = actor(&["finance.read", "pms.reports"]);
        assert_eq!(block_on(pms_work(&mut fake, &finance)).unwrap().len(), 1);
    }

    #[test]
    fn deny_is_empty_and_never_reads() {
        let mut fake = Fake::new(Ok(vec![row()]));
        for denied in [
            actor(&[]),
            actor(&["finance.read"]),
            actor(&["pms.reports"]),
            PmsWorkActor {
                department_id: Some("dept-1".into()),
                ..actor(&["pms.read"])
            },
            PmsWorkActor {
                beta: true,
                ..actor(&["pms.read"])
            },
        ] {
            assert!(block_on(pms_work(&mut fake, &denied)).unwrap().is_empty());
        }
        assert_eq!(*fake.calls.lock().unwrap(), 0);
    }

    #[test]
    fn empty_scope_is_empty_not_an_error() {
        let mut fake = Fake::new(Ok(Vec::new()));
        assert!(
            block_on(pms_work(&mut fake, &actor(&["pms.read"])))
                .unwrap()
                .is_empty()
        );
        assert_eq!(*fake.calls.lock().unwrap(), 1);
    }

    #[test]
    fn owner_refusals_map_to_empty_other_failures_propagate() {
        let who = actor(&["pms.read"]);
        for refusal in [
            BusinessError::new(FailureKind::Forbidden, "PERMISSION_REQUIRED", "denied"),
            BusinessError::new(FailureKind::NotFound, "PMS_NOT_FOUND", "missing"),
        ] {
            let mut fake = Fake::new(Err(refusal));
            assert!(block_on(pms_work(&mut fake, &who)).unwrap().is_empty());
        }
        let mut fake = Fake::new(Err(source_invalid_work()));
        assert_eq!(
            block_on(pms_work(&mut fake, &who)),
            Err(source_invalid_work())
        );
    }

    #[test]
    fn malformed_rows_fail_closed() {
        let mut bad = row();
        bad.label = "unknown".into();
        let mut fake = Fake::new(Ok(vec![bad]));
        assert_eq!(
            block_on(pms_work(&mut fake, &actor(&["pms.read"]))),
            Err(source_invalid_work())
        );
    }
}

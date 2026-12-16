//! POS work-queue use case.
//!
//! Native successor of the retained TypeScript `posWork`
//! (`application/pos.ts`) over the four retired approval-queue owner
//! reads. The retained guard returns an empty queue for actors
//! without `pos.approve` and for department-scoped contexts; this
//! use case preserves it exactly, and never reads in those cases.
//! The `pos` module and expiry guards come from the native POS
//! context policy: module refusal is also an empty queue (a Work
//! Projection binding concern — it must still apply its production
//! `POS: ['pos']` module map and its `!beta` job skip before calling
//! here), while a stale context propagates so the snapshot can fail
//! by its own policy. Owner 403/404 refusals likewise arrive as an
//! empty queue; every other failure propagates.
//!
//! Row scope is bound by the repository from the same actor:
//! Company, branch when scoped (NULL branch sees every branch), and
//! the independence filters exclude the actor's own requests. Job
//! rows are Company-wide only. The `pos.sales` purchase history gate
//! and settle-existing drain overlay stay binding concerns — supply
//! them through [`PosWorkRow::purchase_can_act`]/
//! [`PosWorkRow::purchase_queue`] and skip this source entirely when
//! [`purchase_visible`] is false. Room-charge reversal rows appended
//! by the retained adapter are a separate native port and remain a
//! binding concern (see the domain module).

use crate::domain::pos_work::{PERMISSION_POS_APPROVE, PosWorkRow};
use crate::domain::read::PosReadActor;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use std::future::Future;
use std::pin::Pin;

pub type PosWorkFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner port for the approval-queue work rows. Implementations
/// execute the registered `pos_readposcashmovements2_242`,
/// `pos_readposrefunds3_230`, `pos_readposshifts1_236` and
/// `pos_readposjobs1_245` plans on the caller's unit with the
/// actor's Company/branch scope and return rows in the retained
/// presentation order (cash, refunds, shifts, jobs).
pub trait PosWorkRead: Send {
    fn work_rows<'a>(&'a mut self, actor: &'a PosReadActor) -> PosWorkFuture<'a, Vec<PosWorkRow>>;
}

fn is_owner_refusal(error: &BusinessError) -> bool {
    matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound)
}

/// The retained `posWork` composition: authorize, then return the
/// scoped approval-queue rows. Denial and owner 403/404 refusals
/// return an empty queue; every row is validated before it reaches
/// the caller.
pub async fn pos_work<R: PosWorkRead>(
    repository: &mut R,
    actor: &PosReadActor,
    now: TimestampMillis,
) -> Result<Vec<PosWorkRow>, BusinessError> {
    if actor.department_id.is_some() || !actor.has_permission(PERMISSION_POS_APPROVE) {
        return Ok(Vec::new());
    }
    if let Err(error) = actor.require_work(now) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::pos_work::source_invalid_work;
    use erpx_platform_shared_server::public::{CompanyId, RecordId};
    use std::sync::Mutex;

    const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

    fn actor(
        branch: Option<&str>,
        department: Option<&str>,
        permissions: &[&str],
        modules: &[&str],
    ) -> PosReadActor {
        PosReadActor {
            user_id: "manager".into(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: branch.map(|value| RecordId::new(value).unwrap()),
            department_id: department.map(|value| RecordId::new(value).unwrap()),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            modules: modules.iter().map(|value| (*value).to_owned()).collect(),
            expires_at: NOW.get() + 60_000,
        }
    }

    fn approver(branch: Option<&str>) -> PosReadActor {
        actor(branch, None, &["pos.approve"], &["pos"])
    }

    fn row() -> PosWorkRow {
        PosWorkRow::Cash {
            id: "move-1".into(),
            reason: "float".into(),
            created_at: 100,
        }
    }

    /// The crate declares no direct tokio dependency, so tests use a
    /// std-only executor (the fake future is ready on first poll).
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
        result: Result<Vec<PosWorkRow>, BusinessError>,
        calls: Mutex<usize>,
        scopes: Mutex<Vec<(String, Option<String>, Option<String>)>>,
    }

    impl Fake {
        fn new(result: Result<Vec<PosWorkRow>, BusinessError>) -> Self {
            Self {
                result,
                calls: Mutex::new(0),
                scopes: Mutex::new(Vec::new()),
            }
        }
    }

    impl PosWorkRead for Fake {
        fn work_rows<'a>(
            &'a mut self,
            actor: &'a PosReadActor,
        ) -> PosWorkFuture<'a, Vec<PosWorkRow>> {
            *self.calls.lock().unwrap() += 1;
            self.scopes.lock().unwrap().push((
                actor.company_id.as_str().to_owned(),
                actor.branch_id.as_ref().map(|v| v.as_str().to_owned()),
                actor.department_id.as_ref().map(|v| v.as_str().to_owned()),
            ));
            let result = std::mem::replace(&mut self.result, Ok(Vec::new()));
            Box::pin(async move { result })
        }
    }

    #[test]
    fn authorized_actor_returns_scoped_rows() {
        let mut fake = Fake::new(Ok(vec![row()]));
        let who = approver(Some("branch-1"));
        let rows = block_on(pos_work(&mut fake, &who, NOW)).unwrap();
        assert_eq!(rows, vec![row()]);
        assert_eq!(*fake.calls.lock().unwrap(), 1);
        assert_eq!(
            fake.scopes.lock().unwrap().as_slice(),
            &[("company".into(), Some("branch-1".into()), None)]
        );
    }

    #[test]
    fn deny_is_empty_and_never_reads() {
        let mut fake = Fake::new(Ok(vec![row()]));
        // No `pos.approve` (even with `pos.read`).
        let cashier = actor(Some("branch-1"), None, &["pos.read"], &["pos"]);
        assert!(
            block_on(pos_work(&mut fake, &cashier, NOW))
                .unwrap()
                .is_empty()
        );
        // Department scope is denied even with `pos.approve`.
        let department = actor(None, Some("dept-1"), &["pos.approve"], &["pos"]);
        assert!(
            block_on(pos_work(&mut fake, &department, NOW))
                .unwrap()
                .is_empty()
        );
        // No `pos` module: owner refusal, still no read.
        let foreign = actor(None, None, &["pos.approve"], &["sales"]);
        assert!(
            block_on(pos_work(&mut fake, &foreign, NOW))
                .unwrap()
                .is_empty()
        );
        assert_eq!(*fake.calls.lock().unwrap(), 0);
    }

    #[test]
    fn empty_scope_is_empty_not_an_error() {
        let mut fake = Fake::new(Ok(Vec::new()));
        assert!(
            block_on(pos_work(&mut fake, &approver(None), NOW))
                .unwrap()
                .is_empty()
        );
        assert_eq!(*fake.calls.lock().unwrap(), 1);
    }

    #[test]
    fn owner_refusals_map_to_empty_other_failures_propagate() {
        let who = approver(None);
        for refusal in [
            BusinessError::new(FailureKind::Forbidden, "PERMISSION_REQUIRED", "denied"),
            BusinessError::new(FailureKind::NotFound, "POS_NOT_FOUND", "missing"),
        ] {
            let mut fake = Fake::new(Err(refusal));
            assert!(block_on(pos_work(&mut fake, &who, NOW)).unwrap().is_empty());
        }
        let mut fake = Fake::new(Err(source_invalid_work()));
        assert_eq!(
            block_on(pos_work(&mut fake, &who, NOW)),
            Err(source_invalid_work())
        );
        // A stale context propagates the conflict, never an empty queue.
        let mut stale = approver(None);
        stale.expires_at = NOW.get();
        let mut fake = Fake::new(Ok(vec![row()]));
        assert_eq!(
            block_on(pos_work(&mut fake, &stale, NOW)).unwrap_err().code,
            "WORK_CONTEXT_CHANGED"
        );
        assert_eq!(*fake.calls.lock().unwrap(), 0);
    }

    #[test]
    fn malformed_rows_fail_closed() {
        let bad = PosWorkRow::Refund {
            id: "refund-1".into(),
            reason: "review".into(),
            state: "approved".into(),
            created_at: 1,
        };
        let mut fake = Fake::new(Ok(vec![bad]));
        assert_eq!(
            block_on(pos_work(&mut fake, &approver(None), NOW)),
            Err(source_invalid_work())
        );
    }
}

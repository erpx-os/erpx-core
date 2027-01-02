//! Composition ports for employee-request attachment authorization.
//!
//! Files owns only the scope projection in
//! `crate::domain::employee_request_policy`; Records owns the detail
//! visibility and the upload-policy decision. The TypeScript seam is
//! the pair of adapter helpers `employeeRequest` /
//! `employeeRequestUpload`, both delegating to the Records detail
//! variant (`nativeEmployeeRequestDetailVariant`): the first returns
//! the visibility-proven request row, the second (writes only)
//! re-reads with `uploadPolicy` and checks the stage-locked /
//! purpose rules. The ports below mirror those helpers' exact
//! inputs (actor facts + target + purpose) and outputs (proven row;
//! upload gate outcome). Composition supplies the implementations on
//! the caller's already-open connection, delegating to the landed
//! Records facade (`read_employee_request_attachment_facts` +
//! `EmployeeRequestAttachmentFacts::require_upload_purpose` in
//! `erpx_records_server::public::employee_request_attachment`, whose
//! own/assigned relationship inputs composition computes on the same
//! connection) — no Records statement is duplicated here, and this
//! module never depends on composition types.
use crate::domain::employee_request_policy::{
    EmployeeRequestActor, EmployeeRequestFacts, EmployeeRequestScope, Operation,
    employee_request_scope, target_kind,
};
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Owner query for the employee-request detail reads, mirroring the
/// TypeScript `employeeRequest(actor, id)` /
/// `employeeRequestUpload(actor, id, purpose)` inputs: the
/// selected-work actor facts, the target id, and the registered
/// purpose being authorized (consulted by the upload read only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmployeeRequestQuery {
    pub target_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub user_id: String,
    pub role: String,
    pub purpose_key: String,
}

/// Build the detail query for one call. Pure.
pub fn employee_request_query(
    actor: &EmployeeRequestActor,
    target_id: &str,
    purpose_key: &str,
) -> EmployeeRequestQuery {
    EmployeeRequestQuery {
        target_id: target_id.to_owned(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        user_id: actor.user_id.clone(),
        role: actor.role.clone(),
        purpose_key: purpose_key.to_owned(),
    }
}

/// Records detail reads (TypeScript `employeeRequest` /
/// `employeeRequestUpload`). `read_employee_request` returns the
/// visibility-proven row or the owner's exact detail denial
/// unchanged. `require_employee_request_upload` runs the retained
/// upload-policy gate for non-read operations — unavailable policy
/// projection (503), evidence locked (403
/// `REQUEST_EVIDENCE_LOCKED`), or purpose invalid for the stage
/// (422 `EVIDENCE_PURPOSE_INVALID`) — and returns `Ok(())` only when
/// the actor may add evidence with this purpose. Neither method
/// returns a missing-row outcome: the detail variant throws instead
/// of returning null, and the ports mirror that.
pub type EmployeeRequestFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait EmployeeRequestFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_employee_request<'a>(
        &'a mut self,
        query: &'a EmployeeRequestQuery,
    ) -> EmployeeRequestFactsReadFuture<'a, EmployeeRequestFacts, E>;
    fn require_employee_request_upload<'a>(
        &'a mut self,
        query: &'a EmployeeRequestQuery,
    ) -> EmployeeRequestFactsReadFuture<'a, (), E>;
}

/// Authorize one employee-request attachment target, mirroring the
/// `employee_request` branch of the TypeScript
/// `authorizeAttachmentTarget`. Returns `Ok(None)` for any target
/// type outside `employee_request` so the caller can fall through
/// to the next branch. The detail row is read first; the upload
/// gate runs only for non-read operations, exactly where the
/// TypeScript branch invokes it; owner denials from either read
/// propagate unchanged, and on allow the proven row projects onto
/// the Files scope.
#[allow(clippy::too_many_arguments)]
pub async fn authorize_employee_request_attachment_target<E, F>(
    facts: &mut F,
    actor: &EmployeeRequestActor,
    target_type: &str,
    purpose_key: &str,
    target_id: &str,
    operation: Operation,
) -> Result<Option<EmployeeRequestScope>, E>
where
    E: From<BusinessError>,
    F: EmployeeRequestFactsReadPort<E>,

{
    if target_kind(target_type).is_none() {
        return Ok(None);
    }
    let query = employee_request_query(actor, target_id, purpose_key);
    let row = facts.read_employee_request(&query).await?;
    if !operation.is_read() {
        facts.require_employee_request_upload(&query).await?;
    }
    Ok(Some(employee_request_scope(operation, &row)))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::employee_request_policy::{EmployeeRequestFactsPort};
    use sqlx::PgConnection;
    use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
    use erpx_platform_shared_server::public::FailureKind;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Stub port records both reads so tests can prove routing, the
    /// read-first order, and write-only upload invocation without a
    /// database.
    struct Stub {
        row: Result<EmployeeRequestFacts, BusinessError>,
        upload: Result<(), BusinessError>,
        reads: AtomicUsize,
        uploads: AtomicUsize,
    }

    impl Stub {
        fn new() -> Self {
            Self {
                row: Ok(EmployeeRequestFacts {
                    company_id: "company".into(),
                    branch_id: Some("branch-1".into()),
                    department_id: None,
                    version: 4,
                }),
                upload: Ok(()),
                reads: AtomicUsize::new(0),
                uploads: AtomicUsize::new(0),
            }
        }
    }

    impl EmployeeRequestFactsPort for Stub {
        fn read_employee_request<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            query: &'a EmployeeRequestQuery,
        ) -> PgWorkFuture<'a, EmployeeRequestFacts, BusinessError> {
            Box::pin(async move {
                self.reads.fetch_add(1, Ordering::SeqCst);
                assert_eq!(query.target_id, "request-1");
                assert_eq!(query.company_id, "company");
                assert_eq!(query.branch_id, Some("branch-1".into()));
                assert_eq!(query.department_id, Some("dept-1".into()));
                assert_eq!(query.user_id, "user-1");
                assert_eq!(query.role, "employee");
                match &self.row {
                    Ok(row) => Ok(row.clone()),
                    Err(error) => Err(PgTransactionError::Business(error.clone())),
                }
            })
        }

        fn require_employee_request_upload<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            query: &'a EmployeeRequestQuery,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.uploads.fetch_add(1, Ordering::SeqCst);
                assert_eq!(query.purpose_key, "it_request_evidence");
                match &self.upload {
                    Ok(()) => Ok(()),
                    Err(error) => Err(PgTransactionError::Business(error.clone())),
                }
            })
        }
    }

    fn actor() -> EmployeeRequestActor {
        EmployeeRequestActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            role: "employee".into(),
        }
    }

    #[test]
    fn query_carries_actor_identity_and_purpose() {
        let query = employee_request_query(&actor(), "request-1", "fulfillment");
        assert_eq!(query.target_id, "request-1");
        assert_eq!(query.company_id, "company");
        assert_eq!(query.branch_id, Some("branch-1".into()));
        assert_eq!(query.department_id, Some("dept-1".into()));
        assert_eq!(query.user_id, "user-1");
        assert_eq!(query.role, "employee");
        assert_eq!(query.purpose_key, "fulfillment");
    }

    // The stub ports never touch the connection, so the authorize
    // routing/order proofs run on a leased fixture database handle
    // (skipped when no test admin URL is configured, like every other
    // DB-gated proof in this crate).
    use super::fixture;

    #[tokio::test]
    async fn authorize_routing_read_first_and_upload_gate_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let stub = Stub::new();

            // Outside the family: falls through without any read.
            let scope = authorize_employee_request_attachment_target(&mut stub.bind_employee_request_facts(&mut connection),
                &actor(),
                "leave_request",
                "medical_certificate",
                "request-1",
                Operation::Read,
                )
            .await
            .unwrap();
            assert_eq!(scope, None);
            assert_eq!(stub.reads.load(Ordering::SeqCst), 0);
            assert_eq!(stub.uploads.load(Ordering::SeqCst), 0);

            // Reads never invoke the upload gate, even when it would deny.
            let stub = Stub {
                upload: Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "REQUEST_EVIDENCE_LOCKED",
                    "locked",
                )),
                ..Stub::new()
            };
            let scope = authorize_employee_request_attachment_target(&mut stub.bind_employee_request_facts(&mut connection),
                &actor(),
                "employee_request",
                "request_evidence",
                "request-1",
                Operation::Read,
                )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(scope.version, 4);
            assert!(!scope.editable);
            assert_eq!(stub.reads.load(Ordering::SeqCst), 1);
            assert_eq!(stub.uploads.load(Ordering::SeqCst), 0);

            // Writes run the gate after the row read; its denial
            // propagates unchanged.
            let error = authorize_employee_request_attachment_target(&mut stub.bind_employee_request_facts(&mut connection),
                &actor(),
                "employee_request",
                "it_request_evidence",
                "request-1",
                Operation::Bind,
                )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "REQUEST_EVIDENCE_LOCKED");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }
            assert_eq!(stub.reads.load(Ordering::SeqCst), 2);
            assert_eq!(stub.uploads.load(Ordering::SeqCst), 1);

            // Happy write: gate passes, scope is editable.
            let stub = Stub::new();
            let scope = authorize_employee_request_attachment_target(&mut stub.bind_employee_request_facts(&mut connection),
                &actor(),
                "employee_request",
                "it_request_evidence",
                "request-1",
                Operation::Bind,
                )
            .await
            .unwrap()
            .unwrap();
            assert!(scope.editable);
            assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
            assert_eq!(stub.uploads.load(Ordering::SeqCst), 1);
        })
        .await;
    }
}

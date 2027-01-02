//! Composition port for commerce-fulfillment attachment authorization.
//!
//! Files owns the kind-dependent permission and scope decision in
//! `crate::domain::commerce_fulfillment_policy`; the Commerce owner
//! owns the fact read. The port is called on the caller's
//! already-open connection inside its transaction — it opens no
//! pool, commits nothing, and returns no SQL. Composition
//! (platform/composition) supplies the implementation, executing the
//! registered Commerce fulfillment read (`RD_POLICY_FULFILLMENT` via
//! `read_statement` in
//! `erpx_commerce_server::public::native_commerce_read_sql`) with
//! binds `[target_id, company_id]`, so no Commerce statement is
//! duplicated here; this module never depends on composition types.
use crate::domain::commerce_fulfillment_policy::{
    CommerceFulfillmentActor, CommerceFulfillmentFacts, CommerceFulfillmentScope, Operation,
    commerce_fulfillment_scope, target_kind,
};
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Fulfillment fact read (TypeScript `readFulfillment`). The
/// implementation executes the registered `RD_POLICY_FULFILLMENT`
/// statement (fulfillment joined to its order for Company/Branch/
/// kind) and returns `None` when the fulfillment is not found in
/// the Company; a returned row is data, not a grant.
pub type CommerceFulfillmentFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait CommerceFulfillmentFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_fulfillment<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> CommerceFulfillmentFactsReadFuture<'a, Option<CommerceFulfillmentFacts>, E>;
}

/// Authorize one commerce-fulfillment attachment target, mirroring
/// the `commerce_fulfillment` branch of the TypeScript
/// `authorizeAttachmentTarget`. Returns `Ok(None)` for any target
/// type outside `commerce_fulfillment` so the caller can fall
/// through to the next branch. The owner row is read **first**,
/// exactly where the TypeScript branch reads it (the write
/// permission depends on the row's kind, so no permission pre-check
/// is possible); owner read errors propagate unchanged and domain
/// denials keep their exact codes/messages. `purpose_key` is not
/// consulted: the branch is purpose-independent (the caller has
/// already validated the registered Files policy entry).
#[allow(clippy::too_many_arguments)]
pub async fn authorize_commerce_fulfillment_attachment_target<E, F>(
    facts: &mut F,
    actor: &CommerceFulfillmentActor,
    target_type: &str,
    _purpose_key: &str,
    target_id: &str,
    operation: Operation,
) -> Result<Option<CommerceFulfillmentScope>, E>
where
    E: From<BusinessError>,
    F: CommerceFulfillmentFactsReadPort<E>,

{
    if target_kind(target_type).is_none() {
        return Ok(None);
    }
    let row = facts
        .read_fulfillment(target_id, &actor.company_id)
        .await?;
    Ok(Some(commerce_fulfillment_scope(
        actor,
        operation,
        row.as_ref(),
    )?))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::commerce_fulfillment_policy::{CommerceFulfillmentFactsPort};
    use sqlx::PgConnection;
    use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Stub port records every read so tests can prove routing and
    /// the row-first order without a database.
    struct Stub {
        row: Option<CommerceFulfillmentFacts>,
        reads: AtomicUsize,
    }

    impl Stub {
        fn new() -> Self {
            Self {
                row: Some(CommerceFulfillmentFacts {
                    company_id: "company".into(),
                    branch_id: Some("branch-1".into()),
                    kind: "purchase".into(),
                    version: 6,
                }),
                reads: AtomicUsize::new(0),
            }
        }
    }

    impl CommerceFulfillmentFactsPort for Stub {
        fn read_fulfillment<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            target_id: &'a str,
            company_id: &'a str,
        ) -> PgWorkFuture<'a, Option<CommerceFulfillmentFacts>, BusinessError> {
            Box::pin(async move {
                self.reads.fetch_add(1, Ordering::SeqCst);
                assert_eq!(target_id, "fulfillment-1");
                assert_eq!(company_id, "company");
                Ok(self.row.clone())
            })
        }
    }

    fn actor(permissions: &[&str]) -> CommerceFulfillmentActor {
        CommerceFulfillmentActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    // The stub port never touches the connection, so the authorize
    // routing/order proofs run on a leased fixture database handle
    // (skipped when no test admin URL is configured, like every other
    // DB-gated proof in this crate).
    use super::fixture;

    #[tokio::test]
    async fn authorize_routing_kind_permission_and_row_first_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let stub = Stub::new();

            // Outside the family: falls through without any read.
            let scope = authorize_commerce_fulfillment_attachment_target(&mut stub.bind_commerce_fulfillment_facts(&mut connection),
                &actor(&[]),
                "purchase_receipt",
                "delivery_note",
                "fulfillment-1",
                Operation::Read,
                )
            .await
            .unwrap();
            assert_eq!(scope, None);
            assert_eq!(stub.reads.load(Ordering::SeqCst), 0);

            // Row-first: the sales grant is read against a purchase
            // row and denied 403 — the read happened first.
            let error = authorize_commerce_fulfillment_attachment_target(&mut stub.bind_commerce_fulfillment_facts(&mut connection),
                &actor(&["commerce.sales"]),
                "commerce_fulfillment",
                "return_condition",
                "fulfillment-1",
                Operation::Bind,
                )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(
                        error.kind,
                        erpx_platform_shared_server::public::FailureKind::Forbidden
                    );
                    assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }
            assert_eq!(stub.reads.load(Ordering::SeqCst), 1);

            // Kind-matched write grant allows and echoes the row branch.
            let scope = authorize_commerce_fulfillment_attachment_target(&mut stub.bind_commerce_fulfillment_facts(&mut connection),
                &actor(&["commerce.purchase"]),
                "commerce_fulfillment",
                "return_condition",
                "fulfillment-1",
                Operation::Bind,
                )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
            assert_eq!(scope.department_id, None);
            assert_eq!(scope.version, 6);
            assert!(scope.editable);

            // Missing row is 404 even for a permitted actor.
            let stub = Stub {
                row: None,
                reads: AtomicUsize::new(0),
            };
            let error = authorize_commerce_fulfillment_attachment_target(&mut stub.bind_commerce_fulfillment_facts(&mut connection),
                &actor(&["commerce.read"]),
                "commerce_fulfillment",
                "return_condition",
                "fulfillment-1",
                Operation::Read,
                )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(
                        error.kind,
                        erpx_platform_shared_server::public::FailureKind::NotFound
                    );
                    assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }
        })
        .await;
    }
}

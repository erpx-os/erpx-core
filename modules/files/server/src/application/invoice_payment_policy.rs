//! Composition port for invoice-payment attachment authorization.
//!
//! Files owns exactly one shaping decision in
//! `crate::domain::invoice_payment_policy` (null Branch/Department,
//! owner Company/version, `editable = operation !== "read"`); the
//! Finance owner owns the thick authority behind the TypeScript
//! `invoicePaymentOwner(actor, id, editable)` adapter. The port
//! mirrors those exact inputs/outputs: it takes the actor identity,
//! target id and the branch-computed `editable` flag on the
//! caller's already-open connection, returns the invoice scope
//! facts, and propagates every owner error unchanged (marker
//! `503 INVOICE_OWNER_UNAVAILABLE`, native-service rejection,
//! `404 INVOICE_NOT_FOUND`, `422 PAYABLE_REQUIRED`,
//! `403 TREASURY_REQUIRED` with the flow blocker). It opens no
//! pool, commits nothing, and returns no SQL. Composition
//! (platform/composition) supplies the implementation from the
//! registered Finance plans verbatim — marker
//! `finance_rd_invoice_payment_native_marker` binds `[id]` via
//! `read_statement` in
//! `erpx_finance_server::public::native_finance_read`; the invoice
//! snapshot `FINANCE_RD_INVOICE2_INVOICE_SNAPSHOT` binds
//! `[id, company_id]` (behind the same `finance.read` +
//! document-history gates as `getInvoice`); `native == true` routes
//! to the native field-service evidence rejection; and `editable`
//! applies the posted/partially-paid + workflow-actionable gate —
//! so no Finance statement is duplicated here; this module never
//! depends on composition types.
use crate::domain::invoice_payment_policy::{
    InvoicePaymentActor, InvoicePaymentOwnerFacts, InvoicePaymentScope, Operation,
    invoice_payment_editable, invoice_payment_scope, target_kind,
};
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Invoice-payment owner read (TypeScript `invoicePaymentOwner`).
/// The implementation runs the marker/native routing, the
/// `getInvoice` visibility read, the `payable` kind check, and —
/// only when `editable` — the treasury flow gate, surfacing each
/// owner's error unchanged; a returned fact set is data, not a
/// grant.
pub type InvoicePaymentFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait InvoicePaymentFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_invoice_payment_owner<'a>(
        &'a mut self,
        actor: &'a InvoicePaymentActor,
        target_id: &'a str,
        editable: bool,
    ) -> InvoicePaymentFactsReadFuture<'a, InvoicePaymentOwnerFacts, E>;
}

/// Authorize one invoice-payment attachment target, mirroring the
/// `invoice_payment` branch of the TypeScript
/// `authorizeAttachmentTarget`. Returns `Ok(None)` for any target
/// type other than `invoice_payment` so the caller can fall through
/// to the next branch. The owner outcome is read first, exactly
/// where the TypeScript branch calls `invoicePaymentOwner`, with
/// `editable = operation !== "read"`; owner errors propagate
/// unchanged. The branch is purpose-independent, so `purpose_key`
/// is accepted only to keep the dispatcher call shape uniform
/// across families. The Finance purchase witness
/// (`authorizeFinanceAttachmentPurchase` in the TypeScript
/// adapter, run for `invoice_payment` after the scope) stays
/// composition's responsibility.
#[allow(clippy::too_many_arguments)]
pub async fn authorize_invoice_payment_attachment_target<E, F>(
    facts: &mut F,
    actor: &InvoicePaymentActor,
    target_type: &str,
    _purpose_key: &str,
    target_id: &str,
    operation: Operation,
) -> Result<Option<InvoicePaymentScope>, E>
where
    E: From<BusinessError>,
    F: InvoicePaymentFactsReadPort<E>,

{
    if target_kind(target_type).is_none() {
        return Ok(None);
    }
    let owner = facts
        .read_invoice_payment_owner(actor, target_id, invoice_payment_editable(operation))
        .await?;
    Ok(Some(invoice_payment_scope(operation, &owner)))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::invoice_payment_policy::{InvoicePaymentFactsPort};
    use sqlx::PgConnection;
    use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
    use erpx_platform_shared_server::public::FailureKind;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Stub port records every read and the forwarded `editable`
    /// flag so tests can prove routing, forwarding and error
    /// propagation without a database.
    struct Stub {
        owner: Option<InvoicePaymentOwnerFacts>,
        error: Option<BusinessError>,
        reads: AtomicUsize,
        last_editable: AtomicUsize,
    }

    impl Stub {
        fn new(owner: InvoicePaymentOwnerFacts) -> Self {
            Self {
                owner: Some(owner),
                error: None,
                reads: AtomicUsize::new(0),
                last_editable: AtomicUsize::new(99),
            }
        }

        fn failing(error: BusinessError) -> Self {
            Self {
                owner: None,
                error: Some(error),
                reads: AtomicUsize::new(0),
                last_editable: AtomicUsize::new(99),
            }
        }
    }

    impl InvoicePaymentFactsPort for Stub {
        fn read_invoice_payment_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            actor: &'a InvoicePaymentActor,
            target_id: &'a str,
            editable: bool,
        ) -> PgWorkFuture<'a, InvoicePaymentOwnerFacts, BusinessError> {
            Box::pin(async move {
                self.reads.fetch_add(1, Ordering::SeqCst);
                self.last_editable
                    .store(editable as usize, Ordering::SeqCst);
                assert_eq!(target_id, "invoice-1");
                assert_eq!(actor.company_id, "company-1");
                if let Some(error) = &self.error {
                    return Err(PgTransactionError::Business(error.clone()));
                }
                Ok(self.owner.clone().unwrap())
            })
        }
    }

    fn actor() -> InvoicePaymentActor {
        InvoicePaymentActor {
            user_id: "user-1".into(),
            company_id: "company-1".into(),
        }
    }

    fn owner() -> InvoicePaymentOwnerFacts {
        InvoicePaymentOwnerFacts {
            company_id: "company-1".into(),
            version: 5,
        }
    }

    // The stub port never touches the connection, so the authorize
    // routing/forwarding proofs run on a leased fixture database
    // handle (skipped when no test admin URL is configured, like
    // every other DB-gated proof in this crate).
    use super::fixture;

    #[tokio::test]
    async fn authorize_routing_editable_forwarding_and_owner_error_propagation_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let stub = Stub::new(owner());

            // Outside the family: falls through without any read.
            let scope = authorize_invoice_payment_attachment_target(&mut stub.bind_invoice_payment_facts(&mut connection),
                &actor(),
                "expense_payment",
                "payment_slip",
                "invoice-1",
                Operation::Bind,
                )
            .await
            .unwrap();
            assert_eq!(scope, None);
            assert_eq!(stub.reads.load(Ordering::SeqCst), 0);

            // Reads forward editable=false and shape a null-selector
            // scope carrying the owner version.
            let scope = authorize_invoice_payment_attachment_target(&mut stub.bind_invoice_payment_facts(&mut connection),
                &actor(),
                "invoice_payment",
                "payment_slip",
                "invoice-1",
                Operation::Read,
                )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(stub.reads.load(Ordering::SeqCst), 1);
            assert_eq!(stub.last_editable.load(Ordering::SeqCst), 0);
            assert_eq!(scope.version, 5);
            assert_eq!(scope.branch_id, None);
            assert_eq!(scope.department_id, None);
            assert!(!scope.editable);

            // Writes forward editable=true.
            let scope = authorize_invoice_payment_attachment_target(&mut stub.bind_invoice_payment_facts(&mut connection),
                &actor(),
                "invoice_payment",
                "payment_slip",
                "invoice-1",
                Operation::Bind,
                )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(stub.last_editable.load(Ordering::SeqCst), 1);
            assert!(scope.editable);

            // Owner errors propagate unchanged (never mapped to
            // None or re-decided): the editable treasury gate.
            let stub = Stub::failing(BusinessError::new(
                FailureKind::Forbidden,
                "TREASURY_REQUIRED",
                "The independent assigned Finance payer must attach payment evidence.",
            ));
            let error = authorize_invoice_payment_attachment_target(&mut stub.bind_invoice_payment_facts(&mut connection),
                &actor(),
                "invoice_payment",
                "payment_slip",
                "invoice-1",
                Operation::Write,
                )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Forbidden);
                    assert_eq!(error.code, "TREASURY_REQUIRED");
                    assert_eq!(
                        error.message,
                        "The independent assigned Finance payer must attach payment evidence."
                    );
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }
            assert_eq!(stub.reads.load(Ordering::SeqCst), 1);
            assert_eq!(stub.last_editable.load(Ordering::SeqCst), 1);
        })
        .await;
    }
}

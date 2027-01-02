//! Composition port for generic product attachment authorization.
//!
//! Files owns the either/or permission and scope decision in
//! `crate::domain::product_policy`; the Commerce owner owns the fact
//! read. The port is called on the caller's already-open connection
//! inside its transaction — it opens no pool, commits nothing, and
//! returns no SQL. Composition (platform/composition) supplies the
//! implementation, executing the registered Commerce product read
//! (`RD_POLICY_PRODUCT` via `read_statement` in
//! `erpx_commerce_server::public::native_commerce_read_sql`) with
//! binds `[target_id, company_id]`, so no Commerce statement is
//! duplicated here; this module never depends on composition types.
use crate::domain::product_policy::{
    Operation, ProductActor, ProductFacts, ProductScope, product_scope, target_kind,
};
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Product fact read (TypeScript `readProduct`). The implementation
/// executes the registered `RD_POLICY_PRODUCT` statement
/// (`SELECT company_id,NULL branch_id,NULL department_id,version
/// FROM commerce_products WHERE id=? AND company_id=?`) and returns
/// `None` when the product is not found in the Company; a returned
/// row is data, not a grant. The read is permission-side
/// independent: either/or permission is the actor-side decision in
/// `crate::domain::product_policy`.
pub type ProductFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait ProductFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_product<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> ProductFactsReadFuture<'a, Option<ProductFacts>, E>;
}

/// Authorize one generic product attachment target, mirroring the
/// `product` branch of the TypeScript `authorizeAttachmentTarget`.
/// Returns `Ok(None)` for any target type outside `product` so the
/// caller can fall through to the next branch (the descriptor
/// fallback). The owner row is read **first**, exactly where the
/// TypeScript branch reads it — a denied actor still reads the row
/// before the either/or permission denies; owner read errors
/// propagate unchanged and domain denials keep their exact
/// codes/messages. `purpose_key` is not consulted: the branch is
/// purpose-independent and the caller tries the POS fallback first
/// (the caller has already validated the registered Files policy entry).
#[allow(clippy::too_many_arguments)]
pub async fn authorize_product_attachment_target<E, F>(
    facts: &mut F,
    actor: &ProductActor,
    target_type: &str,
    _purpose_key: &str,
    target_id: &str,
    operation: Operation,
) -> Result<Option<ProductScope>, E>
where
    E: From<BusinessError>,
    F: ProductFactsReadPort<E>,

{
    if target_kind(target_type).is_none() {
        return Ok(None);
    }
    let row = facts.read_product(target_id, &actor.company_id).await?;
    Ok(Some(product_scope(actor, operation, row.as_ref())?))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::product_policy::{ProductFactsPort};
    use sqlx::PgConnection;
    use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Stub port records every read so tests can prove routing and
    /// the row-first order without a database.
    struct Stub {
        row: Option<ProductFacts>,
        reads: AtomicUsize,
    }

    impl Stub {
        fn new() -> Self {
            Self {
                row: Some(ProductFacts {
                    company_id: "company".into(),
                    version: 5,
                }),
                reads: AtomicUsize::new(0),
            }
        }
    }

    impl ProductFactsPort for Stub {
        fn read_product<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            target_id: &'a str,
            company_id: &'a str,
        ) -> PgWorkFuture<'a, Option<ProductFacts>, BusinessError> {
            Box::pin(async move {
                self.reads.fetch_add(1, Ordering::SeqCst);
                assert_eq!(target_id, "product-1");
                assert_eq!(company_id, "company");
                Ok(self.row.clone())
            })
        }
    }

    fn actor(permissions: &[&str]) -> ProductActor {
        ProductActor {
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
    async fn authorize_routing_row_first_order_and_happy_paths_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let stub = Stub::new();

            // Outside the family: falls through without any read.
            let scope = authorize_product_attachment_target(&mut stub.bind_product_facts(&mut connection),
                &actor(&[]),
                "crm_account",
                "brief",
                "product-1",
                Operation::Read,
                )
            .await
            .unwrap();
            assert_eq!(scope, None);
            assert_eq!(stub.reads.load(Ordering::SeqCst), 0);

            // Row-first order: a permissionless actor still reads the
            // row before the either/or permission denies (403).
            let error = authorize_product_attachment_target(&mut stub.bind_product_facts(&mut connection),
                &actor(&[]),
                "product",
                "specification",
                "product-1",
                Operation::Read,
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

            // Either permission side allows; scope nulls selectors.
            for permissions in [&["commerce.read"][..], &["inventory.read"][..]] {
                let scope = authorize_product_attachment_target(&mut stub.bind_product_facts(&mut connection),
                &actor(permissions),
                "product",
                "product_image",
                "product-1",
                Operation::Read,
                )
                .await
                .unwrap()
                .unwrap();
                assert_eq!(scope.version, 5);
                assert_eq!(scope.branch_id, None);
                assert_eq!(scope.department_id, None);
                assert!(!scope.editable);
            }

            // Missing row is 404 even for a permitted actor.
            let stub = Stub {
                row: None,
                reads: AtomicUsize::new(0),
            };
            let error = authorize_product_attachment_target(&mut stub.bind_product_facts(&mut connection),
                &actor(&["commerce.read"]),
                "product",
                "specification",
                "product-1",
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

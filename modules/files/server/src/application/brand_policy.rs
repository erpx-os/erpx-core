//! Composition port for Brand attachment authorization.
//!
//! Files owns the per-target identity/permission/active-target
//! decision in `crate::domain::brand_policy`; the Brand/Organization
//! owners own the fact reads. The port is called on the caller's
//! already-open connection inside its transaction — it opens no
//! pool, commits nothing, and returns no SQL. Composition
//! (platform/composition) supplies the implementation, executing the
//! registered Brand guard plans verbatim (`BRANCH_GUARD_SQL` binds
//! `[target_id, company_id]`, `COMPANY_GUARD_SQL` binds
//! `[target_id]`, both in
//! `erpx_brand_server::public::native_lane_40`) on the caller's
//! connection, so no Brand statement is duplicated here; this module
//! never depends on composition types.
use crate::domain::brand_policy::{
    BrandActor, BrandScope, BrandTargetKind, Operation, brand_management_precheck,
    brand_read_scope, brand_write_scope, target_kind,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::PgConnection;

/// Brand active-target fact reads (TypeScript `readBranchBrand` for
/// reads and the `branch`/`companyExists` guards inside
/// `requireBrandManagement` for writes). Implementations execute the
/// registered Brand guard plans verbatim and return row presence as
/// data, not a grant: Branch is the exact active-Branch-in-Company
/// predicate, Company the exact active-Company predicate.
pub trait BrandFactsPort: Sync {
    fn read_active_branch<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError>;
    fn read_active_company<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError>;
}

/// Authorize one Brand attachment target, mirroring the Brand branch
/// of the TypeScript `authorizeAttachmentTarget`. Returns `Ok(None)`
/// for any target type outside the three Brand types so the caller
/// can fall through to the next branch (the descriptor fallback).
/// Fact reads run exactly where TypeScript runs them: reads consult
/// the Branch fact only for `branch_brand`; writes run the pure
/// management precheck first (identity + current permission) and
/// read the Branch/Company fact only after it passes, exactly as
/// the TypeScript `&&` short-circuits do. Owner read errors
/// propagate unchanged and domain denials keep their exact
/// codes/messages. `purpose_key` is not consulted: the branch is
/// purpose-independent (the caller has already validated the
/// registered Files policy entry).
#[allow(clippy::too_many_arguments)]
pub async fn authorize_brand_attachment_target<F>(
    c: &mut PgConnection,
    facts: &F,
    actor: &BrandActor,
    target_type: &str,
    _purpose_key: &str,
    target_id: &str,
    operation: Operation,
) -> Result<Option<BrandScope>, PgTransactionError<BusinessError>>
where
    F: BrandFactsPort,
{
    let Some(kind) = target_kind(target_type) else {
        return Ok(None);
    };
    if operation.is_read() {
        let branch_active = if kind == BrandTargetKind::Branch {
            facts
                .read_active_branch(c, target_id, &actor.company_id)
                .await?
        } else {
            false
        };
        return Ok(Some(brand_read_scope(
            actor,
            kind,
            target_id,
            branch_active,
        )?));
    }
    brand_management_precheck(actor, kind, target_id)?;
    let target_active = match kind {
        BrandTargetKind::Holding => true,
        BrandTargetKind::Branch => {
            facts
                .read_active_branch(c, target_id, &actor.company_id)
                .await?
        }
        BrandTargetKind::CompanyStorefront => facts.read_active_company(c, target_id).await?,
    };
    Ok(Some(brand_write_scope(
        actor,
        kind,
        target_id,
        target_active,
    )?))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Stub port records every read so tests can prove routing and
    /// the TypeScript read order without a database.
    struct Stub {
        branch_active: bool,
        company_active: bool,
        branch_reads: AtomicUsize,
        company_reads: AtomicUsize,
    }

    impl Stub {
        fn new(branch_active: bool, company_active: bool) -> Self {
            Self {
                branch_active,
                company_active,
                branch_reads: AtomicUsize::new(0),
                company_reads: AtomicUsize::new(0),
            }
        }
    }

    impl BrandFactsPort for Stub {
        fn read_active_branch<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            target_id: &'a str,
            company_id: &'a str,
        ) -> PgWorkFuture<'a, bool, BusinessError> {
            Box::pin(async move {
                self.branch_reads.fetch_add(1, Ordering::SeqCst);
                assert_eq!(target_id, "branch-1");
                assert_eq!(company_id, "company-1");
                Ok(self.branch_active)
            })
        }

        fn read_active_company<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            target_id: &'a str,
        ) -> PgWorkFuture<'a, bool, BusinessError> {
            Box::pin(async move {
                self.company_reads.fetch_add(1, Ordering::SeqCst);
                assert_eq!(target_id, "company-1");
                Ok(self.company_active)
            })
        }
    }

    fn actor(permissions: &[&str]) -> BrandActor {
        BrandActor {
            user_id: "user-1".into(),
            company_id: "company-1".into(),
            holding_id: "holding-1".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => panic!("business error must stay business"),
        }
    }

    // The stub port never touches the connection, so the authorize
    // routing/order proofs run on a leased fixture database handle
    // (skipped when no test admin URL is configured, like every other
    // DB-gated proof in this crate).
    use super::fixture;

    #[tokio::test]
    async fn authorize_routing_read_order_and_write_short_circuits_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let stub = Stub::new(true, true);

            // Outside the family: falls through without any read.
            let scope = authorize_brand_attachment_target(
                &mut connection,
                &stub,
                &actor(&[]),
                "product",
                "primary",
                "branch-1",
                Operation::Read,
            )
            .await
            .unwrap();
            assert_eq!(scope, None);
            assert_eq!(stub.branch_reads.load(Ordering::SeqCst), 0);
            assert_eq!(stub.company_reads.load(Ordering::SeqCst), 0);

            // Holding read with a mismatched identity is a pure 404:
            // no fact read, no permission check on reads.
            let error = business(
                authorize_brand_attachment_target(
                    &mut connection,
                    &stub,
                    &actor(&[]),
                    "holding_brand",
                    "primary",
                    "other",
                    Operation::Read,
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(
                error.kind,
                erpx_platform_shared_server::public::FailureKind::NotFound
            );
            assert_eq!(error.message, "Workspace brand not found.");
            assert_eq!(stub.branch_reads.load(Ordering::SeqCst), 0);

            // Branch read consults only the Branch fact.
            let scope = authorize_brand_attachment_target(
                &mut connection,
                &stub,
                &actor(&[]),
                "branch_brand",
                "primary",
                "branch-1",
                Operation::Read,
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
            assert_eq!(scope.version, 1);
            assert!(!scope.editable);
            assert_eq!(stub.branch_reads.load(Ordering::SeqCst), 1);
            assert_eq!(stub.company_reads.load(Ordering::SeqCst), 0);

            // Write precheck short-circuits before any fact read:
            // a permissionless Branch write forbids with zero reads,
            // exactly as TypeScript `&&` skips the Branch guard.
            let stub = Stub::new(true, true);
            let error = business(
                authorize_brand_attachment_target(
                    &mut connection,
                    &stub,
                    &actor(&[]),
                    "branch_brand",
                    "primary",
                    "branch-1",
                    Operation::Bind,
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.code, "BRAND_MANAGEMENT_FORBIDDEN");
            assert_eq!(stub.branch_reads.load(Ordering::SeqCst), 0);

            // Permitted Storefront write with an inactive Company
            // reads the Company fact once, then forbids.
            let stub = Stub::new(true, false);
            let error = business(
                authorize_brand_attachment_target(
                    &mut connection,
                    &stub,
                    &actor(&["organization.manage"]),
                    "company_storefront_brand",
                    "logo",
                    "company-1",
                    Operation::Write,
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.code, "BRAND_MANAGEMENT_FORBIDDEN");
            assert_eq!(stub.company_reads.load(Ordering::SeqCst), 1);
            assert_eq!(stub.branch_reads.load(Ordering::SeqCst), 0);

            // Holding write happy path never reads a fact.
            let stub = Stub::new(false, false);
            let scope = authorize_brand_attachment_target(
                &mut connection,
                &stub,
                &actor(&["manage_erpx.access"]),
                "holding_brand",
                "inverse",
                "holding-1",
                Operation::Publish,
            )
            .await
            .unwrap()
            .unwrap();
            assert!(scope.editable);
            assert_eq!(scope.branch_id, None);
            assert_eq!(stub.branch_reads.load(Ordering::SeqCst), 0);
            assert_eq!(stub.company_reads.load(Ordering::SeqCst), 0);
        })
        .await;
    }
}

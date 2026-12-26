//! Owner query port for the native release-acceptance reads. No SQL and no
//! axum here. The retained TypeScript application keeps every authority,
//! replay and blocker decision; this port only executes the read statements
//! on the owner's own pool, exactly as the retired TypeScript repository did
//! on the caller's Holding database handle.

use crate::adapters::native_release_acceptance_read::domain::{
    FinanceOwnerRow, ReleaseEvidenceRow, ReleaseInputFacts, ReleaseReviewRow, ReleaseRow,
};
use crate::adapters::release_predicate::ReleaseScopeVersion;
use erpx_platform_shared_server::public::BusinessError;
use std::{future::Future, pin::Pin, sync::Arc};

pub type ReleaseAcceptanceReadFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// The owner executes each read family on its own pool. The router transports
/// only a bounded Company, scope and release identities; it never redecides
/// the caller's review authority, which stays in the retained application.
pub trait ReleaseAcceptanceRead: Send + Sync {
    fn input_facts<'a>(
        &'a self,
        company: &'a str,
        scope: ReleaseScopeVersion,
    ) -> ReleaseAcceptanceReadFuture<'a, ReleaseInputFacts>;

    fn row<'a>(
        &'a self,
        company: &'a str,
        release_id: Option<&'a str>,
        scope: ReleaseScopeVersion,
    ) -> ReleaseAcceptanceReadFuture<'a, Option<ReleaseRow>>;

    fn latest<'a>(
        &'a self,
        company: &'a str,
        scope: ReleaseScopeVersion,
    ) -> ReleaseAcceptanceReadFuture<'a, Option<String>>;

    fn reviews<'a>(
        &'a self,
        company: &'a str,
        release_id: &'a str,
        requested_by: &'a str,
    ) -> ReleaseAcceptanceReadFuture<'a, Vec<ReleaseReviewRow>>;

    fn evidence_row<'a>(
        &'a self,
        company: &'a str,
        release_id: &'a str,
    ) -> ReleaseAcceptanceReadFuture<'a, Option<ReleaseEvidenceRow>>;

    fn finance_owner<'a>(
        &'a self,
        company: &'a str,
        target_id: &'a str,
    ) -> ReleaseAcceptanceReadFuture<'a, Option<FinanceOwnerRow>>;
}

pub type SharedReleaseAcceptanceRead = Arc<dyn ReleaseAcceptanceRead>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_release_acceptance_read::domain::unavailable;
    use erpx_platform_shared_server::public::FailureKind;

    struct Down;

    impl ReleaseAcceptanceRead for Down {
        fn input_facts<'a>(
            &'a self,
            _company: &'a str,
            _scope: ReleaseScopeVersion,
        ) -> ReleaseAcceptanceReadFuture<'a, ReleaseInputFacts> {
            Box::pin(async { Err(unavailable()) })
        }

        fn row<'a>(
            &'a self,
            _company: &'a str,
            _release_id: Option<&'a str>,
            _scope: ReleaseScopeVersion,
        ) -> ReleaseAcceptanceReadFuture<'a, Option<ReleaseRow>> {
            Box::pin(async { Err(unavailable()) })
        }

        fn latest<'a>(
            &'a self,
            _company: &'a str,
            _scope: ReleaseScopeVersion,
        ) -> ReleaseAcceptanceReadFuture<'a, Option<String>> {
            Box::pin(async { Err(unavailable()) })
        }

        fn reviews<'a>(
            &'a self,
            _company: &'a str,
            _release_id: &'a str,
            _requested_by: &'a str,
        ) -> ReleaseAcceptanceReadFuture<'a, Vec<ReleaseReviewRow>> {
            Box::pin(async { Err(unavailable()) })
        }

        fn evidence_row<'a>(
            &'a self,
            _company: &'a str,
            _release_id: &'a str,
        ) -> ReleaseAcceptanceReadFuture<'a, Option<ReleaseEvidenceRow>> {
            Box::pin(async { Err(unavailable()) })
        }

        fn finance_owner<'a>(
            &'a self,
            _company: &'a str,
            _target_id: &'a str,
        ) -> ReleaseAcceptanceReadFuture<'a, Option<FinanceOwnerRow>> {
            Box::pin(async { Err(unavailable()) })
        }
    }

    #[tokio::test]
    async fn reader_fails_closed() {
        let error = Down
            .input_facts("company", ReleaseScopeVersion::Production)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PLATFORM_RELEASE_ACCEPTANCE_READ_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }
}

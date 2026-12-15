//! DISPOSED (f07 lane L4) — do not mount.
//!
//! This axum router duplicated the collaboration beta router's
//! `GET .../posts/{id}/task-source` (plus `task` / `ai-drafts`) with
//! hand-narrowed SQL (no project audience arm, no handover/PMS guards,
//! header branch/department equality that widened visibility) and
//! divergent error precedence. The mounted owner is the collaboration
//! beta router merged in composition (`PgBetaBackend`); mounting this
//! router would collide on the identical paths.
//!
//! Quarantine: `configured` and `router_for_holdings` always fail
//! closed with `OPERATIONS_POSTS_DISPOSED`; no route is registered
//! and no handler runs. The signatures and [`PostsTarget`] are
//! retained only so the existing public re-export in
//! `public/native_r3_posts.rs` keeps compiling until the lead deletes
//! the whole slice (adapters + application + domain + public) in a
//! follow-up lane.

use crate::adapters::native_r3_posts::postgres::{PgPosts, disposed_error};
use crate::application::native_r3_posts::{AiProvider, TaskCreator};
use erpx_platform_runtime_server::public::http_support::Router;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use std::sync::Arc;

/// One exact registered Holding target. Retained for API compatibility
/// with the disposed router constructors below.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PostsTarget {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
}

/// Disposed: always fails closed. See the module doc.
pub fn configured(_targets: Vec<(PostsTarget, Arc<PgPosts>)>) -> Result<Router, BusinessError> {
    Err(disposed_error())
}

/// Disposed: always fails closed. See the module doc.
pub fn router_for_holdings(
    _targets: Vec<(
        PostsTarget,
        DatabasePool,
        Arc<dyn TaskCreator>,
        Arc<dyn AiProvider>,
    )>,
) -> Result<Router, BusinessError> {
    Err(disposed_error())
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;

    fn target() -> PostsTarget {
        PostsTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            company_id: "acme:001".into(),
        }
    }

    fn disposed_code<T>(result: Result<T, BusinessError>) -> FailureKind {
        match result {
            Ok(_) => panic!("disposed router must not mount"),
            Err(error) => {
                assert_eq!(error.code, "OPERATIONS_POSTS_DISPOSED");
                error.kind
            }
        }
    }

    #[test]
    fn configured_is_disposed_with_no_targets() {
        assert_eq!(disposed_code(configured(vec![])), FailureKind::Unavailable);
    }

    #[test]
    fn configured_is_disposed_with_a_valid_target() {
        assert_eq!(
            disposed_code(configured(vec![(target(), Arc::new(PgPosts))])),
            FailureKind::Unavailable
        );
    }

    #[test]
    fn router_for_holdings_is_disposed() {
        assert_eq!(
            disposed_code(router_for_holdings(vec![])),
            FailureKind::Unavailable
        );
    }
}

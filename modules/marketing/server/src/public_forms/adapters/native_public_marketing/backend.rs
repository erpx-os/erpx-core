//! Owner-local pool assembly for the combined public Marketing ingress
//! (`GET|POST /api/public/marketing/{holding_slug}/{form_id}`).
//!
//! Composition supplies one registered Holding per entry — host derived
//! from the registered origin, the public slug, the exact HTTPS origin
//! and the host-derived `versioned` pin (the retained Forms route submits
//! versioned only on the Forms product host) — plus that Holding's own
//! `DatabasePool`. This module binds the pool-backed presentation and
//! submission [`PgBackend`]s built by their sibling owners and delegates
//! route validation to [`router`](super::http::router): a Holding is
//! never served from another Holding's pool, and an empty or duplicated
//! target set fails closed instead of mounting a partial route.
use super::http::{router, Target};
use crate::public_forms::adapters::native_public_presentation::postgres::PgBackend as PresentationPgBackend;
use crate::public_forms::adapters::native_public_submission::postgres::PgBackend as SubmissionPgBackend;
use erpx_platform_runtime_server::public::http_support::Router;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use std::sync::Arc;

/// One registered Holding entry for the combined public ingress.
#[derive(Clone)]
pub struct PublicPoolEntry {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub versioned: bool,
    pub pool: DatabasePool,
}

/// Build the combined router over one pool per registered Holding. The
/// same pool backs both the presentation read and the submission write
/// for its Holding; the purchase witness stays composition-owned around
/// the sibling units, as documented on each `PgBackend`.
pub fn router_with_pools(entries: Vec<PublicPoolEntry>) -> Result<Router, BusinessError> {
    router(
        entries
            .into_iter()
            .map(|entry| Target {
                host: entry.host,
                holding_slug: entry.holding_slug,
                origin: entry.origin,
                versioned: entry.versioned,
                presentation: Arc::new(PresentationPgBackend::new(entry.pool.clone())),
                submission: Arc::new(SubmissionPgBackend::new(entry.pool)),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // Duplicate/invalid target rejection lives in `http::state_from` and is
    // covered there with fake backends; `DatabasePool` has no lazy test
    // constructor, so this module pins only the fail-closed empty case
    // that needs no pool.
    #[test]
    fn empty_targets_fail_closed() {
        assert!(router_with_pools(vec![]).is_err());
    }
}

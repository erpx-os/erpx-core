//! Native Platform Administration release-command HTTP ingress.
//!
//! The owner crate owns the statement allow-list, the executable SQL and the
//! receipt/audit/outbox ledger. Composition only binds Holding pools to exact
//! host/origin targets and mounts the returned router on the private gateway.
pub use crate::adapters::release_command_http::{
    ReleaseCommandHttpBackend, ReleaseCommandHttpFuture, ReleaseCommandHttpRequest,
    ReleaseCommandHttpResponse, ReleaseCommandHttpTarget, release_command_router,
};
pub use crate::adapters::release_command_postgres::{
    PgReleaseCommandBackend, SystemReleaseClock,
};
pub use crate::application::release_command::{
    ReleaseCommandOutcome, ReleaseCommandRepository, execute_release_command,
};
pub use crate::domain::release_command::{ReleaseCommand, ReleaseFollowup};

use erpx_platform_runtime_server::public::http_support::Router;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use std::sync::Arc;

/// Ready mount function for the lead: one router for all registered Holdings.
/// Each tuple is `(host, holding_slug, origin, holding_write_pool)`.
pub fn native_release_command_router(
    targets: Vec<(String, String, String, DatabasePool)>,
) -> Result<Router, BusinessError> {
    let clock = Arc::new(SystemReleaseClock);
    release_command_router(
        targets
            .into_iter()
            .map(|(host, holding_slug, origin, pool)| ReleaseCommandHttpTarget {
                host,
                holding_slug,
                origin,
                backend: Arc::new(PgReleaseCommandBackend::new(pool, clock.clone())),
            })
            .collect(),
    )
}

//! Native R3 owner slice for the remaining
//! `.../people/project-worker-startup[...]` subpaths: workspace (GET
//! collection), accounts (GET), prepare, placement preview/submit and
//! placement cancel (POST). The sibling
//! `native_r3_worker_people_options` owns the `people` read.
//!
//! The axum owner transports the retired route's exact dispatch
//! (Origin first, literal-segment guard, preview keyless,
//! `COMMAND_KEY_REQUIRED` elsewhere, POST query string NOT_FOUND,
//! prepare/submit 201) and the domain gates mirror the retired zod
//! schemas; the four People-owned statements execute verbatim in
//! `postgres`. Company-HR authority, purchase admission, account
//! subject/options, organization source, directory/lifecycle writers
//! and command replay/commit remain the retained cross-owner engine
//! behind composition ports. No TypeScript SQL or fallback is added,
//! and the retained Next route is left in place for the lead.

mod application;
mod domain;
mod engine;
mod http;
mod postgres;

pub use crate::adapters::native_r3_learning_worker_startup::SealedWorkAuthority;
pub use application::{WorkerStartupEnginePort, WorkerStartupFuture, WorkerStartupStorePort};
pub use domain::{
    MAX_BODY, MAX_ID, MAX_KEY, WorkerStartupActor, WorkerStartupSelection, WorkerStartupTarget,
    configuration_invalid, conflict, context_changed, invalid, not_found, origin_forbidden,
    source_changed, unavailable, valid_cancel, valid_context_key, valid_id, valid_origin,
    valid_placement, valid_prepare, valid_profile, valid_slug,
};
pub use engine::ProjectWorkerStartupEngine;
pub use http::{
    UnconfiguredWorkerStartupAuthority, WorkerStartupAuthority, WorkerStartupAuthorityRequest,
    WorkerStartupPorts, router, router_with_authority, router_with_ports,
};
pub use postgres::{
    ALL_STATEMENTS, PgWorkerStartupStore, SQL_ORACLE_SHA256, SQL_WORKER_PLACEMENT_INSERT,
    SQL_WORKER_STARTER_INSERT, SQL_WORKER_STARTUP_RECEIPT, SQL_WORKER_STARTUP_SCHEMA,
};

#[cfg(test)]
mod tests {
    use super::domain::valid_id;

    #[test]
    fn owner_slice_exports_pure_contracts() {
        assert!(valid_id("acme-co"));
        assert!(!valid_id("bad id"));
    }
}

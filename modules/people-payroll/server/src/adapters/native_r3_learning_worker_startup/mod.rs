//! Native R3 owner slice for the Learning twin of the worker-startup
//! family: `.../people/learning-worker-startup[...]` workspace (GET
//! collection), accounts (GET), prepare, placement preview/submit and
//! placement cancel (POST). The sibling people-options read
//! (`native_r3_worker_people_options`) owns the `people` read for both
//! consumers.
//!
//! The axum owner transports the retired Learning route's exact
//! dispatch (Origin first, literal-segment guard, preview keyless,
//! `COMMAND_KEY_REQUIRED` elsewhere, POST query string NOT_FOUND,
//! prepare/submit 201) and the domain gates mirror the retired zod
//! schemas; the four People-owned statements execute verbatim in
//! `postgres` against the fixed Learning tables
//! (`people_learning_worker_starters` /
//! `people_learning_worker_placements`). Company-HR authority,
//! purchase admission (`learn.assignments` +
//! `people.learner-reference`), account subject/options, organization
//! source, directory/lifecycle writers and command replay/commit
//! remain the retained cross-owner engine behind composition ports.
//! The shared owner-local engine (`engine::WorkerStartupEngine`)
//! carries the retained `createWorkerStartup('learn')` orchestration
//! over the `WsBackend` unit primitives composition binds; the
//! project twin reuses the same engine with the `projects` consumer.
//! No TypeScript SQL or fallback is added, and the retained Next
//! route is left in place for the lead.

mod application;
mod domain;
mod engine;
mod http;
mod pg_backend;
mod postgres;

pub use application::{
    LearningWorkerStartupEnginePort, LearningWorkerStartupFuture, LearningWorkerStartupStorePort,
    WsAccess, WsAccount, WsBackend, WsConsumer, WsEngagement, WsManager, WsNode, WsPerson,
    WsPlacement, WsPolicy, WsPosition, WsPurpose, WsSource, WsState, ws_policy,
};
pub use domain::{
    LearningWorkerStartupActor, LearningWorkerStartupSelection, LearningWorkerStartupTarget,
    MAX_BODY, MAX_ID, MAX_KEY, configuration_invalid, conflict, context_changed, invalid,
    not_found, origin_forbidden, source_changed, unavailable, valid_cancel, valid_context_key,
    valid_id, valid_origin, valid_placement, valid_prepare, valid_profile, valid_slug,
};
pub use engine::{
    OP_DIRECTORY_CREATE, OP_DIRECTORY_UPDATE, OP_LIFECYCLE_CANCEL, OP_LIFECYCLE_SUBMIT,
    WorkerStartupEngine,
};
pub use http::{LearningWorkerStartupPorts, router, router_with_ports};
pub use pg_backend::{
    PgWsBackend, SQL_ACTIVE_STAFF_PERSON, SQL_WORKER_STARTUP_EVIDENCE, cancel_purpose,
    history_purpose, require_company_hr, ws_releases,
};
pub use postgres::{
    ALL_STATEMENTS, PgLearningWorkerStartupStore, SQL_ORACLE_SHA256, SQL_WORKER_PLACEMENT_INSERT,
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

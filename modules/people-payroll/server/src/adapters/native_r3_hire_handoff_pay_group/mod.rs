//! Native R3 owner slice for the remaining
//! `POST .../people/hire-handoffs/{id}/pay-groups` creation. The GET
//! workspace read on the same path is owned by
//! `native_r3_people_core`; this slice supplies its deferred
//! `canCreatePayGroup` decision and purchase gate behind
//! `HireWorkspaceGatePort` (`engine::PgHireWorkspaceGate`) for the
//! lead's people-core wiring.
//!
//! The axum owner transports the retired route's exact dispatch
//! (Origin first, `Idempotency-Key: COMMAND_KEY_REQUIRED`, strict
//! `hireHandoffPayGroupSchema` body, 201 `{data}`) and the domain
//! gates mirror the retired zod schemas; the five People-owned
//! statements execute verbatim in `postgres`. The production engine
//! (`engine::PgHirePayGroupEngine`) carries Company-HR and
//! payroll-preparation authority, purchase admission, accepted-hire
//! source eligibility and envelope-bound command replay/commit on
//! one serializable unit with tx-scoped staging; sealed assertion
//! guards and the full rollout predicate stay with the lead's
//! composition wiring (see `engine` module doc). No TypeScript SQL
//! or fallback is added, and the retained Next route is left in
//! place for the lead.

mod application;
mod domain;
mod engine;
#[cfg(test)]
mod http;
mod postgres;

#[cfg(test)]
pub use application::HirePayGroupFuture;
pub use application::{HirePayGroupEnginePort, HireWorkspaceGatePort};
pub use domain::{HirePayGroupActor, HireWorkspaceActor};
pub use engine::{PgHirePayGroupEngine, PgHireWorkspaceGate};

#[cfg(test)]
mod tests {
    use super::domain::valid_id;

    #[test]
    fn owner_slice_exports_pure_contracts() {
        assert!(valid_id("acme-co"));
        assert!(!valid_id("bad id"));
    }
}

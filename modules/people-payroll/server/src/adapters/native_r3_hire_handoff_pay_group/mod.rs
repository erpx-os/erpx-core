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
mod http;
mod postgres;

pub use application::{
    HirePayGroupEnginePort, HirePayGroupFuture, HirePayGroupStorePort, HireWorkspaceGatePort,
};
pub use domain::{
    HirePayGroupActor, HirePayGroupInput, HirePayGroupTarget, HireSourceFacts, HireWorkspaceActor,
    MAX_BODY, MAX_ID, MAX_KEY, already_available, already_consumed, can_create_precheck,
    company_hr_scope_required, configuration_invalid, conflict, eligible, envelope,
    feature_coming_soon, fingerprint, has_permission, hire_handoff_not_found, idempotency_conflict,
    invalid, normalize_input, not_found, origin_forbidden, permission_required,
    purchase_source_unavailable, queued_authority_changed, require_company_authority,
    talent_access_changed, talent_enforcement_mode, unavailable, unprocessable, utc_date,
    valid_hire_pay_group, valid_id, valid_origin, valid_pay_group, valid_slug,
};
pub use engine::{CAPABILITY, OPERATION, PgHirePayGroupEngine, PgHireWorkspaceGate};
pub use http::{HirePayGroupPorts, router, router_with_ports};
pub use postgres::{
    ALL_STATEMENTS, PgHirePayGroupStore, SQL_FINANCE_FLUSH, SQL_HIRE_ASSIGNMENT_VERSION,
    SQL_HIRE_COMMAND_RECEIPT, SQL_HIRE_HANDOFF_CONSUMED, SQL_HIRE_PAY_GROUP_IMAGE,
    SQL_HIRE_PAY_GROUPS, SQL_HIRE_PRODUCT_ENTRY, SQL_HIRE_RECEIPT_REPLAY,
    SQL_HIRE_SCOPE_PEOPLE_MANAGE, SQL_HIRE_SOURCE_IMAGE, SQL_HIRE_SOURCE_ROW,
    SQL_LOCK_COMPANY_ADVISORY, SQL_LOCK_COMPANY_GRANT_IDS, SQL_LOCK_COMPANY_PACKAGE_GRANTS,
    SQL_LOCK_HIRE_COMMAND_RECEIPTS, SQL_LOCK_PACKAGE_SETTLEMENT, SQL_LOCK_QUEUED_AUTHORITY_SHARE,
    SQL_LOCK_QUEUED_ORGANIZATION, SQL_LOCK_QUEUED_PEOPLE, SQL_LOCK_SCHEDULED_FEATURE_SOURCES,
    SQL_LOCK_SCHEDULED_RELEASE_SOURCES, SQL_LOCK_TALENT_HIRE_PEOPLE_SOURCE,
    SQL_LOCK_TALENT_OWNER_SOURCES, SQL_MODULE_ACTIVE, SQL_ORACLE_SHA256, SQL_PAY_GROUP_INSERT,
    SQL_QUEUED_ASSIGNMENT_VERSION, SQL_QUEUED_PERMISSION_AUTHORITY,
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

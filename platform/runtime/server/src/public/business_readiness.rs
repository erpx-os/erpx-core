//! Public surface for the native business-readiness read.
//!
//! Composition binds the cross-owner facts (Company authority, setup
//! acceptance, release status) to `BusinessReadinessFacts`; this owner-local
//! slice owns only the aggregation over the bundled catalogue snapshot.
pub use crate::adapters::business_readiness::{
    AUTHORITY_SQL, AcceptanceRowRec, BRANCHES_SQL, CEO_SQL, COMPANY_SQL, CURRENT_SQL,
    CompanyFactsRec, CompanyRowRec, Criterion, EVENTS_SQL, EventRowRec, LEVELS_SQL, PLACEMENT_SQL,
    PgBusinessReadinessFacts, ReleaseInputFactsRec, ReleaseInputsRec, ReleaseRowRec, ReleaseScope,
    ReviewRowRec, bind_sql, branches_sql, company_checks, company_payload, currency_predicate,
    currency_sql, input_blockers, latest_sql, parse_scope, release_inputs, release_payload,
    reviews_sql, revision_sql, row_sql, setup_sql, software_version,
};
pub use crate::application::business_readiness::{
    BusinessReadiness, BusinessReadinessFacts, CompanyAcceptanceFact, ReadinessFuture,
    ReleaseAcceptanceFact, business_readiness,
};
pub use crate::domain::business_readiness::{
    Capability, CapabilityView, Evidence, Gate, Gates, Implementation, Observation, ReadinessActor,
    ScenarioView, Snapshot, access_required, capabilities, package_for_phase, scenario_id,
    scenarios, snapshot, superseded_ids,
};

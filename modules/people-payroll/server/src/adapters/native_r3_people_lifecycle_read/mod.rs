//! Native R3 owner slice for the retained Next people catch-all
//! read `GET .../people/lifecycle` (`peopleLifecycleData`).
//! People-payroll-owned reads (packages, settings, roster,
//! preparation tasks, GPO jobs, managers) execute the registered
//! `people_payroll_rd_lifecycle_*` plans here; Organization
//! position/node facts, Identity Access case/preparation/GPO/
//! clearance facts, effective GPO rules and the commercial
//! purchase boundary stay composition ports (fail-closed until
//! bound). The retained TS branch stays in place for the lead to
//! cut over; no TypeScript SQL or fallback is added here.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    FailClosedGpoRules, FailClosedIamFacts, FailClosedLifecyclePurchase, FailClosedOrgFacts,
    GpoRulesPort, IamFactsPort, LifecycleFuture, LifecyclePurchasePort, LifecycleReadStore,
    OrgFactsPort, PurchaseAccess, lifecycle_data,
};
pub use domain::{
    LifecycleActor, configuration_invalid, invalid, require_readable, unavailable, valid_id,
    valid_slug, visible,
};
pub use http::{LifecycleReadTarget, router, router_with_ports_external};
pub use postgres::{PgLifecycleRead, numbered};

#[cfg(test)]
mod tests {
    use super::domain::valid_id;

    #[test]
    fn owner_slice_exports_pure_contracts() {
        assert!(valid_id("acme-co"));
        assert!(!valid_id("bad id"));
    }
}

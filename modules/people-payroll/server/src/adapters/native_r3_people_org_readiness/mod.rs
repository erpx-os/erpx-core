//! Native R3 owner slice for the retained Next people catch-all
//! read `GET .../people/organization/readiness` (the
//! `expenseRoute` branch). The route resolution is the landed
//! owner-local expense-route port
//! (`crate::adapters::expense_route`); the Organization department
//! route stays a composition port on the caller's connection
//! (fail-closed until bound). The Organization crate already owns
//! `staff_department_route`, so no new owner fn is added there;
//! composition binds it through `OrgReadinessPort`. The retained
//! TS branch stays in place for the lead to cut over; no
//! TypeScript SQL or fallback is added here.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    FailClosedOrgReadiness, OrgReadinessPort, ReadinessFuture, readiness, readiness_json,
};
pub use domain::{
    configuration_invalid, invalid, readiness_kind, unavailable, valid_id, valid_slug,
};
pub use http::{OrgReadinessTarget, router, router_with_ports_external};
pub use postgres::PgOrgReadiness;

#[cfg(test)]
mod tests {
    use super::domain::valid_id;

    #[test]
    fn owner_slice_exports_pure_contracts() {
        assert!(valid_id("acme-co"));
        assert!(!valid_id("bad id"));
    }
}

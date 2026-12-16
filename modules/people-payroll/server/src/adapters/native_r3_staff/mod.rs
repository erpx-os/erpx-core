//! Native R3 owner slice for the staff-settings `levels` topic of
//! `GET .../people/hr-settings`.
//!
//! Census: staff-settings writes already have a native Operations command
//! (`native_staff_settings_*`), and the other five hr-settings topics are
//! owned by `native_r3_people_core`. The missing People-owned piece was
//! the levels read behind `staffSettings(actor).levels` plus the branch
//! transport; that read executes with sqlx in `postgres` here, while
//! `defaults.leave` (organization default catalog) stays a composition
//! port. No TypeScript SQL or fallback is added, and the retained Next
//! hr-settings route is left in place for the lead.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{StaffDefaultsPort, StaffFuture, StaffLevelsRead};
pub use domain::{
    StaffActor, StaffTarget, configuration_invalid, forbidden, invalid, not_found, unavailable,
    valid_id, valid_slug,
};
pub use http::{StaffPorts, router, router_with_ports};
pub use postgres::{PgStaffLevelsRead, SQL_STAFF_LEVELS};

#[cfg(test)]
mod tests {
    use super::domain::valid_id;

    #[test]
    fn owner_slice_exports_pure_contracts() {
        assert!(valid_id("acme-co"));
        assert!(!valid_id("bad id"));
    }
}

//! Native R3 owner slice for `GET .../people/hr-settings`.
//!
//! Query zod bounds, the one-branch refinement and the retained
//! application gates (Company scope, per-branch permissions, the
//! permission-filtered topic list) live in `domain`/`http` and mirror
//! the retained route and application; the People-owned repository reads (r69
//! collection plans plus the landed lane-8 Rust reads) execute with sqlx
//! in `postgres`. The branch aggregates mix those rows with cross-owner
//! ports (company authority, staff settings, organization, leave
//! administration, IAM, directory, templates, lifecycle, pay groups,
//! purchase controls) and stay behind `HrSettingsDataPort` for
//! composition, exactly as the retained `PeopleHrPorts` wiring did. No
//! TypeScript SQL or fallback is added, and the retained Next route is
//! left in place for the lead.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{HrFuture, HrRepositoryPort, HrSettingsDataPort};
pub use domain::{
    HrActor, HrQuery, HrTarget, PEOPLE_HR_TOPICS, configuration_invalid, full_company,
    hr_settings_forbidden, invalid_hr_setting, not_found, parse_query, require_permissions,
    unavailable, valid_id, valid_slug, visible_topics,
};
pub use http::{HrPorts, router, router_with_ports};
pub use postgres::{
    PgHrRepository, SQL_HR_ACTIVE_CALENDARS, SQL_HR_ACTIVE_POLICIES, SQL_HR_ASSIGNMENTS,
    SQL_HR_FUTURE_LEAVES, SQL_HR_HOLIDAYS,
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

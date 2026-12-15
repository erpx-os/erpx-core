//! Additive native R3 owner slices for the L02 People core reads.
//!
//! This module owns the SQL and the exact `{data: ...}` transport for the
//! HR settings and hire-handoff pay-group workspace reads. Every branch of
//! the retained handler is implemented here: People-owned SQL executes in
//! `postgres`, and cross-owner branches (levels authority/defaults, leave
//! administration, organization/templates, lifecycle/IAM owners, editor
//! directory/staff options) run behind `PeopleCorePorts`, failing closed
//! with `unavailable` until composition supplies them. No TypeScript
//! fallback is added.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    CompanyAuthorityPort, CoreFuture, DirectoryOptionsPort, HrInput, IamOverviewPort,
    LeaveAdministrationPort, LifecyclePort, OrganizationOverviewPort, PeopleCoreActor,
    PeopleCorePorts, PeopleCoreRead, PurchaseControlsPort, StaffSettingsPort, TemplatesPort,
    hire_pay_group_workspace, hr_settings_data, hr_settings_data_with_ports, now_ms,
};
pub use domain::{
    HR_SETTINGS_PATH, HR_TOPICS, HrHoliday, PAY_GROUPS_PATH, command_key_required,
    company_scope_required, configuration_invalid, forbidden, invalid, missing, origin_forbidden,
    unavailable, valid_id, valid_impact, valid_slug, valid_topic,
};
pub use http::{
    CONTEXT_ASSIGNMENT, CONTEXT_COMPANY, CONTEXT_HOLDING, CONTEXT_PERMISSIONS, CONTEXT_ROLE,
    CONTEXT_USER, PeopleCoreTarget, WORKSPACE_BRANCH, WORKSPACE_DEPARTMENT, router,
};
pub use postgres::{
    PgDirectoryOptions, PgLeaveAdministration, PgPeopleCoreRead, SQL_AFFECTED_PEOPLE,
    SQL_ASSIGNMENTS, SQL_CALENDARS, SQL_DIRECTORY_OPTIONS,
    SQL_CURRENT_POLICIES, SQL_ELIGIBILITY, SQL_ENGAGEMENT, SQL_ENGAGEMENT_GROUPS, SQL_FUTURE_LEAVES,
    SQL_FUTURE_SHIFTS, SQL_HIRE_RECEIPT, SQL_HIRE_SOURCE, SQL_HR_HOLIDAYS, SQL_MATCHING_PEOPLE,
    SQL_OFFER_APPLICATION, SQL_PAY_GROUPS, SQL_POLICIES, SQL_SAME_CURRENCY_GROUPS, SQL_TODAY,
    pg_ports,
};

#[cfg(test)]
mod tests {
    use super::domain::{HR_SETTINGS_PATH, PAY_GROUPS_PATH};

    #[test]
    fn slices_are_named_for_the_shared_routes() {
        assert!(HR_SETTINGS_PATH.ends_with("/people/hr-settings"));
        assert!(PAY_GROUPS_PATH.ends_with("/pay-groups"));
    }
}

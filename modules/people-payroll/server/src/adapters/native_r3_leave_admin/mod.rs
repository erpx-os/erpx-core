//! Native R3 owner slice for `GET|POST .../leave/admin`.
//!
//! The six administration collections (types, policies, calendars,
//! engagements, assignments, eligibilities) are People-owned SQL executed
//! with sqlx in `postgres`, in the retained assembly order. The
//! `administerLeave` command ([`PgLeaveAdminCommand`]) mirrors the
//! retained engine owner-locally: full `leaveAdminSchema` validation,
//! replay/commit ledger, per-resource existence checks and staged
//! statements for type/calendar/policy/holiday/assignment/
//! assignment_end/adjustment, plus the accrual pass. The HTTP layer
//! owns Origin, Idempotency-Key, the `leave.policy.manage` header gate
//! and the schema gate. Composition still binds the fail-closed stub
//! until the lead wires [`PgLeaveAdminCommand`] (and the sealed
//! purchase/authority boundary documented in `postgres`); the retained
//! Next route is left in place for the lead.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{LeaveAdminCommandPort, LeaveAdminFuture, LeaveAdminRead};
pub use domain::{
    ADMIN_RESOURCES, AdminInput, LeaveAdminActor, LeaveAdminTarget, MAX_BODY, MAX_KEY,
    PolicyRuleInput, add_days, admin_resource, command_key_required, company_authority_required,
    configuration_invalid, conflict, date_range_check, duplicate_rule_check, forbidden,
    idempotency_conflict, invalid, iso_from_ms, not_found, not_found_message, origin_forbidden,
    parse_admin_input, schema_bad, unavailable, valid_command_key, valid_id, valid_iso_date,
    valid_origin, valid_slug, validation_failed,
};
pub use http::{LeaveAdminPorts, router, router_with_ports};
pub use postgres::{
    PgLeaveAdminCommand, PgLeaveAdminRead, SQL_LEAVE_ADMIN_ACCRUAL_DUE,
    SQL_LEAVE_ADMIN_ASSIGNMENT_ROW, SQL_LEAVE_ADMIN_ASSIGNMENTS, SQL_LEAVE_ADMIN_BALANCE_AVAILABLE,
    SQL_LEAVE_ADMIN_CALENDARS, SQL_LEAVE_ADMIN_CALENDAR_EXISTS, SQL_LEAVE_ADMIN_ELIGIBILITIES,
    SQL_LEAVE_ADMIN_END_ASSIGNMENT, SQL_LEAVE_ADMIN_END_OVERLAP, SQL_LEAVE_ADMIN_ENGAGEMENTS,
    SQL_LEAVE_ADMIN_ENGAGEMENT_EXISTS, SQL_LEAVE_ADMIN_INSERT_ADJUSTMENT,
    SQL_LEAVE_ADMIN_INSERT_ACCRUAL, SQL_LEAVE_ADMIN_INSERT_ASSIGNMENT,
    SQL_LEAVE_ADMIN_INSERT_CALENDAR, SQL_LEAVE_ADMIN_INSERT_HOLIDAY, SQL_LEAVE_ADMIN_INSERT_POLICY,
    SQL_LEAVE_ADMIN_INSERT_RULE, SQL_LEAVE_ADMIN_INSERT_TYPE, SQL_LEAVE_ADMIN_OVERLAPS,
    SQL_LEAVE_ADMIN_POLICIES, SQL_LEAVE_ADMIN_POLICY_VERSION_EXISTS, SQL_LEAVE_ADMIN_TIMEZONE,
    SQL_LEAVE_ADMIN_TYPES, SQL_LEAVE_ADMIN_TYPE_EXISTS,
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

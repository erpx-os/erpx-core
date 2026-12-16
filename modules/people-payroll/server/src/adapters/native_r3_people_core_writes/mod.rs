//! Native R3 owner slice for the people core writes served by the
//! retained Next people catch-all (Table D D28-D34): person create,
//! engagement create / pay-group assign / transition, compensation
//! create / transition, and pay-group create. The axum owner executes
//! the retained statements with sqlx and returns the exact `{data}`
//! bodies; no TypeScript SQL remains for these subpaths.
//!
//! Authority (holding target) and purchased-package admission stay
//! with composition; this module owns the bounded writes and its
//! public constructors. Composition mounts `router` (Pg writer per
//! pool); `router_with_ports` injects test doubles.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    CoreWriteFuture, CoreWriteStore, CoreWrites, FinishRequest, InsertCompensation,
    InsertEngagement, InsertPerson, assign_pay_group, command_digest, create_compensation,
    create_engagement, create_pay_group, create_person, request_hash, transition_compensation,
    transition_engagement,
};
pub use domain::{
    AssignPayGroupInput, AssignPayGroupResult, CompensationComponent, CompensationScopedRow,
    CoreWriteActor, CreateCompensationInput, CreateCompensationResult, CreateEngagementInput,
    CreateEngagementResult, CreatePayGroupInput, CreatePayGroupResult, CreatePersonInput,
    CreatePersonResult, EngagementScopedRow, EngagementUserRow, ReceiptRow, RosterPerson,
    RosterPosition, TransitionCompensationInput, TransitionEngagementInput, TransitionResult,
    command_key_required, conflict, decimal_to_minor, invalid, not_found, parse_assign_pay_group,
    parse_create_compensation, parse_create_engagement, parse_create_pay_group,
    parse_create_person, parse_transition_compensation, parse_transition_engagement,
    permission_required, reporting_issues, require_permission, unavailable, unprocessable,
    valid_command_key, valid_date, valid_id, valid_slug, validation, write_unavailable,
};
pub use http::{CoreWritesTarget, MAX_BODY, router, router_with_ports};
pub use postgres::{
    PgCoreWriteStore, PgCoreWrites, SQL_ASSIGN_PAY_GROUP, SQL_COMPANY_RATES, SQL_COMPANY_SCALE,
    SQL_CREATE_COMPENSATION, SQL_CREATE_ENGAGEMENT, SQL_CREATE_PAY_GROUP, SQL_CREATE_PERSON,
    SQL_DECISION_EVIDENCE, SQL_HR_RECEIPT, SQL_LEVEL_NUMBER, SQL_MONEY_SNAPSHOT,
    SQL_ORG_GRAPH_GUARD, SQL_ORG_GRAPH_SNAPSHOT, SQL_REVOKE_ASSIGNMENTS, SQL_ROSTER_PEOPLE,
    SQL_ROSTER_POSITIONS, SQL_SYNC_EMPLOYEE, SQL_UPDATE_COMPENSATION, SQL_UPDATE_ENGAGEMENT,
    renumber,
};

#[cfg(test)]
mod tests {
    use super::domain::valid_id;

    #[test]
    fn owner_dto_and_bounds_are_pure() {
        assert!(valid_id("acme-co"));
        assert!(!valid_id("bad id"));
    }
}

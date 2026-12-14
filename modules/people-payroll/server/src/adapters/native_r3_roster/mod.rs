//! Native R3 owner slice for `GET|POST .../people/roster`.
//!
//! The People-owned roster data reads (weeks/shifts/assignments/templates/
//! requests/history) execute with sqlx in `postgres`. The retained route
//! gates live owner-locally: Monday/week bounds, the beta-workspace gate,
//! the Origin/`Idempotency-Key` rules, the `rosterCommandSchema` union
//! (422 `VALIDATION_FAILED` before the port) and the department fallback
//! (query, else the workspace department header). The
//! `x-erpx-context-person` header carries the composition-resolved
//! roster-required staff person, so `selfPersonId`/`selfRosterRequired`
//! keep the retained pairing; composition must apply the retained
//! `roster_required === 1` gate when it resolves that header.
//! Department-list selection against the caller's staffing, staffing
//! people, coverage gaps, conflict checks, notifications and the
//! serializable roster command engine are cross-owner orchestration
//! retained behind `RosterCommandPort` and the composition selection;
//! they are not reimplemented here. No TypeScript SQL or fallback is
//! added, and the retained Next route is left in place for the lead to
//! delete after composition mounts this router.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{RosterCommandPort, RosterFuture, RosterRead};
pub use domain::{
    MAX_BODY, MAX_KEY, RosterActor, RosterTarget, add_days, configuration_invalid, invalid,
    monday_of, not_found, origin_forbidden, roster_pending, roster_unavailable, shift_not_found,
    unavailable, valid_id, valid_monday, valid_origin, valid_slug, validate_roster_command,
};
pub use http::{RosterPorts, router, router_with_ports};
pub use postgres::{
    PgRosterRead, SQL_ROSTER_ASSIGNMENTS, SQL_ROSTER_DATA_ASSIGNMENT, SQL_ROSTER_HISTORY,
    SQL_ROSTER_PARTICIPANTS, SQL_ROSTER_REQUESTS, SQL_ROSTER_SHIFT, SQL_ROSTER_SHIFTS,
    SQL_ROSTER_TEMPLATES, SQL_ROSTER_TODAY, SQL_ROSTER_WEEKS,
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

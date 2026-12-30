//! Native R3 owner slice for `GET|POST .../people/roster`.
//!
//! The roster GET enrichment executes with sqlx in `postgres`: scoped
//! departments (Organization plan), active staff (identity plan),
//! roster-required staffing people and coverage gaps (Operations/
//! Organization plans), selected-week conflicts (People issue plans),
//! plus the People-owned weeks/shifts/assignments/templates/requests/
//! history reads. The retained gates live owner-locally: Monday/week
//! bounds, the beta-workspace gate, department scope selection
//! (explicit query department must be scoped in, else staff department,
//! else first scoped department; `ROSTER_SCOPE` 403), the
//! Origin/`Idempotency-Key` rules and the `rosterCommandSchema` union
//! (422 `VALIDATION_FAILED` before the port). The GET purchase gate
//! (`rosterPurchasedAccess` parity) is composition-supplied through
//! `RosterPurchasePort`; no port means enforcement-disabled. The
//! `x-erpx-context-person` header remains only a fallback self identity
//! when no unique active staff row resolves. The POST command engine
//! (`command::apply_roster_command_on`) is owner-local and runs on the
//! caller's serializable connection; production purchase, receipt
//! replay/commit and guard ports live in
//! `crate::adapters::native_r3_roster::ports` (`PgRosterPurchasePort`,
//! `PgRosterCommandPort`, `PgRosterReceiptPort`, `PgRosterGuardPort`)
//! and are wired by [`pg_roster_ports`] so composition only calls
//! that helper. No TypeScript SQL or fallback is added, and the
//! retained Next route is left in place for the lead to delete after
//! composition mounts this router.
//!
//! This file is the module root for the `native_r3_roster/`
//! submodules (replacing the former directory `mod.rs`); lead wiring
//! deletes that `mod.rs` in the same commit (see lane report).

mod application;
mod command;
mod domain;
mod http;
mod ports;
mod postgres;

pub use application::{RosterCommandPort, RosterFuture, RosterPurchasePort, RosterRead};
pub use command::{
    RosterCommandOutcome, SQL_ROSTER_ASSIGN_INSERT, SQL_ROSTER_ASSIGNMENT_BY_ID,
    SQL_ROSTER_ASSIGNMENT_BY_SHIFT, SQL_ROSTER_CAPACITY, SQL_ROSTER_HISTORY_INSERT,
    SQL_ROSTER_INVALIDATE, SQL_ROSTER_LOCK_ASSIGNMENTS, SQL_ROSTER_LOCK_COMPANY,
    SQL_ROSTER_LOCK_PERSON, SQL_ROSTER_LOCK_SHIFTS, SQL_ROSTER_NOTICE_INSERT,
    SQL_ROSTER_NOTICE_USER, SQL_ROSTER_NOTIFY_MANAGERS, SQL_ROSTER_RELEASE_BY_ID,
    SQL_ROSTER_RELEASE_BY_SHIFT, SQL_ROSTER_REQUEST_BY_ID, SQL_ROSTER_REQUEST_DECIDE,
    SQL_ROSTER_REQUEST_INSERT, SQL_ROSTER_REQUEST_PENDING, SQL_ROSTER_ROLE_ALLOWS,
    SQL_ROSTER_SHIFT_CANCEL, SQL_ROSTER_SHIFT_INSERT, SQL_ROSTER_SHIFT_UPSERT,
    SQL_ROSTER_SHIFTS_ACTIVE, SQL_ROSTER_SHIFTS_ACTIVE_ORDER, SQL_ROSTER_TEMPLATE_ACTIVE,
    SQL_ROSTER_TEMPLATE_BY_ID, SQL_ROSTER_TEMPLATE_UPSERT, SQL_ROSTER_TIMES, SQL_ROSTER_TIMEZONE,
    SQL_ROSTER_WEEK_BUMP, SQL_ROSTER_WEEK_BUMP_MANY, SQL_ROSTER_WEEK_BUMP_RETURNING,
    SQL_ROSTER_WEEK_BY_ID, SQL_ROSTER_WEEK_EXISTS, SQL_ROSTER_WEEK_INSERT, SQL_ROSTER_WEEK_PUBLISH,
    apply_roster_command_on,
};
pub use domain::{
    MAX_BODY, MAX_KEY, RosterActor, RosterTarget, add_days, configuration_invalid, conflict,
    date_diff_days, expected, forbidden, future, invalid, monday_of, not_found, origin_forbidden,
    published_reason, roster_pending, roster_purchase_purpose, roster_request_not_found,
    roster_unavailable, roster_week_not_found, scope_error, select_department, shift_not_found,
    staff_eligible, unavailable, unprocessable, valid_id, valid_monday, valid_origin, valid_slug,
    validate_roster_command,
};
pub use http::{RosterPorts, router, router_with_ports};
pub use ports::{
    PgRosterCommandPort, PgRosterGuardPort, PgRosterPurchasePort, PgRosterReceiptPort,
};
pub use postgres::{
    PgRosterRead, SQL_ROSTER_ACTIVE_STAFF, SQL_ROSTER_ASSIGNMENTS, SQL_ROSTER_DATA_ASSIGNMENT,
    SQL_ROSTER_DEPARTMENTS, SQL_ROSTER_GAPS, SQL_ROSTER_HISTORY, SQL_ROSTER_ISSUE_TIME,
    SQL_ROSTER_LEAVE_ISSUE, SQL_ROSTER_OVERLAP_ISSUE, SQL_ROSTER_PARTICIPANTS, SQL_ROSTER_REQUESTS,
    SQL_ROSTER_SHIFT, SQL_ROSTER_SHIFTS, SQL_ROSTER_STAFF_PEOPLE, SQL_ROSTER_TEMPLATES,
    SQL_ROSTER_TODAY, SQL_ROSTER_WEEKS,
};

/// Exact native route (TS register path, axum form).
pub const ROSTER_ROUTE: &str = "/api/v1/holdings/{holding_slug}/people/roster";

/// Production ports for one Holding target: Pg reader, the
/// production command port (owner receipt replay/commit + guard
/// staging around the owner engine) and the production GET purchase
/// gate. Composition only calls this helper with the Holding pool;
/// there is no engine-only shortcut.
pub fn pg_roster_ports(
    pool: erpx_platform_runtime_server::public::postgres::DatabasePool,
) -> std::sync::Arc<RosterPorts> {
    let guards: std::sync::Arc<dyn crate::application::native_r3_roster::RosterGuardPort> =
        std::sync::Arc::new(crate::adapters::native_r3_roster::ports::PgRosterGuardPort::new());
    RosterPorts::with_pg_and_purchase(
        pool.clone(),
        std::sync::Arc::new(
            crate::adapters::native_r3_roster::ports::PgRosterCommandPort::new(
                pool.clone(),
                std::sync::Arc::new(
                    crate::adapters::native_r3_roster::ports::PgRosterReceiptPort::new(),
                ),
                guards.clone(),
            ),
        ),
        std::sync::Arc::new(
            crate::adapters::native_r3_roster::ports::PgRosterPurchasePort::new(pool, guards),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::domain::valid_id;

    #[test]
    fn owner_slice_exports_pure_contracts() {
        assert!(valid_id("acme-co"));
        assert!(!valid_id("bad id"));
    }

    #[test]
    fn route_path_matches_register() {
        assert_eq!(
            super::ROSTER_ROUTE,
            "/api/v1/holdings/{holding_slug}/people/roster"
        );
    }
}

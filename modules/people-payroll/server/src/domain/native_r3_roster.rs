//! Pure domain contract for `GET|POST /api/v1/holdings/{holdingSlug}/people/roster`.
//!
//! Rust mirror of the retained TS domain layer:
//! `modules/people-payroll/ui/src/lib/people-roster-domain.ts`
//! (`rosterCommandSchema`, `addDays`, `rosterMonday`, `rosterPending`,
//! the `Roster*` record shapes) as re-exported by
//! `modules/people-payroll/server/src/domain/roster.ts`, plus
//! `modules/people-payroll/server/src/domain/people-roster.ts`
//! (`fail` default 409, `expected`, `future`, `publishedReason`,
//! `RosterGap`) and `rosterPurchasePurpose` from
//! `adapters/roster-purchases.ts`.
//!
//! The committed owner implementation of every item below lives in
//! `crate::adapters::native_r3_roster::domain` (delivered by the
//! roster GET/POST engine lanes). This module is the domain-layer
//! path for the same contract so application/adapter code does not
//! reach into the adapter slice for pure rules; it re-exports the
//! single implementation instead of duplicating it (one source of
//! truth, no drift between the GET reader and the POST engine).

#[allow(unused_imports)]
pub use crate::adapters::native_r3_roster::{
    MAX_BODY, MAX_KEY, RosterActor, RosterTarget, add_days, configuration_invalid, conflict,
    date_diff_days, expected, forbidden, future, invalid, monday_of, not_found, origin_forbidden,
    published_reason, roster_pending, roster_purchase_purpose, roster_request_not_found,
    roster_week_not_found, scope_error, select_department, shift_not_found, staff_eligible,
    unavailable, unprocessable, valid_id, valid_monday, valid_origin, valid_slug,
    validate_roster_command,
};

/// Retained `rosterMonday(date)` name (`people-roster-domain.ts`):
/// the Monday of the week containing a real `YYYY-MM-DD` date.
#[allow(dead_code)]
pub fn roster_monday(value: &str) -> Option<String> {
    monday_of(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domain_layer_mirrors_retained_names() {
        assert_eq!(roster_monday("2026-11-25").as_deref(), Some("2026-11-23"));
        assert_eq!(roster_monday("2026-02-30"), None);
        assert_eq!(roster_purchase_purpose("shift.cancel"), "settle-existing");
        assert_eq!(roster_purchase_purpose("week.publish"), "new-work");
        assert!(roster_pending("pending_manager"));
        assert!(!roster_pending("approved"));
    }
}

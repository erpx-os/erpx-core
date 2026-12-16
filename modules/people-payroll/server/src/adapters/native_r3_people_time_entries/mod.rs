//! Native R3 owner slice for the retained people time-entry
//! writes `createTimeEntry`, `updateTimeEntry`, `rejectTimeEntry`
//! and `approveTimeEntry`
//! (`POST .../people/time-entries`,
//! `POST .../people/time-entries/{id}`,
//! `POST .../people/time-entries/{id}/reject|approve`).
//! Owner reads, one-transaction staged commits (active-engagement
//! guard + insert, editable-time guard + update, reviewable-time
//! guard + reject/approve effects incl. workflow decision
//! evidence) and the workflow ledger live here; the files
//! correction-proof binding stays a composition port. No
//! TypeScript SQL or fallback is added.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    AttachmentPort, FailClosedAttachments, TimeFuture, TimePorts, TimeReads, TimeUnit,
    approve_entry, create_entry, reject_digest, reject_entry, update_entry,
};
pub use domain::{
    AttachmentBinding, Bind, CreateInput, EngagementRow, EntryRow, ReviewInput, Stmt, TimeActor,
    TimeResult, UpdateInput, can_manage_people, configuration_invalid, create_input_json,
    evaluate_hours, evaluate_window, invalid, js_number, parse_create, parse_expected_version,
    parse_review, parse_update, permission_required, request_hash, require_time_manage,
    review_input_json, sha256_hex, unavailable, update_input_json, valid_id, valid_iso_date,
    valid_slug,
};
pub use http::{TimeTarget, router_with_attachment_port, router_with_ports};
pub use postgres::{
    ALL_STATEMENTS, GUARD_ACTIVE, GUARD_EDITABLE, GUARD_REVIEWABLE, PgTimeEntries, SQL_APPROVE,
    SQL_CREATE, SQL_ENGAGEMENT, SQL_ENTRY, SQL_FACTS_APPROVE, SQL_FACTS_REJECT, SQL_REJECT,
    SQL_REPLAY, SQL_UPDATE,
};

#[cfg(test)]
mod tests {
    use super::domain::valid_id;

    #[test]
    fn owner_slice_exports_pure_contracts() {
        assert!(valid_id("time-key-1"));
        assert!(!valid_id("bad id"));
    }
}

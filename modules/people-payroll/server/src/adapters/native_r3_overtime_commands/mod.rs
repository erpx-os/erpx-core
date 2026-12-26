//! Native R3 owner slice for `POST|PATCH .../overtime-requests[...]`: the
//! create, preview, eligibility and per-request command writes.
//!
//! The sibling `native_r3_overtime_requests` module owns the GET reads;
//! this module owns the mounted writes' transport (Origin first, preview
//! keyless, `COMMAND_KEY_REQUIRED` elsewhere, PATCH aliased to POST) and
//! the eight People-owned write statements (`pp_overtime_stmt_1..8`)
//! executed verbatim in `postgres`. Preview computation is
//! owner-bound (`PgOvertimePreview` over `overtime_flow_facts`);
//! eligibility writes are owner-bound (`eligibility` engine behind
//! `PgOvertimeCreate`, company-authority gate fail-closed until
//! composition binds `PgOvertimeCompanyAuthority`). Approval
//! planning, attachment binding, notification and purchase-cast
//! replay/commit remain the retained cross-owner engine behind
//! composition ports. No TypeScript SQL or fallback is added, and the
//! retained Next route is left in place for the lead.

mod application;
mod create;
mod domain;
mod eligibility;
mod http;
mod postgres;
mod preview;

pub use application::{
    OvertimeCommandPort, OvertimeFuture, OvertimePreviewPort, OvertimeWritePort,
    command_overtime_override,
};
pub use create::{
    OvertimeAttachmentBindingPort, OvertimeBindingContext, OvertimeBindingRequest,
    OvertimeBindingStep, OvertimeNotificationPort, OvertimeNotifyRequest,
    OvertimePreparedBinding, PgOvertimeCreate,
};
pub use eligibility::{
    NoOvertimeCompanyAuthorityPort, OvertimeCompanyAuthorityPort, PgOvertimeCompanyAuthority,
    SQL_OVERTIME_COMPANY_AUTHORITY,
};
pub use domain::{
    COMMAND_ACTIONS, MAX_BODY, MAX_KEY, OvertimeActor, OvertimeTarget, configuration_invalid,
    invalid, not_found, origin_forbidden, overtime_not_found, unavailable, valid_command,
    valid_details, valid_eligibility, valid_id, valid_origin, valid_slug,
};
pub use http::{OvertimeCommandPorts, router, router_with_ports};
pub use postgres::{
    ALL_STATEMENTS, PgOvertimeWriteStore, SQL_OVERTIME_INSERT, SQL_OVERTIME_INSERT_HANDOFF,
    SQL_OVERTIME_SET_NOTE, SQL_OVERTIME_SET_STATE, SQL_OVERTIME_SET_TOP_LEVEL,
    SQL_OVERTIME_STAGE_SNAPSHOT, SQL_OVERTIME_UPDATE_DETAILS, SQL_OVERTIME_UPSERT_ELIGIBILITY,
};
pub use preview::PgOvertimePreview;

#[cfg(test)]
mod tests {
    use super::domain::valid_id;

    #[test]
    fn owner_slice_exports_pure_contracts() {
        assert!(valid_id("acme-co"));
        assert!(!valid_id("bad id"));
    }
}

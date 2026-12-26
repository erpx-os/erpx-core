//! Native R3 owner slice for the retained payroll advance
//! writes `requestPayrollAdvance` and `decidePayrollAdvance`
//! (`POST .../people/payroll/advances`,
//! `POST .../people/payroll/advances/{id}/decide`). Owner reads,
//! one-transaction staged commits (engagement/no-pending guards +
//! advance/event inserts; advance-version guard + decision/event/
//! repayment writes) and the workflow ledger live here; the
//! collaboration notification binding stays a composition port.
//! No TypeScript SQL or fallback is added.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    AdvanceFuture, AdvanceNoticePort, AdvancePorts, AdvanceReads, AdvanceUnit, DecisionCommit,
    DecisionNotice, FailClosedAdvanceNotice, RequestCommit, decide_advance, key_invalid,
    request_advance,
};
pub use domain::{
    AdvanceActor, AdvanceRow, Bind, DecisionInput, DecisionResult, EngagementRow, OP_REQUEST,
    Repayment, RequestInput, RequestResult, Stmt, advance_period_end, advance_period_start,
    configuration_invalid, decide_operation, decimal_to_minor, decision_event_json,
    decision_input_json, int_value, invalid, parse_decision, parse_request, permission_required,
    repayment_plan, request_event_json, request_hash, request_input_json, sha256_hex, unavailable,
    valid_commit_key, valid_id, valid_iso_date, valid_slug,
};
pub use http::{AdvanceTarget, router_with_notice_port, router_with_ports};
pub use postgres::{
    ALL_STATEMENTS, GUARD_ENGAGEMENT, GUARD_NO_PENDING, GUARD_VERSION, PgAdvances, SQL_ADVANCE_ROW,
    SQL_DECIDE, SQL_ENGAGEMENT, SQL_EVENT_DECIDE, SQL_EVENT_REQUEST, SQL_INSERT, SQL_REPAYMENT,
    SQL_REPLAY,
};

#[cfg(test)]
mod tests {
    use super::domain::valid_id;

    #[test]
    fn owner_slice_exports_pure_contracts() {
        assert!(valid_id("payroll-advance-1"));
        assert!(!valid_id("bad id"));
    }
}

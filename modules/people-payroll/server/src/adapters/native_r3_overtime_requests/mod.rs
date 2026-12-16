//! Native R3 owner slice for `GET .../overtime-requests[/{id}]`.
//!
//! The visible-id list, single-row read and payroll handoff are People-owned
//! SQL executed with sqlx (`postgres`); the retained permitted-actions and
//! details projections live in `domain`. Only the Workflow approval view
//! remains a composition port, with a narrow owner-local PG fallback. No
//! TypeScript SQL or fallback is added; POST/PATCH commands are not mounted
//! here and stay with the retained native overtime command ports.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{ApprovalFact, OvertimeApprovalPort, OvertimeRead, OwnerFuture};
pub use domain::{
    OvertimeActor, OvertimeRow, OvertimeTarget, details_of, invalid, not_found, overtime_not_found,
    permitted_actions, unavailable, valid_id, valid_slug,
};
pub use http::{OvertimePorts, router, router_with_reader};
pub use postgres::{
    PgOvertimeApproval, PgOvertimeRead, SQL_OVERTIME_APPROVAL, SQL_OVERTIME_HANDOFF,
    SQL_OVERTIME_LIST, SQL_OVERTIME_ROW,
};

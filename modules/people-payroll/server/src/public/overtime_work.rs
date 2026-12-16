//! Owner-local overtime work-rows port for Work Projection.
//!
//! Composition/WP binding skips the job for beta actors and applies
//! the production `people_payroll` module gate itself, resolves the
//! `people.workforce` purchase axes on the caller's connection, binds
//! the full Workflow approval view (or the narrow
//! [`PgOvertimeApproval`] fallback), and calls
//! [`read_overtime_work_rows`] on the Holding transaction; the
//! retained presentation is [`overtime_work_item`].
pub use crate::adapters::overtime_work::{
    CONTRACT_VERSION, NoOvertimeApprovalPort, OVERTIME_LIST_KIND, OVERTIME_ROW_KIND,
    OVERTIME_WORK_TYPE, OvertimeApprovalFact, OvertimeApprovalFuture, OvertimeApprovalPort,
    OvertimeWorkAction, OvertimeWorkActor, OvertimeWorkItem, OvertimeWorkPurchase,
    OvertimeWorkQueue, OvertimeWorkRow, PgOvertimeApproval, overtime_label, overtime_work_item,
    read_overtime_work_rows, read_overtime_work_rows_pg,
};

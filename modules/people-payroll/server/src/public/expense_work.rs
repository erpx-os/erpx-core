//! Owner-local expense work-rows port for Work Projection.
//!
//! Composition/WP binding skips the production `people_payroll`
//! module gate itself (the domain expense job is not beta-skipped in
//! the retained construction), projects the authorized context onto
//! [`ExpenseWorkActor`], resolves the `people.expenses` purchase
//! fact on the caller's connection, binds [`ExpenseApprovalPort`] to
//! the full Workflow approval/flow views (or the narrow
//! [`PgExpenseApproval`] fallback), and calls
//! [`read_expense_work_rows`] on the Holding transaction; the WP
//! transport row is [`ExpenseWorkRow`] field-for-field. The retained
//! presentation predicates stay WP-side in its `expense_items`
//! mapper.

pub use crate::adapters::expense_work::{
    CONTRACT_VERSION, EXPENSE_VISIBLE_LIST_KIND, EXPENSE_WORK_TYPE, ExpenseApprovalFacts,
    ExpenseApprovalFuture, ExpenseApprovalPort, ExpenseFlowFact, ExpenseWorkActor,
    ExpenseWorkPurchase, ExpenseWorkRow, ExpenseWorkSourceRow, NoExpenseApprovalPort,
    PgExpenseApproval, expense_payers, expense_requirements_missing, purchase_visible,
    read_expense_work_rows, read_expense_work_rows_pg,
};

//! Owner-local expense accounting-save port prep
//! (`saveExpenseAccounting`): pure gate decision plus the PG
//! executor in retained TS order (authority snapshot → approval
//! facts → pure gates → staged guard evaluation in order →
//! registered `pp_expense_workflow_stmt_1` update). Composition
//! binds the approval-view and staff-guard ports, owns replay and
//! the purchased-command ledger commit.
pub use crate::adapters::expense_accounting::{
    ExpenseAccountingApprovalFacts, ExpenseAccountingDecision, ExpenseAccountingInput,
    ExpenseAccountingOutcome, ExpenseAccountingPorts, expense_accounting_decision,
    save_expense_accounting,
};

/// Contract version of this owner-local port.
pub const CONTRACT_VERSION: &str = "people-payroll.expense-accounting-save.v1";

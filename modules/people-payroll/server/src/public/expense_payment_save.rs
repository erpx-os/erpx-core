//! Owner-local expense payment draft-save and slip-revoke port
//! prep (last TS-only expense command surfaces): pure decisions
//! plus PG executors in retained TS order over registered
//! `pp_expense_payments_stmt_1/2` and guard plans. Composition
//! binds payers, staff-guard condition, slip modes, payment
//! evidence, and files removal effects through
//! [`ExpensePaymentSavePorts`]; replay, the purchased-command
//! wrapper and ledger commit stay composition duties.
pub use crate::adapters::expense_payment_save::{
    ExpensePaymentLinkFact, ExpensePaymentRevokeDecision, ExpensePaymentSaveDecision,
    ExpensePaymentSaveInput, ExpensePaymentSaveOutcome, ExpensePaymentSavePorts,
    expense_payment_link, expense_payment_revoke_decision, expense_payment_save_decision,
    revoke_expense_payment_slip, save_expense_payment,
};

/// Contract version of this owner-local port.
pub const CONTRACT_VERSION: &str = "people-payroll.expense-payment-save.v1";

//! Owner-local expense payment prepare/confirm port prep:
//! pure treasury gates plus PG executors in retained TS order
//! (prepare: payer gate → payment guards → claim-version guard →
//! draft insert; confirm: editable treasury gate → payable read →
//! evidence/slip gate → settlement port → guards → settlement +
//! evidence steps → confirm statement → claimant notification).
//! Composition binds payers, staff-guard condition, slip modes,
//! payment evidence, invoice settlement and notification ports;
//! replay, purchased-command wrapper and ledger commit stay
//! composition duties.
pub use crate::adapters::expense_payment::{
    ExpenseInvoiceSettlementRequest, ExpensePaymentConfirmDecision, ExpensePaymentConfirmInput,
    ExpensePaymentConfirmOutcome, ExpensePaymentPorts, ExpensePaymentPrepareDecision,
    ExpensePaymentPrepareOutcome,
    PlannedExpensePaymentStep, PreparedExpensePaymentEvidence, PreparedExpensePaymentSettlement,
    confirm_expense_payment, expense_payment_confirm_decision, expense_payment_prepare_decision,
    prepare_expense_payment,
};

/// Contract version of this owner-local port.
pub const CONTRACT_VERSION: &str = "people-payroll.expense-payment.v1";

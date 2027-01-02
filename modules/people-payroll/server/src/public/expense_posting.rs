//! Owner-local expense GL posting + GL-return command prep.
//!
//! Composition binds [`ExpensePostingPorts`] to the finance
//! owner effects (`prepareJournal`, `retainEmployeeParty`,
//! `postPayableInvoice`, `preparePostedMoney`), the workflow
//! notification, and the legacy-poster resolution, then calls
//! [`post_expense_claim`] / [`return_expense_gl`] inside the
//! purchased-command transaction. Unbound ports fail loud.
pub use crate::adapters::expense_posting::{
    ExpenseGlReturnDecision, ExpenseGlReturnOutcome, ExpensePostedMoneyRequest,
    ExpensePostingDecision, ExpensePostingEmployeeParty, ExpensePostingInput,
    ExpensePostingInvoiceInput, ExpensePostingJournalInput, ExpensePostingJournalLine,
    ExpensePostingOutcome, ExpensePostingPorts, LegacyPosterFacts, expense_gl_return_decision,
    expense_posting_decision, post_expense_claim, return_expense_gl,
};

//! Files-owned expense-payment attachment policy and composition port.
//!
//! Pure decisions live in `domain::expense_payment_policy`; the
//! owner payment-draft read is the application port below, supplied
//! by composition on the caller's connection. Nothing here grants
//! authority by itself: the port implementation must run the
//! retained People order (draft by id/Company, parent expense
//! through the visibility + current-reader reads, Treasury-payer
//! gate for non-read operations, all inside the `people.expenses`
//! purchased-read gate) on the caller's unit and return the
//! `{expense, draft}` pair separately, and the caller must still
//! validate the registered Files policy entry (`expense_payment` /
//! `payment_slip` / `action`). `authorize_expense_payment_attachment_target`
//! returns `Ok(None)` outside `expense_payment` so composition can
//! fall through to the next branch, exactly as in TypeScript.
pub use crate::application::expense_payment_policy::{
    ExpensePaymentFactsPort, ExpensePaymentQuery, authorize_expense_payment_attachment_target,
    expense_payment_query,
};
pub use crate::domain::expense_payment_policy::Operation as ExpensePaymentOperation;
pub use crate::domain::expense_payment_policy::{
    ExpensePaymentActor, ExpensePaymentDraftFacts, ExpensePaymentExpenseFacts,
    ExpensePaymentOwnerFacts, ExpensePaymentScope, ExpensePaymentTargetKind,
    expense_payment_editable, expense_payment_scope, target_kind,
};

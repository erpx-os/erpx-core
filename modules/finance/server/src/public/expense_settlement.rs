//! Finance-owned expense settlement effects (payable read, posting,
//! payment confirmation, reversal) for composition-bound ports.
pub use crate::adapters::expense_settlement::{
    ConfirmExpensePaymentRequest, ExpensePayableFacts, PostExpensePayableRequest,
    ReverseExpensePostingRequest, confirm_expense_payment, expense_payable,
    post_expense_payable, reverse_expense_posting,
};

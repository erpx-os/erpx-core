//! People-owned `expense_claim` / `expense_payment` attachment
//! authorization facade for the Files content authority.
//!
//! `authorize_expense_claim_attachment_read` proves, on the caller's
//! connection, the retained `expenseOwner` outcome in exact oracle
//! order (visibility first, then the `canEditExpense` derivation over
//! the caller's explicit purchased `new_work` input);
//! `authorize_expense_payment_attachment`
//! proves the retained `paymentDraft` owner outcome in exact oracle
//! order (draft, then visible parent expense, then the Treasury gate
//! for non-read operations, roster read owner-side from the landed
//! plans). Both `require_*_current` guards revalidate the exact
//! proven tuple after deferred effects. Fresh assignment authority
//! and the purchased-capability wrapper around the payment read
//! remain composition duties (see the adapter). The former
//! `authorize_expense_payment_attachment_read` signature was replaced
//! (it had no production callers; composition wiring had not landed),
//! as was the claim read's former `(purpose, now)` pre-gated signature
//! (likewise caller-free), now `(actor, id, new_work)`.
pub use crate::adapters::expense_attachment_read::{
    CLAIM_PURPOSES, CLAIM_TARGET_TYPE, CONTRACT_VERSION, ExpenseClaimAttachmentReadFacts,
    ExpensePaymentAttachmentReadFacts, PAYMENT_PURPOSES, PAYMENT_TARGET_TYPE,
    authorize_expense_claim_attachment_purpose, authorize_expense_claim_attachment_read,
    authorize_expense_payment_attachment, authorize_expense_payment_attachment_purpose,
    expense_claim_attachment_eligible, expense_claim_can_edit, expense_payment_payers,
    expense_payment_treasury_candidate, expense_payment_treasury_gate, is_registered_claim_purpose,
    is_registered_payment_purpose, registered_claim_component_kind,
    registered_payment_component_kind, require_expense_claim_attachment_read_current,
    require_expense_payment_attachment_read_current,
};

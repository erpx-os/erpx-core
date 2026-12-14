//! Stable owner ports for the native PMS counter-Stripe refunds.
//!
//! Composition supplies the caller-owned PostgreSQL unit, binds the
//! `pms.approve` purchase guard's entitlement facts, posts the returned
//! declarative Finance effects, and binds the real Stripe provider/mail
//! ports for the settle path later. Until that binding exists the
//! provider/mail ports fail
//! closed with `PMS_REFUND_UNAVAILABLE`; approval itself calls neither.
//! `request_stripe_refund`/`recover_stripe_refund` are the action facade
//! over the counter-payment port (`public::stripe_payment`).
pub use crate::adapters::stripe_refund_postgres::{
    PgPmsStripeRefundPurchaseGuard, PgPmsStripeRefundRepository,
};
pub use crate::application::stripe_refund::{
    PmsAllocationGuestData, PmsAllocationGuestPlan, PmsAllocationReceipt, PmsAllocationTarget,
    PmsRefundAllocationEntry, PmsRefundAllocationFacts, PmsRefundAllocationGuest,
    PmsStripeRefundEffectsPoster, PmsStripeRefundMail, PmsStripeRefundProvider,
    PmsStripeRefundPurchaseGuard, PmsStripeRefundRepository, StripeRefundActionResult,
    StripeRefundApproveOutcome, UnavailableStripeRefundEffectsPoster, UnavailableStripeRefundMail,
    UnavailableStripeRefundProvider, approve_stripe_refund, plan_sync_allocations,
    recover_stripe_refund, request_stripe_refund,
};
pub use crate::domain::stripe_refund::{
    StripeRefundApproveFacts, StripeRefundApproveResult, StripeRefundPaymentRow,
    accounting_required, apply_counter_refund_liability, approval_required, exceeds_balance,
    independent_approval, online_accounting_approved, payment_not_found, pocket,
    provider_unavailable, receipt_missing, require_accounting, require_approval_permission,
    require_independent, require_receipt_entry, require_scope, same_person, scope_not_found,
    validate,
};

//! Native Billing `approve-target` command and `advanceBilling` loop.
//!
//! Owner-local only: no HTTP ingress is exposed here. Composition must
//! mount a route, supply the platform-admin actor and transaction, and
//! provide a real Stripe customer port; the default
//! [`UnavailableStripeCustomer`] fails closed when a mint is required.
pub use crate::adapters::target::{
    execute_approve_target, execute_approve_target_with_customer_port,
};
pub use crate::application::approve_target::{
    ApproveAccountSnapshot, ApproveFacts, ApproveTargetRepository, InvoiceInsert, NewPeriod,
    ScheduledChange, StripeCustomerPort, TargetPeriodRow, UnavailableStripeCustomer,
    advance_billing, approve_target_with_period,
    execute_approve_target as execute_approve_target_with,
};
pub use crate::domain::approve_target::{
    APPROVE_TARGET_ACTION, AdvanceEnrollment, AdvancePlan, ApproveTarget, TargetInvoiceLine,
    ValidatedApproveTarget, already_issued, billing_plan_missing, build_target_invoice_lines,
    consent_required, legacy_enrollment_active, month_already_invoiced, prorated_support,
    scheduled_change_details, scheduled_change_kind, stripe_customer_unavailable,
    target_month_required, target_period_incomplete, target_period_missing,
    target_rollout_not_ready, target_shadow_only,
};

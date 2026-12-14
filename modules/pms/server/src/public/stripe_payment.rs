//! Stable owner ports for native PMS counter-Stripe payments.
//!
//! Composition supplies the caller-owned PostgreSQL unit, the verified
//! Stripe transport, the verified succeeded-time lookup, the Finance
//! money capture and the purchase guard. This module mints no authority,
//! credential, provider result or Finance journal; the Unavailable*
//! ports fail closed until composition binds the real ones.
pub use crate::adapters::stripe_payment_create_http::{
    PmsStripePaymentCreateHttpBackend, PmsStripePaymentCreateHttpFuture,
    PmsStripePaymentCreateHttpTarget, PmsStripePaymentCreateRequest,
    pms_stripe_payment_create_router,
};
pub use crate::adapters::stripe_payment_postgres::{
    COUNTER_PAYMENT_COLUMNS, PgPmsCounterPaymentRepository,
};
pub use crate::adapters::stripe_payment_provider::{
    intent_facts, promptpay_cancel_idempotency_key, promptpay_create_form,
    promptpay_idempotency_key,
};
pub use crate::application::stripe_payment::{
    AllowCounterPurchaseGuard, CounterCreateResult,
    CounterDrainReport, CounterFinanceRow, CounterMoneyCapture, CounterPaymentProvider,
    CounterPaymentRepository, CounterPropertyFacts, CounterPurchaseGuard, CounterReconcileOutcome,
    CounterRefundProcessOutcome, CounterVerifiedTime, UnavailableCounterMoneyCapture,
    UnavailableCounterPaymentProvider, UnavailableCounterVerifiedTime, counter_refunds_for_finance,
    create_counter_payment, create_pms_stripe_payment, drain_counter_payments, ensure_counter_qr,
    process_counter_refund,
    reconcile_counter_payment, recover_counter_refund, request_counter_refund,
};
pub use crate::domain::stripe_payment::{
    COUNTER_TTL_MS, CounterCreateInput, CounterIntentFacts, CounterPaymentRow, CounterRefundFacts,
    apply_counter_receipt, canonical_input_json, digest_payload, legacy_input_json,
    finance_rows_visible, pocket_of, require_cashier, require_create_ready, require_failed_recovery,
    require_intent_matches, require_key_fresh, require_pos_ready, require_promptpay_qr,
    require_provider_refund_matches, require_qr_issuable, require_recoverable,
    require_refund_processable, require_refund_requestable, require_scope, validate_create,
};

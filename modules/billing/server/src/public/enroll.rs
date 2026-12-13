//! Native Billing `enroll` command: create the first Hosted enrollment.
//!
//! Owner-local only: composition must mount a route, supply the
//! Holding-owner actor and transaction, and provide real Stripe ports
//! (customer mint and legacy subscription history); the default
//! [`UnavailableStripeCustomer`] / [`UnavailableStripeLegacySubscriptions`]
//! fail closed when their step is required.
pub use crate::adapters::enroll_postgres::{
    PgBillingEnrollCommand, execute_enroll, execute_enroll_with_stripe_ports,
};
pub use crate::application::enroll::{
    BillingEnrollRepository, EnrollAccountSnapshot, LegacySubscriptionList,
    StripeLegacySubscriptionsPort, UnavailableStripeLegacySubscriptions, advance_billing,
    execute_enroll as execute_enroll_with,
};
pub use crate::domain::enroll::{
    ENROLL_ACTION, Enroll, ValidatedEnroll, already_enrolled, judge_legacy_subscriptions,
    legacy_active, legacy_review_required, plan_required, stripe_subscriptions_unavailable,
};
pub use crate::application::approve_target::{
    StripeCustomerPort, UnavailableStripeCustomer,
};

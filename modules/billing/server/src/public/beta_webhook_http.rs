//! The Billing owner's supported beta Stripe webhook HTTP ingress interface.
pub use crate::adapters::beta_webhook_http::{
    BetaApplyFacts, BetaLegacyApplyBackend, BetaStripeEvent, BetaSubscription,
    BetaSubscriptionRetriever, BetaWebhookBackend, BetaWebhookFuture, BetaWebhookHttpState,
    BetaWebhookTarget, apply_legacy_stripe_event, beta_webhook_router, parse_beta_stripe_event,
    verify_beta_stripe_signature,
};

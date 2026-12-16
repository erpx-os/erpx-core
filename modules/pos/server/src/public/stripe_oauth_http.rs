//! Owner-local HTTP ingress for the POS Stripe Connect OAuth pair
//! (`POST .../pos/connection/oauth`, `GET .../pos/connect/callback`).
pub use crate::adapters::stripe_oauth_http::{
    CONNECTION_OAUTH_PATH, CONNECT_CALLBACK_PATH, PosStripeOAuthBeginReceipt,
    PosStripeOAuthBeginRequest, PosStripeOAuthFinishRequest, PosStripeOAuthHttpBackend,
    PosStripeOAuthHttpFuture, PosStripeOAuthHttpState, PosStripeOAuthHttpTarget,
    pos_stripe_oauth_router,
};

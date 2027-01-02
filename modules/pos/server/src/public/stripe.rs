//! POS-owned verified Stripe facts and authenticated webhook evidence.
pub use crate::adapters::stripe::CurrentStripeDispatchSource;
pub use crate::adapters::stripe::PgStripeWorkRepository;
pub use crate::adapters::stripe::StoreResult;
pub use crate::adapters::stripe::{OAuthConnectionBind, PosOAuthState, StripeOAuthExchange};
pub use crate::adapters::stripe_webhook::{
    StripeWebhookSecret, verify_stripe_webhook, verify_stripe_webhook_with_limit,
};
pub use crate::application::stripe::{
    LeasedStripeWork, StripeFuture, StripeHttpMethod, StripeJobActor, StripeProviderPort,
    StripeProviderRequest, StripeWork, StripeWorkAuthority, StripeWorkPayload,
};
pub use crate::application::stripe::{StripeWorkOutcome, perform_stripe_work};
pub use crate::domain::stripe::{
    StripeAccountProfile, StripeMode, StripePaymentEvidence, StripePaymentSnapshot,
    StripeRefundEvidence, VerifiedStripeEvent, stripe_hosted_url, verify_checkout,
    verify_checkout_charge, verify_refund,
};
pub use crate::domain::stripe::{StripeConnectionSnapshot, StripeRealm};

pub use crate::domain::stripe::{StripePaidPaymentFacts, StripeRefundPaymentFacts};
pub use crate::domain::stripe::{
    ConnectCallback, MAX_OAUTH_CODE_LEN, OAUTH_AUTHORIZE_BASE, OAUTH_STATE_TTL_MS,
    oauth_authorize_url, oauth_connection_state, parse_connect_callback, parse_oauth_begin_input,
    valid_oauth_authorize_url, valid_oauth_state,
};

pub use crate::adapters::stripe_http::{PosStripeWebhookBackend,PosStripeWebhookTarget,pos_stripe_webhook_router};
pub use crate::adapters::stripe_host_webhook::{
    ExactHoldingHostResolver, HoldingHostResolution, HoldingHostResolver, HostStripeWebhookBackend,
    HostStripeWebhookTarget, HostVerifyError, HostWebhookSecrets, StripeAccountRoute,
    StripeAccountRoutePort, HOST_WEBHOOK_PATH, MAX_HOST_WEBHOOK_BODY, pos_stripe_host_webhook_router,
};

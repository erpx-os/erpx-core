//! Native Stripe provider protocol and sandbox-only outbound adapter.
pub use crate::adapters::stripe::StripeApiClient;
pub use crate::application::stripe::{
    StripeFuture, StripeHttpMethod, StripeProviderPort, StripeProviderRequest,
};

//! Native beta draft ingress (`POST beta/drafts*` saves and publish).
//! Composition mounts [`beta_drafts_router`] with the existing social
//! backend targets; the routes reuse the `/feed/drafts*` owner commands
//! behind the retained TS beta transport and schema validation.
pub const CONTRACT_VERSION: &str = "collaboration.beta.drafts.http.v1";

pub use crate::adapters::beta_drafts_http::{BetaDraftsTarget, beta_drafts_router};

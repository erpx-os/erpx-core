//! Native HTTP ingress for `POST posts/{post_id}/ai-drafts`.
//! Composition mounts [`post_ai_drafts_router`] with targets built by
//! [`PostAiDraftsTarget::with_ai_port`] once it binds the agent
//! [`BetaAiDraftPort`]; unbound, the route fails closed 503
//! `SOCIAL_AI_DRAFT_PORT_UNAVAILABLE` ([`unbound_port_error`]).
pub const CONTRACT_VERSION: &str = "collaboration.native_r3_post_ai_drafts.v1";

pub use crate::adapters::native_r3_post_ai_drafts::{
    PostAiDraftsState, PostAiDraftsTarget, post_ai_drafts_router, unbound_port_error,
};
pub use crate::adapters::beta_pg::BetaAiDraftPort;
pub use crate::domain::native_r3_post_ai_drafts::{
    PostAiDraftCommand, kind_wire, parse_command, port_unavailable, status_for_code,
};

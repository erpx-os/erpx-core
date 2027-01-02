#![forbid(unsafe_code)]
//! Agent owner: catalogue/version approval, pool membership, assignments,
//! private-session hold/expire, AI provider settings and per-Company quota.
//!
//! Domain decisions are pure; adapters own SQL and the caller owns the
//! transaction. The platform-owned Agent evidence audit read is not part of
//! this crate and remains in platform_administration.
mod agents_read;
mod assistant_ask;
mod assistant_view;
mod gateway;
mod governance;
mod guided_intake;
mod native_assistant_sources;
mod native_lane_30;
mod native_r3_assistant_get;
mod owner_write;
mod providers;
mod quota;
mod social_ai_draft;
mod supplementary_menu;
mod transport;
mod workspace;
pub mod public;

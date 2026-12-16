//! Native POS owner-projection fragments consumed by the cross-owner
//! TypeScript adapters. The frozen statement lives in the Rust-owned JSON
//! contract; TypeScript reads the same contract through its adapter and
//! carries no statement token for this fragment. The hotel addon
//! settlement fragments were retired in retire.pos.next-read-family-10.
pub use crate::adapters::owner_projection_fragments::{
    OWNER_PROJECTION_FRAGMENTS_JSON, platform_pos_settings,
};

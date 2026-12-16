//! Public owner exports for the R3 generic attachment links-by-set native read.
//!
//! The lead mounts `router` in composition and adds the gateway entry; no
//! TypeScript route, re-export or shared config is changed by this module.
pub use crate::adapters::attachment_link_set_postgres::{
    LinkSetPostgres, SET_TARGET_SQL, parse_links,
};
pub use crate::adapters::attachment_link_set_use_cases::{
    LinkSetPorts, LinkSetTargetFacts, list_link_set, may_read_link_set, validate_link_rows,
};
pub use crate::adapters::native_r3_link_set::{
    GenericLinkSetRead, GenericLinkSetTarget, LINKS_BY_SET_SQL, LinkSetExecutor, LinkSetFuture,
    LinkSetRead, LinkSetRequest, LinkSetResponse, LinkSetTarget, LinkSetWork, MAX_LINKS,
    MAX_RESPONSE_BYTES, PgLinkSetRead, handle, router, valid_set_id, valid_slug,
};

/// Exact mount line for the owner crate:
/// `pub mod native_r3_link_set;`
pub use crate::adapters::native_r3_link_set::LinkRow;

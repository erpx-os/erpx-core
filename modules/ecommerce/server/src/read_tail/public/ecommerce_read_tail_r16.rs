//! Native-owned Ecommerce read-tail r16 statement contract consumed by the
//! listing-evidence attachment reads and the listing version guard. The
//! caller supplies only a closed kind and positional binds; no SQL or
//! relation name crosses this boundary, and no TypeScript SQL duplicate
//! remains.
pub use crate::read_tail::adapters::ecommerce_read_tail_r16::{
    ECOMMERCE_READ_TAIL_R16_SOURCES_JSON, GD_LISTING_VERSION, RD_LISTING_CHANNEL_ROW,
    RD_LISTING_IMAGE, RD_LISTING_WITNESS, ecommerce_read_tail_r16_sources, is_guard, is_read, plan,
};

//! Native-owned Ecommerce read-tail r32 statement contract consumed by the
//! attachment-owner version step. The caller supplies only a closed target
//! discriminator; no SQL or relation name crosses this boundary, and no
//! TypeScript SQL duplicate remains.
pub use crate::read_tail::adapters::ecommerce_read_tail_r32::{
    ECOMMERCE_READ_TAIL_R32_SOURCES_JSON, attachment_version_step,
};

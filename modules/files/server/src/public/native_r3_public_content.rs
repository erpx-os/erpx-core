//! Public owner exports for the native public publication content read.
//!
//! The lead mounts `public_content_router_per_target` in composition
//! (patch 004) and adds the gateway entries (patch 003); no TypeScript
//! route or shared config is changed by this module.
pub use crate::adapters::native_r3_public_content::{
    APPROVED_SQL, ApprovedDerivative, CONTENT_LOCK_SQL, ContentFuture, IMAGE_SQL,
    PgPublicationContentRead, PublicContent, PublicContentEntry, PublicContentTarget,
    PublicationContentRead, PublicationStores,
    content_from, public_content_router_per_target, public_content_router_with_readers,
};

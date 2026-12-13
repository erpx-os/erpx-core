//! Public owner exports for the R3 native profile-media byte read.
//!
//! The lead mounts `router` in composition and adds the gateway entry; no
//! TypeScript route, re-export or shared config is changed by this module.
pub use crate::adapters::native_r3_profile_media::{
    handle, router, router_per_target, removal_request_hash, upload_request_hash, AVATAR_SQL,
    ACTIVE_MEMBER_SQL, COVER_SQL, MediaBytes, MediaKind, MediaRow, ProfileMediaAuthority,
    ProfileMediaContext, ProfileMediaFileStore, ProfileMediaRowStore, ProfileMediaTarget,
    ProfileMediaWriteActor, PgProfileMediaRowStore,
};
pub use crate::adapters::native_r3_profile_media_stores::{
    HeaderProfileMediaAuthority, MinioProfileMediaConfig, MinioProfileMediaFileStore,
};

// Exact owner mount line: `pub mod native_r3_profile_media;`

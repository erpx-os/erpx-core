//! Public owner exports for the R3 native profile-media writes.
//!
//! The lead mounts `profile_media_writes_router_per_target` in composition
//! (patch 002) and adds the gateway entries (patch 001); no TypeScript
//! route or shared config is changed by this module.
pub use crate::adapters::native_r3_profile_media_writes::{
    ImageFuture, NativeProfileMediaImagePorts, ProfileMediaImagePorts, ProfileMediaStores,
    ProfileMediaTargetEntry, RemovalMeta, UploadCall, UploadMeta,
    handle_removal, handle_upload, profile_media_writes_router_per_target,
    profile_media_writes_router_with_ports, removal_after_ready, removal_metadata,
    upload_after_ready, upload_metadata,
};

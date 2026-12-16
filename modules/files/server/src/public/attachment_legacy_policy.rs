//! Public legacy compatibility policy for attachment uploads (Stage 1).
//! Pure mapping and context decisions only; no authority is granted here.
pub use crate::domain::attachment_legacy_policy::{
    LegacyAttachmentPolicy, LegacyCompletion, is_brand_publication, is_generic_upload_starter,
    legacy_attachment_policy, legacy_context_matches,
};

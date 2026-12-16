//! Native Files attachment feature verdicts: process-env-at-call-time
//! booleans mirroring retained `attachmentsV2Enabled`,
//! `attachmentsV2ReadOnly`, `attachmentsV2Readable`,
//! `attachmentUploadsFrozen` and the `requireAttachmentsV2{,Read}`
//! throws, plus the retained intake/binding/publication upload-freeze
//! throws (`ATTACHMENT_UPLOAD_FREEZE` 503) and the retained attachment
//! size/window constants.
pub use crate::adapters::attachment_features::{
    ATTACHMENT_DRAFT_MS, ATTACHMENT_MAX_BYTES, ATTACHMENT_RESERVATION_MS,
    attachment_uploads_frozen, attachments_v2_enabled, attachments_v2_read_only,
    attachments_v2_readable, require_attachment_uploads_not_frozen_binding,
    require_attachment_uploads_not_frozen_intake,
    require_attachment_uploads_not_frozen_publication, require_attachments_v2,
    require_attachments_v2_read,
};

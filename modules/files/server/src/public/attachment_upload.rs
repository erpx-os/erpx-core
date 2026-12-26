//! Public generic bare-upload decisions and composition ports (Stage 1).
//! Pure decisions live in `application::attachment_upload`; the
//! owning-record authority, conditional quarantine writer and scan-now
//! drain behind these ports are composition duties. Nothing here grants
//! authority by itself, and deferred owners stay on the retained TS
//! handler until their slices land.
pub use crate::adapters::generic_attachment_upload::{
    CompleteGenericUploadOutcome, GenericUploadHttpBackend, GenericUploadHttpContext,
    GenericUploadHttpContextFacts, complete_generic_upload_in_unit,
};
pub use crate::adapters::upload_peel_off::{
    UploadPeelOff, classify_upload_peel_off, field_files_native_required,
};
pub use crate::application::attachment_bare_upload::{
    BARE_UPLOAD_MEDIA_TYPES, BARE_UPLOAD_OWNER_TYPES, BareUploadPlan, plan_bare_upload_create,
};
pub use crate::application::attachment_upload::{
    GenericUploadActor, GenericUploadAuthority, GenericUploadEnvironment, GenericUploadFuture,
    GenericUploadPlan, GenericUploadPutOutcome, GenericUploadQuarantineWriter,
    GenericUploadReservation, GenericUploadScanner, GenericUploadTarget, compatibility_stage_reply,
    generic_upload_reply, plan_generic_upload, require_replay_checksum, require_scanned_available,
    require_stage1_plan, require_upload_intake, storage_full, upload_preflight,
};

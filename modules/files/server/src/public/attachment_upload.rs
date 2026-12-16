//! Public generic bare-upload decisions and composition ports (Stage 1).
//! Pure decisions live in `application::attachment_upload`; the
//! owning-record authority, conditional quarantine writer and scan-now
//! drain behind these ports are composition duties. Nothing here grants
//! authority by itself, and deferred owners stay on the retained TS
//! handler until their slices land.
pub use crate::adapters::generic_attachment_upload::{
    CompleteGenericUploadOutcome, complete_direct_upload_in_unit, complete_generic_upload_in_unit,
};
pub use crate::application::attachment_upload::{
    GenericUploadActor, GenericUploadAuthority, GenericUploadEnvironment, GenericUploadFuture,
    GenericUploadPlan, GenericUploadPutOutcome, GenericUploadQuarantineWriter,
    GenericUploadReservation, GenericUploadScanner, GenericUploadTarget, compatibility_stage_reply,
    generic_upload_reply, plan_direct_upload, plan_generic_upload, require_replay_checksum,
    require_scanned_available, require_stage1_plan, require_upload_intake, storage_full,
    upload_preflight,
};

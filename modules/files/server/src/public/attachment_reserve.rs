//! Public Files attachment reserve-file contract.
//!
//! The composition root binds the owning-record read/write authority,
//! intake readiness and the Leave lock (the same
//! `AttachmentCreateSetAuthority` binding the create-set adapter uses),
//! runs `reserve_attachment_file` on its serializable unit through
//! `PostgresAttachmentReserve`, and mounts the result behind the transport
//! `reserve_file` seam.
pub use crate::adapters::attachment_reserve_postgres::{
    PostgresAttachmentReserve, StoragePolicySnapshot,
};
pub use crate::adapters::attachment_reserve_use_cases::{
    AttachmentReserveEnvironment, AttachmentReservePorts, InsertDraftLinkFacts,
    InsertReservedEventFacts, InsertUploadIntentFacts, reserve_attachment_file,
};
pub use crate::domain::attachment_reserve::{
    RecordedReservationRow, ReserveFileInput, ReserveFileResult, ReserveTargetSetRow,
    assert_reserve_metadata, matches_recorded, reserve_link_id, reserved_event_json,
};

//! Public Files attachment-set create contract.
//!
//! The composition root binds the owning-record read/write authority, the
//! Leave lock and intake readiness, runs `create_attachment_set` on its
//! serializable unit through `PostgresAttachmentCreateSet`, and mounts the
//! result behind the transport `create_set` seam.
pub use crate::adapters::attachment_create_set_authority::{
    AttachmentIntakeReadinessPort, LeaveAttachmentLockPort, PgAttachmentCreateSetAuthority,
    PgLeaveAttachmentLock, ProbeIntakeReadiness, SQL_LEAVE_ROW_LOCK, UnavailableIntakeReadiness,
};
#[cfg(feature = "preview-provider")]
pub use crate::adapters::attachment_create_set_authority::ProviderIntakeReadiness;
pub use crate::adapters::attachment_create_set_postgres::{
    AttachmentCreateSetAuthority, PostgresAttachmentCreateSet,
};
pub use crate::adapters::attachment_features::create_set_environment;
pub use crate::adapters::attachment_create_set_use_cases::{
    AttachmentCreateSetEnvironment, AttachmentSetCreatePorts,
    CreateSetCall, DraftSetFacts, InsertSetFacts, create_attachment_set,
};
pub use crate::domain::attachment_create_set::{
    AttachmentIntakeReadiness, AttachmentLinkRow, AttachmentSetRow, CreateAttachmentSetInput,
    stable_id,
};
pub use crate::domain::attachment_policy::{
    ATTACHMENT_POLICY_REGISTRY, AttachmentPolicy, AttachmentRetentionSnapshot, attachment_policy,
    attachment_retention_snapshot,
};

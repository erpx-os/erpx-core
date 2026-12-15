//! Public Files attachment link reuse contract.
//!
//! The composition root binds the owning-record read/write authority and
//! the Leave lock, runs `link_existing_attachment` on its serializable unit
//! through `PostgresAttachmentLink`, and mounts the result behind the
//! transport `link_existing` seam.
pub use crate::adapters::attachment_link_postgres::{
    AttachmentLinkAuthority, PostgresAttachmentLink,
};
pub use crate::adapters::attachment_features::link_environment;
pub use crate::adapters::attachment_link_use_cases::{
    AttachmentLinkEnvironment, AttachmentLinkPorts, InsertLinkFacts, link_existing_attachment,
};
pub use crate::domain::attachment_link::{
    LinkExistingInput, LinkExistingResult, LinkTargetSetRow, PriorLinkRow, SourceLinkRow,
    assert_attachment_media, classification_rank,
};

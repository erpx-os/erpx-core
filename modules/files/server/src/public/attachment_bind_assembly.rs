//! Files-side bind-path assembly over the attachment dispatcher.
//!
//! Composition implements [`AttachmentBindPorts`] (owner version
//! guards / version steps / prepare staging on its Holding unit)
//! alongside [`AttachmentDispatcherPorts`], then calls
//! [`authorize_attachment_bind`] where the retained bind command
//! authorized + prepared. The returned plan carries the scope,
//! staged guards, version step, and manifest for composition's
//! prepare/bind execution — including the retained brand
//! publication-source special path (`brand_source` skips the
//! record version step) and the finance direct-bind path
//! (`finance_version_target` skips generic guard staging).

pub use crate::adapters::attachment_bind_assembly::{
    AttachmentBindPorts, NoAttachmentBindPorts, authorize_attachment_bind,
};
pub use crate::application::attachment_bind_assembly::{
    AttachmentBindInput, AttachmentBindPlan, BindGuardStatement, BindManifestItem,
    BindPreparePlan, BindPrepareQuery, StageGuard, is_brand_publication_target,
    is_finance_version_target,
};

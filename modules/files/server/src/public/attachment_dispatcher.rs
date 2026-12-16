//! Single attachment-authorization dispatcher assembly.
//!
//! Composition implements [`AttachmentDispatcherPorts`] once
//! (each accessor delegating to the owning crate's registered
//! descriptor/facts read on the caller's Holding connection) and
//! calls [`authorize_attachment_target`] at the one dispatch site.
//! Post-scope purchase witnesses stay composition duties after a
//! scope returns (see the application module docs).

pub use crate::application::attachment_dispatcher::{
    AttachmentDispatchActor, AttachmentDispatcherPorts, DispatchedAttachmentScope,
    authorize_attachment_target,
};

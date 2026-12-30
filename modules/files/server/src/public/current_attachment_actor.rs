//! Files-owned current-actor assembly for attachment
//! authorization (retained `currentAttachmentActor`), including
//! the synthetic external-customer exception.
//!
//! Pure projection lives in `domain::current_attachment_actor`;
//! the current-assignment row read is the application port below,
//! supplied by composition bound to the caller's connection. The
//! synthetic exception (`external_customer` +
//! `customer_access_binding` + `customer-portal:{target_id}`)
//! returns the actor unchanged without any assignment read, so
//! the downstream portal-collaboration branch can re-verify the
//! same predicate. Every other actor is rebuilt from the current
//! row (catalogue ∩ row ∩ request permissions; module
//! intersection) or refused with the retained 404.

pub use crate::adapters::current_attachment_actor::{
    BoundCurrentAssignment, CurrentAssignmentFactsPort,
};
pub use crate::application::current_attachment_actor::{
    AttachmentActorFuture, CurrentActor, CurrentAssignmentReadPort, current_attachment_actor,
};
pub use crate::domain::current_attachment_actor::{
    AttachmentActorView, CurrentAssignmentFacts, current_modules, effective_attachment_actor,
    effective_permissions, is_synthetic_customer_actor,
};

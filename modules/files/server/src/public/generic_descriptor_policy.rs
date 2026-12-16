//! Files-owned generic attachment descriptor fallback and port.
//!
//! Pure decisions live in `domain::generic_descriptor_policy`; the
//! owner fact read is the application port below, supplied by
//! composition on the caller's connection. Nothing here grants
//! authority by itself: the port implementation must bind
//! `(target_id, company_id)` per owner, retain every owner
//! source/purchase witness, the caller must still validate the
//! registered Files policy entry, and this fallback must be reached
//! only after the specialized TypeScript branches decline.
//! `authorize_generic_descriptor_attachment_target` returns
//! `Ok(None)` outside the residual set so composition can fall
//! through, exactly as in TypeScript.
pub use crate::application::generic_descriptor_policy::{
    GenericDescriptorFactsPort, authorize_generic_descriptor_attachment_target,
};
pub use crate::domain::generic_descriptor_policy::{
    GenericDescriptorActor, GenericDescriptorFacts, GenericDescriptorScope,
    GenericDescriptorTargetKind, generic_descriptor_precheck,
    generic_descriptor_required_permission, generic_descriptor_scope,
    target_kind as generic_descriptor_target_kind,
};
pub use crate::domain::quality_hold_policy::Operation as GenericDescriptorOperation;

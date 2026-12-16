//! Files-owned Quality-hold attachment policy and composition port.
//!
//! Pure decisions live in `domain::quality_hold_policy`; the owner
//! fact read is the application port below, supplied by composition
//! on the caller's connection. Nothing here grants authority by
//! itself: the port implementation must bind `(target_id,
//! company_id)` and retain the Quality visibility witness, the
//! caller must still validate the registered Files policy entry, and
//! the Quality purchase witness remains composition's
//! responsibility. `authorize_quality_hold_attachment_target`
//! returns `Ok(None)` outside `quality_hold` /
//! `inventory_quality_hold` so composition can fall through to the
//! next branch, exactly as in TypeScript.
pub use crate::application::quality_hold_policy::{
    QualityHoldFactsPort, authorize_quality_hold_attachment_target,
};
pub use crate::domain::quality_hold_policy::Operation as QualityHoldOperation;
pub use crate::domain::quality_hold_policy::{
    QualityHoldActor, QualityHoldFacts, QualityHoldScope, QualityHoldTargetKind,
    quality_hold_required_permission, quality_hold_scope, target_kind,
};

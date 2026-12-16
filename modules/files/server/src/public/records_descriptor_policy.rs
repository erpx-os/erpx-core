//! Files-owned records-group attachment descriptor policy and
//! composition port (`maintenance_work`, `field_service_visit`,
//! `production_run`, `planning_scenario`).
//!
//! Pure decisions live in `domain::records_descriptor_policy`; the
//! owner fact reads are the application port below, supplied by
//! composition on the caller's connection. Nothing here grants
//! authority by itself: the port implementation must bind
//! `(target_id, company_id)` per kind and retain the owner
//! freshness witness, the caller must still validate the
//! registered Files policy entry, and owner source/purchase hooks
//! remain composition's responsibility.
//! `authorize_records_descriptor_attachment_target` returns
//! `Ok(None)` outside the four kinds so composition can fall
//! through to the next branch, exactly as in TypeScript, and
//! refuses `field_service_visit` with the retained
//! `503 FIELD_FILES_NATIVE_REQUIRED` adapter guard.

pub use crate::application::records_descriptor_policy::{
    RecordsDescriptorFactsPort, authorize_records_descriptor_attachment_target,
};
pub use crate::domain::quality_hold_policy::Operation as RecordsDescriptorOperation;
pub use crate::domain::records_descriptor_policy::{
    RecordsActor, RecordsDescriptorFacts, RecordsDescriptorScope, RecordsTargetKind,
    field_files_native_required, records_descriptor_required_permission, records_descriptor_scope,
    target_kind as records_target_kind,
};

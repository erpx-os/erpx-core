//! Composition port for records-group attachment authorization
//! (`maintenance_work`, `field_service_visit`, `production_run`,
//! `planning_scenario`).
//!
//! Files owns the permission/operation/scope decision in
//! `crate::domain::records_descriptor_policy`; each owner owns its
//! descriptor read. The port is called on the caller's already-open
//! connection inside its Holding unit — it opens no pool, commits
//! nothing, and returns no SQL. Composition (platform/composition)
//! supplies the implementation, delegating to the registered owner
//! descriptor reads (maintenance lane-36 descriptor, manufacturing
//! attachment-order descriptor, planning scenario descriptor) so
//! no owner statement is duplicated here; this module never
//! depends on composition types.
//!
//! `field_service_visit` deviation: the production adapter throws
//! `503 FIELD_FILES_NATIVE_REQUIRED` before the dispatcher runs.
//! This port encodes that guard at family entry — before any
//! facts read — so composition binds the same refusal. For exact
//! retained ordering composition should also place the kind check
//! ahead of current-assignment revalidation (the adapter throws
//! before `currentAttachmentActor`); inside the files dispatcher
//! chain position this port is invoked after that revalidation,
//! which is the documented residual ordering nuance.
use crate::domain::quality_hold_policy::Operation;
use crate::domain::records_descriptor_policy::{
    RecordsActor, RecordsDescriptorFacts, RecordsDescriptorScope, RecordsTargetKind,
    field_files_native_required, records_descriptor_scope, target_kind,
};
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Records-group descriptor fact read (TypeScript `readDescriptor`
/// for the four kinds). The implementation binds `(target_id,
/// company_id)` (and the kind, via its own dispatch) and returns
/// `None` when the row is not found in that Company; a returned
/// row is data, not a grant.
pub type RecordsDescriptorFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait RecordsDescriptorFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_records_descriptor<'a>(
        &'a mut self,
        kind: RecordsTargetKind,
        target_id: &'a str,
        company_id: &'a str,
    ) -> RecordsDescriptorFactsReadFuture<'a, Option<RecordsDescriptorFacts>, E>;
}

/// Authorize one records-group attachment target, mirroring the
/// descriptor fallback branch of the TypeScript
/// `authorizeAttachmentTarget` plus the adapter's
/// `field_service_visit` native-required guard. Returns `Ok(None)`
/// for any target type outside the four kinds so the caller can
/// fall through to the next branch. Owner read errors propagate
/// unchanged and domain denials keep their exact codes/messages.
/// Owner source/purchase hooks stay composition's responsibility.
pub async fn authorize_records_descriptor_attachment_target<E, F>(
    facts: &mut F,
    actor: &RecordsActor,
    target_type: &str,
    operation: Operation,
    target_id: &str,
) -> Result<Option<RecordsDescriptorScope>, E>
where
    E: From<BusinessError>,
    F: RecordsDescriptorFactsReadPort<E>,

{
    let Some(kind) = target_kind(target_type) else {
        return Ok(None);
    };
    if kind.native_required() {
        return Err(field_files_native_required().into());
    }
    let row = facts
        .read_records_descriptor(kind, target_id, &actor.company_id)
        .await?;
    Ok(Some(records_descriptor_scope(
        actor,
        kind,
        operation,
        row.as_ref(),
    )?))
}

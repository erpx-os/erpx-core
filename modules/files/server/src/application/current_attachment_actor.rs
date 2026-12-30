//! Composition port for current-actor assembly.
//!
//! Files owns the projection decision in
//! `crate::domain::current_attachment_actor`; Identity owns the
//! current-assignment row. The port is bound to the caller's
//! already-open connection inside its Holding unit by the
//! public compatibility boundary — it opens no pool and
//! commits nothing. Composition (platform/composition)
//! supplies the implementation over the registered identity read
//! (`readCurrentAssignment` binds assignment/company/user/role/
//! now/branch/department and returns the permission/module JSON),
//! parsing the JSON fields into `CurrentAssignmentFacts`; this
//! module never depends on composition types.
//!
//! The synthetic `customer_access_binding` exception is checked
//! before the port is called, exactly as retained: verified
//! external-customer actors never reach the assignment read.
use crate::domain::current_attachment_actor::{
    AttachmentActorView, CurrentAssignmentFacts, effective_attachment_actor,
    is_synthetic_customer_actor,
};
use erpx_platform_shared_server::public::BusinessError;
use std::{future::Future, pin::Pin};

pub type AttachmentActorFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Current-assignment fact read (TypeScript `readCurrentAssignment`),
/// bound to the caller's transaction by the public compatibility
/// boundary (`BoundCurrentAssignment`). The implementation binds
/// `(assignment_id, company_id, user_id, role, now, now,
/// branch_id, department_id)` in retained order and returns
/// `None` when no current assignment matches.
pub trait CurrentAssignmentReadPort: Send {
    fn read_current_assignment<'a>(
        &'a mut self,
        actor: &'a AttachmentActorView,
        now: i64,
    ) -> AttachmentActorFuture<'a, Option<CurrentAssignmentFacts>>;
}

pub struct CurrentActor<'a> {
    pub target_type: &'a str,
    pub target_id: &'a str,
    pub now: i64,
    pub catalogue: &'a [&'a str],
    pub role_modules: &'a [String],
}

/// Assemble the effective attachment actor, mirroring retained
/// `currentAttachmentActor`: the synthetic external-customer
/// exception short-circuits before the assignment read; otherwise
/// the current row is fetched and intersected through the pure
/// domain projection. `catalogue` is the live permission-catalogue
/// id list and `role_modules` the composition-resolved
/// `modulesForRole(role, assigned)` output for non-`custom_` roles
/// (both identity-catalogueowned; see domain docs).
pub async fn current_attachment_actor<F>(
    facts: &mut F,
    actor: &AttachmentActorView,
    call: CurrentActor<'_>,
) -> Result<AttachmentActorView, BusinessError>
where
    F: CurrentAssignmentReadPort,
{
    let CurrentActor {
        target_type,
        target_id,
        now,
        catalogue,
        role_modules,
    } = call;
    if is_synthetic_customer_actor(actor, target_type, target_id) {
        return Ok(actor.clone());
    }
    let current = facts.read_current_assignment(actor, now).await?;
    effective_attachment_actor(
        actor,
        target_type,
        target_id,
        current.as_ref(),
        catalogue,
        role_modules,
    )
}

//! Composition port for current-actor assembly.
//!
//! Files owns the projection decision in
//! `crate::domain::current_attachment_actor`; Identity owns the
//! current-assignment row. The port is called on the caller's
//! already-open connection inside its Holding unit — it opens no
//! pool and commits nothing. Composition (platform/composition)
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
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::PgConnection;

/// Current-assignment fact read (TypeScript `readCurrentAssignment`).
/// The implementation binds `(assignment_id, company_id, user_id,
/// role, now, branch_id, department_id)` in retained order and
/// returns `None` when no current assignment matches.
pub trait CurrentAssignmentFactsPort: Sync {
    fn read_current_assignment<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentActorView,
        now: i64,
    ) -> PgWorkFuture<'a, Option<CurrentAssignmentFacts>, BusinessError>;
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
    c: &mut PgConnection,
    facts: &F,
    actor: &AttachmentActorView,
    call: CurrentActor<'_>,
) -> Result<AttachmentActorView, PgTransactionError<BusinessError>>
where
    F: CurrentAssignmentFactsPort,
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
    let current = facts.read_current_assignment(c, actor, now).await?;
    effective_attachment_actor(
        actor,
        target_type,
        target_id,
        current.as_ref(),
        catalogue,
        role_modules,
    )
    .map_err(PgTransactionError::from)
}

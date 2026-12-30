//! Composition port for leave-request attachment authorization.
//!
//! Files owns the routing, the purpose-to-operation remap and the
//! scope projection in `crate::domain::leave_request_policy`; the
//! People owner owns the whole access decision. The TypeScript seam
//! is the thick optional owner fn `leaveAccess(actor, input)`:
//! purpose validation (`medical_certificate` /
//! `leave_supporting_photo`), the company-scoped target read
//! (plan `RD_LEAVE_EVIDENCE_TARGET`,
//! `people_payroll_rd_leave_evidence_target`), and the
//! requester/editable plus reader/approver decisions all stay
//! owner-side. The port below mirrors that fn's exact inputs
//! (actor facts + leave id + purpose + remapped operation) and its
//! output (the proven scope facts); the returned `editable` is the
//! owner's, never operation-derived. The port is called on the
//! caller's already-open connection inside its transaction — it
//! opens no pool, commits nothing, and returns no SQL; this module
//! never depends on composition types.
use crate::domain::leave_request_policy::{
    LeaveAccessOperation, LeaveRequestActor, LeaveRequestFacts, LeaveRequestScope, Operation,
    leave_request_scope, target_kind,
};
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Owner query for the leave-evidence access read, mirroring the
/// TypeScript `leaveAccess(actor, input)` inputs the Files branch
/// supplies: the leave id, the actor's company and user, the
/// registered purpose verbatim, and the operation **after** the
/// branch remap (`publish`→`read`, removals→`write`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveRequestQuery {
    pub leave_request_id: String,
    pub company_id: String,
    pub user_id: String,
    pub purpose_key: String,
    pub operation: LeaveAccessOperation,
}

/// Build the access query for one call. Pure: the operation remap
/// is applied here, exactly as in TypeScript; the purpose passes
/// through verbatim (owner validates it).
pub fn leave_request_query(
    actor: &LeaveRequestActor,
    target_id: &str,
    purpose_key: &str,
    operation: Operation,
) -> LeaveRequestQuery {
    LeaveRequestQuery {
        leave_request_id: target_id.to_owned(),
        company_id: actor.company_id.clone(),
        user_id: actor.user_id.clone(),
        purpose_key: purpose_key.to_owned(),
        operation: LeaveAccessOperation::from_operation(operation),
    }
}

/// Leave evidence access read (TypeScript `leaveAccess`). The
/// implementation delegates to the people-payroll Rust facade
/// (`authorize_leave_attachment_access_pg` in
/// `erpx_people_payroll_server::public::leave_attachment_read`,
/// target via plan `RD_LEAVE_EVIDENCE_TARGET`, approval facts via
/// the composition-supplied approval port) on the caller's
/// connection and returns the proven scope facts, or the owner's
/// exact denial unchanged (`422 LEAVE_EVIDENCE_PURPOSE`, `404`
/// not-found, the `403` requester/forbidden/approver refusals).
/// There is no missing-row/`None` outcome: the owner fn throws
/// instead of returning null, and the port mirrors that. When the
/// facade is unavailable the implementation returns
/// `leave_request_adapter_unavailable()` — the exact TS `503`
/// refusal — since that unbound behavior stays composition-side.
pub type LeaveRequestFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait LeaveRequestFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_leave_access<'a>(
        &'a mut self,
        query: &'a LeaveRequestQuery,
    ) -> LeaveRequestFactsReadFuture<'a, LeaveRequestFacts, E>;
}

/// Authorize one leave-request attachment target, mirroring the
/// `leave_request` branch of the TypeScript
/// `authorizeAttachmentTarget`. Returns `Ok(None)` for any target
/// type outside `leave_request` so the caller can fall through to
/// the next branch. Otherwise the owner access read runs first
/// (with the remapped operation in the query) and its denials
/// propagate unchanged; on allow the proven facts project onto the
/// Files scope.
#[allow(clippy::too_many_arguments)]
pub async fn authorize_leave_request_attachment_target<E, F>(
    facts: &mut F,
    actor: &LeaveRequestActor,
    target_type: &str,
    purpose_key: &str,
    operation: Operation,
    target_id: &str,
) -> Result<Option<LeaveRequestScope>, E>
where
    E: From<BusinessError>,
    F: LeaveRequestFactsReadPort<E>,

{
    if target_kind(target_type).is_none() {
        return Ok(None);
    }
    let query = leave_request_query(actor, target_id, purpose_key, operation);
    let row = facts.read_leave_access(&query).await?;
    Ok(Some(leave_request_scope(&row)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> LeaveRequestActor {
        LeaveRequestActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
        }
    }

    #[test]
    fn query_mirrors_actor_purpose_and_remapped_operation() {
        let query = leave_request_query(
            &actor(),
            "leave-1",
            "medical_certificate",
            Operation::Publish,
        );
        assert_eq!(query.leave_request_id, "leave-1");
        assert_eq!(query.company_id, "company");
        assert_eq!(query.user_id, "user-1");
        assert_eq!(query.purpose_key, "medical_certificate");
        assert_eq!(query.operation.as_str(), "read");
        let query = leave_request_query(
            &actor(),
            "leave-1",
            "leave_supporting_photo",
            Operation::RevokeHistory,
        );
        assert_eq!(query.operation.as_str(), "write");
        let query =
            leave_request_query(&actor(), "leave-1", "medical_certificate", Operation::Bind);
        assert_eq!(query.operation.as_str(), "bind");
    }
}

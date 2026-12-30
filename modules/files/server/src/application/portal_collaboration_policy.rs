//! Composition ports for portal/collaboration attachment authorization.
//!
//! Rust port of the TypeScript `PortalAttachmentUnit` seam in
//! `application/attachments/portal-collaboration-policy.ts`. Files owns the
//! permission/operation/purpose/scope decisions in
//! `crate::domain::portal_collaboration_policy`; the owning modules own the
//! fact reads and the version guard/step SQL. Every port is called on the
//! caller's already-open connection inside its transaction — no port opens
//! a pool, commits, or returns SQL. Composition (platform/composition)
//! supplies the implementations; this module never depends on composition
//! types.
use crate::domain::portal_collaboration_policy::{
    Operation, PortalBindingFacts, PortalCollaborationActor, PortalCollaborationScope,
    PortalTargetKind, SocialPostFacts, SupportIncidentFacts, is_external_customer,
    portal_binding_precheck, portal_binding_scope, social_post_scope, support_incident_scope,
    target_kind,
};
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Owner query for the Customer Authority binding read, mirroring the
/// TypeScript `readPortalBinding({ external, values })` values assembly:
/// external customers match on `(user_id, email_lowercase, target_id,
/// company_id, now)`; staff match on `(target_id, company_id, now)` and the
/// customer identity fields stay `None`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalBindingQuery {
    pub external: bool,
    pub user_id: Option<String>,
    pub email_lowercase: Option<String>,
    pub target_id: String,
    pub company_id: String,
    pub now: i64,
}

/// Build the binding query for one actor/target. Pure: the same external
/// detection and email lower-casing as the TypeScript policy.
pub fn portal_binding_query(
    actor: &PortalCollaborationActor,
    target_id: &str,
    now: i64,
) -> PortalBindingQuery {
    let external = is_external_customer(actor, target_id);
    PortalBindingQuery {
        external,
        user_id: external.then(|| actor.user_id.clone()),
        email_lowercase: external.then(|| actor.email.to_lowercase()),
        target_id: target_id.to_owned(),
        company_id: actor.company_id.clone(),
        now,
    }
}

/// Customer Authority fact read. Returns `None` when no binding is visible
/// to this actor (TypeScript `row == null`), including when the customer
/// portal purchase is unavailable; the domain layer maps that to the exact
/// not-found failure. The implementation must retain the owner visibility
/// and purchase witness — a returned row is data, not a grant.
pub type PortalBindingFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait PortalBindingFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_portal_binding<'a>(
        &'a mut self,
        query: &'a PortalBindingQuery,
    ) -> PortalBindingFactsReadFuture<'a, Option<PortalBindingFacts>, E>;
}

/// Collaboration readable-post read (TypeScript `readablePost`). The
/// implementation proves the post is currently readable by this actor
/// (including its visibility window at `now`) and returns an error —
/// never a fallback row — when it is not; that owner error propagates
/// unchanged. Only the facts the Files policy reads are projected.
pub type ReadableSocialPostReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait ReadableSocialPostReadPort<E>: Send where E: From<BusinessError> {
    fn readable_post<'a>(
        &'a mut self,
        actor: &'a PortalCollaborationActor,
        post_id: &'a str,
        now: i64,
    ) -> ReadableSocialPostReadFuture<'a, SocialPostFacts, E>;
}

/// Support incident fact read (TypeScript `getSupportIncident`). The
/// implementation must retain its `support.read` authorization, purchase
/// witness and selected-scope predicate for this actor, and answer with an
/// error — never a widened row — when the incident is unavailable there.
pub type SupportIncidentFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait SupportIncidentFactsReadPort<E>: Send where E: From<BusinessError> {
    fn support_incident<'a>(
        &'a mut self,
        actor: &'a PortalCollaborationActor,
        target_id: &'a str,
    ) -> SupportIncidentFactsReadFuture<'a, SupportIncidentFacts, E>;
}

pub struct VersionGuard<'a> {
    pub target_type: &'a str,
    pub target_id: &'a str,
    pub company_id: &'a str,
    pub version: i64,
    pub index: usize,
}

/// Owner version guard/step executed on the caller's connection,
/// mirroring the TypeScript `versionGuard` / `versionStep` effects.
/// Composition selects the owning implementation with
/// [`crate::domain::portal_collaboration_policy::target_kind`]: the guard
/// chain covers all three portal targets, while the step is the
/// collaboration (`social_post`) step only. An implementation must fail
/// closed on a target type it does not own instead of no-oping.
pub type PortalCollaborationVersionReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait PortalCollaborationVersionReadPort<E>: Send where E: From<BusinessError> {
    fn version_guard<'a>(
        &'a mut self,
        command_id: &'a str,
        call: VersionGuard<'a>,
    ) -> PortalCollaborationVersionReadFuture<'a, (), E>;
    fn version_step<'a>(
        &'a mut self,
        target_type: &'a str,
        target_id: &'a str,
        expected_version: i64,
        now: i64,
    ) -> PortalCollaborationVersionReadFuture<'a, (), E>;
}

/// Authorize one portal/collaboration attachment target, mirroring
/// `authorizePortalCollaborationAttachmentTarget`. Returns `Ok(None)` for
/// any target type outside the three portal types so the caller can fall
/// through to the next internal policy. Portal pre-checks run before the
/// binding read, exactly as in TypeScript; owner read errors propagate
/// unchanged and domain denials keep their exact codes/messages.
#[allow(clippy::too_many_arguments)]
pub async fn authorize_portal_collaboration_attachment_target<E, C>(
    ctx: &mut C,
    actor: &PortalCollaborationActor,
    target_type: &str,
    purpose_key: &str,
    target_id: &str,
    operation: Operation,
    now: i64,
) -> Result<Option<PortalCollaborationScope>, E>
where
    E: From<BusinessError>,
    C: PortalBindingFactsReadPort<E> +
        ReadableSocialPostReadPort<E> +
        SupportIncidentFactsReadPort<E>,

{
    match target_kind(target_type) {
        None => Ok(None),
        Some(PortalTargetKind::CustomerAccessBinding) => {
            // Deny before touching the owner read, as in TypeScript.
            portal_binding_precheck(actor, target_id, operation)?;
            let query = portal_binding_query(actor, target_id, now);
            let row = ctx.read_portal_binding(&query).await?;
            Ok(Some(portal_binding_scope(
                actor,
                target_id,
                operation,
                row.as_ref(),
            )?))
        }
        Some(PortalTargetKind::SupportIncident) => {
            let row = ctx.support_incident(actor, target_id).await?;
            Ok(Some(support_incident_scope(actor, operation, &row)?))
        }
        Some(PortalTargetKind::SocialPost) => {
            let row = ctx.readable_post(actor, target_id, now).await?;
            Ok(Some(social_post_scope(
                actor,
                purpose_key,
                operation,
                &row,
            )?))
        }
    }
}

/// Passthrough mirroring `portalCollaborationAttachmentTargetVersionGuard`:
/// the caller routes to the owning port (see
/// [`crate::domain::portal_collaboration_policy::owns_version_guard`]) and
/// this helper only forwards the exact command identity and index.
#[allow(clippy::too_many_arguments)]
pub async fn portal_collaboration_attachment_target_version_guard<E, V>(
    port: &mut V,
    command_id: &str,
    target_type: &str,
    target_id: &str,
    company_id: &str,
    version: i64,
    index: usize,
) -> Result<(), E>
where
    E: From<BusinessError>,
    V: PortalCollaborationVersionReadPort<E>,

{
    port.version_guard(
        command_id,
        VersionGuard {
            target_type,
            target_id,
            company_id,
            version,
            index,
        },
    )
    .await
}

/// Passthrough mirroring `portalCollaborationAttachmentRecordVersionStep`
/// (collaboration `social_post` only; see
/// [`crate::domain::portal_collaboration_policy::owns_version_step`]).
pub async fn portal_collaboration_attachment_record_version_step<E, V>(
    port: &mut V,
    target_type: &str,
    target_id: &str,
    expected_version: i64,
    now: i64,
) -> Result<(), E>
where
    E: From<BusinessError>,
    V: PortalCollaborationVersionReadPort<E>,

{
    port.version_step(target_type, target_id, expected_version, now)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(assignment_id: &str, role: &str) -> PortalCollaborationActor {
        PortalCollaborationActor {
            user_id: "customer-1".into(),
            email: "Customer@Example.COM".into(),
            company_id: "company".into(),
            role: role.into(),
            assignment_id: assignment_id.into(),
            branch_id: None,
            department_id: None,
            commerce_read: false,
            support_read: false,
            support_manage: false,
            support_work: false,
        }
    }

    #[test]
    fn external_query_carries_lowercased_customer_identity() {
        let customer = actor("customer-portal:binding-1", "external_customer");
        let query = portal_binding_query(&customer, "binding-1", 42);
        assert!(query.external);
        assert_eq!(query.user_id.as_deref(), Some("customer-1"));
        assert_eq!(
            query.email_lowercase.as_deref(),
            Some("customer@example.com")
        );
        assert_eq!(query.target_id, "binding-1");
        assert_eq!(query.company_id, "company");
        assert_eq!(query.now, 42);
    }

    #[test]
    fn staff_query_omits_customer_identity() {
        let staff = actor("grant-1", "support_agent");
        let query = portal_binding_query(&staff, "binding-1", 42);
        assert!(!query.external);
        assert_eq!(query.user_id, None);
        assert_eq!(query.email_lowercase, None);
        assert_eq!(query.target_id, "binding-1");
        assert_eq!(query.company_id, "company");
        assert_eq!(query.now, 42);

        // A customer-role actor bound to a different target is staff-shaped
        // for this target, matching the TypeScript external test.
        let other = actor("customer-portal:binding-2", "external_customer");
        let query = portal_binding_query(&other, "binding-1", 7);
        assert!(!query.external);
        assert_eq!(query.user_id, None);
    }
}

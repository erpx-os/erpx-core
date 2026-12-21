use super::*;
use crate::workspace_query_http::WorkspaceQuerySources;
use erpx_identity_access_server::public::{
    DeviceProof,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, WorkAuthorizationRequest,
        WorkPermissionRequirement,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::HoldingId;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub const QUERY_READ: &str = "workspace.query.read";
pub const QUERY_DESTINATION: &str = "workspace/query";

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis().try_into().unwrap_or(i64::MAX))
        .unwrap_or(i64::MAX)
}

fn admit_at(actor: &Actor, fresh: TrustedActor, now: i64) -> Option<TrustedActor> {
    if actor.validate().is_err() || fresh.expires_at <= now || !fresh.matches(actor) {
        return None;
    }
    Some(fresh)
}

fn admit(actor: &Actor, fresh: TrustedActor) -> Option<TrustedActor> {
    admit_at(actor, fresh, now_ms())
}

fn checked(actor: &Actor, fresh: TrustedActor, permission: &str) -> Option<TrustedActor> {
    if permission.is_empty() || !fresh.permissions.contains(permission) {
        return None;
    }
    admit(actor, fresh)
}

pub fn fresh_actor(
    actor: &Actor,
    holding: &HoldingId,
    company: &str,
    permission: &str,
    current: &AuthorizedWorkContext,
) -> Option<TrustedActor> {
    if permission.is_empty()
        || current.holding_id() != holding
        || current.selection().workspace().company_id.as_str() != company
        || current.expires_at() <= now_ms()
        || current.require_permission(permission).is_err()
    {
        return None;
    }
    let fresh = TrustedActor::from_context(current).ok()?;
    checked(actor, fresh, permission)
}

pub struct PgActorAuthorityPort {
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding: HoldingId,
    host: String,
    proof: DeviceProof,
    workspace: HoldingWorkspaceRequest,
}

impl PgActorAuthorityPort {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding: HoldingId,
        host: String,
        proof: DeviceProof,
        mut workspace: HoldingWorkspaceRequest,
    ) -> Result<Self, BusinessError> {
        if host.trim().is_empty() {
            return Err(invalid());
        }
        workspace.mutation = false;
        Ok(Self {
            authorizer,
            holding,
            host,
            proof,
            workspace,
        })
    }
}

impl PgActorAuthorityPort {
    pub fn resolve_checked<'a>(
        &'a self,
        actor: &'a Actor,
        permission: &'a str,
    ) -> Fut<'a, Option<TrustedActor>> {
        let authorizer = self.authorizer.clone();
        let holding = self.holding.clone();
        let host = self.host.clone();
        let proof = self.proof.clone();
        let workspace = self.workspace.clone();
        let actor = actor.clone();
        let permission = permission.to_owned();
        Box::pin(async move {
            if permission.is_empty()
                || actor.validate().is_err()
                || actor.holding_id() != holding.as_str()
                || actor.company_id() != workspace.company_id.as_str()
                || actor.roles.is_empty()
                || actor.expires_at <= now_ms()
            {
                return Ok(None);
            }
            let company = workspace.company_id.clone();
            let expected_company = company.clone();
            let grant = permission.clone();
            let fresh = authorizer
                .execute_with_sources_deferred(
                    &host,
                    proof,
                    move || {
                        let mut selected = workspace;
                        selected.mutation = false;
                        if selected.company_id != expected_company {
                            return Err(invalid());
                        }
                        Ok(selected)
                    },
                    WorkAuthorizationRequest {
                        permission: WorkPermissionRequirement::Exact(grant),
                        module: None,
                        destination: QUERY_DESTINATION.to_owned(),
                        api: true,
                    },
                    WorkspaceQuerySources,
                    move |_connection, current| {
                        let actor = actor.clone();
                        let holding = holding.clone();
                        let company = company.as_str().to_owned();
                        let permission = permission.clone();
                        Box::pin(async move {
                            Ok(fresh_actor(
                                &actor,
                                &holding,
                                &company,
                                &permission,
                                current,
                            ))
                        })
                    },
                )
                .await;
            match fresh {
                Ok(fresh) => Ok(fresh),
                Err(PgTransactionError::Business(_)) => Ok(None),
                Err(PgTransactionError::Persistence(_)) => Err(owner_down()),
            }
        })
    }
}

impl ActorAuthorityPort for PgActorAuthorityPort {
    fn resolve<'a>(&'a self, actor: &'a Actor) -> Fut<'a, Option<TrustedActor>> {
        self.resolve_checked(actor, QUERY_READ)
    }
}

#[cfg(test)]
mod tests {
    use super::{QUERY_DESTINATION, QUERY_READ, admit, admit_at, checked};
    use crate::workspace_query::{Actor, TrustedActor};
    use erpx_identity_access_server::public::work_admission::beta_destination_allowed;
    use erpx_identity_access_server::public::work_context::WorkScopeKind;
    use std::collections::BTreeSet;

    fn actor() -> Actor {
        Actor {
            user_id: "u1".to_string(),
            holding_id: "h1".to_string(),
            company_id: "c1".to_string(),
            branch_id: None,
            department_id: None,
            org_wide: true,
            session_id: "s1".to_string(),
            roles: vec!["tech".to_string()],
            expires_at: 4_102_444_800_000,
            identity_version: 1,
            assignment_id: "a1".to_string(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Holding,
            assignment_scope_node_id: None,
        }
    }

    fn fresh() -> TrustedActor {
        TrustedActor {
            user_id: "u1".to_string(),
            holding_id: "h1".to_string(),
            company_id: "c1".to_string(),
            branch_id: None,
            department_id: None,
            org_wide: true,
            session_id: "s1".to_string(),
            roles: BTreeSet::from(["tech".to_string()]),
            permissions: BTreeSet::from(["workspace.query.read".to_string()]),
            expires_at: 4_102_444_800_000,
            identity_version: 1,
            assignment_id: "a1".to_string(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Holding,
            assignment_scope_node_id: None,
        }
    }

    #[test]
    fn matching_fresh_actor_is_admitted() {
        assert_eq!(admit(&actor(), fresh()), Some(fresh()));
    }

    #[test]
    fn changed_tenant_assignment_or_session_is_denied() {
        let mut company = fresh();
        company.company_id = "c2".to_string();
        assert_eq!(admit(&actor(), company), None);
        let mut holding = fresh();
        holding.holding_id = "h2".to_string();
        assert_eq!(admit(&actor(), holding), None);
        let mut assignment = fresh();
        assignment.assignment_version = 2;
        assert_eq!(admit(&actor(), assignment), None);
        let mut other_assignment = fresh();
        other_assignment.assignment_id = "a2".to_string();
        assert_eq!(admit(&actor(), other_assignment), None);
        let mut session = fresh();
        session.session_id = "s2".to_string();
        assert_eq!(admit(&actor(), session), None);
        let mut user = fresh();
        user.user_id = "u2".to_string();
        assert_eq!(admit(&actor(), user), None);
    }

    #[test]
    fn query_destination_is_approved_and_distinct_from_permission() {
        assert_ne!(QUERY_DESTINATION, QUERY_READ);
        assert_eq!(QUERY_DESTINATION, "workspace/query");
        assert!(beta_destination_allowed(QUERY_DESTINATION, true));
        assert!(!beta_destination_allowed(QUERY_DESTINATION, false));
        assert!(!beta_destination_allowed(QUERY_READ, true));
    }

    #[test]
    fn checked_exact_permission_is_admitted() {
        assert_eq!(checked(&actor(), fresh(), QUERY_READ), Some(fresh()));
    }

    #[test]
    fn revoked_role_is_denied() {
        let mut revoked = fresh();
        revoked.roles.clear();
        assert_eq!(checked(&actor(), revoked, QUERY_READ), None);
        let mut reassigned = fresh();
        reassigned.roles = BTreeSet::from(["viewer".to_string()]);
        assert_eq!(checked(&actor(), reassigned, QUERY_READ), None);
        let mut caller_revoked = actor();
        caller_revoked.roles.clear();
        assert_eq!(checked(&caller_revoked, fresh(), QUERY_READ), None);
    }

    #[test]
    fn insufficient_permission_is_denied() {
        let mut narrowed = fresh();
        narrowed.permissions.remove(QUERY_READ);
        assert_eq!(checked(&actor(), narrowed, QUERY_READ), None);
        assert_eq!(checked(&actor(), fresh(), "records.read"), None);
        assert_eq!(checked(&actor(), fresh(), ""), None);
    }

    #[test]
    fn expired_at_boundary_is_denied() {
        let mut stale_actor = actor();
        stale_actor.expires_at = 1000;
        let mut stale_fresh = fresh();
        stale_fresh.expires_at = 1000;
        assert_eq!(admit_at(&stale_actor, stale_fresh.clone(), 999), Some(stale_fresh.clone()));
        assert_eq!(admit_at(&stale_actor, stale_fresh.clone(), 1000), None);
        assert_eq!(admit_at(&stale_actor, stale_fresh, 1001), None);
    }

    #[test]
    fn invalid_actor_is_denied_without_fresh_match() {
        let mut bad = actor();
        bad.assignment_id = String::new();
        assert_eq!(admit(&bad, fresh()), None);
    }
}

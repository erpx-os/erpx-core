//! Composition-ready Front authority backend: binds the S1 ports of
//! `FrontCatchAllBackend` (`brand`, `ensure_role_state`, `role_state`,
//! `work_context`, `session`, `preference`, `select_role`,
//! `front_action_ids_for_actor`) to the owner executors — Organization
//! front-company facts and role definitions, Identity verified
//! session/access/selection/presentation reads and writes, and this
//! crate's work-role preference store + pure Front option filtering.
//! Every other port keeps the trait's fail-closed default until its
//! owning slice binds it in composition.
//!
//! The retained service sequence is preserved step-for-step:
//! `frontRoleState` (scope from location over org slug facts, account
//! access, IAM role definitions, option filter, stored selection),
//! then `ensureFrontRole` (restore saved preference, else select the
//! first option swallowing only `WORK_CONTEXT_CHANGED`, else the
//! retained 409), and `requireWorkContext` after it in `frontActor`.
use crate::adapters::identity_selection_preferences::read_work_role_preference;
use crate::application::front_catchall::{
    FrontActorFacts, FrontBrandFacts, FrontCatchAllBackend, FrontCatchAllFuture,
    FrontEnsureRoleRequest, FrontHeaderFacts, FrontPreferenceFacts, FrontPreferenceReply,
    FrontRoleOptionFact, FrontRoleStateFacts, FrontSelectRoleReply, FrontSelectRoleRequest,
    FrontSessionFacts, FrontWorkContextRequest,
};
use crate::domain::front_app::{
    front_role_options, front_selected_assignment, FrontAppKind, FrontAssignmentFact,
    FrontAssignmentScopeKind, FrontResolvedScope, FrontScopeKind, FrontSelectionFact,
};
use crate::domain::front_quick_access::front_action_item_ids;
use erpx_identity_access_server::public::front_authority::{
    front_has_permission_in_edition, FrontAccessFacts as IdentityAccessFacts, PgFrontAuthority,
};
use erpx_identity_access_server::public::permission_catalog::{
    PermissionCatalog, PermissionEdition,
};
use erpx_organization_server::public::front_company_facts::PgFrontCompanyFacts;
use erpx_organization_server::public::workspace_choices::PgWorkspaceChoices;
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, HeaderValue};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, UserId};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

fn error(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

fn internal_error() -> BusinessError {
    error(
        FailureKind::InvalidInput,
        "INTERNAL_ERROR",
        "The request could not be completed.",
    )
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

/// Header facts -> the HeaderMap the Identity session parser consumes
/// (host/origin/cookie, exactly the presented proof material).
fn headers_map(facts: &FrontHeaderFacts) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in [
        ("host", facts.host.as_deref()),
        ("origin", facts.origin.as_deref()),
        ("cookie", facts.cookie.as_deref()),
    ] {
        if let Some(value) = value
            && let Ok(name) = HeaderName::from_bytes(name.as_bytes())
                && let Ok(value) = HeaderValue::from_str(value) {
                    headers.insert(name, value);
                }
    }
    headers
}

/// Location slug parts, mirroring `frontScopeFromLocation`'s parse:
/// exact `holding`, else `/`-split with empty segments dropped.
/// Returns `(branch_slug, department_slug)` unvalidated parts.
fn location_parts(location: &str) -> Result<(Option<String>, Option<String>), BusinessError> {
    if location == "holding" {
        return Ok((None, None));
    }
    let parts: Vec<&str> = location
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    match parts.as_slice() {
        ["branches", branch] => Ok((Some((*branch).to_owned()), None)),
        ["departments", department] => Ok((None, Some((*department).to_owned()))),
        ["branches", branch, "departments", department] => {
            Ok((Some((*branch).to_owned()), Some((*department).to_owned())))
        }
        _ => Err(error(
            FailureKind::NotFound,
            "WORKSPACE_NOT_FOUND",
            "Choose a valid Company location.",
        )),
    }
}

fn location_unavailable() -> BusinessError {
    error(
        FailureKind::NotFound,
        "WORKSPACE_NOT_FOUND",
        "This storefront location is unavailable.",
    )
}

fn deployment_edition(actor: &FrontActorFacts) -> PermissionEdition {
    match actor.iam.get("deploymentEdition").and_then(Value::as_str) {
        Some("enterprise") => PermissionEdition::Enterprise,
        _ => PermissionEdition::Community,
    }
}

fn edition_label(edition: PermissionEdition) -> &'static str {
    match edition {
        PermissionEdition::Enterprise => "enterprise",
        PermissionEdition::Community => "community",
    }
}

fn front_actions(
    catalog: &PermissionCatalog,
    app: FrontAppKind,
    actor: &FrontActorFacts,
) -> Vec<String> {
    let permissions: Option<Vec<String>> = actor
        .iam
        .get("permissions")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        });
    let workspace_kind = if actor.department_id.is_some() {
        "department"
    } else if actor.branch_id.is_some() {
        "branch"
    } else {
        "holding"
    };
    let edition = deployment_edition(actor);
    front_action_item_ids(app, |permission| {
        front_has_permission_in_edition(
            catalog,
            &actor.user_id,
            &actor.role,
            workspace_kind,
            permissions.as_deref(),
            permission,
            edition,
        )
    })
}

struct OwnedAssignment {
    id: String,
    role: String,
    company_id: String,
    scope_kind: FrontAssignmentScopeKind,
    scope_node_id: Option<String>,
    version: i64,
}

struct ReadState {
    facts: FrontRoleStateFacts,
    branch_slug: Option<String>,
    department_slug: Option<String>,
}

/// S1 authority backend over the owner executors. Composition (S0)
/// constructs one per deployment and delegates the eight authority
/// ports of `FrontCatchAllBackend` to it (directly, or wrapped).
pub struct FrontAuthorityBackend {
    identity: Arc<PgFrontAuthority>,
    org_facts: Arc<PgFrontCompanyFacts>,
    workspace_choices: Arc<PgWorkspaceChoices>,
    catalog: Arc<PermissionCatalog>,
    holding_pools: BTreeMap<String, DatabasePool>,
}

impl FrontAuthorityBackend {
    pub fn new(
        identity: Arc<PgFrontAuthority>,
        org_facts: Arc<PgFrontCompanyFacts>,
        workspace_choices: Arc<PgWorkspaceChoices>,
        catalog: Arc<PermissionCatalog>,
        holding_pools: Vec<(String, DatabasePool)>,
    ) -> Self {
        Self {
            identity,
            org_facts,
            workspace_choices,
            catalog,
            holding_pools: holding_pools.into_iter().collect(),
        }
    }

    /// `frontScopeFromLocation` slug resolution over the org facts:
    /// unknown branch/department slugs keep the retained 404.
    async fn resolve_scope_slugs(
        &self,
        holding_slug: &str,
        company_id: &str,
        location: &str,
    ) -> Result<(Option<String>, Option<String>), BusinessError> {
        let (branch, department) = location_parts(location)?;
        match (branch, department) {
            (None, None) => Ok((None, None)),
            (Some(branch), None) => Ok((
                Some(
                    self.org_facts
                        .branch_slug(holding_slug, company_id, &branch)
                        .await?
                        .ok_or_else(location_unavailable)?,
                ),
                None,
            )),
            (None, Some(department)) => Ok((
                None,
                Some(
                    self.org_facts
                        .department_slug(holding_slug, company_id, &department)
                        .await?
                        .ok_or_else(location_unavailable)?,
                ),
            )),
            (Some(branch), Some(department)) => {
                let fact = self
                    .org_facts
                    .branch_department_slug(holding_slug, company_id, &department, &branch)
                    .await?
                    .ok_or_else(location_unavailable)?;
                Ok((Some(fact.branch_slug), Some(fact.slug)))
            }
        }
    }
}

impl FrontAuthorityBackend {
    /// `frontRoleState` over the org slug resolution + identity access
    /// read + IAM definitions, filtered by the pure wave-2 legs.
    async fn read_state(
        &self,
        request: &FrontEnsureRoleRequest<'_>,
    ) -> Result<ReadState, BusinessError> {
        let (branch_slug, department_slug) = self
            .resolve_scope_slugs(request.holding_slug, request.company_id, request.location)
            .await?;
        let headers = headers_map(request.headers);
        let raw = self
            .identity
            .role_state(
                &headers,
                request.holding_slug,
                request.company_id,
                branch_slug.clone(),
                department_slug.clone(),
            )
            .await?;
        let facts = self.state_facts(request, raw).await?;
        Ok(ReadState {
            facts,
            branch_slug,
            department_slug,
        })
    }

    async fn state_facts(
        &self,
        request: &FrontEnsureRoleRequest<'_>,
        raw: IdentityAccessFacts,
    ) -> Result<FrontRoleStateFacts, BusinessError> {
        if raw.workspace.company_id != request.company_id {
            return Err(error(
                FailureKind::NotFound,
                "FRONT_NOT_FOUND",
                "This Front app is unavailable.",
            ));
        }
        let roles: Vec<String> = raw.assignments.iter().map(|a| a.role.clone()).collect();
        let definitions = self
            .workspace_choices
            .front_role_permissions(request.holding_slug, request.company_id, &roles)
            .await?;
        let owned: Vec<OwnedAssignment> = raw
            .assignments
            .iter()
            .map(|a| OwnedAssignment {
                id: a.id.clone(),
                role: a.role.clone(),
                company_id: a.company_id.clone(),
                scope_kind: match a.scope_kind.as_str() {
                    "holding" => FrontAssignmentScopeKind::Holding,
                    "branch" => FrontAssignmentScopeKind::Branch,
                    "department" => FrontAssignmentScopeKind::Department,
                    _ => FrontAssignmentScopeKind::Platform,
                },
                scope_node_id: a.scope_node_id.clone(),
                version: a.version,
            })
            .collect();
        let refs: Vec<FrontAssignmentFact<'_>> = owned
            .iter()
            .map(|a| FrontAssignmentFact {
                id: &a.id,
                role: &a.role,
                company_id: Some(&a.company_id),
                scope_kind: a.scope_kind,
                scope_node_id: a.scope_node_id.as_deref(),
                version: Some(a.version),
            })
            .collect();
        let scope = FrontResolvedScope {
            kind: match raw.workspace.kind.as_str() {
                "branch" => FrontScopeKind::Branch,
                "department" => FrontScopeKind::Department,
                _ => FrontScopeKind::Holding,
            },
            company_id: &raw.workspace.company_id,
            branch_id: raw.workspace.branch_id.as_deref(),
            department_id: raw.workspace.department_id.as_deref(),
        };
        let options = front_role_options(&refs, &scope, request.app, |role, permission| {
            definitions
                .get(role)
                .is_some_and(|held| held.iter().any(|p| p == permission))
        });
        let selection_fact = raw.selection.as_ref().map(|s| FrontSelectionFact {
            assignment_id: s.assignment_id.as_deref(),
            assignment_version: s.assignment_version,
            expires_at: s.expires_at,
        });
        let selected = front_selected_assignment(&options, selection_fact.as_ref(), now_ms());
        Ok(FrontRoleStateFacts {
            access_user_id: raw.access_user_id,
            access_session_id: raw.access_session_id,
            access_expires_at: Some(raw.access_expires_at),
            options: options
                .iter()
                .map(|option| FrontRoleOptionFact {
                    id: option.id.to_owned(),
                    version: option.version,
                })
                .collect(),
            selection_revision: raw.selection.as_ref().map(|s| s.revision),
            selection_assignment_id: raw.selection.as_ref().and_then(|s| s.assignment_id.clone()),
            selection_assignment_version: raw.selection.as_ref().and_then(|s| s.assignment_version),
            selected_assignment_id: selected.map(|option| option.id.to_owned()),
            selected_assignment_version: selected.and_then(|option| option.version),
        })
    }

    /// Saved work-role preference (`readWorkSelection` restore input),
    /// read in its own serializable unit on the Holding pool exactly
    /// as the wp-owned store requires.
    async fn saved_preference(
        &self,
        holding_slug: &str,
        user_id: &str,
        company_id: &str,
    ) -> Result<Option<(String, i64)>, BusinessError> {
        let pool = self
            .holding_pools
            .get(holding_slug)
            .cloned()
            .ok_or_else(|| {
                error(
                    FailureKind::Unavailable,
                    "WORK_ROLE_UNAVAILABLE",
                    "The work role selection is unavailable.",
                )
            })?;
        let user = UserId::new(user_id.to_owned()).map_err(|_| {
            error(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your access or work role changed. Review and choose again.",
            )
        })?;
        let company = CompanyId::new(company_id.to_owned()).map_err(|_| {
            error(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your access or work role changed. Review and choose again.",
            )
        })?;
        let current = PgUnitOfWork::new(pool)
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    read_work_role_preference(&mut *connection, &user, &company).await
                })
            })
            .await
            .map_err(|cause| match cause {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => error(
                    FailureKind::Unavailable,
                    "WORK_ROLE_UNAVAILABLE",
                    "The work role selection is unavailable.",
                ),
            })?;
        Ok(current
            .preference()
            .map(|reference| (reference.id.as_str().to_owned(), reference.version)))
    }
}

impl FrontCatchAllBackend for FrontAuthorityBackend {
    fn brand<'a>(
        &'a self,
        holding_slug: &'a str,
        company_slug: &'a str,
        _headers: &'a FrontHeaderFacts,
    ) -> FrontCatchAllFuture<'a, Option<FrontBrandFacts>> {
        Box::pin(async move {
            let brand = self
                .org_facts
                .company_brand(holding_slug, company_slug)
                .await?;
            Ok(brand.map(|row| FrontBrandFacts { company_id: row.id }))
        })
    }

    fn ensure_role_state<'a>(
        &'a self,
        request: FrontEnsureRoleRequest<'a>,
    ) -> FrontCatchAllFuture<'a, FrontRoleStateFacts> {
        Box::pin(async move {
            let mut state = self.read_state(&request).await?;
            if state.facts.selected_assignment_id.is_some() {
                return Ok(state.facts);
            }
            // Restore a saved preference (native `restore` mode), then
            // re-read; the retained service does not catch restore errors.
            let saved = self
                .saved_preference(
                    request.holding_slug,
                    &state.facts.access_user_id,
                    request.company_id,
                )
                .await?;
            let headers = headers_map(request.headers);
            let restored = self
                .identity
                .restore(
                    &headers,
                    request.holding_slug,
                    request.company_id,
                    state.branch_slug.clone(),
                    state.department_slug.clone(),
                    saved,
                )
                .await?;
            state = ReadState {
                facts: self.state_facts(&request, restored).await?,
                branch_slug: state.branch_slug,
                department_slug: state.department_slug,
            };
            if state.facts.selected_assignment_id.is_some() {
                return Ok(state.facts);
            }
            let Some(first) = state.facts.options.first() else {
                return Err(error(
                    FailureKind::Forbidden,
                    "FRONT_ACCESS_DENIED",
                    "No active assignment can open this Front workspace.",
                ));
            };
            let version = first.version.ok_or_else(internal_error)?;
            let assignment_id = first.id.clone();
            // The retained transport selected at holding scope (company
            // header only); the capture write is scope-independent.
            let outcome = self
                .identity
                .select_role(
                    &headers,
                    request.holding_slug,
                    request.company_id,
                    None,
                    None,
                    &assignment_id,
                    version,
                    state.facts.selection_revision.unwrap_or(0),
                )
                .await;
            match outcome {
                Ok(_) => {}
                // A concurrent tab may have selected a role; the re-read
                // below decides, exactly as the retained service did.
                Err(cause) if cause.code == "WORK_CONTEXT_CHANGED" => {}
                Err(cause) => return Err(cause),
            }
            let state = self.read_state(&request).await?;
            if state.facts.selected_assignment_id.is_none() {
                return Err(error(
                    FailureKind::Conflict,
                    "WORK_CONTEXT_CHANGED",
                    "Your work access changed. Reload this page.",
                ));
            }
            Ok(state.facts)
        })
    }

    fn role_state<'a>(
        &'a self,
        request: FrontEnsureRoleRequest<'a>,
    ) -> FrontCatchAllFuture<'a, FrontRoleStateFacts> {
        Box::pin(async move { Ok(self.read_state(&request).await?.facts) })
    }

    fn work_context<'a>(
        &'a self,
        request: FrontWorkContextRequest<'a>,
    ) -> FrontCatchAllFuture<'a, FrontActorFacts> {
        Box::pin(async move {
            let (branch_slug, department_slug) = location_parts(request.location_path)?;
            // Company hint chain (front-company slug -> brand id);
            // absent hints leave discovery to the identity executor.
            let company_id = match request.headers.front_company.as_deref() {
                Some(slug) if !slug.is_empty() => self
                    .org_facts
                    .company_brand(request.holding_slug, slug)
                    .await?
                    .map(|row| row.id),
                _ => None,
            };
            let headers = headers_map(request.headers);
            let actor = self
                .identity
                .work_context(
                    &headers,
                    request.holding_slug,
                    company_id.as_deref(),
                    branch_slug,
                    department_slug,
                    "",
                    true,
                )
                .await?;
            let edition = edition_label(actor.deployment_edition);
            let mut iam = actor.iam;
            if let Value::Object(fields) = &mut iam {
                fields.insert(
                    "deploymentEdition".to_owned(),
                    Value::String(edition.to_owned()),
                );
            }
            Ok(FrontActorFacts {
                user_id: actor.user_id,
                session_id: actor.session_id,
                holding_id: actor.holding_id,
                holding_slug: actor.holding_slug,
                company_id: actor.company_id,
                branch_id: actor.branch_id,
                department_id: actor.department_id,
                assignment_id: Some(actor.assignment_id),
                role: actor.role,
                authority: actor.authority,
                iam,
            })
        })
    }

    fn session<'a>(
        &'a self,
        headers: &'a FrontHeaderFacts,
    ) -> FrontCatchAllFuture<'a, FrontSessionFacts> {
        Box::pin(async move {
            let map = headers_map(headers);
            let verified = self.identity.session(&map).await?;
            Ok(FrontSessionFacts {
                user_id: verified.user_id,
                session_id: verified.session_id,
            })
        })
    }

    fn preference<'a>(
        &'a self,
        facts: FrontPreferenceFacts,
    ) -> FrontCatchAllFuture<'a, FrontPreferenceReply> {
        Box::pin(async move {
            let reply = self
                .identity
                .preference(erpx_identity_access_server::public::front_authority::FrontPreferenceFacts {
                    user_id: facts.user_id,
                    session_id: facts.session_id,
                    host: facts.host,
                    audience: facts.audience,
                    surface: facts.surface,
                    context_key: facts.context_key,
                    available_ids: facts.available_ids,
                    change: facts.change.map(|change| {
                        erpx_identity_access_server::public::front_authority::FrontPreferenceChange {
                            pinned_ids: change.pinned_ids,
                            expected_version: change.expected_version,
                            request_key: change.request_key,
                        }
                    }),
                })
                .await?;
            Ok(FrontPreferenceReply {
                pinned_ids: reply.pinned_ids,
                version: reply.version,
            })
        })
    }

    fn front_action_ids_for_actor(
        &self,
        app: FrontAppKind,
        actor: &FrontActorFacts,
    ) -> Vec<String> {
        front_actions(&self.catalog, app, actor)
    }

    fn select_role<'a>(
        &'a self,
        request: FrontSelectRoleRequest,
    ) -> FrontCatchAllFuture<'a, FrontSelectRoleReply> {
        Box::pin(async move {
            // Holding-scope selection write, mirroring the retained
            // transport (company identity + presented session proof);
            // `expires_at` is advisory — the executor re-verifies the
            // session inside the unit and uses its verified expiry.
            let headers = headers_map(&request.headers);
            let reply = self
                .identity
                .select_role(
                    &headers,
                    &request.holding_slug,
                    &request.company_id,
                    None,
                    None,
                    &request.assignment_id,
                    request.assignment_version,
                    request.revision,
                )
                .await?;
            Ok(FrontSelectRoleReply {
                revision: reply.revision,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_identity_access_server::public::permission_catalog::{
        PermissionAvailability, PermissionMetadata, PermissionNamespace,
    };

    fn meta(id: &str, edition: PermissionEdition) -> PermissionMetadata {
        PermissionMetadata {
            id: id.to_owned(),
            label: id.to_owned(),
            module: "test".to_owned(),
            roles: vec!["cashier".to_owned()],
            conditions: Vec::new(),
            risk: "normal".to_owned(),
            availability: PermissionAvailability::Live,
            namespace: PermissionNamespace::Customer,
            permitted_scopes: None,
            identity_based: false,
            edition,
        }
    }

    fn catalog() -> PermissionCatalog {
        PermissionCatalog::new(vec![
            meta("pos.read", PermissionEdition::Community),
            meta("pos.sell", PermissionEdition::Enterprise),
        ])
        .unwrap()
    }

    fn actor(iam: Value) -> FrontActorFacts {
        FrontActorFacts {
            user_id: "u-1".into(),
            session_id: "s-1".into(),
            holding_id: "h-1".into(),
            holding_slug: "acme".into(),
            company_id: "co-1".into(),
            branch_id: None,
            department_id: None,
            assignment_id: Some("a-1".into()),
            role: "cashier".into(),
            authority: serde_json::json!({}),
            iam,
        }
    }

    #[test]
    fn location_parts_mirror_front_scope_from_location_parse() {
        assert_eq!(location_parts("holding").unwrap(), (None, None));
        assert_eq!(
            location_parts("branches/hq").unwrap(),
            (Some("hq".to_owned()), None)
        );
        assert_eq!(
            location_parts("departments/front").unwrap(),
            (None, Some("front".to_owned()))
        );
        assert_eq!(
            location_parts("branches/hq/departments/front").unwrap(),
            (Some("hq".to_owned()), Some("front".to_owned()))
        );
        // Empty segments are dropped before matching (TS filter(Boolean)).
        assert_eq!(
            location_parts("/branches//hq/").unwrap(),
            (Some("hq".to_owned()), None)
        );
        for bad in [
            "",
            " holding",
            "branches",
            "branches/hq/extra",
            "departments/front/extra",
            "branches/hq/departments",
        ] {
            let error = location_parts(bad).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_NOT_FOUND", "{bad}");
            assert_eq!(error.message, "Choose a valid Company location.", "{bad}");
        }
    }

    #[test]
    fn unspecified_edition_fails_closed_to_community_at_front_check() {
        let catalog = catalog();
        let community_only = vec!["history".to_owned()];
        let held = actor(serde_json::json!({"permissions": ["pos.sell", "pos.read"]}));
        assert_eq!(deployment_edition(&held), PermissionEdition::Community);
        assert_eq!(
            front_actions(&catalog, FrontAppKind::Pos, &held),
            community_only
        );
        for stamp in [
            "community",
            "ENTERPRISE",
            "Enterprise",
            "admin",
            " enterprise",
        ] {
            let held = actor(serde_json::json!({
                "permissions": ["pos.sell", "pos.read"],
                "deploymentEdition": stamp,
            }));
            assert_eq!(deployment_edition(&held), PermissionEdition::Community, "{stamp}");
            assert_eq!(
                front_actions(&catalog, FrontAppKind::Pos, &held),
                community_only,
                "{stamp}"
            );
        }
        for stamp in [
            serde_json::json!(42),
            serde_json::json!(true),
            serde_json::Value::Null,
        ] {
            let held = actor(serde_json::json!({
                "permissions": ["pos.sell", "pos.read"],
                "deploymentEdition": stamp,
            }));
            assert_eq!(deployment_edition(&held), PermissionEdition::Community);
            assert_eq!(
                front_actions(&catalog, FrontAppKind::Pos, &held),
                community_only
            );
        }
    }

    #[test]
    fn verified_enterprise_edition_admits_enterprise_actions_at_front_check() {
        let catalog = catalog();
        let held = actor(serde_json::json!({
            "permissions": ["pos.sell", "pos.read"],
            "deploymentEdition": "enterprise",
        }));
        assert_eq!(deployment_edition(&held), PermissionEdition::Enterprise);
        assert_eq!(
            front_actions(&catalog, FrontAppKind::Pos, &held),
            vec![
                "sale".to_owned(),
                "shifts".to_owned(),
                "history".to_owned()
            ]
        );
        assert_eq!(edition_label(PermissionEdition::Enterprise), "enterprise");
        assert_eq!(edition_label(PermissionEdition::Community), "community");
    }
}

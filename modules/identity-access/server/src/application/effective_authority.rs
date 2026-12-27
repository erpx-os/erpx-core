use crate::domain::{
    effective_authority::*,
    permission_catalog::{
        PermissionAvailability, PermissionCatalog, PermissionEdition, PermissionNamespace,
    },
    work_admission::{WorkModuleCatalog, beta_destination_allowed},
    work_context::WorkContextRequest,
};
use erpx_platform_shared_server::public::BusinessError;
use std::collections::BTreeSet;

/// Evaluates current identity and selection without granting a module or permission.
/// This is data for a borrowed ingress observation, never a Work actor.
pub(crate) fn inspect_selected_work(
    facts: &EffectiveAuthorityFacts,
    access: &WorkAuthorizationRequest,
    now: i64,
) -> Result<i64, BusinessError> {
    if facts.iam.role.id != facts.selection.assignment().role
        || facts.iam.role.revision != facts.selection.role_revision()
    {
        return Err(authority_error(
            "ROLE_UNAVAILABLE",
            "This role is unavailable.",
        ));
    }
    let evaluated = evaluate_current_iam_authority(&facts.iam, now)?;
    if facts.beta && !beta_destination_allowed(&access.destination, access.api) {
        return Err(authority_error(
            "BETA_CAPABILITY_UNAVAILABLE",
            "This capability is not part of the public beta.",
        ));
    }
    let deadline = facts
        .selection
        .expires_at()
        .min(evaluated.fresh_until.unwrap_or(i64::MAX))
        .min(evaluated.emergency_until.unwrap_or(i64::MAX));
    if now >= deadline {
        return Err(authority_error(
            "WORK_AUTHORITY_EXPIRED",
            "Your work authority expired. Review your current access.",
        ));
    }
    Ok(deadline)
}

/// Presentation-only facts from the same inspected selected source, not a grant.
pub(crate) fn selected_context_read(
    request: &WorkContextRequest,
    facts: &EffectiveAuthorityFacts,
    modules: &WorkModuleCatalog,
    now: i64,
    deadline: i64,
) -> Result<SelectedContextRead, BusinessError> {
    let evaluated = evaluate_current_iam_authority(&facts.iam, now)?;
    if now >= deadline {
        return Err(authority_error(
            "WORK_AUTHORITY_EXPIRED",
            "Your work authority expired. Review your current access.",
        ));
    }
    Ok(SelectedContextRead {
        holding_id: request.holding_id.clone(),
        user_id: request.user_id.clone(),
        selection: facts.selection.clone(),
        modules: modules.effective_modules(
            &facts.iam.role.id,
            &facts.selection.assignment().modules,
            &evaluated.permissions,
            facts.beta,
        ),
        permissions: evaluated.permissions,
        expires_at: deadline,
    })
}

pub(crate) fn same_selected_work(a: &EffectiveAuthorityFacts, b: &EffectiveAuthorityFacts) -> bool {
    let x = a.selection.workspace();
    let y = b.selection.workspace();
    let u = a.selection.assignment();
    let v = b.selection.assignment();
    let role_a = &a.iam.role;
    let role_b = &b.iam.role;
    let members = match (&a.iam.member, &b.iam.member) {
        (None, None) => true,
        (Some(x), Some(y)) => {
            x.active == y.active
                && x.login_policy == y.login_policy
                && x.version == y.version
                && x.principal_id == y.principal_id
                && x.person_id == y.person_id
                && x.directory_enabled == y.directory_enabled
                && x.directory_provenance_current == y.directory_provenance_current
                && x.directory_connection_active == y.directory_connection_active
                && x.directory_observed_at == y.directory_observed_at
        }
        _ => false,
    };
    let appointments = match (&a.iam.hr, &b.iam.hr) {
        (None, None) => true,
        (Some(x), Some(y)) => {
            x.version == y.version
                && x.active_person == y.active_person
                && x.unmerged_person == y.unmerged_person
                && x.active_engagement == y.active_engagement
                && x.person_user_id == y.person_user_id
                && x.same_person_as_principal == y.same_person_as_principal
        }
        _ => false,
    };
    a.beta == b.beta
        && a.edition == b.edition
        && x.company_id == y.company_id
        && x.branch_id == y.branch_id
        && x.department_id == y.department_id
        && x.branch_slug == y.branch_slug
        && x.department_slug == y.department_slug
        && u.id == v.id
        && u.user_id == v.user_id
        && u.company_id == v.company_id
        && u.role == v.role
        && u.modules == v.modules
        && u.scope_kind == v.scope_kind
        && u.scope_node_id == v.scope_node_id
        && u.version == v.version
        && u.valid_from == v.valid_from
        && u.valid_until == v.valid_until
        && u.revoked == v.revoked
        && a.selection.revision() == b.selection.revision()
        && a.selection.role_revision() == b.selection.role_revision()
        && a.selection.expires_at() == b.selection.expires_at()
        && role_a.id == role_b.id
        && role_a.revision == role_b.revision
        && role_a.permissions == role_b.permissions
        && role_a.grantable_permissions == role_b.grantable_permissions
        && role_a.scopes == role_b.scopes
        && members
        && appointments
        && a.iam.fallback_person_id == b.iam.fallback_person_id
        && a.iam.aliases == b.iam.aliases
        && a.iam.emergency_until == b.iam.emergency_until
}

#[derive(Debug)]
pub(crate) enum InitialAdmissionFailure {
    PermissionRequired(BusinessError),
    Other(BusinessError),
}
impl From<BusinessError> for InitialAdmissionFailure {
    fn from(error: BusinessError) -> Self {
        Self::Other(error)
    }
}
impl InitialAdmissionFailure {
    fn into_business(self) -> BusinessError {
        match self {
            Self::PermissionRequired(error) | Self::Other(error) => error,
        }
    }
}
/// One metadata projection for commands and read-only native Work rendering.
pub(crate) fn current_iam_metadata(
    request: &WorkContextRequest,
    facts: &EffectiveAuthorityFacts,
    evaluated: &EvaluatedIamAuthority,
) -> CommandIamMetadata {
    let mut person_aliases = vec![request.user_id.clone()];
    for alias in &facts.iam.aliases {
        if !person_aliases.contains(alias) {
            person_aliases.push(alias.clone());
        }
    }
    CommandIamMetadata {
        person_user_ids: person_aliases,
        emergency_until: evaluated.emergency_until,
        role_revision: facts.iam.role.revision,
        identity_version: facts.iam.member.as_ref().map_or(0, |m| m.version),
        permissions: evaluated.permissions.clone(),
        hr_appointment_version: evaluated.hr_appointment_version,
        grantable_permissions: facts.iam.role.grantable_permissions.clone(),
        principal_id: facts
            .iam
            .member
            .as_ref()
            .map(|m| m.principal_id.clone())
            .unwrap_or_else(|| format!("local:{}", request.user_id.as_str())),
        person_id: facts
            .iam
            .member
            .as_ref()
            .and_then(|m| m.person_id.clone())
            .or(facts.iam.fallback_person_id.clone()),
        fresh_until: facts
            .iam
            .member
            .as_ref()
            .filter(|member| member.login_policy == LoginPolicy::Directory)
            .and(evaluated.fresh_until),
    }
}
const MENU_VISIBLE_WILDCARD: &str = "agent.menu.visible:*";
const MENU_VISIBLE_PREFIX: &str = "agent.menu.visible:";
const MENU_VISIBLE_MAX_GRANTS: usize = 512;
const MENU_VISIBLE_MAX_ID_CHARS: usize = 180;

fn bounded_menu_visible_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().count() <= MENU_VISIBLE_MAX_ID_CHARS
        && !id.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn concrete_menu_visible_permissions(
    raw: &BTreeSet<String>,
    catalog: &PermissionCatalog,
    scope: &str,
    edition: PermissionEdition,
) -> BTreeSet<String> {
    let Some(definition) = catalog.definition(MENU_VISIBLE_WILDCARD) else {
        return BTreeSet::new();
    };
    if definition.availability != PermissionAvailability::Live
        || definition.namespace != PermissionNamespace::Customer
        || definition.identity_based
        || !definition.edition.admits(edition)
        || definition
            .permitted_scopes
            .as_ref()
            .is_some_and(|scopes| !scopes.iter().any(|value| value == scope))
    {
        return BTreeSet::new();
    }
    let concrete: BTreeSet<String> = raw
        .iter()
        .filter(|permission| {
            permission
                .strip_prefix(MENU_VISIBLE_PREFIX)
                .is_some_and(|id| id != "*" && bounded_menu_visible_id(id))
        })
        .cloned()
        .collect();
    if concrete.len() > MENU_VISIBLE_MAX_GRANTS {
        BTreeSet::new()
    } else {
        concrete
    }
}

pub(crate) fn authorize_effective_work(
    request: &WorkContextRequest,
    access: &WorkAuthorizationRequest,
    facts: EffectiveAuthorityFacts,
    catalog: &PermissionCatalog,
    modules: &WorkModuleCatalog,
    now: i64,
) -> Result<AuthorizedWorkContext, BusinessError> {
    authorize_effective_work_tagged(request, access, facts, catalog, modules, now)
        .map_err(InitialAdmissionFailure::into_business)
}
pub(crate) fn authorize_effective_work_tagged(
    request: &WorkContextRequest,
    access: &WorkAuthorizationRequest,
    facts: EffectiveAuthorityFacts,
    catalog: &PermissionCatalog,
    modules: &WorkModuleCatalog,
    now: i64,
) -> Result<AuthorizedWorkContext, InitialAdmissionFailure> {
    if facts.iam.role.id != facts.selection.assignment().role
        || facts.iam.role.revision != facts.selection.role_revision()
    {
        return Err(authority_error("ROLE_UNAVAILABLE", "This role is unavailable.").into());
    }
    let evaluated = evaluate_current_iam_authority(&facts.iam, now)?;
    let expires_at = facts
        .selection
        .expires_at()
        .min(evaluated.fresh_until.unwrap_or(i64::MAX))
        .min(evaluated.emergency_until.unwrap_or(i64::MAX));
    let command_iam = current_iam_metadata(request, &facts, &evaluated);
    let permissions = evaluated.permissions;
    let effective_modules = modules.effective_modules(
        &facts.iam.role.id,
        &facts.selection.assignment().modules,
        &permissions,
        facts.beta,
    );
    if facts.beta && !beta_destination_allowed(&access.destination, access.api) {
        return Err(authority_error(
            "BETA_CAPABILITY_UNAVAILABLE",
            "This capability is not part of the public beta.",
        )
        .into());
    }
    if access
        .module
        .as_ref()
        .is_some_and(|module| !effective_modules.contains(module))
    {
        return Err(authority_error(
            "MODULE_UNAVAILABLE",
            "This module is unavailable for the current role.",
        )
        .into());
    }
    let scope = if facts.selection.workspace().department_id.is_some() {
        "department"
    } else if facts.selection.workspace().branch_id.is_some() {
        "branch"
    } else {
        "holding"
    };
    let raw_permissions: BTreeSet<String> = permissions.into_iter().collect();
    let mut permissions = catalog
        .definitions()
        .iter()
        .filter(|p| {
            catalog.allows_current_permissions_in_edition(
                &p.id,
                scope,
                true,
                &raw_permissions,
                facts.edition,
            )
        })
        .map(|p| p.id.clone())
        .collect::<BTreeSet<_>>();
    permissions.extend(concrete_menu_visible_permissions(
        &raw_permissions,
        catalog,
        scope,
        facts.edition,
    ));
    if !access.permission.is_satisfied_by(&permissions) {
        return Err(InitialAdmissionFailure::PermissionRequired(
            authority_error(
                "PERMISSION_REQUIRED",
                "Your selected role does not grant this permission.",
            ),
        ));
    }
    let mut person_user_ids: BTreeSet<_> = facts.iam.aliases.into_iter().collect();
    person_user_ids.insert(request.user_id.clone());
    let context = AuthorizedWorkContext {
        prepared_holding_token: None,
        admitted_access: access.clone(),
        selected_unit: None,
        selected_request: None,
        #[cfg(feature = "directory-ldaps")]
        directory_administration: None,
        holding_id: request.holding_id.clone(),
        user_id: request.user_id.clone(),
        session_id: request.session_id.clone(),
        person_id: facts
            .iam
            .member
            .as_ref()
            .and_then(|m| m.person_id.clone())
            .or(facts.iam.fallback_person_id),
        principal_id: facts
            .iam
            .member
            .as_ref()
            .map(|m| m.principal_id.clone())
            .unwrap_or_else(|| format!("local:{}", request.user_id.as_str())),
        identity_version: facts.iam.member.as_ref().map_or(0, |m| m.version),
        hr_appointment_version: evaluated.hr_appointment_version,
        emergency_until: evaluated.emergency_until,
        grantable_permissions: facts.iam.role.grantable_permissions,
        beta: facts.beta,
        edition: facts.edition,
        selection: facts.selection,
        permissions,
        modules: effective_modules,
        person_user_ids,
        expires_at,
        command_iam,
    };
    context.require_current_time(now)?;
    Ok(context)
}

/// Pure current IAM evaluation for retained original-source operations that do
/// not own an interactive Work selection (for example reviewed invitations).
/// This produces facts, never a sealed permission-bearing Work context.
pub(crate) fn evaluate_current_iam_authority(
    facts: &CurrentIamAuthorityFacts,
    now: i64,
) -> Result<EvaluatedIamAuthority, BusinessError> {
    if facts.role.id.is_empty()
        || facts.role.revision < 1
        || facts
            .role
            .scopes
            .iter()
            .any(|s| !matches!(s.as_str(), "holding" | "branch" | "department" | "platform"))
    {
        return Err(authority_error(
            "ROLE_UNAVAILABLE",
            "This role is unavailable.",
        ));
    }
    // TS `createIamAuthority` parity (queued path mirrors the same
    // decisions in `adapters::queued_iam_authority`): suspension is
    // status-only (member version 0 is legal, `identityVersion`
    // defaults to 0), directory freshness is the sole source of
    // `freshUntil`, and emergency elevation lives only in
    // `emergency_until` — it never contributes to `fresh_until`.
    let mut fresh_until: Option<i64> = None;
    if let Some(member) = &facts.member {
        if !member.active {
            return Err(authority_error(
                "IDENTITY_SUSPENDED",
                "This identity no longer has access to this company.",
            ));
        }
        if member.login_policy == LoginPolicy::Directory {
            let deadline = member
                .directory_observed_at
                .checked_add(300000)
                .ok_or_else(|| {
                    authority_error(
                        "DIRECTORY_ACCESS_UNAVAILABLE",
                        "Your directory access needs a successful refresh. Contact your administrator.",
                    )
                })?;
            if !member.directory_enabled
                || !member.directory_connection_active
                || member.directory_provenance_current != Some(true)
                || member.directory_observed_at > now
                || deadline <= now
            {
                return Err(authority_error(
                    "DIRECTORY_ACCESS_UNAVAILABLE",
                    "Your directory access needs a successful refresh. Contact your administrator.",
                ));
            }
            fresh_until = Some(deadline);
        }
        if member.login_policy == LoginPolicy::Emergency {
            facts
                .emergency_until
                .filter(|until| *until > now)
                .ok_or_else(|| {
                    authority_error(
                        "EMERGENCY_ACCESS_REQUIRED",
                        "Verify MFA and activate a temporary emergency session in account security.",
                    )
                })?;
        }
    }
    let appointment = facts.hr.as_ref().filter(|hr| {
        hr.version > 0
            && hr.active_person
            && hr.unmerged_person
            && hr.active_engagement
            && hr.person_user_id.is_some()
            && hr.same_person_as_principal
    });
    let permissions = effective_authority_permissions(
        &facts.role.id,
        &facts.role.permissions,
        appointment.is_some(),
    );
    Ok(EvaluatedIamAuthority {
        permissions,
        hr_appointment_version: appointment.map(|hr| hr.version),
        emergency_until: facts
            .member
            .as_ref()
            .filter(|m| m.login_policy == LoginPolicy::Emergency)
            .and(facts.emergency_until),
        fresh_until,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        permission_catalog::{
            PermissionAvailability, PermissionEdition, PermissionMetadata, PermissionNamespace,
        },
        work_admission::BusinessRoleModules,
        work_context::{CurrentWorkSelection, WorkAssignmentFact, WorkScopeKind, WorkspaceLineageFact},
    };
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, RecordId, UserId};

    fn member(login_policy: LoginPolicy, version: i64) -> EffectiveMemberFact {
        EffectiveMemberFact {
            active: true,
            login_policy,
            version,
            principal_id: "principal-1".into(),
            person_id: None,
            directory_enabled: true,
            directory_provenance_current: Some(true),
            directory_connection_active: true,
            directory_observed_at: 1_699_999_900_000,
        }
    }

    fn facts(member: Option<EffectiveMemberFact>) -> CurrentIamAuthorityFacts {
        CurrentIamAuthorityFacts {
            role: EffectiveRoleFact {
                id: "counter".into(),
                revision: 2,
                permissions: vec!["inventory.read".into()],
                grantable_permissions: vec![],
                scopes: vec!["holding".into()],
            },
            member,
            fallback_person_id: None,
            aliases: vec![],
            hr: None,
            emergency_until: None,
        }
    }

    const NOW: i64 = 1_700_000_000_000;

    #[test]
    fn active_member_with_version_zero_is_not_suspended() {
        // TS parity: suspension is status-only (`member.status !==
        // 'active'`); version 0 yields identityVersion 0, no denial.
        let evaluated =
            evaluate_current_iam_authority(&facts(Some(member(LoginPolicy::Local, 0))), NOW)
                .unwrap();
        assert_eq!(evaluated.permissions, vec!["inventory.read".to_string()]);
        assert_eq!(evaluated.fresh_until, None);
    }

    #[test]
    fn suspended_member_denies_with_exact_message() {
        let mut suspended = member(LoginPolicy::Local, 5);
        suspended.active = false;
        let error = evaluate_current_iam_authority(&facts(Some(suspended)), NOW).unwrap_err();
        assert_eq!(error.code, "IDENTITY_SUSPENDED");
        assert_eq!(
            error.message,
            "This identity no longer has access to this company."
        );
    }

    #[test]
    fn directory_freshness_is_the_only_fresh_until_source() {
        // Observed 100s ago: deadline = observed + 300k.
        let evaluated =
            evaluate_current_iam_authority(&facts(Some(member(LoginPolicy::Directory, 5))), NOW)
                .unwrap();
        assert_eq!(evaluated.fresh_until, Some(1_699_999_900_000 + 300_000));
    }

    #[test]
    fn directory_denial_carries_ts_exact_message() {
        // Observed 400s ago: stale under the 300s window.
        let mut stale = member(LoginPolicy::Directory, 5);
        stale.directory_observed_at = NOW - 400_000;
        let error = evaluate_current_iam_authority(&facts(Some(stale)), NOW).unwrap_err();
        assert_eq!(error.code, "DIRECTORY_ACCESS_UNAVAILABLE");
        assert_eq!(
            error.message,
            "Your directory access needs a successful refresh. Contact your administrator."
        );
    }

    #[test]
    fn emergency_never_contributes_to_fresh_until() {
        let mut emergency = facts(Some(member(LoginPolicy::Emergency, 5)));
        emergency.emergency_until = Some(NOW + 60_000);
        let evaluated = evaluate_current_iam_authority(&emergency, NOW).unwrap();
        assert_eq!(evaluated.emergency_until, Some(NOW + 60_000));
        assert_eq!(evaluated.fresh_until, None);
    }

    #[test]
    fn emergency_denial_carries_ts_exact_message() {
        let error =
            evaluate_current_iam_authority(&facts(Some(member(LoginPolicy::Emergency, 5))), NOW)
                .unwrap_err();
        assert_eq!(error.code, "EMERGENCY_ACCESS_REQUIRED");
        assert_eq!(
            error.message,
            "Verify MFA and activate a temporary emergency session in account security."
        );
        // Expired elevation denies identically.
        let mut expired = facts(Some(member(LoginPolicy::Emergency, 5)));
        expired.emergency_until = Some(NOW);
        let error = evaluate_current_iam_authority(&expired, NOW).unwrap_err();
        assert_eq!(error.code, "EMERGENCY_ACCESS_REQUIRED");
    }

    fn meta(
        id: &str,
        module: &str,
        scopes: Option<Vec<&str>>,
        availability: PermissionAvailability,
    ) -> PermissionMetadata {
        PermissionMetadata {
            id: id.into(),
            label: id.into(),
            module: module.into(),
            roles: vec!["counter".into()],
            conditions: vec![],
            risk: "normal".into(),
            availability,
            namespace: PermissionNamespace::Customer,
            permitted_scopes: scopes
                .map(|values| values.iter().map(|value| value.to_string()).collect()),
            identity_based: false,
            edition: PermissionEdition::Community,
        }
    }

    fn enterprise_meta(id: &str, module: &str) -> PermissionMetadata {
        let mut definition = meta(id, module, None, PermissionAvailability::Live);
        definition.edition = PermissionEdition::Enterprise;
        definition
    }

    fn catalog() -> PermissionCatalog {
        PermissionCatalog::new(vec![
            meta("inventory.read", "inventory", None, PermissionAvailability::Live),
            meta("finance.read", "finance", None, PermissionAvailability::Live),
            meta("sales.read", "sales", None, PermissionAvailability::Live),
            meta(
                "iam.read",
                "identity_access",
                None,
                PermissionAvailability::Live,
            ),
            meta(
                "iam.access.apply",
                "identity_access",
                None,
                PermissionAvailability::Live,
            ),
            meta(
                "scoped.read",
                "inventory",
                Some(vec!["branch", "department"]),
                PermissionAvailability::Live,
            ),
            meta(
                "holding.read",
                "inventory",
                Some(vec!["holding"]),
                PermissionAvailability::Live,
            ),
            meta(
                "preview.read",
                "inventory",
                None,
                PermissionAvailability::Preview,
            ),
            meta(
                "extension.custom.read",
                "extension",
                None,
                PermissionAvailability::Live,
            ),
            enterprise_meta("inventory.cost_price.read", "inventory"),
            enterprise_meta("enterprise_reports.read", "enterprise_reports"),
        ])
        .unwrap()
    }

    fn modules() -> WorkModuleCatalog {
        WorkModuleCatalog::new(vec![BusinessRoleModules {
            id: "counter".into(),
            modules: vec![
                "inventory".into(),
                "finance".into(),
                "extension".into(),
                "enterprise_reports".into(),
            ],
        }])
        .unwrap()
    }

    fn selection(
        role: &str,
        assigned: Vec<&str>,
        branch: Option<&str>,
        department: Option<&str>,
    ) -> CurrentWorkSelection {
        let (scope_kind, scope_node_id) = match (branch, department) {
            (_, Some(department)) => (
                WorkScopeKind::Department,
                Some(RecordId::new(department).unwrap()),
            ),
            (Some(branch), None) => (
                WorkScopeKind::Branch,
                Some(RecordId::new(branch).unwrap()),
            ),
            (None, None) => (WorkScopeKind::Holding, None),
        };
        CurrentWorkSelection {
            workspace: WorkspaceLineageFact {
                company_id: CompanyId::new("company-1").unwrap(),
                branch_id: branch.map(|value| RecordId::new(value).unwrap()),
                department_id: department.map(|value| RecordId::new(value).unwrap()),
                branch_slug: None,
                department_slug: None,
            },
            assignment: WorkAssignmentFact {
                id: AssignmentId::new("assignment-1").unwrap(),
                user_id: UserId::new("user-1").unwrap(),
                company_id: CompanyId::new("company-1").unwrap(),
                role: role.into(),
                modules: assigned.iter().map(|value| value.to_string()).collect(),
                scope_kind,
                scope_node_id,
                version: 2,
                valid_from: 0,
                valid_until: NOW + 3_600_000,
                revoked: false,
            },
            revision: 5,
            role_revision: 2,
            expires_at: NOW + 60_000,
        }
    }

    fn authority(
        role: &str,
        revision: i64,
        permissions: Vec<&str>,
        selection: CurrentWorkSelection,
        beta: bool,
    ) -> EffectiveAuthorityFacts {
        EffectiveAuthorityFacts {
            selection,
            iam: CurrentIamAuthorityFacts {
                role: EffectiveRoleFact {
                    id: role.into(),
                    revision,
                    permissions: permissions.iter().map(|value| value.to_string()).collect(),
                    grantable_permissions: vec![],
                    scopes: vec![
                        "holding".into(),
                        "branch".into(),
                        "department".into()
                    ],
                },
                member: None,
                fallback_person_id: None,
                aliases: vec![],
                hr: None,
                emergency_until: None,
            },
            beta,
            edition: PermissionEdition::Community,
        }
    }

    fn happy_facts() -> EffectiveAuthorityFacts {
        authority(
            "counter",
            2,
            vec!["inventory.read"],
            selection("counter", vec!["inventory"], None, None),
            false,
        )
    }

    fn owner_facts(assigned: Vec<&str>) -> EffectiveAuthorityFacts {
        authority(
            "holding_owner",
            2,
            vec!["iam.read", "iam.access.apply"],
            selection("holding_owner", assigned, None, None),
            false,
        )
    }

    fn work_request() -> WorkContextRequest {
        WorkContextRequest {
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_slug: None,
            department_slug: None,
            session_id: RecordId::new("session-1").unwrap(),
            user_id: UserId::new("user-1").unwrap(),
            session_expires_at: NOW + 60_000,
            expected: None,
            mutation: false,
        }
    }

    fn access_req(
        permission: WorkPermissionRequirement,
        module: Option<&str>,
        destination: &str,
        api: bool,
    ) -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission,
            module: module.map(|value| value.into()),
            destination: destination.into(),
            api,
        }
    }

    fn authorize(
        facts: EffectiveAuthorityFacts,
        access: &WorkAuthorizationRequest,
    ) -> Result<AuthorizedWorkContext, InitialAdmissionFailure> {
        authorize_effective_work_tagged(
            &work_request(),
            access,
            facts,
            &catalog(),
            &modules(),
            NOW,
        )
    }

    fn denied(
        facts: EffectiveAuthorityFacts,
        access: &WorkAuthorizationRequest,
    ) -> String {
        match authorize(facts, access) {
            Ok(_) => panic!("authorization must be denied"),
            Err(InitialAdmissionFailure::PermissionRequired(error))
            | Err(InitialAdmissionFailure::Other(error)) => error.code.to_string(),
        }
    }

    fn admitted(
        facts: EffectiveAuthorityFacts,
        access: &WorkAuthorizationRequest,
    ) -> AuthorizedWorkContext {
        match authorize(facts, access) {
            Ok(context) => context,
            Err(InitialAdmissionFailure::PermissionRequired(error))
            | Err(InitialAdmissionFailure::Other(error)) => panic!("denied: {}", error.code),
        }
    }

    #[test]
    fn happy_path_holding_scope_admits_granted_module_and_permission() {
        let access = access_req(
            WorkPermissionRequirement::Exact("inventory.read".into()),
            Some("inventory"),
            "/inventory",
            true,
        );
        let context = admitted(happy_facts(), &access);
        assert!(context.has_permission("inventory.read"));
        assert_eq!(context.modules(), ["inventory"]);
    }

    fn catalogue_authorize(
        facts: EffectiveAuthorityFacts,
        access: &WorkAuthorizationRequest,
    ) -> AuthorizedWorkContext {
        let catalog = PermissionCatalog::new(vec![
            meta("inventory.read", "inventory", None, PermissionAvailability::Live),
            meta(
                "catalogue.read",
                "catalogue",
                None,
                PermissionAvailability::Live,
            ),
        ])
        .unwrap();
        match authorize_effective_work_tagged(&work_request(), access, facts, &catalog, &modules(), NOW) {
            Ok(context) => context,
            Err(InitialAdmissionFailure::PermissionRequired(error))
            | Err(InitialAdmissionFailure::Other(error)) => panic!("denied: {}", error.code),
        }
    }

    #[test]
    fn catalogue_read_grants_catalogue_permission_and_module_stamps() {
        let facts = authority(
            "counter",
            2,
            vec!["inventory.read", "catalogue.read"],
            selection("counter", vec!["inventory"], None, None),
            false,
        );
        let access = access_req(
            WorkPermissionRequirement::Exact("catalogue.read".into()),
            Some("catalogue"),
            "/catalogue",
            true,
        );
        let context = catalogue_authorize(facts, &access);
        assert!(context.has_permission("catalogue.read"));
        assert_eq!(context.modules(), ["inventory", "catalogue"]);
    }

    #[test]
    fn without_catalogue_read_context_stamps_are_unchanged() {
        let access = access_req(
            WorkPermissionRequirement::Exact("inventory.read".into()),
            Some("inventory"),
            "/inventory",
            true,
        );
        let context = catalogue_authorize(happy_facts(), &access);
        assert!(!context.has_permission("catalogue.read"));
        assert_eq!(
            context.permissions.iter().cloned().collect::<Vec<_>>(),
            ["inventory.read"]
        );
        assert_eq!(context.modules(), ["inventory"]);
    }

    #[test]
    fn module_not_granted_denied_despite_held_permission() {
        let access = access_req(
            WorkPermissionRequirement::Exact("inventory.read".into()),
            Some("finance"),
            "/finance",
            true,
        );
        assert_eq!(denied(happy_facts(), &access), "MODULE_UNAVAILABLE");
    }

    #[test]
    fn holding_owner_with_identity_access_module_passes_people_grants_gate() {
        let access = access_req(
            WorkPermissionRequirement::Exact("iam.access.apply".into()),
            Some("identity_access"),
            "iam",
            true,
        );
        let context = admitted(owner_facts(vec!["identity_access", "finance"]), &access);
        assert!(context.has_permission("iam.access.apply"));
        assert!(context.modules().contains(&"identity_access".to_string()));
    }

    #[test]
    fn role_without_identity_access_module_still_module_unavailable() {
        let access = access_req(
            WorkPermissionRequirement::Exact("iam.access.apply".into()),
            Some("identity_access"),
            "iam",
            true,
        );
        assert_eq!(
            denied(owner_facts(vec!["people_payroll", "collaboration"]), &access),
            "MODULE_UNAVAILABLE"
        );
        assert_eq!(
            denied(owner_facts(vec!["iam"]), &access),
            "MODULE_UNAVAILABLE"
        );
    }

    #[test]
    fn permission_not_held_denied_as_permission_required() {
        let access = access_req(
            WorkPermissionRequirement::Exact("finance.read".into()),
            Some("inventory"),
            "/inventory",
            true,
        );
        match authorize(happy_facts(), &access) {
            Err(InitialAdmissionFailure::PermissionRequired(error)) => {
                assert_eq!(error.code, "PERMISSION_REQUIRED");
            }
            Err(InitialAdmissionFailure::Other(_)) => panic!("wrong failure tag"),
            Ok(_) => panic!("authorization must be denied"),
        }
    }

    #[test]
    fn permission_absent_from_catalogue_denied_despite_role_grant() {
        let facts = authority(
            "counter",
            2,
            vec!["ghost.read"],
            selection("counter", vec!["inventory"], None, None),
            false,
        );
        let access = access_req(
            WorkPermissionRequirement::Exact("ghost.read".into()),
            Some("inventory"),
            "/inventory",
            true,
        );
        assert_eq!(denied(facts, &access), "PERMISSION_REQUIRED");
    }

    fn menu_authorize(
        facts: EffectiveAuthorityFacts,
        access: &WorkAuthorizationRequest,
        wildcard: Option<PermissionMetadata>,
    ) -> Result<AuthorizedWorkContext, InitialAdmissionFailure> {
        let mut definitions = vec![meta(
            "inventory.read",
            "inventory",
            None,
            PermissionAvailability::Live,
        )];
        if let Some(wildcard) = wildcard {
            definitions.push(wildcard);
        }
        let catalog = PermissionCatalog::new(definitions).unwrap();
        authorize_effective_work_tagged(&work_request(), access, facts, &catalog, &modules(), NOW)
    }

    fn menu_wildcard() -> PermissionMetadata {
        meta(
            "agent.menu.visible:*",
            "agent",
            None,
            PermissionAvailability::Live,
        )
    }

    fn menu_facts(permissions: Vec<&str>) -> EffectiveAuthorityFacts {
        authority(
            "counter",
            2,
            permissions,
            selection("counter", vec!["inventory"], None, None),
            false,
        )
    }

    fn menu_access(permission: &str) -> WorkAuthorizationRequest {
        access_req(
            WorkPermissionRequirement::Exact(permission.into()),
            None,
            "/agent/supplementary-menus",
            true,
        )
    }

    fn menu_denied(result: Result<AuthorizedWorkContext, InitialAdmissionFailure>) -> String {
        match result {
            Ok(_) => panic!("authorization must be denied"),
            Err(InitialAdmissionFailure::PermissionRequired(error))
            | Err(InitialAdmissionFailure::Other(error)) => error.code.to_string(),
        }
    }

    #[test]
    fn menu_visible_concrete_retained_satisfies_requirement_and_stamps() {
        let facts = menu_facts(vec!["inventory.read", "agent.menu.visible:menu-1"]);
        let access = menu_access("agent.menu.visible:menu-1");
        let context = menu_authorize(facts, &access, Some(menu_wildcard())).unwrap();
        assert!(context.has_permission("agent.menu.visible:menu-1"));
        assert!(
            context
                .command_iam_metadata()
                .permissions
                .iter()
                .any(|permission| permission == "agent.menu.visible:menu-1")
        );
    }

    #[test]
    fn menu_visible_other_concrete_and_wildcard_alone_denied() {
        let facts = menu_facts(vec!["inventory.read", "agent.menu.visible:menu-1"]);
        let access = menu_access("agent.menu.visible:menu-2");
        assert_eq!(
            menu_denied(menu_authorize(facts, &access, Some(menu_wildcard()))),
            "PERMISSION_REQUIRED"
        );
        let facts = menu_facts(vec!["inventory.read", "agent.menu.visible:*"]);
        let access = menu_access("agent.menu.visible:menu-1");
        assert_eq!(
            menu_denied(menu_authorize(facts, &access, Some(menu_wildcard()))),
            "PERMISSION_REQUIRED"
        );
    }

    #[test]
    fn menu_visible_concrete_requires_live_admitted_wildcard() {
        let preview = meta(
            "agent.menu.visible:*",
            "agent",
            None,
            PermissionAvailability::Preview,
        );
        let facts = menu_facts(vec!["inventory.read", "agent.menu.visible:menu-1"]);
        let access = menu_access("agent.menu.visible:menu-1");
        assert_eq!(
            menu_denied(menu_authorize(facts.clone(), &access, Some(preview))),
            "PERMISSION_REQUIRED"
        );
        assert_eq!(
            menu_denied(menu_authorize(facts.clone(), &access, None)),
            "PERMISSION_REQUIRED"
        );
        let enterprise = enterprise_meta("agent.menu.visible:*", "agent");
        assert_eq!(
            menu_denied(menu_authorize(
                facts.clone(),
                &access,
                Some(enterprise.clone())
            )),
            "PERMISSION_REQUIRED"
        );
        let mut enterprise_facts = facts;
        enterprise_facts.edition = PermissionEdition::Enterprise;
        assert!(menu_authorize(enterprise_facts, &access, Some(enterprise)).is_ok());
    }

    #[test]
    fn menu_visible_concrete_bounds_and_oversize_fail_closed() {
        let long = format!("agent.menu.visible:{}", "x".repeat(181));
        for permission in ["agent.menu.visible:", "agent.menu.visible:has space"] {
            let facts = menu_facts(vec!["inventory.read", permission]);
            let access = menu_access(permission);
            assert_eq!(
                menu_denied(menu_authorize(facts, &access, Some(menu_wildcard()))),
                "PERMISSION_REQUIRED",
                "{permission}"
            );
        }
        let facts = menu_facts(vec!["inventory.read"]);
        let access = menu_access(&long);
        let mut facts = facts;
        facts.iam.role.permissions.push(long);
        assert_eq!(
            menu_denied(menu_authorize(facts, &access, Some(menu_wildcard()))),
            "PERMISSION_REQUIRED"
        );
        let mut facts = menu_facts(vec!["inventory.read"]);
        facts.iam.role.permissions = (0..513)
            .map(|index| format!("agent.menu.visible:menu-{index}"))
            .collect();
        let access = menu_access("agent.menu.visible:menu-0");
        assert_eq!(
            menu_denied(menu_authorize(facts, &access, Some(menu_wildcard()))),
            "PERMISSION_REQUIRED"
        );
    }

    #[test]
    fn menu_visible_concrete_respects_wildcard_scope() {
        let scoped = meta(
            "agent.menu.visible:*",
            "agent",
            Some(vec!["branch"]),
            PermissionAvailability::Live,
        );
        let access = menu_access("agent.menu.visible:menu-1");
        let holding = menu_facts(vec!["inventory.read", "agent.menu.visible:menu-1"]);
        assert_eq!(
            menu_denied(menu_authorize(holding, &access, Some(scoped.clone()))),
            "PERMISSION_REQUIRED"
        );
        let branch = authority(
            "counter",
            2,
            vec!["inventory.read", "agent.menu.visible:menu-1"],
            selection("counter", vec!["inventory"], Some("branch-1"), None),
            false,
        );
        assert!(menu_authorize(branch, &access, Some(scoped)).is_ok());
    }

    #[test]
    fn preview_permission_denied_despite_role_grant() {
        let facts = authority(
            "counter",
            2,
            vec!["preview.read"],
            selection("counter", vec!["inventory"], None, None),
            false,
        );
        let access = access_req(
            WorkPermissionRequirement::Exact("preview.read".into()),
            Some("inventory"),
            "/inventory",
            true,
        );
        assert_eq!(denied(facts, &access), "PERMISSION_REQUIRED");
    }

    #[test]
    fn any_of_denied_when_none_held_and_admitted_when_one_held() {
        let held = access_req(
            WorkPermissionRequirement::AnyOf(vec![
                "finance.read".into(),
                "inventory.read".into(),
            ]),
            Some("inventory"),
            "/inventory",
            true,
        );
        assert!(authorize(happy_facts(), &held).is_ok());
        let none = access_req(
            WorkPermissionRequirement::AnyOf(vec![
                "finance.read".into(),
                "sales.read".into(),
            ]),
            Some("inventory"),
            "/inventory",
            true,
        );
        assert_eq!(denied(happy_facts(), &none), "PERMISSION_REQUIRED");
    }

    #[test]
    fn permission_scope_matches_workspace_kind() {
        let permissions = vec!["scoped.read", "holding.read"];
        let cases: [(Option<&str>, Option<&str>, &str, bool); 6] = [
            (Some("branch-1"), None, "scoped.read", true),
            (Some("branch-1"), Some("department-1"), "scoped.read", true),
            (Some("branch-1"), Some("department-1"), "holding.read", false),
            (None, None, "holding.read", true),
            (None, None, "scoped.read", false),
            (Some("branch-1"), None, "holding.read", false),
        ];
        for (branch, department, permission, allowed) in cases {
            let facts = authority(
                "counter",
                2,
                permissions.clone(),
                selection("counter", vec!["inventory"], branch, department),
                false,
            );
            let access = access_req(
                WorkPermissionRequirement::Exact(permission.into()),
                Some("inventory"),
                "/inventory",
                true,
            );
            if allowed {
                assert!(authorize(facts, &access).is_ok(), "{permission}");
            } else {
                assert_eq!(denied(facts, &access), "PERMISSION_REQUIRED", "{permission}");
            }
        }
    }

    #[test]
    fn stale_role_revision_and_role_mismatch_denied() {
        let access = access_req(
            WorkPermissionRequirement::Exact("inventory.read".into()),
            Some("inventory"),
            "/inventory",
            true,
        );
        let stale = authority(
            "counter",
            3,
            vec!["inventory.read"],
            selection("counter", vec!["inventory"], None, None),
            false,
        );
        assert_eq!(denied(stale, &access), "ROLE_UNAVAILABLE");
        let mismatched = authority(
            "auditor",
            2,
            vec!["inventory.read"],
            selection("counter", vec!["inventory"], None, None),
            false,
        );
        assert_eq!(denied(mismatched, &access), "ROLE_UNAVAILABLE");
    }

    #[test]
    fn beta_empties_modules_and_blocks_non_beta_destination() {
        let with_module = access_req(
            WorkPermissionRequirement::Exact("inventory.read".into()),
            Some("inventory"),
            "billing",
            true,
        );
        let beta_facts = authority(
            "counter",
            2,
            vec!["inventory.read"],
            selection("counter", vec!["inventory"], None, None),
            true,
        );
        assert_eq!(denied(beta_facts, &with_module), "MODULE_UNAVAILABLE");
        let blocked = access_req(
            WorkPermissionRequirement::Exact("inventory.read".into()),
            Some("inventory"),
            "inventory",
            true,
        );
        let beta_facts = authority(
            "counter",
            2,
            vec!["inventory.read"],
            selection("counter", vec!["inventory"], None, None),
            true,
        );
        assert_eq!(
            denied(beta_facts, &blocked),
            "BETA_CAPABILITY_UNAVAILABLE"
        );
        let module_free = access_req(
            WorkPermissionRequirement::Exact("inventory.read".into()),
            None,
            "billing",
            true,
        );
        let beta_facts = authority(
            "counter",
            2,
            vec!["inventory.read"],
            selection("counter", vec!["inventory"], None, None),
            true,
        );
        let context = admitted(beta_facts, &module_free);
        assert!(context.modules().is_empty());
        assert!(context.has_permission("inventory.read"));
        assert!(context.beta());
    }

    #[test]
    fn destination_unchecked_outside_beta() {
        let access = access_req(
            WorkPermissionRequirement::Exact("inventory.read".into()),
            Some("inventory"),
            "unlisted/route",
            true,
        );
        assert!(authorize(happy_facts(), &access).is_ok());
    }

    #[test]
    fn selected_assignment_auto_satisfies_but_module_gate_still_applies() {
        let facts = || {
            authority(
                "counter",
                2,
                vec![],
                selection("counter", vec!["inventory"], None, None),
                false,
            )
        };
        let granted = access_req(
            WorkPermissionRequirement::SelectedAssignment,
            Some("inventory"),
            "/inventory",
            true,
        );
        let context = admitted(facts(), &granted);
        assert!(context.permissions.is_empty());
        assert_eq!(context.modules(), ["inventory"]);
        let ungranted = access_req(
            WorkPermissionRequirement::SelectedAssignment,
            Some("finance"),
            "/finance",
            true,
        );
        assert_eq!(denied(facts(), &ungranted), "MODULE_UNAVAILABLE");
        let module_free = access_req(
            WorkPermissionRequirement::SelectedAssignment,
            None,
            "/inventory",
            true,
        );
        assert!(authorize(facts(), &module_free).is_ok());
    }

    #[test]
    fn extension_grant_cannot_satisfy_core_permission() {
        let facts = || {
            authority(
                "counter",
                2,
                vec!["extension.custom.read"],
                selection("counter", vec!["extension"], None, None),
                false,
            )
        };
        let core_with_module = access_req(
            WorkPermissionRequirement::Exact("inventory.read".into()),
            Some("inventory"),
            "/inventory",
            true,
        );
        assert_eq!(denied(facts(), &core_with_module), "MODULE_UNAVAILABLE");
        let core_module_free = access_req(
            WorkPermissionRequirement::Exact("inventory.read".into()),
            None,
            "/inventory",
            true,
        );
        assert_eq!(
            denied(facts(), &core_module_free),
            "PERMISSION_REQUIRED"
        );
        let extension = access_req(
            WorkPermissionRequirement::Exact("extension.custom.read".into()),
            Some("extension"),
            "/extension",
            true,
        );
        let context = admitted(facts(), &extension);
        assert!(context.has_permission("extension.custom.read"));
        assert!(!context.has_permission("inventory.read"));
    }

    #[test]
    fn custom_role_modules_derive_from_module_permissions() {
        let with_module_permission = authority(
            "custom_auditor",
            2,
            vec!["module.inventory.read", "inventory.read"],
            selection("custom_auditor", vec![], None, None),
            false,
        );
        let access = access_req(
            WorkPermissionRequirement::Exact("inventory.read".into()),
            Some("inventory"),
            "/inventory",
            true,
        );
        let context = admitted(with_module_permission, &access);
        assert_eq!(context.modules(), ["inventory"]);
        let without_module_permission = authority(
            "custom_auditor",
            2,
            vec!["inventory.read"],
            selection("custom_auditor", vec![], None, None),
            false,
        );
        assert_eq!(
            denied(without_module_permission, &access),
            "MODULE_UNAVAILABLE"
        );
    }

    #[test]
    fn module_and_permission_gates_do_not_cross_check_catalogue_module() {
        let facts = authority(
            "counter",
            2,
            vec!["finance.read"],
            selection("counter", vec!["inventory"], None, None),
            false,
        );
        let access = access_req(
            WorkPermissionRequirement::Exact("finance.read".into()),
            Some("inventory"),
            "/inventory",
            true,
        );
        assert!(authorize(facts, &access).is_ok());
    }

    #[test]
    fn community_denies_enterprise_field_permission_per_app_module_and_field() {
        let facts = || {
            authority(
                "counter",
                2,
                vec!["inventory.read", "inventory.cost_price.read"],
                selection("counter", vec!["inventory"], None, None),
                false,
            )
        };
        for (module, destination) in [
            (Some("inventory"), "/inventory"),
            (Some("inventory"), "unlisted/route"),
            (None, "/inventory"),
            (None, "unlisted/route"),
        ] {
            let access = access_req(
                WorkPermissionRequirement::Exact("inventory.cost_price.read".into()),
                module,
                destination,
                true,
            );
            assert_eq!(denied(facts(), &access), "PERMISSION_REQUIRED");
        }
        let community = access_req(
            WorkPermissionRequirement::Exact("inventory.read".into()),
            Some("inventory"),
            "/inventory",
            true,
        );
        assert!(authorize(facts(), &community).is_ok());
    }

    #[test]
    fn enterprise_admits_enterprise_and_community_field_permissions() {
        let facts = || {
            let mut facts = authority(
                "counter",
                2,
                vec!["inventory.read", "inventory.cost_price.read"],
                selection("counter", vec!["inventory"], None, None),
                false,
            );
            facts.edition = PermissionEdition::Enterprise;
            facts
        };
        let enterprise = access_req(
            WorkPermissionRequirement::Exact("inventory.cost_price.read".into()),
            Some("inventory"),
            "/inventory",
            true,
        );
        let context = admitted(facts(), &enterprise);
        assert!(context.has_permission("inventory.cost_price.read"));
        let community = access_req(
            WorkPermissionRequirement::Exact("inventory.read".into()),
            Some("inventory"),
            "/inventory",
            true,
        );
        assert!(authorize(facts(), &community).is_ok());
    }

    #[test]
    fn enterprise_permission_still_requires_granted_module() {
        let access = access_req(
            WorkPermissionRequirement::Exact("enterprise_reports.read".into()),
            Some("enterprise_reports"),
            "/enterprise-reports",
            true,
        );
        let mut ungranted = authority(
            "counter",
            2,
            vec!["enterprise_reports.read"],
            selection("counter", vec!["inventory"], None, None),
            false,
        );
        ungranted.edition = PermissionEdition::Enterprise;
        assert_eq!(denied(ungranted, &access), "MODULE_UNAVAILABLE");
        let mut granted = authority(
            "counter",
            2,
            vec!["enterprise_reports.read"],
            selection("counter", vec!["enterprise_reports"], None, None),
            false,
        );
        granted.edition = PermissionEdition::Enterprise;
        assert!(authorize(granted, &access).is_ok());
        let community = authority(
            "counter",
            2,
            vec!["enterprise_reports.read"],
            selection("counter", vec!["enterprise_reports"], None, None),
            false,
        );
        assert_eq!(denied(community, &access), "PERMISSION_REQUIRED");
    }

    fn pms_authorize(
        permissions: Vec<&str>,
        access: &WorkAuthorizationRequest,
    ) -> AuthorizedWorkContext {
        let catalog = PermissionCatalog::new(vec![
            meta("pms.reservations", "pms", None, PermissionAvailability::Live),
            meta("pms.approve", "pms", None, PermissionAvailability::Live),
        ])
        .unwrap();
        let modules = WorkModuleCatalog::new(vec![BusinessRoleModules {
            id: "counter".into(),
            modules: vec!["pms".into()],
        }])
        .unwrap();
        let facts = authority(
            "counter",
            2,
            permissions,
            selection("counter", vec!["pms"], None, None),
            false,
        );
        match authorize_effective_work_tagged(&work_request(), access, facts, &catalog, &modules, NOW) {
            Ok(context) => context,
            Err(InitialAdmissionFailure::PermissionRequired(error))
            | Err(InitialAdmissionFailure::Other(error)) => panic!("denied: {}", error.code),
        }
    }

    #[test]
    fn staff_override_pair_requires_both_permissions() {
        let override_access = access_req(
            WorkPermissionRequirement::Exact("pms.approve".into()),
            Some("pms"),
            "/pms",
            true,
        );
        let approve_only = pms_authorize(vec!["pms.approve"], &override_access);
        assert!(approve_only.require_permission("pms.approve").is_ok());
        assert_eq!(
            approve_only.require_permission("pms.reservations").unwrap_err().code,
            "PERMISSION_REQUIRED"
        );
        let both = pms_authorize(vec!["pms.approve", "pms.reservations"], &override_access);
        assert!(both.require_permission("pms.approve").is_ok());
        assert!(both.require_permission("pms.reservations").is_ok());
        let plain_access = access_req(
            WorkPermissionRequirement::Exact("pms.reservations".into()),
            Some("pms"),
            "/pms",
            true,
        );
        let reservations_only = pms_authorize(vec!["pms.reservations"], &plain_access);
        assert!(reservations_only.require_permission("pms.reservations").is_ok());
        assert_eq!(
            reservations_only.require_permission("pms.approve").unwrap_err().code,
            "PERMISSION_REQUIRED"
        );
    }
}

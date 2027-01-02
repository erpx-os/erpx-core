//! Current authority facts. Only authorized_work owns the fresh transaction that
//! is allowed to mint a sealed context; these readers remain crate-private.
use crate::{
    adapters::postgres_work_context::PgWorkContextReader,
    application::work_context::inspect_current_work_selection,
    domain::{effective_authority::*, work_context::WorkContextRequest},
};
use super::deployment_edition::{
    PgDeploymentEditionReader, lock_deployment_edition_sources,
};
use crate::domain::permission_catalog::PermissionEdition;
use erpx_manage_erpx_server::public::{
    BetaPolicyReadPort, PgBetaPolicyReader, lock_beta_policy_sources,
};
use erpx_organization_server::public::{
    PgOrganizationAuthorityReader, lock_organization_authority_sources,
};
use erpx_people_payroll_server::public::identity_facts::{
    PgPeopleAuthorityReader, lock_people_authority_sources,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, FailureKind, RecordId, TimestampMillis, UserId,
};
use sqlx::{Connection, PgConnection, Row};

/// Must be the first operation of the coordinator's new SERIALIZABLE transaction.
/// LOCK utility statements do not establish its data snapshot. Holding every
/// policy source first covers inserted denials as well as updated known rows.
pub(crate) async fn lock_effective_authority_sources(
    connection: &mut PgConnection,
) -> Result<(), PgTransactionError<BusinessError>> {
    sqlx::query("LOCK TABLE assignments,iam_roles,iam_role_revisions,iam_members,iam_identities,iam_connections,iam_revoked_sessions,iam_emergency_sessions,active_work_contexts,iam_access_subjects,iam_access_invitations,um_attributes,um_values,um_groups,um_memberships,um_policies,um_attachments,um_candidates IN SHARE MODE").execute(&mut *connection).await?;
    super::directory_source_postgres::lock_sources(connection).await?;
    lock_organization_authority_sources(&mut *connection).await?;
    lock_people_authority_sources(&mut *connection).await?;
    lock_beta_policy_sources(connection).await?;
    lock_deployment_edition_sources(connection).await?;
    Ok(())
}

/// Check the complete source set acquired by `lock_effective_authority_sources`
/// on this connection, delegating foreign-table checks to their owners. This
/// does not acquire locks, include the separately fenced permission catalog,
/// prove when locks were acquired, or grant any selected actor authority.
pub async fn require_effective_authority_sources_held(
    connection: &mut PgConnection,
) -> Result<(), PgTransactionError<BusinessError>> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("IAM_EFFECTIVE_AUTHORITY_TRANSACTION_REQUIRED").into());
    }
    let held:bool=sqlx::query_scalar("SELECT count(DISTINCT relation)=21 FROM pg_locks WHERE pid=pg_backend_pid() AND locktype='relation' AND relation IN ('assignments'::regclass,'iam_roles'::regclass,'iam_role_revisions'::regclass,'iam_members'::regclass,'iam_identities'::regclass,'iam_connections'::regclass,'iam_revoked_sessions'::regclass,'iam_emergency_sessions'::regclass,'active_work_contexts'::regclass,'iam_access_subjects'::regclass,'iam_access_invitations'::regclass,'um_attributes'::regclass,'um_values'::regclass,'um_groups'::regclass,'um_memberships'::regclass,'um_policies'::regclass,'um_attachments'::regclass,'um_candidates'::regclass,'iam_directory_source_selections'::regclass,'iam_directory_observation_sources'::regclass,'deployment_editions'::regclass) AND granted AND mode IN ('ShareLock','ShareRowExclusiveLock','ExclusiveLock','AccessExclusiveLock')").fetch_one(&mut *connection).await?;
    if !held {
        return Err(PersistenceError::new("IAM_EFFECTIVE_AUTHORITY_LOCKS_REQUIRED").into());
    }
    erpx_organization_server::public::require_organization_authority_sources_held(&mut *connection)
        .await?;
    erpx_people_payroll_server::public::identity_facts::require_people_authority_sources_held(
        &mut *connection,
    )
    .await?;
    erpx_manage_erpx_server::public::require_beta_policy_sources_held(connection).await?;
    super::deployment_edition::require_deployment_edition_sources_held(connection).await?;
    Ok(())
}
struct SnapshotClock(i64);
impl Clock for SnapshotClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(self.0)
    }
}
fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "IAM_AUTHORITY_UNAVAILABLE",
        "Unable to read current authority.",
    )
}
pub(crate) async fn current_authority_facts(
    connection: &mut PgConnection,
    request: &WorkContextRequest,
    now: i64,
) -> Result<EffectiveAuthorityFacts, PgTransactionError<BusinessError>> {
    let fact = PgDeploymentEditionReader::new(&mut *connection)
        .company_deployment_edition(request.company_id.as_str())
        .await?;
    if fact.company_id != request.company_id.as_str() {
        return Err(unavailable().into());
    }
    current_authority_facts_with_edition(connection, request, now, fact.edition).await
}
pub async fn resolve_authorized_work_context(
    connection: &mut PgConnection,
    request: &WorkContextRequest,
    access: &WorkAuthorizationRequest,
    now: i64,
) -> Result<AuthorizedWorkContext, PgTransactionError<BusinessError>> {
    let facts = current_authority_facts(connection, request, now).await?;
    let mut context = crate::application::effective_authority::authorize_effective_work(
        request,
        access,
        facts,
        crate::adapters::permission_catalog::permission_catalog()?,
        crate::adapters::work_admission::work_module_catalog()?,
        now,
    )?;
    context.selected_unit =
        Some(super::selected_command_authority::selected_unit(connection).await?);
    context.selected_request = Some(request.clone());
    Ok(context)
}
async fn current_authority_facts_with_edition(
    connection: &mut PgConnection,
    request: &WorkContextRequest,
    now: i64,
    deployment_edition: PermissionEdition,
) -> Result<EffectiveAuthorityFacts, PgTransactionError<BusinessError>> {
    let selection = inspect_current_work_selection(
        &mut PgWorkContextReader::new(request.holding_id.clone(), &mut *connection),
        &SnapshotClock(now),
        request,
    )
    .await?;
    let iam = current_iam_authority_facts(
        connection,
        &IamAuthorityQuery {
            company_id: request.company_id.clone(),
            user_id: request.user_id.clone(),
            role: selection.assignment().role.clone(),
            session_id: Some(request.session_id.clone()),
        },
        now,
    )
    .await?;
    let beta = PgBetaPolicyReader::new(&mut *connection)
        .company_beta_policy(&request.company_id)
        .await?;
    if beta.company_id != request.company_id {
        return Err(unavailable().into());
    }
    Ok(EffectiveAuthorityFacts {
        selection,
        iam,
        beta: beta.enabled,
        edition: deployment_edition,
    })
}
fn role_index(companies: &[String], company_id: &str) -> Option<usize> {
    let exact: Vec<usize> = companies
        .iter()
        .enumerate()
        .filter_map(|(i, c)| (c == company_id).then_some(i))
        .collect();
    match exact.len() {
        1 => Some(exact[0]),
        0 if companies.len() == 1 => Some(0),
        _ => None,
    }
}
/// Current IAM facts only, with no selected Work context or business actor.
/// The caller must first retain the full policy source locks and prove its
/// original owner/assignment/review scope. Persistence errors remain retryable.
pub(crate) async fn current_iam_authority_facts(
    connection: &mut PgConnection,
    request: &IamAuthorityQuery,
    now: i64,
) -> Result<CurrentIamAuthorityFacts, PgTransactionError<BusinessError>> {
    let roles=sqlx::query("SELECT r.id,r.company_id,r.published_revision::bigint revision,v.permissions_json,v.grantable_json,v.scopes_json FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.company_id IN ('*',$1) AND r.id=$2 AND r.status='active'")
        .bind(request.company_id.as_str()).bind(&request.role).fetch_all(&mut *connection).await?;
    let companies: Vec<String> = roles
        .iter()
        .map(|r| r.try_get("company_id"))
        .collect::<Result<_, _>>()?;
    let role = &roles[role_index(&companies, request.company_id.as_str()).ok_or_else(unavailable)?];
    let role = EffectiveRoleFact {
        id: role.try_get("id")?,
        revision: role.try_get("revision")?,
        permissions: serde_json::from_value(role.try_get("permissions_json")?)
            .map_err(|_| unavailable())?,
        grantable_permissions: serde_json::from_value(role.try_get("grantable_json")?)
            .map_err(|_| unavailable())?,
        scopes: serde_json::from_value(role.try_get("scopes_json")?).map_err(|_| unavailable())?,
    };
    let member=sqlx::query("SELECT m.connection_id,m.status,m.login_policy,m.version::bigint version,m.principal_id,m.person_id,COALESCE(i.enabled,false) enabled,COALESCE(i.observed_at,0)::bigint observed_at,COALESCE(c.status='active',false) connection_active FROM iam_members m LEFT JOIN iam_identities i ON i.id=m.identity_id AND i.company_id=m.company_id AND i.user_id=m.user_id AND i.connection_id=m.connection_id LEFT JOIN iam_connections c ON c.id=m.connection_id AND c.company_id=m.company_id WHERE m.company_id=$1 AND m.user_id=$2")
        .bind(request.company_id.as_str()).bind(request.user_id.as_str()).fetch_optional(&mut *connection).await?;
    let source_current = if let Some(m) = member.as_ref() {
        if m.try_get::<&str, _>("login_policy")? == "directory" {
            let id = m
                .try_get::<Option<String>, _>("connection_id")?
                .ok_or_else(unavailable)?;
            Some(
                super::directory_source_postgres::require_member_observation(
                    connection,
                    &id,
                    request.company_id.as_str(),
                    m.try_get("observed_at")?,
                    now,
                )
                .await?,
            )
        } else {
            None
        }
    } else {
        None
    };
    let member = member
        .map(|m| -> Result<_, PgTransactionError<BusinessError>> {
            Ok(EffectiveMemberFact {
                active: m.try_get::<String, _>("status")? == "active",
                login_policy: match m.try_get::<String, _>("login_policy")?.as_str() {
                    "local" => LoginPolicy::Local,
                    "directory" => LoginPolicy::Directory,
                    "emergency" => LoginPolicy::Emergency,
                    _ => return Err(unavailable().into()),
                },
                version: m.try_get("version")?,
                principal_id: m.try_get("principal_id")?,
                person_id: m
                    .try_get::<Option<String>, _>("person_id")?
                    .map(RecordId::new)
                    .transpose()?,
                directory_enabled: m.try_get("enabled")?,
                directory_provenance_current: source_current,
                directory_connection_active: m.try_get("connection_active")?,
                directory_observed_at: m.try_get("observed_at")?,
            })
        })
        .transpose()?;
    let mut people = PgPeopleAuthorityReader::new(&mut *connection);
    let fallback_person = if member.as_ref().and_then(|m| m.person_id.as_ref()).is_none() {
        people
            .person_for_user(&request.company_id, &request.user_id)
            .await?
            .map(|p| p.person_id)
    } else {
        None
    };
    let person = member
        .as_ref()
        .and_then(|m| m.person_id.as_ref())
        .or(fallback_person.as_ref());
    let aliases = if let Some(person) = person {
        sqlx::query_scalar::<_, String>(
            "SELECT user_id FROM iam_members WHERE company_id=$1 AND person_id=$2 ORDER BY user_id",
        )
        .bind(request.company_id.as_str())
        .bind(person.as_str())
        .fetch_all(&mut *connection)
        .await?
        .into_iter()
        .map(UserId::new)
        .collect::<Result<Vec<_>, _>>()?
    } else {
        Vec::new()
    };
    let emergency_until=sqlx::query_scalar::<_,i64>("SELECT expires_at FROM iam_emergency_sessions WHERE company_id=$1 AND user_id=$2 AND session_id=$3").bind(request.company_id.as_str()).bind(request.user_id.as_str()).bind(request.session_id.as_ref().map(|id|id.as_str()).unwrap_or("")).fetch_optional(&mut *connection).await?;
    let seat = PgOrganizationAuthorityReader::new(&mut *connection)
        .current_hr_seat(&request.company_id, TimestampMillis::new(now))
        .await?;
    let hr = if let Some(seat) = seat {
        let person = PgPeopleAuthorityReader::new(&mut *connection)
            .person_subject(&request.company_id, &seat.person_id)
            .await?;
        if let Some(person) = person {
            let same = if let Some(user) = &person.user_id {
                sqlx::query_scalar::<_, bool>("SELECT COALESCE(iam_same_person($1,$2,$3),false)")
                    .bind(user.as_str())
                    .bind(request.user_id.as_str())
                    .bind(request.company_id.as_str())
                    .fetch_one(&mut *connection)
                    .await?
            } else {
                false
            };
            Some(HrAppointmentFact {
                version: seat.version,
                active_person: person.status == "active",
                unmerged_person: person.merged_into_id.is_none(),
                active_engagement: !person.active_engagements.is_empty(),
                person_user_id: person.user_id,
                same_person_as_principal: same,
            })
        } else {
            None
        }
    } else {
        None
    };
    Ok(CurrentIamAuthorityFacts {
        role,
        member,
        fallback_person_id: fallback_person,
        aliases,
        hr,
        emergency_until,
    })
}
#[cfg(test)]
mod tests {
    use super::role_index;
    use crate::adapters::deployment_edition::edition_from_stored;
    use crate::domain::permission_catalog::{
        PermissionAvailability, PermissionCatalog, PermissionEdition, PermissionMetadata,
        PermissionNamespace,
    };
    use std::collections::BTreeSet;

    fn meta(id: &str, edition: PermissionEdition) -> PermissionMetadata {
        PermissionMetadata {
            id: id.to_owned(),
            label: id.to_owned(),
            module: "test".to_owned(),
            roles: vec!["a".to_owned()],
            conditions: Vec::new(),
            risk: "normal".to_owned(),
            availability: PermissionAvailability::Live,
            namespace: PermissionNamespace::Customer,
            permitted_scopes: None,
            identity_based: false,
            edition,
        }
    }

    #[test]
    fn default_community_edition_denies_enterprise_permission() {
        let catalog = PermissionCatalog::new(vec![
            meta("community.read", PermissionEdition::Community),
            meta("enterprise.read", PermissionEdition::Enterprise),
        ])
        .unwrap();
        let granted = BTreeSet::from([
            "community.read".to_owned(),
            "enterprise.read".to_owned(),
        ]);
        assert!(PermissionEdition::Community.is_community());
        assert!(catalog.allows_current_permissions_in_edition(
            "community.read",
            "holding",
            true,
            &granted,
            PermissionEdition::Community,
        ));
        assert!(!catalog.allows_current_permissions_in_edition(
            "enterprise.read",
            "holding",
            true,
            &granted,
            PermissionEdition::Community,
        ));
        assert!(!catalog.allows_current_permissions(
            "enterprise.read",
            "holding",
            true,
            &granted,
        ));
        assert!(catalog.allows_current_permissions_in_edition(
            "enterprise.read",
            "holding",
            true,
            &granted,
            PermissionEdition::Enterprise,
        ));
    }

    #[test]
    fn missing_deployment_fact_resolves_to_community_and_denies() {
        let deployment = edition_from_stored(None).unwrap();
        let catalog = PermissionCatalog::new(vec![
            meta("community.read", PermissionEdition::Community),
            meta("enterprise.read", PermissionEdition::Enterprise),
        ])
        .unwrap();
        let granted = BTreeSet::from([
            "community.read".to_owned(),
            "enterprise.read".to_owned(),
        ]);
        assert!(deployment.is_community());
        assert!(!catalog.allows_current_permissions_in_edition(
            "enterprise.read",
            "holding",
            true,
            &granted,
            deployment,
        ));
    }

    fn companies(rows: &[&str]) -> Vec<String> {
        rows.iter().map(|c| (*c).to_owned()).collect()
    }

    #[test]
    fn company_role_shadows_inherited_role() {
        assert_eq!(role_index(&companies(&["*", "acme"]), "acme"), Some(1));
        assert_eq!(role_index(&companies(&["acme", "*"]), "acme"), Some(0));
    }

    #[test]
    fn single_role_row_keeps_allowed_access() {
        assert_eq!(role_index(&companies(&["*"]), "acme"), Some(0));
        assert_eq!(role_index(&companies(&["acme"]), "acme"), Some(0));
    }

    #[test]
    fn ambiguous_role_rows_fail_closed() {
        assert_eq!(role_index(&companies(&[]), "acme"), None);
        assert_eq!(role_index(&companies(&["acme", "acme"]), "acme"), None);
        assert_eq!(role_index(&companies(&["*", "*"]), "acme"), None);
        assert_eq!(role_index(&companies(&["*", "other"]), "acme"), None);
    }
}

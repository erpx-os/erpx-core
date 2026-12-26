use erpx_identity_access_server::public::permission_catalog::PermissionEdition;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

pub const TARGET_COMPANY_KEY: &str = "target_company_id";
pub const CROSS_COMPANY_PERMISSION: &str = "automation.cross_company.manage";

fn binding_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_ENTITLEMENT_BINDING_MISSING",
        "The persisted graph outbox intent does not bind a target company.",
    )
}

fn enterprise_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_ENTITLEMENT_ENTERPRISE_REQUIRED",
        "Cross-company automated effects require an Enterprise organization.",
    )
}

fn entitlement_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_ENTITLEMENT_REQUIRED",
        "Cross-company automated effects require an eligible manager or administrator entitlement.",
    )
}

fn edition_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_ENTITLEMENT_UNAVAILABLE",
        "Unable to verify the organization edition.",
    )
}

fn target_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_ENTITLEMENT_TARGET_UNAVAILABLE",
        "Unable to verify the cross-company target organization.",
    )
}

pub fn edition_from_stored(stored: Option<&str>) -> Result<PermissionEdition, BusinessError> {
    match stored {
        None => Ok(PermissionEdition::Community),
        Some("community") => Ok(PermissionEdition::Community),
        Some("enterprise") => Ok(PermissionEdition::Enterprise),
        Some(_) => Err(edition_unavailable()),
    }
}

pub fn bound_target(payload: &Value) -> Result<CompanyId, BusinessError> {
    payload
        .get(TARGET_COMPANY_KEY)
        .and_then(Value::as_str)
        .and_then(|target| CompanyId::new(target).ok())
        .ok_or_else(binding_missing)
}

pub fn effective_target(
    payload: &Value,
    source: &CompanyId,
) -> Result<CompanyId, BusinessError> {
    if !payload.is_object() {
        return Err(binding_missing());
    }
    match payload.get(TARGET_COMPANY_KEY) {
        None => Ok(source.clone()),
        Some(_) => bound_target(payload),
    }
}

pub fn require_dispatch(
    source: &CompanyId,
    target: &CompanyId,
    edition: PermissionEdition,
    entitled: bool,
) -> Result<(), BusinessError> {
    if source == target {
        return Ok(());
    }
    if !PermissionEdition::Enterprise.admits(edition) {
        return Err(enterprise_required());
    }
    if !entitled {
        return Err(entitlement_required());
    }
    Ok(())
}

fn org_entitled(edition: PermissionEdition) -> bool {
    edition == PermissionEdition::Enterprise
}

const ENTITLED_SQL: &str = "SELECT a.id FROM assignments a \
 JOIN iam_roles r ON r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active' \
 JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision \
 JOIN iam_permissions p ON p.id=$2 AND p.definition->>'availability'='live' \
 JOIN iam_members m ON m.company_id=a.company_id AND m.user_id=a.user_id \
 WHERE a.company_id=$1 AND a.role IN ('holding_owner','it_admin') AND a.scope_kind='holding' \
 AND (p.definition->'permittedScopes' IS NULL OR p.definition->'permittedScopes' @> jsonb_build_array('holding')) \
 AND a.revoked_at IS NULL \
 AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
 AND iam_principal_active(a.user_id,$1,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
 AND v.permissions_json @> jsonb_build_array($2) \
 FOR SHARE OF a,r,v,p,m";

const CHAIN_SQL: &str = "WITH RECURSIVE chain AS (\
 SELECT a.id,a.parent_id,ARRAY[a.id] AS path FROM assignments a WHERE a.id=$1 \
 UNION ALL SELECT p.id,p.parent_id,c.path||p.id FROM assignments p JOIN chain c ON p.id=c.parent_id \
 WHERE NOT p.id=ANY(c.path) AND cardinality(c.path)<32) \
 SELECT p.id FROM assignments p JOIN chain c ON c.id=p.id \
 WHERE iam_assignment_active($1,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
 AND EXISTS(SELECT 1 FROM chain r WHERE r.parent_id IS NULL) \
 AND NOT EXISTS(SELECT 1 FROM chain r WHERE cardinality(r.path)>=32) \
 FOR SHARE OF p";

const WITNESS_SQL: &[&str] = &[
    "SELECT 1 FROM assignments a JOIN iam_members m ON m.company_id=a.company_id AND m.user_id=a.user_id \
     JOIN iam_identities i ON i.id=m.identity_id AND i.company_id=m.company_id AND i.user_id=m.user_id \
     WHERE a.id=$1 FOR SHARE OF i",
    "SELECT 1 FROM assignments a JOIN iam_members m ON m.company_id=a.company_id AND m.user_id=a.user_id \
     JOIN iam_connections c ON c.id=m.connection_id AND c.company_id=m.company_id \
     WHERE a.id=$1 FOR SHARE OF c",
    "SELECT 1 FROM assignments a JOIN iam_members m ON m.company_id=a.company_id AND m.user_id=a.user_id \
     JOIN iam_connections c ON c.id=m.connection_id AND c.company_id=m.company_id \
     JOIN iam_directory_source_selections ds ON ds.connection_id=c.id AND ds.company_id=c.company_id \
     WHERE a.id=$1 FOR SHARE OF ds",
    "SELECT 1 FROM assignments a JOIN iam_members m ON m.company_id=a.company_id AND m.user_id=a.user_id \
     JOIN iam_connections c ON c.id=m.connection_id AND c.company_id=m.company_id \
     JOIN iam_directory_source_selections ds ON ds.connection_id=c.id AND ds.company_id=c.company_id \
     JOIN iam_directory_observation_sources os ON os.connection_id=ds.connection_id AND os.company_id=ds.company_id \
     WHERE a.id=$1 FOR SHARE OF os",
    "SELECT 1 FROM assignments a JOIN iam_members m ON m.company_id=a.company_id AND m.user_id=a.user_id \
     JOIN iam_access_subjects s ON s.company_id=a.company_id AND (s.user_id=a.user_id OR (s.person_id IS NOT NULL AND s.person_id=m.person_id)) \
     WHERE a.id=$1 FOR SHARE OF s",
    "SELECT 1 FROM assignments a JOIN iam_members m ON m.company_id=a.company_id AND m.user_id=a.user_id \
     JOIN iam_access_subjects s ON s.company_id=a.company_id AND (s.user_id=a.user_id OR (s.person_id IS NOT NULL AND s.person_id=m.person_id)) \
     JOIN iam_access_invitations inv ON inv.company_id=s.company_id AND inv.subject_id=s.id \
     WHERE a.id=$1 FOR SHARE OF inv",
    "SELECT 1 FROM assignments a \
     JOIN people_access_cutoffs x ON x.company_id=a.company_id AND people_person_user(a.company_id,x.person_id,a.user_id) \
     WHERE a.id=$1 FOR SHARE OF x",
    "SELECT 1 FROM assignments a \
     JOIN people_access_cutoffs x ON x.company_id=a.company_id AND people_person_user(a.company_id,x.person_id,a.user_id) \
     JOIN hr_people hp ON hp.company_id=x.company_id AND hp.id=x.person_id AND hp.user_id=a.user_id \
     WHERE a.id=$1 FOR SHARE OF hp",
    "SELECT 1 FROM assignments a \
     JOIN iam_roles ar ON ar.id=a.role AND ar.company_id IN ('*',a.company_id) AND ar.status='active' \
     WHERE a.id=$1 FOR SHARE OF ar",
    "SELECT 1 FROM assignments a \
     JOIN iam_roles ar ON ar.id=a.role AND ar.company_id IN ('*',a.company_id) AND ar.status='active' \
     JOIN iam_role_revisions av ON av.company_id=ar.company_id AND av.role_id=ar.id AND av.revision=ar.published_revision \
     WHERE a.id=$1 FOR SHARE OF av",
];

const RECHECK_SQL: &str =
    "SELECT iam_assignment_active($1,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";

const TARGET_SQL: &str = "SELECT id FROM organization_nodes WHERE id=$1 AND company_id=$1 \
 AND kind='company' AND status='active' FOR SHARE";

async fn require_company(connection: &mut PgConnection, company: &CompanyId) -> Result<(), Error> {
    let current: Option<String> = sqlx::query_scalar(TARGET_SQL)
        .bind(company.as_str())
        .fetch_optional(&mut *connection)
        .await?;
    if current.is_none() {
        return Err(target_unavailable().into());
    }
    Ok(())
}

async fn lock_witnesses(connection: &mut PgConnection, assignment_id: &str) -> Result<(), Error> {
    for witness in WITNESS_SQL.iter().copied() {
        sqlx::query_scalar::<_, i32>(witness)
            .bind(assignment_id)
            .fetch_all(&mut *connection)
            .await?;
    }
    Ok(())
}

async fn source_entitled(connection: &mut PgConnection, source: &CompanyId) -> Result<bool, Error> {
    let grants: Vec<String> = sqlx::query_scalar(ENTITLED_SQL)
        .bind(source.as_str())
        .bind(CROSS_COMPANY_PERMISSION)
        .fetch_all(&mut *connection)
        .await?;
    let mut seen: Vec<String> = Vec::new();
    for grant in grants {
        if seen.contains(&grant) {
            continue;
        }
        seen.push(grant.clone());
        let chain: Vec<String> = sqlx::query_scalar(CHAIN_SQL)
            .bind(&grant)
            .fetch_all(&mut *connection)
            .await?;
        if chain.is_empty() {
            continue;
        }
        let mut locked: Vec<String> = Vec::new();
        for ancestor in &chain {
            if locked.contains(ancestor) {
                continue;
            }
            locked.push(ancestor.clone());
            lock_witnesses(connection, ancestor).await?;
        }
        let active: Option<bool> = sqlx::query_scalar(RECHECK_SQL)
            .bind(&grant)
            .fetch_optional(&mut *connection)
            .await?;
        if active == Some(true) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub async fn require_dispatch_edition(
    connection: &mut PgConnection,
    source: &CompanyId,
    target: &CompanyId,
) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(edition_unavailable().into());
    }
    if source == target {
        return Ok(());
    }
    let stored: Option<String> =
        sqlx::query_scalar("SELECT edition FROM deployment_editions WHERE company_id=$1 FOR SHARE")
            .bind(source.as_str())
            .fetch_optional(&mut *connection)
            .await?;
    let edition = edition_from_stored(stored.as_deref())?;
    let entitled = org_entitled(edition) && source_entitled(connection, source).await?;
    require_dispatch(source, target, edition, entitled)?;
    require_company(connection, source).await?;
    require_company(connection, target).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn company(id: &str) -> CompanyId {
        CompanyId::new(id).unwrap()
    }

    #[test]
    fn stored_edition_defaults_to_community_and_fails_closed() {
        assert_eq!(
            edition_from_stored(None).unwrap(),
            PermissionEdition::Community
        );
        assert_eq!(
            edition_from_stored(Some("community")).unwrap(),
            PermissionEdition::Community
        );
        assert_eq!(
            edition_from_stored(Some("enterprise")).unwrap(),
            PermissionEdition::Enterprise
        );
        for stored in ["", "ENTERPRISE", "Enterprise", "admin", " enterprise"] {
            let error = edition_from_stored(Some(stored)).unwrap_err();
            assert_eq!(error.code, "GRAPH_ENTITLEMENT_UNAVAILABLE", "{stored}");
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
    }

    #[test]
    fn bound_target_reads_only_the_persisted_target_binding() {
        let same = serde_json::json!({"target_company_id": "company-1", "a": 2});
        assert_eq!(bound_target(&same).unwrap(), company("company-1"));
        let cross = serde_json::json!({"target_company_id": "company-2"});
        assert_eq!(bound_target(&cross).unwrap(), company("company-2"));
    }

    #[test]
    fn bound_target_denies_missing_or_malformed_bindings() {
        for payload in [
            serde_json::json!({"a": 2}),
            serde_json::json!({"target_company_id": 2}),
            serde_json::json!({"target_company_id": ""}),
            serde_json::json!({"target_company_id": "bad\tcompany"}),
            serde_json::json!([{"target_company_id": "company-1"}]),
            serde_json::json!("company-1"),
        ] {
            let error = bound_target(&payload).unwrap_err();
            assert_eq!(error.code, "GRAPH_ENTITLEMENT_BINDING_MISSING", "{payload}");
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
    }

    #[test]
    fn same_company_dispatch_stays_community() {
        let source = company("company-1");
        for edition in [PermissionEdition::Community, PermissionEdition::Enterprise] {
            for entitled in [false, true] {
                assert_eq!(
                    require_dispatch(&source, &source.clone(), edition, entitled),
                    Ok(())
                );
            }
        }
    }

    #[test]
    fn cross_company_dispatch_requires_enterprise_edition() {
        let source = company("company-1");
        let target = company("company-2");
        assert_eq!(
            require_dispatch(&source, &target, PermissionEdition::Enterprise, true),
            Ok(())
        );
        for entitled in [false, true] {
            let error =
                require_dispatch(&source, &target, PermissionEdition::Community, entitled)
                    .unwrap_err();
            assert_eq!(error.code, "GRAPH_ENTITLEMENT_ENTERPRISE_REQUIRED");
            assert_eq!(error.kind, FailureKind::Forbidden);
        }
    }

    #[test]
    fn cross_company_dispatch_requires_manager_entitlement() {
        let source = company("company-1");
        let target = company("company-2");
        let error = require_dispatch(&source, &target, PermissionEdition::Enterprise, false)
            .unwrap_err();
        assert_eq!(error.code, "GRAPH_ENTITLEMENT_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn cross_company_org_owned_after_creator_leaves() {
        let source = company("company-1");
        let target = company("company-2");
        assert_eq!(
            require_dispatch(
                &source,
                &source.clone(),
                PermissionEdition::Community,
                false
            ),
            Ok(())
        );
        assert_eq!(
            require_dispatch(&source, &target, PermissionEdition::Enterprise, true),
            Ok(())
        );
        let error = require_dispatch(&source, &target, PermissionEdition::Enterprise, false)
            .unwrap_err();
        assert_eq!(error.code, "GRAPH_ENTITLEMENT_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        let error = require_dispatch(&source, &target, PermissionEdition::Community, true)
            .unwrap_err();
        assert_eq!(error.code, "GRAPH_ENTITLEMENT_ENTERPRISE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn entitled_query_requires_holding_scoped_source_admin() {
        assert!(ENTITLED_SQL.contains("a.company_id=$1"));
        assert!(ENTITLED_SQL.contains("a.role IN ('holding_owner','it_admin')"));
        assert!(ENTITLED_SQL.contains("a.scope_kind='holding'"));
        assert!(ENTITLED_SQL.contains("a.revoked_at IS NULL"));
        assert!(ENTITLED_SQL.contains("v.permissions_json @> jsonb_build_array($2)"));
        assert!(ENTITLED_SQL.contains("p.definition->>'availability'='live'"));
    }

    #[test]
    fn entitled_query_locks_witness_rows_against_permission_changes() {
        assert!(ENTITLED_SQL.contains("SELECT a.id FROM assignments a"));
        assert!(ENTITLED_SQL.contains("JOIN iam_roles r ON r.id=a.role"));
        assert!(ENTITLED_SQL.contains("r.company_id IN ('*',a.company_id) AND r.status='active'"));
        assert!(ENTITLED_SQL.contains("v.revision=r.published_revision"));
        assert!(ENTITLED_SQL.contains("FOR SHARE OF a,r,v,p,m"));
        assert!(!ENTITLED_SQL.contains("LIMIT 1"));
    }

    #[test]
    fn entitled_query_locks_every_witness_without_limit() {
        assert!(!ENTITLED_SQL.contains("LIMIT"));
        assert!(ENTITLED_SQL.contains("FOR SHARE OF a,r,v,p,m"));
        let witnesses = WITNESS_SQL.join(" ");
        assert!(witnesses.contains("JOIN iam_access_subjects s"));
        assert!(witnesses.contains("JOIN iam_access_invitations inv"));
    }

    #[test]
    fn locking_clauses_never_name_nullable_outer_join_aliases() {
        assert!(!ENTITLED_SQL.contains("LEFT JOIN"), "{ENTITLED_SQL}");
        assert!(ENTITLED_SQL.ends_with("FOR SHARE OF a,r,v,p,m"), "{ENTITLED_SQL}");
        assert!(!CHAIN_SQL.contains("LEFT JOIN"), "{CHAIN_SQL}");
        assert!(CHAIN_SQL.ends_with("FOR SHARE OF p"), "{CHAIN_SQL}");
        for witness in WITNESS_SQL {
            assert!(!witness.contains("LEFT JOIN"), "{witness}");
            assert!(witness.contains("FOR SHARE OF "), "{witness}");
            assert_eq!(witness.matches("FOR SHARE OF").count(), 1, "{witness}");
        }
    }

    #[test]
    fn chain_revalidates_ancestors_in_the_locking_statement() {
        assert!(CHAIN_SQL.contains("iam_assignment_active($1,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"));
        assert!(CHAIN_SQL.contains("EXISTS(SELECT 1 FROM chain r WHERE r.parent_id IS NULL)"));
        assert!(CHAIN_SQL.contains("NOT EXISTS(SELECT 1 FROM chain r WHERE cardinality(r.path)>=32)"));
        assert!(RECHECK_SQL.contains("iam_assignment_active($1,"));
    }

    #[test]
    fn target_query_requires_active_company_in_same_holding() {
        assert!(TARGET_SQL.contains("FROM organization_nodes WHERE id=$1 AND company_id=$1"));
        assert!(TARGET_SQL.contains("kind='company' AND status='active' FOR SHARE"));
        let error = target_unavailable();
        assert_eq!(error.code, "GRAPH_ENTITLEMENT_TARGET_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn entitled_chain_lock_covers_every_ancestor_grant() {
        assert!(CHAIN_SQL.contains("WITH RECURSIVE chain AS"));
        assert!(CHAIN_SQL.contains("p.id=c.parent_id"));
        assert!(CHAIN_SQL.contains("cardinality(c.path)<32"));
        assert!(CHAIN_SQL.contains("JOIN chain c ON c.id=p.id"));
        assert!(CHAIN_SQL.contains("FOR SHARE OF p"));
    }

    #[test]
    fn lock_witnesses_cover_principal_suspension_and_ancestor_roles() {
        let witnesses = WITNESS_SQL.join(" ");
        for subject in [
            "JOIN iam_identities i ON i.id=m.identity_id AND i.company_id=m.company_id AND i.user_id=m.user_id",
            "JOIN iam_directory_source_selections ds ON ds.connection_id=c.id AND ds.company_id=c.company_id",
            "JOIN iam_directory_observation_sources os ON os.connection_id=ds.connection_id AND os.company_id=ds.company_id",
            "JOIN iam_access_subjects s ON s.company_id=a.company_id AND (s.user_id=a.user_id OR (s.person_id IS NOT NULL AND s.person_id=m.person_id))",
            "JOIN iam_access_invitations inv ON inv.company_id=s.company_id AND inv.subject_id=s.id",
            "JOIN people_access_cutoffs x ON x.company_id=a.company_id AND people_person_user(a.company_id,x.person_id,a.user_id)",
            "JOIN hr_people hp ON hp.company_id=x.company_id AND hp.id=x.person_id AND hp.user_id=a.user_id",
            "JOIN iam_connections c ON c.id=m.connection_id AND c.company_id=m.company_id",
            "JOIN iam_roles ar ON ar.id=a.role AND ar.company_id IN ('*',a.company_id) AND ar.status='active'",
            "JOIN iam_role_revisions av ON av.company_id=ar.company_id AND av.role_id=ar.id AND av.revision=ar.published_revision",
        ] {
            assert!(witnesses.contains(subject), "{subject}");
        }
        for alias in ["i", "c", "ds", "os", "s", "inv", "x", "hp", "ar", "av"] {
            assert!(
                WITNESS_SQL.iter().any(|w| w.ends_with(&format!("FOR SHARE OF {alias}"))),
                "{alias}"
            );
        }
        assert!(!CHAIN_SQL.contains("iam_connections cn"));
    }

    #[test]
    fn entitled_query_revalidates_current_contract_and_locks_suspension_witness() {
        assert!(ENTITLED_SQL.contains("JOIN iam_members m ON m.company_id=a.company_id AND m.user_id=a.user_id"));
        assert!(ENTITLED_SQL.contains("FOR SHARE OF a,r,v,p,m"));
        assert!(ENTITLED_SQL.contains("p.definition->'permittedScopes' IS NULL OR p.definition->'permittedScopes' @> jsonb_build_array('holding')"));
        assert!(WITNESS_SQL.join(" ").contains("JOIN iam_members m ON m.company_id=a.company_id AND m.user_id=a.user_id"));
        assert!(CHAIN_SQL.contains("FOR SHARE OF p"));
    }

    #[test]
    fn entitled_query_fails_closed_on_company_mismatch_and_creator_departure() {
        assert!(ENTITLED_SQL.contains("a.company_id=$1"));
        assert!(ENTITLED_SQL.contains("iam_principal_active(a.user_id,$1,"));
        assert!(ENTITLED_SQL.contains("v.permissions_json @> jsonb_build_array($2)"));
        assert!(ENTITLED_SQL.contains("a.revoked_at IS NULL"));
        assert!(!ENTITLED_SQL.contains("a.user_id=$"));
        assert!(org_entitled(PermissionEdition::Enterprise));
        assert!(!org_entitled(PermissionEdition::Community));
    }

    #[test]
    fn forged_scope_fields_cannot_smuggle_a_cross_company_effect() {
        let source = company("company-1");
        let decoy = serde_json::json!({
            "company_id": "company-1",
            "source_company_id": "company-1",
            "target_company_id": "company-2"
        });
        let forged = bound_target(&decoy).unwrap();
        assert_eq!(forged, company("company-2"));
        let error = require_dispatch(
            &source,
            &forged,
            PermissionEdition::Community,
            org_entitled(PermissionEdition::Community),
        )
        .unwrap_err();
        assert_eq!(error.code, "GRAPH_ENTITLEMENT_ENTERPRISE_REQUIRED");
        let duplicate: Value = serde_json::from_str(
            r#"{"target_company_id":"company-1","target_company_id":"company-2"}"#,
        )
        .unwrap();
        assert_eq!(bound_target(&duplicate).unwrap(), company("company-2"));
        assert!(require_dispatch(
            &source,
            &bound_target(&duplicate).unwrap(),
            PermissionEdition::Community,
            false,
        )
        .is_err());
        for near in ["Company-1", "company-1 ", " company-1"] {
            let payload = serde_json::json!({"target_company_id": near});
            let target = bound_target(&payload).unwrap();
            assert_ne!(target, source, "{near}");
            let error = require_dispatch(
                &source,
                &target,
                PermissionEdition::Community,
                org_entitled(PermissionEdition::Community),
            )
            .unwrap_err();
            assert_eq!(error.code, "GRAPH_ENTITLEMENT_ENTERPRISE_REQUIRED", "{near}");
        }
        let nested = serde_json::json!({"target": {"target_company_id": "company-1"}});
        assert_eq!(
            bound_target(&nested).unwrap_err().code,
            "GRAPH_ENTITLEMENT_BINDING_MISSING"
        );
    }

    #[test]
    fn revoked_edition_denies_cross_company_but_keeps_same_company_open() {
        let source = company("company-1");
        let target = company("company-2");
        let enterprise = edition_from_stored(Some("enterprise")).unwrap();
        assert_eq!(
            require_dispatch(&source, &target, enterprise, org_entitled(enterprise)),
            Ok(())
        );
        for stored in [Some("community"), None] {
            let edition = edition_from_stored(stored).unwrap();
            let error =
                require_dispatch(&source, &target, edition, org_entitled(edition)).unwrap_err();
            assert_eq!(error.code, "GRAPH_ENTITLEMENT_ENTERPRISE_REQUIRED", "{stored:?}");
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(
                require_dispatch(&source, &source.clone(), edition, org_entitled(edition)),
                Ok(())
            );
        }
        let error = edition_from_stored(Some("ENTERPRISE")).unwrap_err();
        assert_eq!(error.code, "GRAPH_ENTITLEMENT_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn effective_target_defaults_absent_binding_to_trusted_source_only() {
        let source = company("company-1");
        let unbound = serde_json::json!({
            "company_id": "company-2",
            "source_company_id": "company-2",
            "a": 2
        });
        assert_eq!(
            bound_target(&unbound).unwrap_err().code,
            "GRAPH_ENTITLEMENT_BINDING_MISSING"
        );
        let target = effective_target(&unbound, &source).unwrap();
        assert_eq!(target, source);
        assert_eq!(
            require_dispatch(&source, &target, PermissionEdition::Community, false),
            Ok(())
        );
        let cross = serde_json::json!({"target_company_id": "company-2"});
        assert_eq!(effective_target(&cross, &source).unwrap(), company("company-2"));
        let error = require_dispatch(
            &source,
            &effective_target(&cross, &source).unwrap(),
            PermissionEdition::Community,
            false,
        )
        .unwrap_err();
        assert_eq!(error.code, "GRAPH_ENTITLEMENT_ENTERPRISE_REQUIRED");
        assert_eq!(
            require_dispatch(
                &source,
                &effective_target(&cross, &source).unwrap(),
                PermissionEdition::Enterprise,
                org_entitled(PermissionEdition::Enterprise),
            ),
            Ok(())
        );
        for payload in [
            serde_json::json!({"target_company_id": 2}),
            serde_json::json!({"target_company_id": ""}),
            serde_json::json!({"target_company_id": "bad\tcompany"}),
            serde_json::json!([{"target_company_id": "company-1"}]),
            serde_json::json!("company-1"),
        ] {
            let error = effective_target(&payload, &source).unwrap_err();
            assert_eq!(error.code, "GRAPH_ENTITLEMENT_BINDING_MISSING", "{payload}");
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
    }
}

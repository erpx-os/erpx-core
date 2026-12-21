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

const ENTITLED_SQL: &str = "SELECT a.id FROM assignments a \
 JOIN iam_roles r ON r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active' \
 JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision \
 JOIN iam_permissions p ON p.id=$2 AND p.definition->>'availability'='live' \
 WHERE a.company_id=$1 AND a.role IN ('holding_owner','it_admin') AND a.scope_kind='holding' \
 AND a.revoked_at IS NULL \
 AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
 AND iam_principal_active(a.user_id,$1,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
 AND v.permissions_json @> jsonb_build_array($2) \
 LIMIT 1 FOR SHARE OF a,r,v,p";

const CHAIN_SQL: &str = "WITH RECURSIVE chain AS (\
 SELECT a.id,a.parent_id,ARRAY[a.id] AS path FROM assignments a WHERE a.id=$1 \
 UNION ALL SELECT p.id,p.parent_id,c.path||p.id FROM assignments p JOIN chain c ON p.id=c.parent_id \
 WHERE NOT p.id=ANY(c.path) AND cardinality(c.path)<32) \
 SELECT p.id FROM assignments p JOIN chain c ON c.id=p.id FOR SHARE OF p";

async fn source_entitled(connection: &mut PgConnection, source: &CompanyId) -> Result<bool, Error> {
    let grant: Option<String> = sqlx::query_scalar(ENTITLED_SQL)
        .bind(source.as_str())
        .bind(CROSS_COMPANY_PERMISSION)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(grant) = grant else {
        return Ok(false);
    };
    let chain: Vec<String> = sqlx::query_scalar(CHAIN_SQL)
        .bind(&grant)
        .fetch_all(&mut *connection)
        .await?;
    Ok(!chain.is_empty())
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
    let entitled = edition == PermissionEdition::Enterprise
        && source_entitled(connection, source).await?;
    require_dispatch(source, target, edition, entitled)?;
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
        assert!(ENTITLED_SQL.contains("LIMIT 1 FOR SHARE OF a,r,v,p"));
    }

    #[test]
    fn entitled_chain_lock_covers_every_ancestor_grant() {
        assert!(CHAIN_SQL.contains("WITH RECURSIVE chain AS"));
        assert!(CHAIN_SQL.contains("p.id=c.parent_id"));
        assert!(CHAIN_SQL.contains("cardinality(c.path)<32"));
        assert!(CHAIN_SQL.contains("JOIN chain c ON c.id=p.id FOR SHARE OF p"));
    }

    #[test]
    fn cross_company_dispatch_requires_manager_admin_entitlement() {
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
    fn entitled_query_fails_closed_on_company_mismatch() {
        assert!(ENTITLED_SQL.contains("a.company_id=$1"));
        assert!(ENTITLED_SQL.contains("iam_principal_active(a.user_id,$1,"));
        assert!(ENTITLED_SQL.contains("v.permissions_json @> jsonb_build_array($2)"));
        assert!(ENTITLED_SQL.contains("a.revoked_at IS NULL"));
        assert!(!ENTITLED_SQL.contains("a.user_id=$"));
    }
}

use crate::domain::permission_catalog::PermissionEdition;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{Connection, PgConnection};

#[derive(Clone, Debug)]
pub(crate) struct DeploymentEditionFact {
    pub company_id: String,
    pub edition: PermissionEdition,
}
pub(crate) fn edition_from_stored(
    stored: Option<&str>,
) -> Result<PermissionEdition, BusinessError> {
    match stored {
        None => Ok(PermissionEdition::Community),
        Some("community") => Ok(PermissionEdition::Community),
        Some("enterprise") => Ok(PermissionEdition::Enterprise),
        Some(_) => Err(BusinessError::new(
            FailureKind::Unavailable,
            "IAM_AUTHORITY_UNAVAILABLE",
            "Unable to read current authority.",
        )),
    }
}
pub(crate) async fn lock_deployment_edition_sources(
    connection: &mut PgConnection,
) -> Result<(), PgTransactionError<BusinessError>> {
    if !connection.is_in_transaction() {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "TRANSACTION_REQUIRED",
            "A caller transaction is required.",
        )
        .into());
    }
    sqlx::query("LOCK TABLE deployment_editions IN SHARE MODE")
        .execute(connection)
        .await?;
    Ok(())
}
pub(crate) async fn require_deployment_edition_sources_held(
    connection: &mut PgConnection,
) -> Result<(), PgTransactionError<BusinessError>> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("DEPLOYMENT_EDITION_TRANSACTION_REQUIRED").into());
    }
    let held: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pg_locks WHERE pid=pg_backend_pid() AND locktype='relation' AND relation='deployment_editions'::regclass AND granted AND mode IN ('ShareLock','ShareRowExclusiveLock','ExclusiveLock','AccessExclusiveLock'))").fetch_one(connection).await?;
    if !held {
        return Err(PersistenceError::new("DEPLOYMENT_EDITION_LOCK_REQUIRED").into());
    }
    Ok(())
}
pub(crate) struct PgDeploymentEditionReader<'c> {
    connection: &'c mut PgConnection,
}
impl<'c> PgDeploymentEditionReader<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }
    pub(crate) async fn company_deployment_edition(
        &mut self,
        company_id: &str,
    ) -> Result<DeploymentEditionFact, PgTransactionError<BusinessError>> {
        if !self.connection.is_in_transaction() {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "TRANSACTION_REQUIRED",
                "A caller transaction is required.",
            )
            .into());
        }
        let stored: Option<String> = sqlx::query_scalar(
            "SELECT edition FROM deployment_editions WHERE company_id=$1",
        )
        .bind(company_id)
        .fetch_optional(&mut *self.connection)
        .await?;
        Ok(DeploymentEditionFact {
            company_id: company_id.to_owned(),
            edition: edition_from_stored(stored.as_deref())?,
        })
    }
}
pub(crate) async fn queued_deployment_edition(
    connection: &mut PgConnection,
    company_id: &str,
) -> Result<PermissionEdition, PgTransactionError<BusinessError>> {
    if !connection.is_in_transaction() {
        return Ok(PermissionEdition::Community);
    }
    Ok(PgDeploymentEditionReader::new(&mut *connection)
        .company_deployment_edition(company_id)
        .await?
        .edition)
}
#[cfg(test)]
mod tests {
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
    fn missing_row_defaults_to_community() {
        assert_eq!(
            super::edition_from_stored(None).unwrap(),
            PermissionEdition::Community
        );
        assert_eq!(
            super::edition_from_stored(Some("community")).unwrap(),
            PermissionEdition::Community
        );
    }

    #[test]
    fn stored_values_require_exact_match_and_fail_closed() {
        assert_eq!(
            super::edition_from_stored(Some("enterprise")).unwrap(),
            PermissionEdition::Enterprise
        );
        for stored in ["", "ENTERPRISE", "Enterprise", "admin", " enterprise", "ent"] {
            assert!(super::edition_from_stored(Some(stored)).is_err());
        }
    }

    #[test]
    fn missing_fact_denies_granted_enterprise_permission() {
        let deployment = super::edition_from_stored(None).unwrap();
        let catalog = PermissionCatalog::new(vec![
            meta("community.read", PermissionEdition::Community),
            meta("enterprise.read", PermissionEdition::Enterprise),
        ])
        .unwrap();
        let granted = BTreeSet::from([
            "community.read".to_owned(),
            "enterprise.read".to_owned(),
        ]);
        assert!(catalog.allows_current_permissions_in_edition(
            "community.read",
            "holding",
            true,
            &granted,
            deployment,
        ));
        assert!(!catalog.allows_current_permissions_in_edition(
            "enterprise.read",
            "holding",
            true,
            &granted,
            deployment,
        ));
    }

    #[test]
    fn verified_enterprise_fact_admits_enterprise_and_community() {
        let deployment = super::edition_from_stored(Some("enterprise")).unwrap();
        let catalog = PermissionCatalog::new(vec![
            meta("community.read", PermissionEdition::Community),
            meta("enterprise.read", PermissionEdition::Enterprise),
        ])
        .unwrap();
        let granted = BTreeSet::from([
            "community.read".to_owned(),
            "enterprise.read".to_owned(),
        ]);
        assert!(catalog.allows_current_permissions_in_edition(
            "community.read",
            "holding",
            true,
            &granted,
            deployment,
        ));
        assert!(catalog.allows_current_permissions_in_edition(
            "enterprise.read",
            "holding",
            true,
            &granted,
            deployment,
        ));
    }
}

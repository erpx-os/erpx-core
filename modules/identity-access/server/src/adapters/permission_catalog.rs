use crate::domain::permission_catalog::{PermissionCatalog, PermissionMetadata};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::sync::OnceLock;
static CATALOG: OnceLock<Result<PermissionCatalog, BusinessError>> = OnceLock::new();
pub fn permission_catalog() -> Result<&'static PermissionCatalog, BusinessError> {
    CATALOG
        .get_or_init(|| {
            let definitions: Vec<PermissionMetadata> = serde_json::from_str(include_str!(
                "../../resources/permissions.v1.json"
            ))
            .map_err(|_| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "PERMISSION_CATALOG_INVALID",
                    "The permission catalog is invalid.",
                )
            })?;
            PermissionCatalog::new(definitions)
        })
        .as_ref()
        .map_err(Clone::clone)
}
pub fn permission_for_roles(roles: &[&str]) -> String {
    permission_catalog()
        .map(|catalog| catalog.permission_for_roles(roles))
        .unwrap_or_else(|_| "unavailable".to_owned())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::permission_catalog::{PermissionAvailability, PermissionNamespace};

    #[test]
    fn shipped_catalog_contains_catalogue_read_without_a_built_in_role() {
        let catalog = permission_catalog().unwrap();
        let definition = catalog.definition("catalogue.read").unwrap();
        assert_eq!(definition.module, "catalogue");
        assert_eq!(definition.availability, PermissionAvailability::Live);
        assert_eq!(definition.namespace, PermissionNamespace::Customer);
        assert!(definition.roles.is_empty());
        assert!(catalog.allows_current_permissions(
            "catalogue.read",
            "holding",
            true,
            &["catalogue.read".to_owned()].into_iter().collect(),
        ));
        assert!(!catalog.allows_current_permissions(
            "catalogue.read",
            "holding",
            true,
            &std::collections::BTreeSet::new(),
        ));
    }

    #[test]
    fn catalogue_entry_preserves_first_match_role_sets() {
        assert_eq!(
            permission_for_roles(&["holding_owner"]),
            "manage_erpx.access"
        );
        assert_eq!(permission_for_roles(&[]), "preview.brand");
    }
}

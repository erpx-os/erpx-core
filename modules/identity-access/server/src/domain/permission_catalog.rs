use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PermissionAvailability {
    Live,
    Preview,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PermissionNamespace {
    Customer,
    Platform,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PermissionEdition {
    Community,
    Enterprise,
}
impl Default for PermissionEdition {
    fn default() -> Self {
        Self::Community
    }
}
impl PermissionEdition {
    pub fn is_community(&self) -> bool {
        *self == Self::Community
    }
    pub fn admits(self, deployment: Self) -> bool {
        deployment == Self::Enterprise || self == Self::Community
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PermissionMetadata {
    pub id: String,
    pub label: String,
    pub module: String,
    pub roles: Vec<String>,
    pub conditions: Vec<String>,
    pub risk: String,
    pub availability: PermissionAvailability,
    pub namespace: PermissionNamespace,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permitted_scopes: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub identity_based: bool,
    #[serde(default, skip_serializing_if = "PermissionEdition::is_community")]
    pub edition: PermissionEdition,
}
#[derive(Clone, Debug)]
pub struct PermissionCatalog {
    definitions: Vec<PermissionMetadata>,
}
impl PermissionCatalog {
    pub fn new(definitions: Vec<PermissionMetadata>) -> Result<Self, BusinessError> {
        let mut ids = BTreeSet::new();
        if definitions.is_empty()
            || definitions.iter().any(|d| {
                d.id.is_empty()
                    || d.id.chars().count() > 200
                    || !ids.insert(&d.id)
                    || !matches!(d.risk.as_str(), "normal" | "privileged")
                    || d.permitted_scopes.as_ref().is_some_and(|scopes| {
                        scopes.iter().any(|scope| {
                            !matches!(
                                scope.as_str(),
                                "holding" | "branch" | "department" | "platform"
                            )
                        })
                    })
            })
        {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PERMISSION_CATALOG_INVALID",
                "The permission catalog is invalid.",
            ));
        }
        Ok(Self { definitions })
    }
    pub fn definitions(&self) -> &[PermissionMetadata] {
        &self.definitions
    }
    pub fn definition(&self, id: &str) -> Option<&PermissionMetadata> {
        self.definitions.iter().find(|p| p.id == id)
    }
    /// Mirror of TS `permissionForRoles`: first customer-namespace definition
    /// whose role set exactly equals the deduped input role set, else
    /// `"unavailable"`. No availability filter. Caller-side special cases
    /// (for example `it_admin` mapping to `ai.manage` in TS
    /// `companyAuthority`) are not applied here.
    pub fn permission_for_roles(&self, roles: &[&str]) -> String {
        let key: BTreeSet<&str> = roles.iter().copied().collect();
        self.definitions
            .iter()
            .find(|p| {
                p.namespace == PermissionNamespace::Customer
                    && p.roles.iter().map(String::as_str).collect::<BTreeSet<_>>() == key
            })
            .map(|p| p.id.clone())
            .unwrap_or_else(|| "unavailable".to_owned())
    }
    /// The current published IAM list is mandatory; this never falls back to a role name.
    pub fn allows_current_permissions(
        &self,
        id: &str,
        workspace_kind: &str,
        identity_present: bool,
        permissions: &BTreeSet<String>,
    ) -> bool {
        self.allows_current_permissions_in_edition(
            id,
            workspace_kind,
            identity_present,
            permissions,
            PermissionEdition::Community,
        )
    }
    pub fn allows_current_permissions_in_edition(
        &self,
        id: &str,
        workspace_kind: &str,
        identity_present: bool,
        permissions: &BTreeSet<String>,
        deployment: PermissionEdition,
    ) -> bool {
        self.definition(id).is_some_and(|p| {
            p.availability == PermissionAvailability::Live
                && p.edition.admits(deployment)
                && p.permitted_scopes
                    .as_ref()
                    .is_none_or(|scopes| scopes.iter().any(|scope| scope == workspace_kind))
                && if p.identity_based {
                    identity_present
                } else {
                    permissions.contains(id)
                }
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn meta(id: &str, namespace: PermissionNamespace, roles: &[&str]) -> PermissionMetadata {
        PermissionMetadata {
            id: id.to_owned(),
            label: id.to_owned(),
            module: "test".to_owned(),
            roles: roles.iter().map(|r| (*r).to_owned()).collect(),
            conditions: Vec::new(),
            risk: "normal".to_owned(),
            availability: PermissionAvailability::Live,
            namespace,
            permitted_scopes: None,
            identity_based: false,
            edition: PermissionEdition::Community,
        }
    }

    fn make_catalog(definitions: Vec<PermissionMetadata>) -> PermissionCatalog {
        PermissionCatalog::new(definitions).unwrap()
    }

    #[test]
    fn first_customer_exact_set_wins_after_dedupe_and_sort_on_both_sides() {
        let catalog = make_catalog(vec![
            meta("first", PermissionNamespace::Customer, &["b", "a", "a"]),
            meta("second", PermissionNamespace::Customer, &["a", "b"]),
        ]);
        assert_eq!(catalog.permission_for_roles(&["a", "b"]), "first");
        assert_eq!(catalog.permission_for_roles(&["b", "a", "b"]), "first");
    }

    #[test]
    fn platform_namespace_and_non_exact_role_sets_never_match() {
        let catalog = make_catalog(vec![
            meta("platform.only", PermissionNamespace::Platform, &["a", "b"]),
            meta("customer.ab", PermissionNamespace::Customer, &["a", "b"]),
        ]);
        // The earlier platform entry is skipped; the customer entry wins.
        assert_eq!(catalog.permission_for_roles(&["b", "a"]), "customer.ab");
        // Subset, superset, and unknown sets fall back instead of matching.
        assert_eq!(catalog.permission_for_roles(&["a"]), "unavailable");
        assert_eq!(
            catalog.permission_for_roles(&["a", "b", "c"]),
            "unavailable"
        );
        assert_eq!(catalog.permission_for_roles(&["unknown"]), "unavailable");
        let platform_only = make_catalog(vec![meta(
            "platform.only",
            PermissionNamespace::Platform,
            &["a"],
        )]);
        assert_eq!(platform_only.permission_for_roles(&["a"]), "unavailable");
    }

    #[test]
    fn empty_roles_match_first_empty_customer_entry_without_availability_filter() {
        let mut preview_empty = meta("empty.first", PermissionNamespace::Customer, &[]);
        preview_empty.availability = PermissionAvailability::Preview;
        let catalog = make_catalog(vec![
            preview_empty,
            meta("empty.second", PermissionNamespace::Customer, &[]),
        ]);
        assert_eq!(catalog.permission_for_roles(&[]), "empty.first");
        let no_empty = make_catalog(vec![meta(
            "nonempty",
            PermissionNamespace::Customer,
            &["a"],
        )]);
        assert_eq!(no_empty.permission_for_roles(&[]), "unavailable");
    }

    #[test]
    fn enterprise_permission_denied_in_community_and_admitted_in_enterprise() {
        let mut enterprise = meta("enterprise.read", PermissionNamespace::Customer, &["a"]);
        enterprise.edition = PermissionEdition::Enterprise;
        let catalog = make_catalog(vec![
            meta("community.read", PermissionNamespace::Customer, &["a"]),
            enterprise,
        ]);
        let granted = std::collections::BTreeSet::from([
            "community.read".to_owned(),
            "enterprise.read".to_owned(),
        ]);
        assert!(catalog.allows_current_permissions(
            "community.read",
            "holding",
            true,
            &granted
        ));
        assert!(!catalog.allows_current_permissions(
            "enterprise.read",
            "holding",
            true,
            &granted
        ));
        assert!(catalog.allows_current_permissions_in_edition(
            "enterprise.read",
            "holding",
            true,
            &granted,
            PermissionEdition::Enterprise,
        ));
        assert!(catalog.allows_current_permissions_in_edition(
            "community.read",
            "holding",
            true,
            &granted,
            PermissionEdition::Enterprise,
        ));
    }

    #[test]
    fn missing_edition_deserializes_as_community() {
        let definition: PermissionMetadata = serde_json::from_str(
            r#"{"id":"legacy.read","label":"Legacy","module":"test","roles":["a"],"conditions":[],"risk":"normal","availability":"live","namespace":"customer"}"#,
        )
        .unwrap();
        assert_eq!(definition.edition, PermissionEdition::Community);
        assert!(!serde_json::to_string(&definition)
            .unwrap()
            .contains("edition"));
        let enterprise: PermissionMetadata = serde_json::from_str(
            r#"{"id":"ent.read","label":"Enterprise","module":"test","roles":["a"],"conditions":[],"risk":"normal","availability":"live","namespace":"customer","edition":"enterprise"}"#,
        )
        .unwrap();
        assert_eq!(enterprise.edition, PermissionEdition::Enterprise);
    }
}

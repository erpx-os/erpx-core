use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BusinessRoleModules {
    pub id: String,
    pub modules: Vec<String>,
}
#[derive(Clone, Debug)]
pub struct WorkModuleCatalog {
    definitions: Vec<BusinessRoleModules>,
}
impl WorkModuleCatalog {
    pub fn new(definitions: Vec<BusinessRoleModules>) -> Result<Self, BusinessError> {
        let mut ids = BTreeSet::new();
        if definitions.is_empty()
            || definitions.iter().any(|d| {
                d.id.is_empty()
                    || !ids.insert(&d.id)
                    || d.modules.is_empty()
                    || d.modules.iter().any(String::is_empty)
            })
        {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "WORK_MODULE_CATALOG_INVALID",
                "The work module catalog is invalid.",
            ));
        }
        Ok(Self { definitions })
    }
    pub fn definitions(&self) -> &[BusinessRoleModules] {
        &self.definitions
    }
    pub fn effective_modules(
        &self,
        role: &str,
        assigned: &[String],
        permissions: &[String],
        beta: bool,
    ) -> Vec<String> {
        let mut modules = if beta {
            Vec::new()
        } else if role.starts_with("custom_") {
            unique(permissions.iter().filter_map(|p| {
                p.strip_prefix("module.")
                    .map(|p| p.split('.').next().unwrap_or_default().to_owned())
            }))
        } else if let Some(definition) = self.definitions.iter().find(|d| d.id == role) {
            assigned
                .iter()
                .filter(|id| definition.modules.contains(id))
                .cloned()
                .collect()
        } else {
            assigned.to_vec()
        };
        let mut modules = if permissions
            .iter()
            .any(|p| p == "module.people_payroll.read")
        {
            modules.push("people_payroll".into());
            unique(modules)
        } else {
            modules.retain(|id| id != "people_payroll");
            modules
        };
        if permissions.iter().any(|p| p == "catalogue.read") {
            modules.push("catalogue".into());
            unique(modules)
        } else {
            modules.retain(|id| id != "catalogue");
            modules
        }
    }
}
fn unique(values: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    values
        .into_iter()
        .filter(|v| seen.insert(v.clone()))
        .collect()
}
/// Trusted composition supplies the actual matched route, without a leading slash.
/// This beta restriction never supplies a permission or bypasses record policy.
pub fn beta_destination_allowed(destination: &str, api: bool) -> bool {
    if destination.chars().any(char::is_control) {
        return false;
    }
    let s: Vec<&str> = destination.split('/').collect();
    let prefix = |base: &str| destination == base || destination.starts_with(&format!("{base}/"));
    let one_id = |root: &str| s.len() == 2 && s[0] == root && !s[1].is_empty();
    if !api {
        return destination == "people/organization"
            || matches!(
                destination,
                "home" | "feed" | "work" | "people" | "settings" | "inbox"
            )
            || ["requests", "handbook", "expenses", "staff-tasks"]
                .iter()
                .any(|root| destination == *root || one_id(root))
            || one_id("posts");
    }
    if [
        "people/organization",
        "messaging",
        "beta",
        "billing",
        "requests",
        "service-teams",
        "handbook",
        "ai-providers",
        "expenses",
        "staff-tasks",
        "branding",
        "pos",
    ]
    .iter()
    .any(|base| prefix(base))
    {
        return true;
    }
    if matches!(
        destination,
        "work/summary"
            | "work/card-preferences"
            | "assignments/active"
            | "companies/active"
            | "catalog/verify"
            | "workspace/query"
            | "workspace/submission"
            | "agent/supplementary-menus"
    ) {
        return true;
    }
    match s.as_slice() {
        ["flows", "expense" | "request" | "staff_task", id] => !id.is_empty(),
        ["people", "directory"] => true,
        ["people", "directory", id] => !id.is_empty(),
        ["people", "directory", id, "status" | "grant" | "revoke"] => !id.is_empty(),
        ["posts", id] => !id.is_empty(),
        [
            "posts",
            id,
            "task" | "task-source" | "ai-drafts" | "revisions",
        ] => !id.is_empty(),
        ["approvals", id, "reroute"] => !id.is_empty(),
        ["staff", "people" | "settings" | "levels" | "notifications"] => true,
        ["staff", "levels", id] => !id.is_empty(),
        ["staff", "engagements", id, "level"]
        | ["staff", "departments", id, "head"]
        | ["staff", "notifications", id, "read"] => !id.is_empty(),
        ["uploads"] => true,
        ["uploads", id, "content"] | ["attachments", id, "content" | "derivatives"] => {
            !id.is_empty()
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{BusinessRoleModules, WorkModuleCatalog, beta_destination_allowed};

    fn stamp_catalog() -> WorkModuleCatalog {
        WorkModuleCatalog::new(vec![
            BusinessRoleModules {
                id: "finance_preparer".into(),
                modules: vec!["finance".into()],
            },
            BusinessRoleModules {
                id: "counter".into(),
                modules: vec!["inventory".into(), "finance".into()],
            },
        ])
        .unwrap()
    }

    #[test]
    fn catalogue_read_stamps_catalogue_module() {
        let catalog = stamp_catalog();
        assert_eq!(
            catalog.effective_modules(
                "finance_preparer",
                &["finance".to_owned()],
                &["finance.read".to_owned(), "catalogue.read".to_owned()],
                false,
            ),
            ["finance", "catalogue"]
        );
        assert_eq!(
            catalog.effective_modules(
                "custom_catalogue_reader",
                &[],
                &["catalogue.read".to_owned()],
                false,
            ),
            ["catalogue"]
        );
    }

    #[test]
    fn without_catalogue_read_modules_are_unchanged() {
        let catalog = stamp_catalog();
        assert_eq!(
            catalog.effective_modules(
                "finance_preparer",
                &["finance".to_owned()],
                &["finance.read".to_owned()],
                false,
            ),
            ["finance"]
        );
        assert_eq!(
            catalog.effective_modules(
                "counter",
                &["inventory".to_owned(), "finance".to_owned()],
                &["inventory.read".to_owned(), "finance.read".to_owned()],
                false,
            ),
            ["inventory", "finance"]
        );
    }

    #[test]
    fn catalogue_module_without_catalogue_read_is_stripped() {
        let catalog = stamp_catalog();
        assert_eq!(
            catalog.effective_modules(
                "unknown_role",
                &["finance".to_owned(), "catalogue".to_owned()],
                &["finance.read".to_owned()],
                false,
            ),
            ["finance"]
        );
    }

    fn sales_catalog() -> WorkModuleCatalog {
        WorkModuleCatalog::new(vec![
            BusinessRoleModules {
                id: "sales_operator".into(),
                modules: vec![
                    "sales".into(),
                    "crm".into(),
                    "customer_360".into(),
                    "inventory".into(),
                    "support".into(),
                    "ecommerce".into(),
                ],
            },
            BusinessRoleModules {
                id: "sales_manager".into(),
                modules: vec![
                    "sales".into(),
                    "crm".into(),
                    "customer_360".into(),
                    "customer_authority".into(),
                    "inventory".into(),
                    "support".into(),
                    "marketing".into(),
                    "ecommerce".into(),
                ],
            },
            BusinessRoleModules {
                id: "finance_preparer".into(),
                modules: vec!["finance".into()],
            },
            BusinessRoleModules {
                id: "purchasing_operator".into(),
                modules: vec!["procurement".into(), "inventory".into()],
            },
        ])
        .unwrap()
    }

    #[test]
    fn sales_roles_ecommerce_requires_assignment_intersection() {
        let catalog = sales_catalog();
        assert_eq!(
            catalog.effective_modules(
                "sales_operator",
                &["sales".to_owned(), "ecommerce".to_owned()],
                &["commerce.read".to_owned(), "commerce.sales".to_owned()],
                false,
            ),
            ["sales", "ecommerce"]
        );
        assert_eq!(
            catalog.effective_modules(
                "sales_manager",
                &[
                    "ecommerce".to_owned(),
                    "marketing".to_owned(),
                    "finance".to_owned()
                ],
                &["commerce.read".to_owned()],
                false,
            ),
            ["ecommerce", "marketing"]
        );
        assert_eq!(
            catalog.effective_modules(
                "sales_operator",
                &["sales".to_owned()],
                &[
                    "commerce.read".to_owned(),
                    "commerce.sales".to_owned(),
                    "module.sales.read".to_owned()
                ],
                false,
            ),
            ["sales"]
        );
        assert!(
            catalog
                .effective_modules(
                    "sales_manager",
                    &[],
                    &["commerce.read".to_owned()],
                    false,
                )
                .is_empty()
        );
        assert_eq!(
            catalog.effective_modules(
                "finance_preparer",
                &["ecommerce".to_owned(), "finance".to_owned()],
                &["finance.read".to_owned()],
                false,
            ),
            ["finance"]
        );
        assert!(
            catalog
                .effective_modules(
                    "purchasing_operator",
                    &["ecommerce".to_owned()],
                    &["commerce.read".to_owned()],
                    false,
                )
                .is_empty()
        );
    }

    #[test]
    fn ecommerce_beta_and_permission_stamps_unchanged() {
        let catalog = sales_catalog();
        assert!(
            catalog
                .effective_modules(
                    "sales_operator",
                    &["ecommerce".to_owned(), "sales".to_owned()],
                    &["commerce.read".to_owned()],
                    true,
                )
                .is_empty()
        );
        assert_eq!(
            catalog.effective_modules(
                "sales_manager",
                &["ecommerce".to_owned()],
                &[
                    "catalogue.read".to_owned(),
                    "module.people_payroll.read".to_owned()
                ],
                true,
            ),
            ["people_payroll", "catalogue"]
        );
        assert_eq!(
            catalog.effective_modules(
                "sales_operator",
                &["ecommerce".to_owned()],
                &["catalogue.read".to_owned()],
                false,
            ),
            ["ecommerce", "catalogue"]
        );
        assert_eq!(
            catalog.effective_modules(
                "sales_manager",
                &["ecommerce".to_owned(), "people_payroll".to_owned()],
                &["module.people_payroll.read".to_owned()],
                false,
            ),
            ["ecommerce", "people_payroll"]
        );
        assert_eq!(
            catalog.effective_modules(
                "sales_operator",
                &["sales".to_owned()],
                &[
                    "commerce.read".to_owned(),
                    "commerce.sales".to_owned(),
                    "module.sales.read".to_owned(),
                    "catalogue.read".to_owned()
                ],
                false,
            ),
            ["sales", "catalogue"]
        );
    }

    #[test]
    fn beta_infrastructure_api_destinations_are_exact_only() {
        for destination in ["catalog/verify", "agent/supplementary-menus"] {
            assert!(beta_destination_allowed(destination, true), "{destination}");
            assert!(!beta_destination_allowed(destination, false), "{destination}");
        }
        for destination in [
            "catalog/verify/",
            "catalog/verify/x",
            "catalog/verifyx",
            "catalog",
            "x/catalog/verify",
            "Catalog/verify",
            "catalog/verify ",
            "catalog/verify\n",
            "agent/supplementary-menus/",
            "agent/supplementary-menus/x",
            "agent/supplementary-menusx",
            "agent/supplementary-menu",
            "agent",
            "x/agent/supplementary-menus",
            "Agent/supplementary-menus",
            "",
        ] {
            assert!(!beta_destination_allowed(destination, true), "{destination:?}");
            assert!(!beta_destination_allowed(destination, false), "{destination:?}");
        }
    }

    #[test]
    fn beta_workspace_query_api_destination_is_exact_only() {
        assert!(beta_destination_allowed("workspace/query", true));
        assert!(!beta_destination_allowed("workspace/query", false));
        for destination in [
            "workspace/query/",
            "workspace/query/x",
            "workspace/queryx",
            "workspace",
            "workspace/",
            "workspace//query",
            "/workspace/query",
            "workspace/query ",
            "Workspace/query",
            "workspace/Query",
            "x/workspace/query",
            "workspace.query.read",
            "workspace.query",
            "workspace_query",
            "query",
            "workspace%2Fquery",
            "workspace/query%2F",
            "%77orkspace/query",
            "workspace%252Fquery",
            "",
        ] {
            assert!(!beta_destination_allowed(destination, true), "{destination:?}");
            assert!(!beta_destination_allowed(destination, false), "{destination:?}");
        }
    }

    #[test]
    fn beta_workspace_submission_api_destination_is_exact_only() {
        assert!(beta_destination_allowed("workspace/submission", true));
        assert!(!beta_destination_allowed("workspace/submission", false));
        for destination in [
            "workspace/submission/",
            "workspace/submission/x",
            "workspace/submissionx",
            "workspace/submissions",
            "workspace/submission-submit",
            "workspace/submissio",
            "workspace",
            "workspace/",
            "workspace//submission",
            "/workspace/submission",
            "workspace/submission ",
            " workspace/submission",
            "workspace/submission\n",
            "Workspace/submission",
            "workspace/Submission",
            "WORKSPACE/SUBMISSION",
            "workspace/SUBMISSION",
            "x/workspace/submission",
            "workspace/submission/x/y",
            "workspace.submission.write",
            "workspace.submission",
            "workspace_submission",
            "submission",
            "workspace%2Fsubmission",
            "workspace%2fsubmission",
            "workspace/submission%2F",
            "%77orkspace/submission",
            "workspace%252Fsubmission",
            "workspace/submission%252F",
            "%2577orkspace/submission",
            "workspace/submissio%6e",
            "",
        ] {
            assert!(!beta_destination_allowed(destination, true), "{destination:?}");
            assert!(!beta_destination_allowed(destination, false), "{destination:?}");
        }
    }
}

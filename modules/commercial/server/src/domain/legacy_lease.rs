//! Pure lease-snapshot helpers ported byte-identically from the TS identity
//! domain: effective authority permissions, effective work modules, and
//! legacy module compatibility evidence. DB-backed snapshot reads stay with
//! their native owner kinds; these functions are the pure composition layer.
use crate::domain::legacy_packages::LegacyModuleCompatibility;
use std::collections::BTreeSet;

/// TS `effectiveAuthorityPermissions`: hr_admin without an HR appointment
/// loses the appointment permission set; with one, every role gains it.
pub fn effective_authority_permissions(
    role_id: &str,
    permissions: &[String],
    has_hr_appointment: bool,
) -> Vec<String> {
    const APPOINTMENT: [&str; 4] = [
        "people.read",
        "people.manage",
        "leave.policy.manage",
        "module.people_payroll.read",
    ];
    let base: Vec<String> = if role_id == "hr_admin" && !has_hr_appointment {
        permissions
            .iter()
            .filter(|permission| !APPOINTMENT.contains(&permission.as_str()))
            .cloned()
            .collect()
    } else {
        permissions.to_vec()
    };
    if has_hr_appointment {
        let mut seen: Vec<String> = Vec::new();
        for permission in base.iter().chain(
            APPOINTMENT
                .iter()
                .map(|permission| (*permission).to_owned())
                .collect::<Vec<_>>()
                .iter(),
        ) {
            if !seen.contains(permission) {
                seen.push((*permission).to_owned());
            }
        }
        seen
    } else {
        base
    }
}

/// Role -> permitted work modules, generated from the canonical Rust Work
/// module catalogue (`platform/contracts/src/business-role-modules.generated.ts`).
fn business_role_modules(role: &str) -> Option<&'static [&'static str]> {
    Some(match role {
        "support_agent" => &["support"],
        "support_manager" => &["support"],
        "quality_inspector" => &["quality"],
        "quality_manager" => &["quality"],
        "legal_counsel" => &["legal", "collaboration"],
        "legal_manager" => &["legal", "collaboration"],
        "legal_requester" => &["legal", "collaboration"],
        "executive_author" => &["collaboration"],
        "pms_reservation" => &["pms"],
        "pms_frontdesk" => &["pms"],
        "pms_cashier" => &["pms"],
        "pms_housekeeping" => &["pms"],
        "pms_supervisor" => &["pms"],
        "pms_maintenance" => &["pms"],
        "pms_night_auditor" => &["pms"],
        "pms_manager" => &["pms"],
        "pos_cashier" => &["pos"],
        "pos_server" => &["pos"],
        "pos_kitchen" => &["pos"],
        "pos_manager" => &["pos", "inventory"],
        "it_admin" => &["collaboration"],
        "employee" => &["people_payroll", "collaboration"],
        "people_manager" => &["people_payroll", "collaboration"],
        "hr_admin" => &["people_payroll", "collaboration"],
        "payroll_preparer" => &["people_payroll"],
        "payroll_approver" => &["people_payroll"],
        "finance_preparer" => &["finance"],
        "finance_approver" => &["finance", "pms"],
        "treasury" => &["finance", "people_payroll"],
        "sales_operator" => &["sales", "crm", "customer_360", "inventory", "support"],
        "sales_manager" => &[
            "sales",
            "crm",
            "customer_360",
            "inventory",
            "support",
            "marketing",
        ],
        "purchasing_operator" => &["procurement", "inventory"],
        "purchasing_manager" => &["procurement", "inventory"],
        "warehouse_manager" => &["inventory", "operations"],
        "operations_manager" => &["inventory", "operations", "procurement"],
        "auditor" => &["finance", "people_payroll", "inventory"],
        _ => return None,
    })
}

fn modules_for_role(role: &str, assigned: &[String]) -> Vec<String> {
    match business_role_modules(role) {
        Some(permitted) => assigned
            .iter()
            .filter(|id| permitted.contains(&id.as_str()))
            .cloned()
            .collect(),
        None => assigned.to_vec(),
    }
}

/// TS `effectiveWorkModules`.
pub fn effective_work_modules(
    role: &str,
    assigned: &[String],
    permissions: &[String],
    beta: bool,
) -> Vec<String> {
    let mut modules: Vec<String> = if beta {
        Vec::new()
    } else if role.starts_with("custom_") {
        let mut seen: Vec<String> = Vec::new();
        for permission in permissions
            .iter()
            .filter(|permission| permission.starts_with("module."))
        {
            let module = permission.split('.').nth(1).unwrap_or_default().to_owned();
            if !seen.contains(&module) {
                seen.push(module);
            }
        }
        seen
    } else {
        modules_for_role(role, assigned)
    };
    if permissions
        .iter()
        .any(|permission| permission == "module.people_payroll.read")
    {
        if !modules.iter().any(|module| module == "people_payroll") {
            modules.push("people_payroll".to_owned());
        }
    } else {
        modules.retain(|module| module != "people_payroll");
    }
    modules
}

struct PermissionDefinition {
    available: bool,
    permitted_scopes: Option<Vec<String>>,
    identity_based: bool,
    roles: Vec<String>,
}

fn permission_definition(id: &str) -> Option<PermissionDefinition> {
    static CATALOG: std::sync::OnceLock<Vec<(String, PermissionDefinition)>> =
        std::sync::OnceLock::new();
    let catalog = CATALOG.get_or_init(|| {
        let document: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../platform/contracts/src/permission-catalog.generated.json"
        ))
        .expect("permission catalogue contract must be valid JSON");
        document
            .as_array()
            .expect("permission catalogue array")
            .iter()
            .filter_map(|entry| {
                let strings = |key: &str| -> Vec<String> {
                    entry
                        .get(key)
                        .and_then(serde_json::Value::as_array)
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(|item| item.as_str().map(str::to_owned))
                                .collect()
                        })
                        .unwrap_or_default()
                };
                Some((
                    entry.get("id")?.as_str()?.to_owned(),
                    PermissionDefinition {
                        available: entry
                            .get("availability")
                            .and_then(serde_json::Value::as_str)
                            == Some("live"),
                        permitted_scopes: entry
                            .get("permittedScopes")
                            .map(|_| strings("permittedScopes")),
                        identity_based: entry
                            .get("identityBased")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false),
                        roles: strings("roles"),
                    },
                ))
            })
            .collect()
    });
    catalog
        .iter()
        .find(|(entry_id, _)| entry_id == id)
        .map(|(_, definition)| PermissionDefinition {
            available: definition.available,
            permitted_scopes: definition.permitted_scopes.clone(),
            identity_based: definition.identity_based,
            roles: definition.roles.clone(),
        })
}

/// TS `hasPermission` over the lease actor shape (role + effective
/// permissions + assignment scope; no session user, matching the snapshot
/// call site in legacy-module-access.ts).
fn has_permission(
    role: &str,
    permissions: Option<&[String]>,
    assignment_scope: Option<&str>,
    permission: &str,
) -> bool {
    let Some(definition) = permission_definition(permission) else {
        return false;
    };
    if !definition.available {
        return false;
    }
    if let (Some(scope), Some(permitted)) = (assignment_scope, &definition.permitted_scopes) {
        if !permitted.iter().any(|allowed| allowed == scope) {
            return false;
        }
    }
    if definition.identity_based {
        return false;
    }
    match permissions {
        Some(granted) => granted.iter().any(|entry| entry == permission),
        None => definition.roles.iter().any(|allowed| allowed == role),
    }
}

/// TS `legacyModuleCompatibility` for the snapshot actor shape.
pub fn legacy_module_compatibility(
    role: &str,
    permissions: Option<&[String]>,
    assignment_scope: &str,
    modules: &[String],
) -> Vec<LegacyModuleCompatibility> {
    let mut result = Vec::new();
    let mut record = |label: &str, owners: Vec<String>| {
        if modules.iter().any(|module| module == label) && !owners.is_empty() {
            result.push(LegacyModuleCompatibility {
                label: label.to_owned(),
                modules: owners,
                source: "published-permission-policy/v1".to_owned(),
            });
        }
    };
    record(
        "iam",
        if has_permission(role, permissions, Some(assignment_scope), "iam.read") {
            vec!["identity_access".to_owned()]
        } else {
            Vec::new()
        },
    );
    record(
        "people",
        if has_permission(
            role,
            permissions,
            Some(assignment_scope),
            "module.people_payroll.read",
        ) {
            vec!["people_payroll".to_owned()]
        } else {
            Vec::new()
        },
    );
    record(
        "commerce",
        if has_permission(role, permissions, Some(assignment_scope), "commerce.read") {
            let mut owners = Vec::new();
            if has_permission(
                role,
                permissions,
                Some(assignment_scope),
                "module.sales.read",
            ) && has_permission(role, permissions, Some(assignment_scope), "commerce.sales")
            {
                owners.push("sales".to_owned());
            }
            if has_permission(
                role,
                permissions,
                Some(assignment_scope),
                "module.procurement.read",
            ) && has_permission(
                role,
                permissions,
                Some(assignment_scope),
                "commerce.purchase",
            ) {
                owners.push("procurement".to_owned());
            }
            if has_permission(
                role,
                permissions,
                Some(assignment_scope),
                "module.inventory.read",
            ) && has_permission(role, permissions, Some(assignment_scope), "inventory.read")
            {
                owners.push("inventory".to_owned());
            }
            owners
        } else {
            Vec::new()
        },
    );
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    /// Oracle values from the bun harness executing the real TS functions
    /// (.scratch/dev/render/g5-lease-oracle.ts).
    #[test]
    fn pure_lease_helpers_match_typescript_oracle() {
        // effectiveAuthorityPermissions
        assert_eq!(
            effective_authority_permissions(
                "hr_admin",
                &strings(&["people.read", "x.y", "module.people_payroll.read"]),
                false
            ),
            strings(&["x.y"])
        );
        assert_eq!(
            effective_authority_permissions("hr_admin", &strings(&["people.read", "x.y"]), true),
            strings(&[
                "people.read",
                "x.y",
                "people.manage",
                "leave.policy.manage",
                "module.people_payroll.read"
            ])
        );
        assert_eq!(
            effective_authority_permissions("sales_operator", &strings(&["commerce.read"]), false),
            strings(&["commerce.read"])
        );
        assert_eq!(
            effective_authority_permissions("sales_operator", &strings(&["commerce.read"]), true),
            strings(&[
                "commerce.read",
                "people.read",
                "people.manage",
                "leave.policy.manage",
                "module.people_payroll.read"
            ])
        );
        assert_eq!(
            effective_authority_permissions("custom_role", &[], true),
            strings(&[
                "people.read",
                "people.manage",
                "leave.policy.manage",
                "module.people_payroll.read"
            ])
        );
        // effectiveWorkModules
        assert_eq!(
            effective_work_modules(
                "sales_operator",
                &strings(&["sales", "crm", "people_payroll"]),
                &[],
                false
            ),
            strings(&["sales", "crm"])
        );
        assert_eq!(
            effective_work_modules(
                "sales_operator",
                &strings(&["sales", "crm"]),
                &strings(&["module.people_payroll.read"]),
                false
            ),
            strings(&["sales", "crm", "people_payroll"])
        );
        assert_eq!(
            effective_work_modules("unknown_role_xyz", &strings(&["sales", "crm"]), &[], false),
            strings(&["sales", "crm"])
        );
        assert_eq!(
            effective_work_modules(
                "custom_foo",
                &strings(&["sales"]),
                &strings(&["module.sales.read", "module.crm.read", "other.read"]),
                false
            ),
            strings(&["sales", "crm"])
        );
        assert_eq!(
            effective_work_modules("custom_foo", &[], &[], false),
            Vec::<String>::new()
        );
        assert_eq!(
            effective_work_modules("sales_operator", &strings(&["sales"]), &[], true),
            Vec::<String>::new()
        );
        assert_eq!(
            effective_work_modules(
                "sales_operator",
                &strings(&["sales"]),
                &strings(&["module.people_payroll.read"]),
                true
            ),
            strings(&["people_payroll"])
        );
        assert_eq!(
            effective_work_modules(
                "holding_owner",
                &strings(&["sales", "people_payroll", "crm"]),
                &[],
                false
            ),
            strings(&["sales", "crm"])
        );
        // legacyModuleCompatibility
        let compat = |role: &str, perms: Option<&[String]>, scope: &str, modules: &[&str]| {
            legacy_module_compatibility(role, perms, scope, &strings(modules))
        };
        assert_eq!(
            compat(
                "holding_owner",
                Some(&strings(&["iam.read"])),
                "holding",
                &["iam"]
            )
            .len(),
            1
        );
        assert_eq!(
            compat(
                "holding_owner",
                Some(&strings(&["iam.read", "inventory.read"])),
                "department",
                &["iam"]
            )
            .len(),
            1
        );
        let commerce_full = compat(
            "sales_manager",
            Some(&strings(&[
                "commerce.read",
                "module.sales.read",
                "commerce.sales",
                "module.procurement.read",
                "commerce.purchase",
                "module.inventory.read",
                "inventory.read",
            ])),
            "holding",
            &["commerce"],
        );
        assert_eq!(commerce_full.len(), 1);
        assert_eq!(
            commerce_full[0].modules,
            strings(&["sales", "procurement", "inventory"])
        );
        let commerce_partial = compat(
            "sales_manager",
            Some(&strings(&[
                "commerce.read",
                "module.sales.read",
                "commerce.sales",
            ])),
            "branch",
            &["commerce"],
        );
        assert_eq!(commerce_partial[0].modules, strings(&["sales"]));
        assert!(
            compat(
                "warehouse_manager",
                Some(&strings(&[
                    "commerce.read",
                    "module.inventory.read",
                    "inventory.read"
                ])),
                "department",
                &["commerce"]
            )
            .is_empty()
        );
        assert_eq!(
            compat(
                "hr_admin",
                Some(&strings(&["module.people_payroll.read"])),
                "holding",
                &["people"]
            )
            .len(),
            1
        );
        assert_eq!(
            compat("holding_owner", None, "holding", &["iam", "commerce"]).len(),
            2
        );
        assert!(
            compat(
                "sales_operator",
                Some(&strings(&["commerce.read"])),
                "holding",
                &["sales"]
            )
            .is_empty()
        );
    }
}

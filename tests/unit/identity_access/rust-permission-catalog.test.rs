use erpx_identity_access_server::public::permission_catalog::*;
use std::collections::BTreeSet;
#[test]
fn current_permission_catalog_matches_legacy_explicit_iam_scope_and_identity_decisions() {
    let catalog = permission_catalog().unwrap();
    let corpus: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/identity_access/permissions/legacy-explicit-permissions.v1.json"
    ))
    .unwrap();
    assert_eq!(catalog.definitions().len(), 218);
    assert_eq!(corpus["cases"].as_array().unwrap().len(), 3216);
    for case in corpus["cases"].as_array().unwrap() {
        let permission = case["permission"].as_str().unwrap();
        let permissions = if case["granted"] == true {
            BTreeSet::from([permission.to_owned()])
        } else {
            BTreeSet::new()
        };
        assert_eq!(
            catalog.allows_current_permissions(
                permission,
                case["scope"].as_str().unwrap(),
                case["identity"].as_bool().unwrap(),
                &permissions
            ),
            case["expected"].as_bool().unwrap(),
            "{case}"
        );
    }
}
#[test]
fn unknown_preview_and_scope_restricted_permissions_never_use_role_name_fallback() {
    let catalog = permission_catalog().unwrap();
    let empty = BTreeSet::new();
    assert!(!catalog.allows_current_permissions("finance.read", "holding", true, &empty));
    assert!(!catalog.allows_current_permissions(
        "unknown",
        "holding",
        true,
        &BTreeSet::from(["unknown".into()])
    ));
    for p in catalog
        .definitions()
        .iter()
        .filter(|p| p.availability == PermissionAvailability::Preview)
    {
        assert!(!catalog.allows_current_permissions(
            &p.id,
            "holding",
            true,
            &BTreeSet::from([p.id.clone()])
        ));
    }
    assert!(!catalog.allows_current_permissions(
        "iam.roles.manage",
        "department",
        true,
        &BTreeSet::from(["iam.roles.manage".into()])
    ));
    assert!(catalog.allows_current_permissions("iam.self", "department", true, &empty));
    assert!(!catalog.allows_current_permissions("iam.self", "department", false, &empty));
}
#[test]
fn permission_for_roles_matches_first_exact_customer_role_set() {
    // First customer entry in catalog order with exactly {holding_owner}
    // (seven entries share that set; manage_erpx.access is first).
    assert_eq!(
        permission_for_roles(&["holding_owner"]),
        "manage_erpx.access"
    );
    assert_eq!(
        permission_for_roles(&["finance_preparer"]),
        "expense.prepare"
    );
    assert_eq!(
        permission_for_roles(&["holding_owner", "operations_manager"]),
        "billing.usage.read"
    );
    assert_eq!(
        permission_for_roles(&["support_agent", "support_manager", "holding_owner"]),
        "support.work"
    );
    assert_eq!(
        permission_for_roles(&["auditor", "holding_owner"]),
        "iam.export"
    );
}
#[test]
fn permission_for_roles_dedupes_and_sorts_input_roles() {
    assert_eq!(
        permission_for_roles(&["holding_owner", "holding_owner"]),
        "manage_erpx.access"
    );
    assert_eq!(
        permission_for_roles(&["it_admin", "holding_owner"]),
        permission_for_roles(&["holding_owner", "it_admin"])
    );
    assert_eq!(
        permission_for_roles(&["it_admin", "holding_owner"]),
        "iam.manage"
    );
    assert_eq!(
        permission_for_roles(&["operations_manager", "holding_owner", "operations_manager"]),
        "billing.usage.read"
    );
}
#[test]
fn permission_for_roles_is_exact_set_customer_only_without_caller_special_cases() {
    // Caller-side TS companyAuthority maps any it_admin set to ai.manage and
    // length-2 hr_admin sets to organization.manage; the catalog lookup
    // itself does neither beyond the exact-set customer match.
    assert_eq!(permission_for_roles(&["it_admin"]), "workflow.it_admin");
    assert_eq!(
        permission_for_roles(&["holding_owner", "it_admin"]),
        "iam.manage"
    );
    assert_eq!(
        permission_for_roles(&["holding_owner", "hr_admin"]),
        "organization.manage"
    );
    assert_eq!(
        permission_for_roles(&["holding_owner", "hr_admin", "it_admin"]),
        "people.relationships.read"
    );
    // Subsets, supersets, and unknown sets never match.
    assert_eq!(
        permission_for_roles(&["support_agent", "holding_owner"]),
        "unavailable"
    );
    assert_eq!(
        permission_for_roles(&["it_admin", "hr_admin"]),
        "unavailable"
    );
    assert_eq!(
        permission_for_roles(&["holding_owner", "unknown_role"]),
        "unavailable"
    );
    assert_eq!(permission_for_roles(&["unknown_role"]), "unavailable");
    // Platform-namespace entries never match, even on an exact role set.
    assert_eq!(permission_for_roles(&["platform_admin"]), "unavailable");
    assert_eq!(
        permission_for_roles(&["platform_admin", "platform_auditor"]),
        "unavailable"
    );
    // No availability filter in TS: the empty set matches the first
    // empty-roles customer entry in catalog order.
    assert_eq!(permission_for_roles(&[]), "preview.brand");
}
#[test]
fn permission_catalog_matches_generated_frontend_catalog() {
    // TS permissionForRoles reads the generated catalog; the Rust owner
    // reads resources/permissions.v1.json. They must not drift.
    let generated: serde_json::Value = serde_json::from_str(include_str!(
        "../../../platform/contracts/src/permission-catalog.generated.json"
    ))
    .unwrap();
    let catalog = permission_catalog().unwrap();
    assert_eq!(
        serde_json::to_value(catalog.definitions()).unwrap(),
        generated
    );
}
#[test]
fn agent_menu_permissions_resolve_in_catalog() {
    let catalog = permission_catalog().unwrap();
    for id in [
        "agent.menu.publish",
        "agent.menu.visible:*",
        "agent.menu.records.read_all",
        "agent.menu.records.write_all",
        "agent.menu.money.read",
        "agent.menu.money.export",
        "agent.menu.money.write",
    ] {
        let definition = catalog.definition(id).unwrap_or_else(|| panic!("missing {id}"));
        assert_eq!(definition.module, "agent");
        assert_eq!(definition.namespace, PermissionNamespace::Customer);
        assert_eq!(definition.availability, PermissionAvailability::Live);
        assert!(catalog.allows_current_permissions(
            id,
            "holding",
            true,
            &BTreeSet::from([id.to_owned()]),
        ));
    }
}
#[test]
fn agent_menu_organization_approve_is_explicit_holding_only_without_role_grant() {
    let catalog = permission_catalog().unwrap();
    let id = "agent.menu.organization_approve";
    assert_eq!(catalog.definitions().len(), 218);
    assert_eq!(
        catalog.definitions().iter().filter(|p| p.id == id).count(),
        1
    );
    let definition = catalog.definition(id).unwrap_or_else(|| panic!("missing {id}"));
    assert_eq!(
        serde_json::to_value(definition).unwrap(),
        serde_json::json!({
            "id": "agent.menu.organization_approve",
            "label": "Approve agent menu organization changes",
            "module": "agent",
            "roles": [],
            "conditions": ["Independent approver distinct from author"],
            "risk": "privileged",
            "availability": "live",
            "namespace": "customer",
            "permittedScopes": ["holding"]
        })
    );
    assert_eq!(definition.risk, "privileged");
    assert!(definition.roles.is_empty());
    assert_eq!(definition.edition, PermissionEdition::Community);
    assert!(!definition.identity_based);
    let granted = BTreeSet::from([id.to_owned()]);
    assert!(catalog.allows_current_permissions(id, "holding", true, &granted));
    assert!(catalog.allows_current_permissions_in_edition(
        id,
        "holding",
        true,
        &granted,
        PermissionEdition::Enterprise
    ));
    for scope in ["department", "branch", "platform", "unknown", "company", ""] {
        assert!(
            !catalog.allows_current_permissions(id, scope, true, &granted),
            "{scope}"
        );
    }
    assert!(!catalog.allows_current_permissions(
        id,
        "holding",
        true,
        &BTreeSet::new()
    ));
    for other in [
        "agent.menu.publish",
        "agent.menu.visible:*",
        "agent.menu.money.write",
        "holding_owner",
        "it_admin",
        "*",
    ] {
        assert!(
            !catalog.allows_current_permissions(
                id,
                "holding",
                true,
                &BTreeSet::from([other.to_owned()])
            ),
            "{other}"
        );
    }
    assert!(!catalog.allows_current_permissions(
        "agent.menu.publish",
        "holding",
        true,
        &granted
    ));
    assert_eq!(permission_for_roles(&[]), "preview.brand");
    assert_ne!(permission_for_roles(&["holding_owner"]), id);
    assert_ne!(permission_for_roles(&["holding_owner", "it_admin"]), id);
}
#[test]
fn pair_permissions_resolve_in_catalog() {
    let catalog = permission_catalog().unwrap();
    for id in [
        "pair.manage",
        "pair.app_grant.manage",
        "pair.field_sharing.manage",
    ] {
        let definition = catalog.definition(id).unwrap_or_else(|| panic!("missing {id}"));
        assert_eq!(definition.module, "identity_access");
        assert_eq!(definition.namespace, PermissionNamespace::Customer);
        assert_eq!(definition.availability, PermissionAvailability::Live);
        assert!(catalog.allows_current_permissions(
            id,
            "holding",
            true,
            &BTreeSet::from([id.to_owned()]),
        ));
    }
}
#[test]
fn cross_company_automation_manage_is_enterprise_only_and_fail_closed() {
    use erpx_identity_access_server::public::queued_iam_authority::{
        CurrentIamAuthority, has_queued_permission, has_queued_permission_in_edition,
        require_queued_permission, require_queued_permission_in_edition,
    };
    let catalog = permission_catalog().unwrap();
    let id = "automation.cross_company.manage";
    let definition = catalog.definition(id).unwrap_or_else(|| panic!("missing {id}"));
    assert_eq!(definition.module, "identity_access");
    assert_eq!(definition.namespace, PermissionNamespace::Customer);
    assert_eq!(definition.availability, PermissionAvailability::Live);
    assert_eq!(definition.edition, PermissionEdition::Enterprise);
    assert_eq!(definition.risk, "privileged");
    assert_eq!(
        definition.roles.iter().map(String::as_str).collect::<Vec<_>>(),
        ["holding_owner", "it_admin"]
    );
    for other in catalog.definitions() {
        if other.id != id {
            assert_eq!(other.edition, PermissionEdition::Community, "{}", other.id);
        }
    }
    let granted = BTreeSet::from([
        id.to_owned(),
        "pair.field_sharing.manage".to_owned(),
        "finance.write".to_owned(),
    ]);
    assert!(!catalog.allows_current_permissions(id, "holding", true, &granted));
    assert!(!catalog.allows_current_permissions_in_edition(
        id,
        "holding",
        true,
        &granted,
        PermissionEdition::Community
    ));
    assert!(catalog.allows_current_permissions_in_edition(
        id,
        "holding",
        true,
        &granted,
        PermissionEdition::Enterprise
    ));
    assert!(!catalog.allows_current_permissions_in_edition(
        id,
        "holding",
        true,
        &BTreeSet::from(["finance.write".to_owned()]),
        PermissionEdition::Enterprise
    ));
    assert!(catalog.allows_current_permissions(
        "pair.field_sharing.manage",
        "holding",
        true,
        &granted
    ));
    assert!(catalog.allows_current_permissions(
        "finance.write",
        "holding",
        true,
        &granted
    ));
    let current = CurrentIamAuthority {
        identity_version: 5,
        role_revision: 2,
        hr_appointment_version: Some(7),
        emergency_until: None,
        permissions: vec![id.to_owned(), "pair.field_sharing.manage".to_owned()],
        grantable_permissions: Vec::new(),
        principal_id: "principal-1".to_owned(),
        person_id: Some("person-1".to_owned()),
        person_user_ids: vec!["user-1".to_owned()],
        fresh_until: None,
    };
    assert!(!has_queued_permission(
        &catalog,
        &current,
        id,
        Some("holding"),
        true
    ));
    assert!(!has_queued_permission_in_edition(
        &catalog,
        &current,
        id,
        Some("holding"),
        true,
        PermissionEdition::Community
    ));
    assert!(has_queued_permission_in_edition(
        &catalog,
        &current,
        id,
        Some("holding"),
        true,
        PermissionEdition::Enterprise
    ));
    assert!(has_queued_permission_in_edition(
        &catalog,
        &current,
        "pair.field_sharing.manage",
        Some("holding"),
        true,
        PermissionEdition::Community
    ));
    assert!(require_queued_permission_in_edition(
        &catalog,
        &current,
        id,
        Some("holding"),
        true,
        PermissionEdition::Enterprise
    )
    .is_ok());
    assert!(require_queued_permission_in_edition(
        &catalog,
        &current,
        id,
        Some("holding"),
        true,
        PermissionEdition::Community
    )
    .is_err());
    assert!(require_queued_permission(
        &catalog,
        &current,
        id,
        Some("holding"),
        true
    )
    .is_err());
}
#[test]
fn workspace_query_read_is_explicit_holding_only_without_role_grant() {
    let catalog = permission_catalog().unwrap();
    let id = "workspace.query.read";
    let definition = catalog.definition(id).unwrap_or_else(|| panic!("missing {id}"));
    assert_eq!(
        serde_json::to_value(definition).unwrap(),
        serde_json::json!({
            "id": "workspace.query.read",
            "label": "Query workspace records",
            "module": "collaboration",
            "roles": [],
            "conditions": ["Company scope"],
            "risk": "normal",
            "availability": "live",
            "namespace": "customer",
            "permittedScopes": ["holding"]
        })
    );
    assert!(definition.roles.is_empty());
    assert_eq!(definition.edition, PermissionEdition::Community);
    assert!(!definition.identity_based);
    let granted = BTreeSet::from([id.to_owned()]);
    assert!(catalog.allows_current_permissions(id, "holding", true, &granted));
    assert!(catalog.allows_current_permissions_in_edition(
        id,
        "holding",
        true,
        &granted,
        PermissionEdition::Enterprise
    ));
    for scope in ["department", "branch", "platform", "unknown", "company", ""] {
        assert!(
            !catalog.allows_current_permissions(id, scope, true, &granted),
            "{scope}"
        );
    }
    assert!(!catalog.allows_current_permissions(
        id,
        "holding",
        true,
        &BTreeSet::new()
    ));
    for other in [
        "workspace.query.write",
        "workspace.submission.write",
        "workspace.read",
        "records.read",
        "*",
        "holding_owner",
        "it_admin",
    ] {
        assert!(
            !catalog.allows_current_permissions(
                id,
                "holding",
                true,
                &BTreeSet::from([other.to_owned()])
            ),
            "{other}"
        );
    }
    assert_eq!(permission_for_roles(&[]), "preview.brand");
    assert_ne!(permission_for_roles(&["holding_owner"]), id);
}
#[test]
fn workspace_submission_write_is_explicit_holding_only_without_role_grant() {
    let catalog = permission_catalog().unwrap();
    let id = "workspace.submission.write";
    let definition = catalog.definition(id).unwrap_or_else(|| panic!("missing {id}"));
    assert_eq!(
        serde_json::to_value(definition).unwrap(),
        serde_json::json!({
            "id": "workspace.submission.write",
            "label": "Submit workspace forms",
            "module": "collaboration",
            "roles": [],
            "conditions": ["Company scope"],
            "risk": "privileged",
            "availability": "live",
            "namespace": "customer",
            "permittedScopes": ["holding"]
        })
    );
    assert_eq!(definition.risk, "privileged");
    assert!(definition.roles.is_empty());
    assert_eq!(definition.edition, PermissionEdition::Community);
    assert!(!definition.identity_based);
    let granted = BTreeSet::from([id.to_owned()]);
    assert!(catalog.allows_current_permissions(id, "holding", true, &granted));
    assert!(catalog.allows_current_permissions_in_edition(
        id,
        "holding",
        true,
        &granted,
        PermissionEdition::Enterprise
    ));
    for scope in ["department", "branch", "platform", "unknown", "company", ""] {
        assert!(
            !catalog.allows_current_permissions(id, scope, true, &granted),
            "{scope}"
        );
    }
    assert!(!catalog.allows_current_permissions(
        id,
        "holding",
        true,
        &BTreeSet::new()
    ));
    for other in [
        "workspace.query.read",
        "workspace.write",
        "workspace.read",
        "records.read",
        "*",
        "holding_owner",
        "it_admin",
    ] {
        assert!(
            !catalog.allows_current_permissions(
                id,
                "holding",
                true,
                &BTreeSet::from([other.to_owned()])
            ),
            "{other}"
        );
    }
    assert!(!catalog.allows_current_permissions(
        "workspace.query.read",
        "holding",
        true,
        &granted
    ));
    assert!(catalog.allows_current_permissions(
        "workspace.query.read",
        "holding",
        true,
        &BTreeSet::from(["workspace.query.read".to_owned()])
    ));
    assert_eq!(permission_for_roles(&[]), "preview.brand");
    assert_ne!(permission_for_roles(&["holding_owner"]), id);
}

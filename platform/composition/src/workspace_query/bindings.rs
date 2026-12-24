use super::*;
use erpx_agent_server::public::supplementary_menu::{
    ApprovedFields, MenuDefinitionState, PgSupplementaryMenu, SupplementaryMenuPorts,
};
use erpx_agent_server::public::workspace_revision::PgWorkspaceRevision;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use erpx_identity_access_server::public::work_context::WorkScopeKind;
use erpx_sales_server::public::sales_documents::SalesDocumentKind;
use std::collections::{BTreeMap, BTreeSet};

fn published_denied() -> BusinessError {
    menu_denied()
}

fn tx_error(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => owner_down(),
    }
}

fn supported(target: &Target) -> bool {
    [
        super::crm::CrmOwnerQuery::target(),
        super::finance::FinanceOwnerQuery::target(),
        super::people::PeopleOwnerQuery::target(),
        super::pms::PmsOwnerQuery::target(),
        super::pos::PosOwnerQuery::target(),
        super::procurement::ProcurementOwnerQuery::target(),
        super::projects::ProjectsOwnerQuery::target(),
        super::sales::SalesOwnerQuery::target(SalesDocumentKind::Quote),
        super::sales::SalesOwnerQuery::target(SalesDocumentKind::Sales),
        super::support::SupportOwnerQuery::target(),
    ]
    .contains(target)
}

fn validate_approved(fields: &BTreeSet<String>) -> Result<ApprovedFields, BusinessError> {
    let approved = ApprovedFields::new(fields.iter().cloned());
    if approved.len() != fields.len() {
        return Err(invalid());
    }
    Ok(approved)
}

pub fn resolve_candidates(
    trusted: &TrustedActor,
    workspace_id: &str,
    candidates: Vec<(Target, WorkspaceBindingKey)>,
) -> Result<BTreeMap<Target, WorkspaceBindingKey>, BusinessError> {
    if candidates.is_empty()
        || !valid_id(&trusted.user_id)
        || !valid_id(&trusted.holding_id)
        || !valid_id(&trusted.company_id)
        || !valid_id(&trusted.session_id)
        || trusted
            .branch_id
            .as_deref()
            .is_some_and(|value| !valid_id(value))
        || trusted
            .department_id
            .as_deref()
            .is_some_and(|value| !valid_id(value))
        || trusted.roles.len() > MAX_ROLES
        || trusted.roles.iter().any(|value| !valid_id(value))
        || trusted.expires_at <= 0
        || trusted.identity_version < 0
        || !valid_id(&trusted.assignment_id)
        || trusted.assignment_version < 0
        || trusted
            .assignment_scope_node_id
            .as_deref()
            .is_some_and(|value| !valid_id(value))
        || (trusted.assignment_scope == WorkScopeKind::Holding
            && (trusted.branch_id.is_some() || trusted.department_id.is_some()))
        || trusted.org_wide != (trusted.assignment_scope == WorkScopeKind::Holding)
        || (trusted.assignment_scope == WorkScopeKind::Branch
            && (trusted.assignment_scope_node_id.is_none()
                || trusted.assignment_scope_node_id != trusted.branch_id))
        || (trusted.assignment_scope == WorkScopeKind::Department
            && (trusted.assignment_scope_node_id.is_none()
                || trusted.assignment_scope_node_id != trusted.department_id))
        || !bounded_key(workspace_id)
    {
        return Err(invalid());
    }
    let mut resolved: BTreeMap<Target, WorkspaceBindingKey> = BTreeMap::new();
    let mut keys: Vec<WorkspaceBindingKey> = Vec::new();
    for (target, key) in candidates {
        if !target.valid()
            || !supported(&target)
            || !key.valid()
            || key.workspace_id != workspace_id
            || keys.contains(&key)
        {
            return Err(invalid());
        }
        keys.push(key.clone());
        if resolved.insert(target, key).is_some() {
            return Err(invalid());
        }
    }
    Ok(resolved)
}

pub async fn load_published_bindings(
    pool: DatabasePool,
    approved_fields: BTreeSet<String>,
    trusted: TrustedActor,
    workspace_id: String,
    candidates: Vec<(Target, WorkspaceBindingKey)>,
) -> Result<BTreeMap<Target, WorkspaceBindingKey>, BusinessError> {
    let approved = validate_approved(&approved_fields)?;
    let resolved = resolve_candidates(&trusted, &workspace_id, candidates)?;
    let company_id = trusted.company_id.clone();
    PgUnitOfWork::new(pool)
        .run::<_, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let company_id = company_id.clone();
                let approved = approved.clone();
                let resolved = resolved.clone();
                Box::pin(async move {
                    let mut keys: Vec<&WorkspaceBindingKey> = Vec::new();
                    for key in resolved.values() {
                        if !keys.contains(&key) {
                            keys.push(key);
                        }
                    }
                    for key in keys {
                        let mut revisions = PgWorkspaceRevision::new(&mut *connection);
                        let pointer = revisions
                            .active(&company_id, &key.workspace_id)
                            .await?;
                        let Some(pointer) = pointer else {
                            return Err(published_denied().into());
                        };
                        if pointer.company_id != company_id
                            || pointer.workspace_id != key.workspace_id
                            || pointer.menu_id != key.menu_id
                            || pointer.version < 1
                            || pointer.pointer_version < 1
                            || pointer.updated_at < 1
                        {
                            return Err(published_denied().into());
                        }
                        let record = revisions
                            .revision(&company_id, &key.workspace_id, pointer.version)
                            .await?;
                        let Some(record) = record else {
                            return Err(published_denied().into());
                        };
                        if record.document.company_id != pointer.company_id
                            || record.document.id != pointer.workspace_id
                            || record.document.menu_id != pointer.menu_id
                            || record.document.version != pointer.version
                            || record.document.state != MenuDefinitionState::Published
                        {
                            return Err(published_denied().into());
                        }
                        drop(revisions);
                        let mut menus = PgSupplementaryMenu::new(&mut *connection);
                        let menu = menus.published(&key.menu_id, &company_id).await?;
                        let Some(menu) = menu else {
                            return Err(published_denied().into());
                        };
                        drop(menus);
                        if menu.id != key.menu_id
                            || menu.company_id != company_id
                            || menu.state != MenuDefinitionState::Published
                            || record
                                .document
                                .validate_for_version(&menu, &approved, pointer.version)
                                .is_err()
                        {
                            return Err(published_denied().into());
                        }
                        let mut revisions = PgWorkspaceRevision::new(&mut *connection);
                        let current = revisions
                            .active(&company_id, &key.workspace_id)
                            .await?;
                        if current.as_ref() != Some(&pointer) {
                            return Err(published_denied().into());
                        }
                    }
                    Ok(resolved)
                })
            },
        )
        .await
        .map_err(tx_error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_identity_access_server::public::work_context::WorkScopeKind;

    fn trusted() -> TrustedActor {
        TrustedActor {
            user_id: "u1".to_string(),
            holding_id: "h1".to_string(),
            company_id: "c1".to_string(),
            branch_id: None,
            department_id: None,
            org_wide: true,
            session_id: "s1".to_string(),
            roles: BTreeSet::from(["tech".to_string()]),
            permissions: BTreeSet::new(),
            expires_at: 1000,
            identity_version: 1,
            assignment_id: "a1".to_string(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Holding,
            assignment_scope_node_id: None,
        }
    }

    fn people() -> Target {
        super::super::people::PeopleOwnerQuery::target()
    }

    fn crm() -> Target {
        super::super::crm::CrmOwnerQuery::target()
    }

    fn sales(kind: SalesDocumentKind) -> Target {
        super::super::sales::SalesOwnerQuery::target(kind)
    }

    fn finance() -> Target {
        super::super::finance::FinanceOwnerQuery::target()
    }

    fn pos() -> Target {
        super::super::pos::PosOwnerQuery::target()
    }

    fn raw(app: &str, module: &str, record_type: &str) -> Target {
        Target {
            app: app.to_string(),
            module: module.to_string(),
            record_type: record_type.to_string(),
        }
    }

    fn key(workspace_id: &str, menu_id: &str) -> WorkspaceBindingKey {
        WorkspaceBindingKey {
            workspace_id: workspace_id.to_string(),
            menu_id: menu_id.to_string(),
        }
    }

    #[test]
    fn bindings_reject_mixed_workspace_and_duplicate_keys() {
        let trusted = trusted();
        let exact = resolve_candidates(&trusted, "ws1", vec![(people(), key("ws1", "menu1"))])
            .unwrap();
        assert_eq!(exact.len(), 1);
        assert_eq!(exact.get(&people()), Some(&key("ws1", "menu1")));
        let mixed = resolve_candidates(
            &trusted,
            "ws1",
            vec![(people(), key("ws1", "menu1")), (crm(), key("ws2", "menu2"))],
        )
        .unwrap_err();
        assert_eq!(mixed.code, "WORKSPACE_QUERY_INVALID");
        let duplicate_target = resolve_candidates(
            &trusted,
            "ws1",
            vec![(people(), key("ws1", "menu1")), (people(), key("ws1", "menu2"))],
        )
        .unwrap_err();
        assert_eq!(duplicate_target.code, "WORKSPACE_QUERY_INVALID");
        let duplicate_target_same_key = resolve_candidates(
            &trusted,
            "ws1",
            vec![(people(), key("ws1", "menu1")), (people(), key("ws1", "menu1"))],
        )
        .unwrap_err();
        assert_eq!(duplicate_target_same_key.code, "WORKSPACE_QUERY_INVALID");
        let empty = resolve_candidates(&trusted, "ws1", Vec::new()).unwrap_err();
        assert_eq!(empty.code, "WORKSPACE_QUERY_INVALID");
    }

    #[test]
    fn bindings_reject_shared_key_and_unsupported_targets() {
        let trusted = trusted();
        let shared = resolve_candidates(
            &trusted,
            "ws1",
            vec![
                (people(), key("ws1", "menu1")),
                (crm(), key("ws1", "menu1")),
                (sales(SalesDocumentKind::Quote), key("ws1", "menu1")),
            ],
        )
        .unwrap_err();
        assert_eq!(shared.code, "WORKSPACE_QUERY_INVALID");
        for target in [
            raw("field", "visits", "visit"),
            raw("assets", "assets", "asset"),
            raw("ops", "inventory", "availability"),
            raw("sales", "sales", "invoice"),
            raw("ops", "people", "booking"),
        ] {
            assert_eq!(
                resolve_candidates(&trusted, "ws1", vec![(target, key("ws1", "menu1"))])
                    .err()
                    .unwrap()
                    .code,
                "WORKSPACE_QUERY_INVALID"
            );
        }
        let bad_approved = validate_approved(&BTreeSet::from([
            "valid_field".to_string(),
            "bad field".to_string(),
        ]))
        .unwrap_err();
        assert_eq!(bad_approved.code, "WORKSPACE_QUERY_INVALID");
        let core_approved = validate_approved(&BTreeSet::from(["core.secret".to_string()]))
            .unwrap_err();
        assert_eq!(core_approved.code, "WORKSPACE_QUERY_INVALID");
        assert!(validate_approved(&BTreeSet::from(["valid_field".to_string()])).is_ok());
    }

    #[test]
    fn bindings_allow_supported_targets_with_distinct_keys() {
        let trusted = trusted();
        let distinct_keys = resolve_candidates(
            &trusted,
            "ws1",
            vec![
                (people(), key("ws1", "menu1")),
                (crm(), key("ws1", "menu2")),
                (sales(SalesDocumentKind::Quote), key("ws1", "menu3")),
                (sales(SalesDocumentKind::Sales), key("ws1", "menu4")),
                (finance(), key("ws1", "menu5")),
                (pos(), key("ws1", "menu6")),
            ],
        )
        .unwrap();
        assert_eq!(distinct_keys.len(), 6);
        assert_eq!(distinct_keys.get(&people()), Some(&key("ws1", "menu1")));
        assert_eq!(distinct_keys.get(&crm()), Some(&key("ws1", "menu2")));
        assert_eq!(
            distinct_keys.get(&sales(SalesDocumentKind::Quote)),
            Some(&key("ws1", "menu3"))
        );
        assert_eq!(
            distinct_keys.get(&sales(SalesDocumentKind::Sales)),
            Some(&key("ws1", "menu4"))
        );
        assert_eq!(distinct_keys.get(&finance()), Some(&key("ws1", "menu5")));
        assert_eq!(distinct_keys.get(&pos()), Some(&key("ws1", "menu6")));
        assert_eq!(distinct_keys.get(&raw("field", "visits", "visit")), None);
        let shared_finance = resolve_candidates(
            &trusted,
            "ws1",
            vec![
                (finance(), key("ws1", "menu1")),
                (people(), key("ws1", "menu1")),
            ],
        )
        .unwrap_err();
        assert_eq!(shared_finance.code, "WORKSPACE_QUERY_INVALID");
        let shared_pos = resolve_candidates(
            &trusted,
            "ws1",
            vec![
                (pos(), key("ws1", "menu1")),
                (people(), key("ws1", "menu1")),
            ],
        )
        .unwrap_err();
        assert_eq!(shared_pos.code, "WORKSPACE_QUERY_INVALID");
    }

    #[test]
    fn bindings_reject_invalid_trusted_scope_and_allow_branch_scope() {
        let mut bad_branch = trusted();
        bad_branch.branch_id = Some("bad branch".to_string());
        bad_branch.assignment_scope = WorkScopeKind::Branch;
        bad_branch.assignment_scope_node_id = Some("bad branch".to_string());
        bad_branch.org_wide = false;
        assert_eq!(
            resolve_candidates(&bad_branch, "ws1", vec![(people(), key("ws1", "menu1"))])
                .err()
                .unwrap()
                .code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut holding_with_branch = trusted();
        holding_with_branch.branch_id = Some("branch1".to_string());
        assert_eq!(
            resolve_candidates(
                &holding_with_branch,
                "ws1",
                vec![(people(), key("ws1", "menu1"))],
            )
            .err()
            .unwrap()
            .code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut bad_role = trusted();
        bad_role.roles = BTreeSet::from(["bad role".to_string()]);
        assert_eq!(
            resolve_candidates(&bad_role, "ws1", vec![(people(), key("ws1", "menu1"))])
                .err()
                .unwrap()
                .code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut expired_shape = trusted();
        expired_shape.expires_at = 0;
        assert_eq!(
            resolve_candidates(&expired_shape, "ws1", vec![(people(), key("ws1", "menu1"))])
                .err()
                .unwrap()
                .code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut branch_scoped = trusted();
        branch_scoped.branch_id = Some("branch1".to_string());
        branch_scoped.org_wide = false;
        branch_scoped.assignment_scope = WorkScopeKind::Branch;
        branch_scoped.assignment_scope_node_id = Some("branch1".to_string());
        let resolved = resolve_candidates(
            &branch_scoped,
            "ws1",
            vec![(finance(), key("ws1", "menu1"))],
        )
        .unwrap();
        assert_eq!(resolved.get(&finance()), Some(&key("ws1", "menu1")));
    }

    #[test]
    fn bindings_reject_scope_node_mismatch_and_noncanonical_aliases() {
        let mut wrong_node = trusted();
        wrong_node.branch_id = Some("branch1".to_string());
        wrong_node.org_wide = false;
        wrong_node.assignment_scope = WorkScopeKind::Branch;
        wrong_node.assignment_scope_node_id = Some("branch2".to_string());
        assert_eq!(
            resolve_candidates(&wrong_node, "ws1", vec![(pos(), key("ws1", "menu1"))])
                .err()
                .unwrap()
                .code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut missing_node = trusted();
        missing_node.department_id = Some("dept1".to_string());
        missing_node.org_wide = false;
        missing_node.assignment_scope = WorkScopeKind::Department;
        assert_eq!(
            resolve_candidates(&missing_node, "ws1", vec![(pos(), key("ws1", "menu1"))])
                .err()
                .unwrap()
                .code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut wide_branch = trusted();
        wide_branch.branch_id = Some("branch1".to_string());
        wide_branch.assignment_scope = WorkScopeKind::Branch;
        wide_branch.assignment_scope_node_id = Some("branch1".to_string());
        assert_eq!(
            resolve_candidates(&wide_branch, "ws1", vec![(pos(), key("ws1", "menu1"))])
                .err()
                .unwrap()
                .code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut pos_branch = wide_branch;
        pos_branch.org_wide = false;
        let resolved =
            resolve_candidates(&pos_branch, "ws1", vec![(pos(), key("ws1", "menu1"))]).unwrap();
        assert_eq!(resolved.get(&pos()), Some(&key("ws1", "menu1")));
        for alias in [
            "Ext.Title",
            "ext%2etitle",
            "ext/title",
            "ext\\title",
            "ext..title",
            "core.title",
            "ext.core_title",
        ] {
            assert_eq!(
                validate_approved(&BTreeSet::from([alias.to_string()]))
                    .err()
                    .unwrap()
                    .code,
                "WORKSPACE_QUERY_INVALID"
            );
        }
        assert!(validate_approved(&BTreeSet::from(["ext.title".to_string()])).is_ok());
    }
}

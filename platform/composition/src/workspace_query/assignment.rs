use erpx_identity_access_server::public::work_context::WorkScopeKind;

pub(super) fn validate_assignment(
    admitted: &super::Admitted,
) -> Result<(), super::BusinessError> {
    if !super::valid_id(&admitted.assignment_id)
        || !super::valid_id(&admitted.company_id)
        || !super::valid_id(&admitted.holding_id)
        || admitted.assignment_version < 0
        || admitted
            .assignment_scope_node_id
            .as_deref()
            .is_some_and(|node| !super::valid_id(node))
    {
        return Err(super::record_denied());
    }
    match admitted.assignment_scope {
        WorkScopeKind::Holding => {
            if !admitted.org_wide || admitted.assignment_scope_node_id.is_some() {
                return Err(super::record_denied());
            }
        }
        WorkScopeKind::Branch => {
            let branch = admitted.branch_id.as_deref();
            if admitted.org_wide
                || !branch.is_some_and(super::valid_id)
                || admitted.assignment_scope_node_id.as_deref() != branch
            {
                return Err(super::record_denied());
            }
        }
        WorkScopeKind::Department => {
            let department = admitted.department_id.as_deref();
            if admitted.org_wide
                || !department.is_some_and(super::valid_id)
                || admitted.assignment_scope_node_id.as_deref() != department
            {
                return Err(super::record_denied());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{Admitted, Target};
    use super::validate_assignment;
    use erpx_identity_access_server::public::work_context::WorkScopeKind;

    fn admitted() -> Admitted {
        Admitted {
            target: Target {
                app: "ops".to_string(),
                module: "visits".to_string(),
                record_type: "visit".to_string(),
            },
            user_id: "u1".to_string(),
            holding_id: "h1".to_string(),
            company_id: "c1".to_string(),
            branch_id: None,
            department_id: None,
            org_wide: true,
            record_version: 1,
            session_id: "s1".to_string(),
            roles: vec!["tech".to_string()],
            identity_version: 1,
            assignment_id: "a1".to_string(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Holding,
            assignment_scope_node_id: None,
            prepared_at: 100,
            fields: vec![],
            filters: vec![],
            sorts: vec![],
            limit: 10,
            offset: 0,
            agg: None,
        }
    }

    fn denied(admitted: &Admitted) {
        assert_eq!(
            validate_assignment(admitted).unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
    }

    #[test]
    fn valid_holding_branch_and_department_assignments_pass() {
        assert!(validate_assignment(&admitted()).is_ok());
        let mut zero_version = admitted();
        zero_version.assignment_version = 0;
        assert!(validate_assignment(&zero_version).is_ok());
        let mut branch = admitted();
        branch.org_wide = false;
        branch.branch_id = Some("b1".to_string());
        branch.assignment_scope = WorkScopeKind::Branch;
        branch.assignment_scope_node_id = Some("b1".to_string());
        assert!(validate_assignment(&branch).is_ok());
        let mut department = admitted();
        department.org_wide = false;
        department.department_id = Some("d1".to_string());
        department.assignment_scope = WorkScopeKind::Department;
        department.assignment_scope_node_id = Some("d1".to_string());
        assert!(validate_assignment(&department).is_ok());
    }

    #[test]
    fn blank_noncanonical_and_stale_assignment_are_denied() {
        let mut blank = admitted();
        blank.assignment_id = String::new();
        denied(&blank);
        let mut noncanonical = admitted();
        noncanonical.assignment_id = "a 1".to_string();
        denied(&noncanonical);
        let mut stale = admitted();
        stale.assignment_version = -1;
        denied(&stale);
        let mut invalid_node = admitted();
        invalid_node.org_wide = false;
        invalid_node.branch_id = Some("b 1".to_string());
        invalid_node.assignment_scope = WorkScopeKind::Branch;
        invalid_node.assignment_scope_node_id = Some("b 1".to_string());
        denied(&invalid_node);
        let mut blank_company = admitted();
        blank_company.company_id = String::new();
        denied(&blank_company);
        let mut malformed_company = admitted();
        malformed_company.company_id = "c 1".to_string();
        denied(&malformed_company);
        let mut malformed_holding = admitted();
        malformed_holding.holding_id = "h 1".to_string();
        denied(&malformed_holding);
        let mut malformed_holding_node = admitted();
        malformed_holding_node.assignment_scope_node_id = Some("b 1".to_string());
        denied(&malformed_holding_node);
    }

    #[test]
    fn incoherent_scope_is_denied() {
        let mut holding_not_wide = admitted();
        holding_not_wide.org_wide = false;
        denied(&holding_not_wide);
        let mut holding_node = admitted();
        holding_node.assignment_scope_node_id = Some("b1".to_string());
        denied(&holding_node);
        let mut branch_wide = admitted();
        branch_wide.branch_id = Some("b1".to_string());
        branch_wide.assignment_scope = WorkScopeKind::Branch;
        branch_wide.assignment_scope_node_id = Some("b1".to_string());
        denied(&branch_wide);
        let mut branch_no_node = admitted();
        branch_no_node.org_wide = false;
        branch_no_node.branch_id = Some("b1".to_string());
        branch_no_node.assignment_scope = WorkScopeKind::Branch;
        denied(&branch_no_node);
        let mut branch_mismatch = admitted();
        branch_mismatch.org_wide = false;
        branch_mismatch.branch_id = Some("b1".to_string());
        branch_mismatch.assignment_scope = WorkScopeKind::Branch;
        branch_mismatch.assignment_scope_node_id = Some("b2".to_string());
        denied(&branch_mismatch);
        let mut branch_missing = admitted();
        branch_missing.org_wide = false;
        branch_missing.assignment_scope = WorkScopeKind::Branch;
        branch_missing.assignment_scope_node_id = Some("b1".to_string());
        denied(&branch_missing);
        let mut branch_empty = admitted();
        branch_empty.org_wide = false;
        branch_empty.branch_id = Some(String::new());
        branch_empty.assignment_scope = WorkScopeKind::Branch;
        branch_empty.assignment_scope_node_id = Some(String::new());
        denied(&branch_empty);
        let mut department_wide = admitted();
        department_wide.department_id = Some("d1".to_string());
        department_wide.assignment_scope = WorkScopeKind::Department;
        department_wide.assignment_scope_node_id = Some("d1".to_string());
        denied(&department_wide);
        let mut department_mismatch = admitted();
        department_mismatch.org_wide = false;
        department_mismatch.department_id = Some("d1".to_string());
        department_mismatch.assignment_scope = WorkScopeKind::Department;
        department_mismatch.assignment_scope_node_id = Some("d2".to_string());
        denied(&department_mismatch);
        let mut department_missing = admitted();
        department_missing.org_wide = false;
        department_missing.assignment_scope = WorkScopeKind::Department;
        department_missing.assignment_scope_node_id = Some("d1".to_string());
        denied(&department_missing);
    }
}

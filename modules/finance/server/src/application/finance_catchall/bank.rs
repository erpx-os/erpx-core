use crate::domain::finance_catchall::Action;

pub(super) fn is_get_workspace(action: &Action) -> bool {
    matches!(
        action,
        Action::BankWorkspace | Action::BankMatchGroupWorkspace
    )
}

pub(super) fn is_post_command(action: &Action) -> bool {
    matches!(
        action,
        Action::BankStatementsImport
            | Action::BankGenericImport
            | Action::BankTransactionReconcile { .. }
            | Action::BankOther
            | Action::BankCsvMappingCreate
            | Action::BankCsvImportCreate
            | Action::BankMatchGroupPropose
            | Action::BankMatchGroupDecide { .. }
    )
}

pub(super) fn route_requires_key(action: &Action) -> bool {
    matches!(
        action,
        Action::BankCsvMappingCreate
            | Action::BankCsvImportCreate
            | Action::BankMatchGroupPropose
            | Action::BankMatchGroupDecide { .. }
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::finance_catchall::Action;

    #[test]
    fn bank_get_workspaces_require_actor() {
        for action in [Action::BankWorkspace, Action::BankMatchGroupWorkspace] {
            assert!(is_get_workspace(&action), "{action:?}");
            assert!(!is_post_command(&action), "{action:?}");
        }
        assert!(!is_get_workspace(&Action::BankOther));
    }

    #[test]
    fn bank_post_family_owns_key_downstream() {
        for action in [
            Action::BankStatementsImport,
            Action::BankGenericImport,
            Action::BankTransactionReconcile { id: "t1".into() },
            Action::BankOther,
        ] {
            assert!(is_post_command(&action), "{action:?}");
            assert!(!route_requires_key(&action), "{action:?}");
        }
    }

    #[test]
    fn bank_csv_match_commands_require_key() {
        for action in [
            Action::BankCsvMappingCreate,
            Action::BankCsvImportCreate,
            Action::BankMatchGroupPropose,
            Action::BankMatchGroupDecide {
                id: "g1".into(),
                action: "confirm",
            },
        ] {
            assert!(is_post_command(&action), "{action:?}");
            assert!(route_requires_key(&action), "{action:?}");
        }
    }
}

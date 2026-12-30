use super::{Action, Classification, PINNED, RUST, TRANSPORT, classified, id, sub_action};

pub(super) fn workspace(segments: &[&str]) -> Option<Classification> {
    if segments.len() == 1 && segments.first() == Some(&"bank") {
        return Some(classified(Action::BankWorkspace, TRANSPORT));
    }
    None
}

pub(super) fn match_workspace(segments: &[&str]) -> Option<Classification> {
    if segments.len() == 1 && segments.first() == Some(&"bank-match-groups") {
        return Some(classified(Action::BankMatchGroupWorkspace, RUST));
    }
    None
}

pub(super) fn command(segments: &[&str]) -> Option<Classification> {
    if segments.first() != Some(&"bank") {
        return None;
    }
    if segments.get(1) == Some(&"statements") && segments.get(2) == Some(&"import") {
        return Some(classified(Action::BankStatementsImport, PINNED));
    }
    if segments.len() == 3 && segments[1] == "statements" && segments[2] == "generic-import" {
        return Some(classified(Action::BankGenericImport, PINNED));
    }
    if segments.len() == 4 && segments[1] == "transactions" && segments[3] == "reconcile" {
        return Some(classified(
            Action::BankTransactionReconcile {
                id: id(segments, 2),
            },
            PINNED,
        ));
    }
    Some(classified(Action::BankOther, TRANSPORT))
}

pub(super) fn csv_match(segments: &[&str]) -> Option<Classification> {
    match segments.first().copied().unwrap_or_default() {
        "bank-csv-mappings" if segments.len() == 1 => {
            Some(classified(Action::BankCsvMappingCreate, RUST))
        }
        "bank-csv-imports" if segments.len() == 1 => {
            Some(classified(Action::BankCsvImportCreate, RUST))
        }
        "bank-match-groups" if segments.len() == 1 => {
            Some(classified(Action::BankMatchGroupPropose, RUST))
        }
        "bank-match-groups" if segments.len() == 3 => {
            sub_action(segments, 2, &["confirm", "reverse", "reject"]).map(|a| {
                classified(
                    Action::BankMatchGroupDecide {
                        id: id(segments, 1),
                        action: a,
                    },
                    RUST,
                )
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Action, Disposition, GetQuery, classify_get, classify_post};

    fn get(segments: &[&str]) -> Result<super::super::Classification, super::super::CatchAllError> {
        classify_get(segments, GetQuery::default())
    }

    fn post(
        segments: &[&str],
    ) -> Result<super::super::Classification, super::super::CatchAllError> {
        classify_post(segments)
    }

    #[test]
    fn bank_get_workspace() {
        let c = get(&["bank"]).unwrap();
        assert_eq!(c.action, Action::BankWorkspace);
        assert_eq!(c.disposition, Disposition::NativeTransport);
        let q = GetQuery {
            has_any: true,
            ..Default::default()
        };
        assert_eq!(
            classify_get(&["bank"], q).unwrap().action,
            Action::BankWorkspace
        );
        assert_eq!(get(&["bank", "accounts"]).unwrap_err().code, "NOT_FOUND");
        assert_eq!(get(&[]).unwrap_err().code, "NOT_FOUND");
    }

    #[test]
    fn bank_get_match_group_workspace() {
        let c = get(&["bank-match-groups"]).unwrap();
        assert_eq!(c.action, Action::BankMatchGroupWorkspace);
        assert_eq!(c.disposition, Disposition::RustWorkspace);
        assert_eq!(
            get(&["bank-match-groups", "g1"]).unwrap_err().code,
            "NOT_FOUND"
        );
    }

    #[test]
    fn bank_post_command_family() {
        let c = post(&["bank", "statements", "import"]).unwrap();
        assert_eq!(c.action, Action::BankStatementsImport);
        assert_eq!(c.disposition, Disposition::NativePinned);
        let c = post(&["bank", "statements", "import", "extra"]).unwrap();
        assert_eq!(c.action, Action::BankStatementsImport);
        let c = post(&["bank", "statements", "generic-import"]).unwrap();
        assert_eq!(c.action, Action::BankGenericImport);
        assert_eq!(c.disposition, Disposition::NativePinned);
        let c = post(&["bank", "transactions", "t1", "reconcile"]).unwrap();
        assert_eq!(
            c.action,
            Action::BankTransactionReconcile { id: "t1".into() }
        );
        assert_eq!(c.disposition, Disposition::NativePinned);
        for segments in [
            &["bank"][..],
            &["bank", "accounts"][..],
            &["bank", "transactions", "t1", "bogus"][..],
            &["bank", "statements", "bogus"][..],
        ] {
            let c = post(segments).unwrap();
            assert_eq!(c.action, Action::BankOther, "{segments:?}");
            assert_eq!(c.disposition, Disposition::NativeTransport, "{segments:?}");
        }
    }

    #[test]
    fn bank_post_csv_and_match_group() {
        let c = post(&["bank-csv-mappings"]).unwrap();
        assert_eq!(c.action, Action::BankCsvMappingCreate);
        assert_eq!(c.disposition, Disposition::RustWorkspace);
        let c = post(&["bank-csv-imports"]).unwrap();
        assert_eq!(c.action, Action::BankCsvImportCreate);
        assert_eq!(c.disposition, Disposition::RustWorkspace);
        let c = post(&["bank-match-groups"]).unwrap();
        assert_eq!(c.action, Action::BankMatchGroupPropose);
        assert_eq!(c.disposition, Disposition::RustWorkspace);
        for action in ["confirm", "reverse", "reject"] {
            let c = post(&["bank-match-groups", "g1", action]).unwrap();
            assert_eq!(
                c.action,
                Action::BankMatchGroupDecide {
                    id: "g1".into(),
                    action
                },
                "{action}"
            );
            assert_eq!(c.disposition, Disposition::RustWorkspace, "{action}");
        }
        assert_eq!(
            post(&["bank-match-groups", "g1", "bogus"])
                .unwrap_err()
                .code,
            "NOT_FOUND"
        );
        assert_eq!(
            post(&["bank-csv-mappings", "x"]).unwrap_err().code,
            "NOT_FOUND"
        );
        assert_eq!(
            post(&["bank-csv-imports", "x"]).unwrap_err().code,
            "NOT_FOUND"
        );
    }
}

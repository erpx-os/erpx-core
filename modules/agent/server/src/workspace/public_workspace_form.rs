pub use crate::workspace::workspace_form_postgres::{
    PgWorkspaceForm, WorkspaceFormEditRequest, WorkspaceFormError, WorkspaceFormRequest,
    WorkspaceFormSubmitRequest,
};
pub use crate::supplementary_menu::domain_supplementary_menu::{
    ApprovedFields, MenuDefinition, MenuField, MenuSubmissionValue, ValidatedMenuSubmission,
};
pub use crate::workspace::domain_workspace_collection::CollectionRecord;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supplementary_menu::domain_supplementary_menu::{
        MenuDefinitionState, MenuFieldKind, MenuStorageBinding,
    };
    use std::collections::BTreeMap;

    fn definition() -> MenuDefinition {
        MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![MenuField {
                name: "note".to_owned(),
                label: "note".to_owned(),
                kind: MenuFieldKind::Text,
                required: true,
                validation: None,
                default: None,
                audience: Vec::new(),
                read_audience: Vec::new(),
                export_audience: Vec::new(),
                extension_field: "shift.note".to_owned(),
            }],
        }
    }

    fn validated(company_id: &str, version: i64) -> ValidatedMenuSubmission {
        ValidatedMenuSubmission {
            menu_id: "menu-shift-record".to_owned(),
            company_id: company_id.to_owned(),
            version,
            collection: "ext_shift_records".to_owned(),
            values: BTreeMap::from([(
                "note".to_owned(),
                MenuSubmissionValue::Text("hi".to_owned()),
            )]),
            extension_values: BTreeMap::new(),
        }
    }

    fn approved() -> ApprovedFields {
        ApprovedFields::new(["shift.note".to_owned()])
    }

    #[test]
    fn typed_submission_becomes_versioned_collection_record() {
        let record =
            CollectionRecord::from_validated(&validated("company", 1), &definition(), &approved())
                .unwrap();
        assert_eq!(record.company_id, "company");
        assert_eq!(record.menu_id, "menu-shift-record");
        assert_eq!(record.collection, "ext_shift_records");
        assert_eq!(record.version, 1);
        assert_eq!(record.values["note"], serde_json::json!("hi"));
    }

    #[test]
    fn foreign_tenant_and_stale_version_submissions_are_rejected() {
        let definition = definition();
        assert_eq!(
            CollectionRecord::from_validated(&validated("other", 1), &definition, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_SCOPE_MISMATCH"
        );
        assert_eq!(
            CollectionRecord::from_validated(&validated("company", 2), &definition, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_VERSION_MISMATCH"
        );
    }
}

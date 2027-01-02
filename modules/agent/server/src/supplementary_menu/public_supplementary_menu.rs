pub use crate::supplementary_menu::supplementary_menu_postgres::{
    PgSupplementaryMenu, SupplementaryMenuError,
};
pub use crate::supplementary_menu::application_supplementary_menu::{
    MENU_GENERATION_FEATURE, MENU_PUBLISHED_MAX_BATCHES, MENU_PUBLISHED_PAGE_SIZE,
    MENU_PUBLISHED_RAW_BATCH, MENU_SUBMISSION_READ_LIMIT, MenuDraftProvenance, MenuDraftRecord,
    MenuGenerationFunding, MenuGenerationInput, MenuGenerationPorts, MenuGenerationRecord,
    MenuProviderSnapshot, MenuPublishGate, MenuPublishGateReason, MenuPublishInput,
    MenuPublishOutcome, MenuPublishedSummary, MenuResolvedEndpoint, MenuSubmissionEditInput,
    MenuSubmissionEditRecord, MenuSubmissionInput, MenuSubmissionReadInput, MenuSubmissionRecord,
    StoredMenuSubmission, SupplementaryMenuPorts, VisibleMenuSubmission, decode_menu_cursor,
    edit_menu_submission, encode_menu_cursor, export_menu_submissions, gate_menu_publish,
    gate_menu_publish_routed, generate_menu_draft, parse_menu_definition,
    preview_permission_impact, publish_initial_menu_definition, publish_menu_definition,
    read_menu_submissions, submit_menu_submission, validate_menu_definition,
    validate_menu_submission,
};
pub use crate::workspace::application_workspace_form::{
    WorkspaceFormEditInput, WorkspaceFormInput, WorkspaceFormSubmitInput, edit_workspace_form,
    submit_workspace_form, workspace_form_fields,
};
pub use crate::workspace::application_workspace_generation::{
    WORKSPACE_GENERATION_FEATURE, WorkspaceDraftProvenance, WorkspaceDraftRecord,
    WorkspaceGenerationInput, WorkspaceGenerationRecord, WorkspaceGenerationStore,
    generate_workspace_draft, validate_workspace_draft, workspace_generation_messages_with_key,
    workspace_generation_request_with_key,
};
pub use crate::supplementary_menu::workspace_projection::{
    ApprovedChart, ApprovedChartPoint, ApprovedChartSeries, ProjectedFieldValue,
    ProjectedWorkspaceDocument, ProjectedWorkspaceNode, ProjectedWorkspacePage,
    PublishedWorkspace, WorkspacePreviewInput, WorkspaceProjectionInput,
    parse_projected_document, project_approved_chart, project_published_workspace,
    project_workspace_preview, project_workspace_view,
};
pub use crate::workspace::application_workspace_relation::{
    RelationDeleteInput, RelationReadInput, RelationWriteInput, check_relation_before_write,
    check_relation_set_before_write, check_relation_submission, edit_menu_submission_with_relation,
    plan_relation_delete_for_command, resolve_relation_for_read, resolve_relations_for_read,
    stored_record, submit_menu_submission_with_relation,
};
pub use crate::supplementary_menu::menu_impact::{
    FieldAccessAction, FieldPermissionImpact, MenuHumanDecision, MenuImpact, MenuImpactAssessment,
    MenuImpactDecision, MenuImpactLevel, MenuImpactReason, PermissionAccessChange,
    PermissionImpact, classify_menu_impact, permission_impact,
};
pub use crate::supplementary_menu::schema_projection::{
    FieldAccess, FieldTypeDescriptor, FieldValueType, ProjectedSchema, field_type, field_types,
    project_schema,
};
pub use crate::supplementary_menu::domain_supplementary_menu::{
    ApprovedFields, MAX_APPROVED_FIELDS, MenuDefinition, MenuDefinitionState, MenuField,
    MenuFieldKind, MenuFieldRule, MenuStorageBinding, MenuSubmission, MenuSubmissionValue,
    ValidatedMenuSubmission,
};
pub use crate::supplementary_menu::synthetic_rows::{SyntheticRow, synthetic_rows};
pub use crate::workspace::domain_workspace_collection::CollectionRecord;
pub use crate::workspace::domain_workspace_relation::{
    CollectionRelation, RelationCardinality, RelationDeletionPlan, RelationOnDelete,
    ResolvedRelation, check_relation_set, check_relation_write,
    check_relation_write_set_with_existing, check_relation_write_with_existing,
    plan_relation_delete, resolve_relation,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::workspace_document::{
        DocumentNode, NodePropValue, PageDocument, WorkspaceDocument,
    };
    use serde_json::json;
    use std::collections::{BTreeMap, BTreeSet};

    fn menu_field(name: &str, kind: MenuFieldKind, extension: &str) -> MenuField {
        MenuField {
            name: name.to_owned(),
            label: name.to_owned(),
            kind,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: extension.to_owned(),
        }
    }

    fn menu() -> MenuDefinition {
        MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![
                menu_field("hours", MenuFieldKind::Number, "shift.hours"),
                menu_field("amount", MenuFieldKind::Money, "shift.amount"),
            ],
        }
    }

    fn bound(id: &str, field: &str) -> DocumentNode {
        let mut node = DocumentNode {
            id: id.to_owned(),
            component: "menu_field_value".to_owned(),
            field: Some(field.to_owned()),
            label: Some(field.to_owned()),
            text: None,
            props: BTreeMap::new(),
            children: Vec::new(),
        };
        node.props
            .insert("field".to_owned(), NodePropValue::Text(field.to_owned()));
        node.props
            .insert("label".to_owned(), NodePropValue::Text(field.to_owned()));
        node.props
            .insert("show_empty".to_owned(), NodePropValue::Boolean(false));
        node
    }

    fn document() -> WorkspaceDocument {
        WorkspaceDocument {
            id: "workspace-shift".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift workspace".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            menu_id: "menu-shift-record".to_owned(),
            pages: vec![PageDocument {
                id: "page-main".to_owned(),
                title: "Main".to_owned(),
                route: "ext/shift-record".to_owned(),
                children: vec![bound("node-hours", "hours"), bound("node-amount", "amount")],
            }],
        }
    }

    fn input() -> WorkspaceProjectionInput {
        WorkspaceProjectionInput {
            company_id: "company".to_owned(),
            expected_menu_version: 1,
            expected_document_version: 1,
            approved_extension_fields: ["shift.hours".to_owned(), "shift.amount".to_owned()]
                .into_iter()
                .collect(),
            actor_roles: BTreeSet::new(),
            authorized_fields: ["hours".to_owned(), "amount".to_owned()]
                .into_iter()
                .collect(),
            money_allowed: true,
            actor_id: Some("owner-1".to_owned()),
            read_all_records: false,
            branch_id: None,
            department_id: None,
            record_actor_id: "owner-1".to_owned(),
            record_branch_id: None,
            record_department_id: None,
            record_version: 1,
            stored_values: BTreeMap::from([
                ("hours".to_owned(), json!(987)),
                ("amount".to_owned(), json!(500)),
            ]),
        }
    }

    #[test]
    fn published_projection_reaches_authorized_caller() {
        let view = project_workspace_view(&document(), &menu(), &input()).unwrap();
        assert_eq!(view.id, "workspace-shift");
        assert_eq!(view.version, 1);
        assert_eq!(view.pages.len(), 1);
        assert_eq!(view.pages[0].id, "page-main");
        let published =
            project_published_workspace(&document(), &menu(), &input(), "page-main").unwrap();
        assert_eq!(published.page_id, "page-main");
        assert_eq!(published.menu_version, 1);
        assert_eq!(published.document, view);
        assert_eq!(
            project_published_workspace(&document(), &menu(), &input(), "page-absent")
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_NOT_FOUND"
        );
        let chart = project_approved_chart(&menu(), &input(), &["hours".to_owned()]).unwrap();
        assert_eq!(chart.series[0].points[0].value, 987);
        let wire = serde_json::to_string(&view).unwrap();
        assert_eq!(parse_projected_document(&wire).unwrap(), view);
    }

    #[test]
    fn denied_caller_fails_closed_without_state_leak() {
        let mut denied = input();
        denied.actor_id = Some("other-1".to_owned());
        let mut draft = menu();
        draft.state = MenuDefinitionState::Draft;
        assert_eq!(
            project_workspace_view(&document(), &draft, &denied)
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_NOT_FOUND"
        );
        assert_eq!(
            project_workspace_view(&document(), &menu(), &denied)
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_NOT_FOUND"
        );
        let mut hidden = input();
        hidden.authorized_fields.remove("hours");
        let error = project_approved_chart(&menu(), &hidden, &["hours".to_owned()]).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_CHART_INVALID");
        assert!(!error.message.contains("987"));
    }

    #[test]
    fn relation_guards_deny_source_read_through_public_surface() {
        let mut note = menu_field("note", MenuFieldKind::Text, "shift.note");
        note.required = true;
        let mut lead = menu_field("lead", MenuFieldKind::Text, "shift.lead");
        lead.audience = vec!["managers".to_owned()];
        lead.read_audience = vec!["supervisors".to_owned()];
        let source = MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![
                note,
                menu_field("hours", MenuFieldKind::Number, "shift.hours"),
                lead,
            ],
        };
        let mut code = menu_field("code", MenuFieldKind::Text, "crew.code");
        code.required = true;
        code.read_audience = vec!["managers".to_owned()];
        let target = MenuDefinition {
            id: "menu-crew-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Crew record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_crew_records".to_owned(),
            },
            fields: vec![
                code,
                menu_field("display", MenuFieldKind::Text, "crew.display"),
                menu_field("level", MenuFieldKind::Number, "crew.level"),
            ],
        };
        let relation = CollectionRelation {
            id: "shift-lead-relation".to_owned(),
            company_id: "company".to_owned(),
            source_menu_id: "menu-shift-record".to_owned(),
            source_collection: "ext_shift_records".to_owned(),
            source_field: "lead".to_owned(),
            target_menu_id: "menu-crew-record".to_owned(),
            target_collection: "ext_crew_records".to_owned(),
            target_key_field: "code".to_owned(),
            cardinality: RelationCardinality::ManyToOne,
            on_delete: RelationOnDelete::Restrict,
        };
        let approved: BTreeSet<String> = [
            "shift.note", "shift.hours", "shift.lead", "crew.code", "crew.display", "crew.level",
        ]
        .iter()
        .map(|tag| tag.to_string())
        .collect();
        let roles = |tags: &[&str]| {
            tags.iter().map(|tag| tag.to_string()).collect::<BTreeSet<String>>()
        };
        let source_record = |lead: &str| CollectionRecord {
            company_id: "company".to_owned(),
            menu_id: "menu-shift-record".to_owned(),
            collection: "ext_shift_records".to_owned(),
            version: 1,
            values: BTreeMap::from([
                ("note".to_owned(), json!("hello")),
                ("hours".to_owned(), json!(8)),
                ("lead".to_owned(), json!(lead)),
            ]),
            preserved: BTreeMap::new(),
        };
        let target_record = |code: &str| CollectionRecord {
            company_id: "company".to_owned(),
            menu_id: "menu-crew-record".to_owned(),
            collection: "ext_crew_records".to_owned(),
            version: 1,
            values: BTreeMap::from([
                ("code".to_owned(), json!(code)),
                ("display".to_owned(), json!("Crew lead")),
                ("level".to_owned(), json!(3)),
            ]),
            preserved: BTreeMap::new(),
        };
        let targets = vec![target_record("crew-1")];
        let write_denied = check_relation_before_write(
            &relation,
            &source,
            &target,
            &RelationWriteInput {
                company_id: "company".to_owned(),
                approved_extension_fields: approved.clone(),
                actor_roles: roles(&["managers"]),
                authorized_fields: BTreeSet::from([
                    "note".to_owned(),
                    "hours".to_owned(),
                    "lead".to_owned(),
                ]),
            },
            &source_record("crew-1"),
            &targets,
        )
        .unwrap_err();
        assert_eq!(write_denied.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        let read_denied = resolve_relation_for_read(
            &relation,
            &source,
            &target,
            &RelationReadInput {
                company_id: "company".to_owned(),
                approved_extension_fields: approved.clone(),
                actor_roles: roles(&["managers"]),
                authorized_fields: BTreeSet::from([
                    "lead".to_owned(),
                    "code".to_owned(),
                    "display".to_owned(),
                    "level".to_owned(),
                ]),
            },
            &source_record("crew-1"),
            &targets,
        )
        .unwrap_err();
        assert_eq!(read_denied.code, write_denied.code);
        let delete_input = |tags: &[&str]| RelationDeleteInput {
            company_id: "company".to_owned(),
            approved_extension_fields: approved.clone(),
            actor_roles: roles(tags),
            authorized_fields: BTreeSet::from([
                "lead".to_owned(),
                "code".to_owned(),
                "display".to_owned(),
                "level".to_owned(),
            ]),
            actor_id: "editor-1".to_owned(),
        };
        let denied = plan_relation_delete_for_command(
            &relation,
            &source,
            &target,
            &delete_input(&["managers"]),
            &target_record("crew-1"),
            &[source_record("crew-1")],
        )
        .unwrap_err();
        let denied_unreferenced = plan_relation_delete_for_command(
            &relation,
            &source,
            &target,
            &delete_input(&["managers"]),
            &target_record("crew-3"),
            &[source_record("crew-2")],
        )
        .unwrap_err();
        assert_eq!(denied.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(denied_unreferenced.code, denied.code);
        let mut clearing = relation.clone();
        clearing.on_delete = RelationOnDelete::Clear;
        let denied_clear = plan_relation_delete_for_command(
            &clearing,
            &source,
            &target,
            &delete_input(&["managers"]),
            &target_record("crew-1"),
            &[source_record("crew-1")],
        )
        .unwrap_err();
        assert_eq!(denied_clear.code, denied.code);
        let mut no_lead = delete_input(&["managers", "supervisors"]);
        no_lead.authorized_fields.remove("lead");
        let denied_no_lead = plan_relation_delete_for_command(
            &relation,
            &source,
            &target,
            &no_lead,
            &target_record("crew-3"),
            &[source_record("crew-2")],
        )
        .unwrap_err();
        assert_eq!(denied_no_lead.code, denied.code);
        let mut no_code = delete_input(&["managers", "supervisors"]);
        no_code.authorized_fields.remove("code");
        let denied_no_code = plan_relation_delete_for_command(
            &relation,
            &source,
            &target,
            &no_code,
            &target_record("crew-3"),
            &[source_record("crew-2")],
        )
        .unwrap_err();
        assert_eq!(denied_no_code.code, denied.code);
        let plan = plan_relation_delete_for_command(
            &relation,
            &source,
            &target,
            &delete_input(&["managers", "supervisors"]),
            &target_record("crew-3"),
            &[source_record("crew-2")],
        )
        .unwrap();
        assert_eq!(plan, RelationDeletionPlan::default());
    }

    #[test]
    fn with_key_builders_are_exported_from_supplementary_menu() {
        let _: fn(
            &WorkspaceGenerationInput,
            &ProjectedSchema,
            &[SyntheticRow],
            Option<&str>,
        ) -> serde_json::Value = workspace_generation_request_with_key;
        let _: fn(
            &WorkspaceGenerationInput,
            &ProjectedSchema,
            &[SyntheticRow],
            Option<&str>,
        ) -> Vec<crate::transport::domain_transport::AiMessage> = workspace_generation_messages_with_key;
    }

    #[test]
    fn relation_write_with_existing_allows_self_rename_through_public_surface() {
        let mut name = menu_field("name", MenuFieldKind::Text, "category.name");
        name.required = true;
        let category = MenuDefinition {
            id: "menu-category-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Category record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_category_records".to_owned(),
            },
            fields: vec![
                name,
                menu_field("parent", MenuFieldKind::Text, "category.parent"),
            ],
        };
        let mut relation = CollectionRelation {
            id: "category-parent-relation".to_owned(),
            company_id: "company".to_owned(),
            source_menu_id: "menu-category-record".to_owned(),
            source_collection: "ext_category_records".to_owned(),
            source_field: "parent".to_owned(),
            target_menu_id: "menu-category-record".to_owned(),
            target_collection: "ext_category_records".to_owned(),
            target_key_field: "name".to_owned(),
            cardinality: RelationCardinality::OneToOne,
            on_delete: RelationOnDelete::Cascade,
        };
        let approved = ApprovedFields::new(
            ["category.name", "category.parent"]
                .into_iter()
                .map(str::to_owned),
        );
        let record = |value: &str, parent: Option<&str>| {
            let mut values = BTreeMap::from([("name".to_owned(), json!(value))]);
            if let Some(parent) = parent {
                values.insert("parent".to_owned(), json!(parent));
            }
            CollectionRecord {
                company_id: "company".to_owned(),
                menu_id: "menu-category-record".to_owned(),
                collection: "ext_category_records".to_owned(),
                version: 1,
                values,
                preserved: BTreeMap::new(),
            }
        };
        let records = vec![record("root", None), record("alpha", Some("root"))];
        let roles = BTreeSet::from(["staff".to_owned()]);
        let authorized = BTreeSet::from(["parent".to_owned()]);
        check_relation_write_with_existing(
            &relation,
            &category,
            &category,
            &approved,
            &roles,
            &authorized,
            Some(&records[1]),
            &record("alpha2", Some("root")),
            &records,
        )
        .unwrap();
        assert_eq!(
            check_relation_write(
                &relation,
                &category,
                &category,
                &approved,
                &roles,
                &authorized,
                &record("alpha2", Some("root")),
                &records,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_CARDINALITY"
        );
        let with_sibling = vec![
            record("root", None),
            record("alpha", Some("root")),
            record("beta", Some("root")),
        ];
        assert_eq!(
            check_relation_write_with_existing(
                &relation,
                &category,
                &category,
                &approved,
                &roles,
                &authorized,
                Some(&with_sibling[1]),
                &record("alpha2", Some("root")),
                &with_sibling,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_CARDINALITY"
        );
        relation.cardinality = RelationCardinality::ManyToOne;
        check_relation_write_with_existing(
            &relation,
            &category,
            &category,
            &approved,
            &roles,
            &authorized,
            Some(&records[1]),
            &record("alpha2", Some("root")),
            &records,
        )
        .unwrap();
    }

    #[test]
    fn write_set_insert_rejects_duplicate_self_key_through_public_surface() {
        let mut name = menu_field("name", MenuFieldKind::Text, "category.name");
        name.required = true;
        let category = MenuDefinition {
            id: "menu-category-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Category record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_category_records".to_owned(),
            },
            fields: vec![
                name,
                menu_field("parent", MenuFieldKind::Text, "category.parent"),
            ],
        };
        let mut relation = CollectionRelation {
            id: "category-parent-relation".to_owned(),
            company_id: "company".to_owned(),
            source_menu_id: "menu-category-record".to_owned(),
            source_collection: "ext_category_records".to_owned(),
            source_field: "parent".to_owned(),
            target_menu_id: "menu-category-record".to_owned(),
            target_collection: "ext_category_records".to_owned(),
            target_key_field: "name".to_owned(),
            cardinality: RelationCardinality::ManyToOne,
            on_delete: RelationOnDelete::Cascade,
        };
        let approved = ApprovedFields::new(
            ["category.name", "category.parent"]
                .into_iter()
                .map(str::to_owned),
        );
        let record = |value: &str, parent: Option<&str>| {
            let mut values = BTreeMap::from([("name".to_owned(), json!(value))]);
            if let Some(parent) = parent {
                values.insert("parent".to_owned(), json!(parent));
            }
            CollectionRecord {
                company_id: "company".to_owned(),
                menu_id: "menu-category-record".to_owned(),
                collection: "ext_category_records".to_owned(),
                version: 1,
                values,
                preserved: BTreeMap::new(),
            }
        };
        let records = vec![record("root", None), record("alpha", Some("root"))];
        let roles = BTreeSet::from(["staff".to_owned()]);
        let authorized = BTreeSet::from(["parent".to_owned()]);
        check_relation_write_set_with_existing(
            &relation,
            &category,
            &category,
            &approved,
            &roles,
            &authorized,
            None,
            &record("beta", Some("alpha")),
            &records,
            &records,
        )
        .unwrap();
        assert_eq!(
            check_relation_write_set_with_existing(
                &relation,
                &category,
                &category,
                &approved,
                &roles,
                &authorized,
                None,
                &record("alpha", None),
                &records,
                &records,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_AMBIGUOUS_REFERENCE"
        );
        relation.cardinality = RelationCardinality::OneToOne;
        assert_eq!(
            check_relation_write_set_with_existing(
                &relation,
                &category,
                &category,
                &approved,
                &roles,
                &authorized,
                None,
                &record("beta", Some("root")),
                &records,
                &records,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_CARDINALITY"
        );
    }

    #[test]
    fn relation_set_guard_rejects_non_self_one_to_one_duplicates_through_public_surface() {
        let mut note = menu_field("note", MenuFieldKind::Text, "shift.note");
        note.required = true;
        let mut lead = menu_field("lead", MenuFieldKind::Text, "shift.lead");
        lead.audience = vec!["managers".to_owned()];
        let source = MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![
                note,
                menu_field("hours", MenuFieldKind::Number, "shift.hours"),
                lead,
                menu_field("reviewed", MenuFieldKind::Boolean, "shift.reviewed"),
            ],
        };
        let mut code = menu_field("code", MenuFieldKind::Text, "crew.code");
        code.required = true;
        code.read_audience = vec!["managers".to_owned()];
        let target = MenuDefinition {
            id: "menu-crew-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Crew record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_crew_records".to_owned(),
            },
            fields: vec![
                code,
                menu_field("display", MenuFieldKind::Text, "crew.display"),
                menu_field("level", MenuFieldKind::Number, "crew.level"),
            ],
        };
        let relation = CollectionRelation {
            id: "shift-lead-relation".to_owned(),
            company_id: "company".to_owned(),
            source_menu_id: "menu-shift-record".to_owned(),
            source_collection: "ext_shift_records".to_owned(),
            source_field: "lead".to_owned(),
            target_menu_id: "menu-crew-record".to_owned(),
            target_collection: "ext_crew_records".to_owned(),
            target_key_field: "code".to_owned(),
            cardinality: RelationCardinality::ManyToOne,
            on_delete: RelationOnDelete::Restrict,
        };
        let approved = ApprovedFields::new(
            [
                "shift.note",
                "shift.hours",
                "shift.lead",
                "shift.reviewed",
                "crew.code",
                "crew.display",
                "crew.level",
            ]
            .into_iter()
            .map(str::to_owned),
        );
        let shift = |lead: Option<&str>| {
            let mut values = BTreeMap::from([
                ("note".to_owned(), json!("hello")),
                ("hours".to_owned(), json!(8)),
            ]);
            if let Some(lead) = lead {
                values.insert("lead".to_owned(), json!(lead));
            }
            CollectionRecord {
                company_id: "company".to_owned(),
                menu_id: "menu-shift-record".to_owned(),
                collection: "ext_shift_records".to_owned(),
                version: 1,
                values,
                preserved: BTreeMap::new(),
            }
        };
        let crew = |value: &str| CollectionRecord {
            company_id: "company".to_owned(),
            menu_id: "menu-crew-record".to_owned(),
            collection: "ext_crew_records".to_owned(),
            version: 1,
            values: BTreeMap::from([
                ("code".to_owned(), json!(value)),
                ("display".to_owned(), json!("Crew lead")),
                ("level".to_owned(), json!(3)),
            ]),
            preserved: BTreeMap::new(),
        };
        let targets = vec![crew("crew-1"), crew("crew-2")];
        let sources = vec![shift(Some("crew-1")), shift(Some("crew-1")), shift(None)];
        check_relation_set(&relation, &source, &target, &approved, &sources, &targets).unwrap();
        let mut one_to_one = relation;
        one_to_one.cardinality = RelationCardinality::OneToOne;
        assert_eq!(
            check_relation_set(&one_to_one, &source, &target, &approved, &sources, &targets)
                .unwrap_err()
                .code,
            "WORKSPACE_RELATION_CARDINALITY"
        );
        let distinct = vec![shift(Some("crew-1")), shift(Some("crew-2"))];
        check_relation_set(&one_to_one, &source, &target, &approved, &distinct, &targets)
            .unwrap();
    }
}

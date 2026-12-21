use crate::application::supplementary_menu::{
    MenuSubmissionEditInput, MenuSubmissionInput, SupplementaryMenuPorts, edit_menu_submission,
    submit_menu_submission,
};
use crate::domain::supplementary_menu::{
    ApprovedFields, MAX_APPROVED_FIELDS, MenuDefinition, MenuDefinitionState, MenuField,
    MenuFieldKind, ValidatedMenuSubmission, core_reference,
};
use crate::domain::workspace_document::{DocumentNode, NodePropValue, WorkspaceDocument};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceFormInput {
    pub company_id: String,
    pub actor_id: String,
    pub expected_menu_version: i64,
    pub expected_document_version: i64,
    pub approved_extension_fields: BTreeSet<String>,
    pub actor_roles: BTreeSet<String>,
    pub money_write: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceFormSubmitInput {
    pub form: WorkspaceFormInput,
    pub submission: Value,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceFormEditInput {
    pub form: WorkspaceFormInput,
    pub submission: Value,
    pub submission_id: i64,
    pub write_all_records: bool,
}

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("WORKSPACE_FORM_INVALID", message)
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "WORKSPACE_FORM_NOT_FOUND",
        "No supplementary workspace form exists for this scope.",
    )
}

fn menu_not_published() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_FORM_MENU_NOT_PUBLISHED",
        "Submit a supplementary workspace form only against a published menu version.",
    )
}

fn document_not_published() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_FORM_DOCUMENT_NOT_PUBLISHED",
        "Submit a supplementary workspace form only from a published workspace document version.",
    )
}

fn menu_version_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_FORM_MENU_VERSION_MISMATCH",
        "Submit a supplementary workspace form only against the current published menu version.",
    )
}

fn document_version_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_FORM_DOCUMENT_VERSION_MISMATCH",
        "Submit a supplementary workspace form only from the current workspace document version.",
    )
}

fn field_not_permitted() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_FORM_FIELD_NOT_PERMITTED",
        "The submission includes a field that is not a permitted workspace form field for this record.",
    )
}

fn core_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_FORM_CORE_DENIED",
        "A supplementary workspace form may never edit a Core field.",
    )
}

fn record_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MENU_SUBMISSION_NOT_FOUND",
        "No editable supplementary menu submission exists for this menu.",
    )
}

fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

struct FormScope {
    menu_id: String,
    company_id: String,
    authorized_fields: BTreeSet<String>,
}

fn effective_field(node: &DocumentNode) -> Option<String> {
    node.field
        .clone()
        .or_else(|| match node.props.get("field") {
            Some(NodePropValue::Text(text)) => Some(text.clone()),
            _ => None,
        })
}

fn collect_bound(
    nodes: &[DocumentNode],
    bound: &mut BTreeSet<String>,
) -> Result<(), BusinessError> {
    for node in nodes {
        if let Some(field) = effective_field(node) {
            if core_reference(&field) {
                return Err(core_denied());
            }
            if node.component == "menu_field_value" {
                bound.insert(field);
            }
        }
        collect_bound(&node.children, bound)?;
    }
    Ok(())
}

fn scope(
    document: &WorkspaceDocument,
    menu: &MenuDefinition,
    input: &WorkspaceFormInput,
) -> Result<FormScope, BusinessError> {
    if !bounded(&input.company_id, 180) {
        return Err(invalid(
            "Provide a bounded supplementary workspace form for the selected Company.",
        ));
    }
    if !bounded(&input.actor_id, 180) {
        return Err(invalid(
            "Provide a bounded supplementary workspace form actor.",
        ));
    }
    if input.actor_roles.len() > 64 || input.actor_roles.iter().any(|role| !bounded(role, 64)) {
        return Err(invalid(
            "Provide bounded supplementary workspace actor roles.",
        ));
    }
    if input.approved_extension_fields.len() > MAX_APPROVED_FIELDS {
        return Err(invalid(
            "Provide bounded supplementary workspace approved extension fields.",
        ));
    }
    if input.company_id != document.company_id
        || input.company_id != menu.company_id
        || document.menu_id != menu.id
    {
        return Err(not_found());
    }
    if menu.state != MenuDefinitionState::Published {
        return Err(menu_not_published());
    }
    if document.state != MenuDefinitionState::Published {
        return Err(document_not_published());
    }
    if input.expected_menu_version != menu.version {
        return Err(menu_version_mismatch());
    }
    if input.expected_document_version != document.version {
        return Err(document_version_mismatch());
    }
    let approved = ApprovedFields::new(input.approved_extension_fields.iter().cloned());
    menu.validate_approved(&approved)?;
    document.validate_for_version(menu, &approved, document.version)?;
    let mut bound = BTreeSet::new();
    for page in &document.pages {
        collect_bound(&page.children, &mut bound)?;
    }
    let permitted: BTreeSet<String> = menu
        .fields
        .iter()
        .filter(|field| field.write_permitted(&input.actor_roles))
        .map(|field| field.name.clone())
        .collect();
    Ok(FormScope {
        menu_id: document.menu_id.clone(),
        company_id: input.company_id.clone(),
        authorized_fields: bound.intersection(&permitted).cloned().collect(),
    })
}

fn check_submission(
    authorized_fields: &BTreeSet<String>,
    submission: &Value,
) -> Result<(), BusinessError> {
    let Some(object) = submission.as_object() else {
        return Err(invalid(
            "Provide a supplementary workspace form submission object.",
        ));
    };
    for key in object.keys() {
        if core_reference(key) {
            return Err(core_denied());
        }
        if !authorized_fields.contains(key) {
            return Err(field_not_permitted());
        }
    }
    Ok(())
}

pub fn workspace_form_fields(
    document: &WorkspaceDocument,
    menu: &MenuDefinition,
    input: &WorkspaceFormInput,
) -> Result<Vec<MenuField>, BusinessError> {
    let scope = scope(document, menu, input)?;
    let mut fields = menu.form_fields(
        &input.approved_extension_fields,
        &input.actor_roles,
        &scope.authorized_fields,
        input.money_write,
    )?;
    if !input.money_write {
        fields.retain(|field| field.kind != MenuFieldKind::Money);
    }
    Ok(fields)
}

pub async fn submit_workspace_form<P: SupplementaryMenuPorts>(
    ports: &mut P,
    document: &WorkspaceDocument,
    menu: &MenuDefinition,
    input: &WorkspaceFormSubmitInput,
) -> Result<ValidatedMenuSubmission, P::Error> {
    let idempotency_key = CommandKey::new(input.idempotency_key.clone())?;
    let scope = scope(document, menu, &input.form)?;
    check_submission(&scope.authorized_fields, &input.submission)?;
    submit_menu_submission(
        ports,
        &MenuSubmissionInput {
            menu_id: scope.menu_id,
            company_id: scope.company_id,
            expected_version: input.form.expected_menu_version,
            approved_extension_fields: input.form.approved_extension_fields.clone(),
            actor_roles: input.form.actor_roles.clone(),
            authorized_fields: scope.authorized_fields,
            money_write: input.form.money_write,
            submission: input.submission.clone(),
        },
        &input.form.actor_id,
        input.branch_id.as_deref(),
        input.department_id.as_deref(),
        idempotency_key.as_str(),
    )
    .await
}

pub async fn edit_workspace_form<P: SupplementaryMenuPorts>(
    ports: &mut P,
    document: &WorkspaceDocument,
    menu: &MenuDefinition,
    input: &WorkspaceFormEditInput,
) -> Result<ValidatedMenuSubmission, P::Error> {
    let scope = scope(document, menu, &input.form)?;
    check_submission(&scope.authorized_fields, &input.submission)?;
    let actor_id = input.form.actor_id.trim().to_owned();
    let stored = ports
        .stored_submission_for_edit(
            &scope.menu_id,
            &scope.company_id,
            input.form.expected_menu_version,
            input.submission_id,
            Some(&actor_id),
            input.write_all_records,
            None,
            None,
        )
        .await?
        .ok_or_else(record_not_found)?;
    let money_fields: BTreeSet<&str> = menu
        .fields
        .iter()
        .filter(|field| field.kind == MenuFieldKind::Money)
        .map(|field| field.name.as_str())
        .collect();
    let mut merged = serde_json::Map::new();
    for (name, value) in &stored.values {
        if scope.authorized_fields.contains(name)
            && (input.form.money_write || !money_fields.contains(name.as_str()))
        {
            merged.insert(name.clone(), value.clone());
        }
    }
    if let Some(object) = input.submission.as_object() {
        for (name, value) in object {
            merged.insert(name.clone(), value.clone());
        }
    }
    edit_menu_submission(
        ports,
        &MenuSubmissionEditInput {
            submission_id: input.submission_id,
            menu_id: scope.menu_id,
            company_id: scope.company_id,
            expected_version: input.form.expected_menu_version,
            approved_extension_fields: input.form.approved_extension_fields.clone(),
            actor_roles: input.form.actor_roles.clone(),
            authorized_fields: scope.authorized_fields,
            money_write: input.form.money_write,
            submission: Value::Object(merged),
            write_all_records: input.write_all_records,
            branch_id: None,
            department_id: None,
        },
        &actor_id,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::supplementary_menu::{
        MenuDraftRecord, MenuPublishGate, MenuSubmissionEditRecord, MenuSubmissionRecord,
        StoredMenuSubmission,
    };
    use crate::domain::supplementary_menu::{
        MenuFieldKind, MenuStorageBinding, MenuSubmissionValue,
    };
    use crate::domain::workspace_document::PageDocument;
    use serde_json::json;
    use std::collections::BTreeMap;

    fn approved() -> BTreeSet<String> {
        [
            "shift.note",
            "shift.hours",
            "shift.amount",
            "shift.secret",
            "shift.extra",
            "shift.reviewed",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect()
    }

    fn field(
        name: &str,
        kind: MenuFieldKind,
        extension_field: &str,
        audience: &[&str],
    ) -> MenuField {
        MenuField {
            name: name.to_owned(),
            label: name.to_owned(),
            kind,
            required: false,
            validation: None,
            default: None,
            audience: audience.iter().map(|tag| tag.to_string()).collect(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: extension_field.to_owned(),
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
                field("note", MenuFieldKind::Text, "shift.note", &[]),
                field("hours", MenuFieldKind::Number, "shift.hours", &[]),
                field("amount", MenuFieldKind::Money, "shift.amount", &[]),
                field("secret", MenuFieldKind::Text, "shift.secret", &["managers"]),
                field("extra", MenuFieldKind::Text, "shift.extra", &[]),
                field("reviewed", MenuFieldKind::Boolean, "shift.reviewed", &[]),
            ],
        }
    }

    fn node(id: &str, component: &str) -> DocumentNode {
        DocumentNode {
            id: id.to_owned(),
            component: component.to_owned(),
            field: None,
            label: None,
            text: None,
            props: BTreeMap::new(),
            children: Vec::new(),
        }
    }

    fn bound(id: &str, field: &str, label: &str) -> DocumentNode {
        let mut node = node(id, "menu_field_value");
        node.field = Some(field.to_owned());
        node.label = Some(label.to_owned());
        node.props
            .insert("field".to_owned(), NodePropValue::Text(field.to_owned()));
        node.props
            .insert("label".to_owned(), NodePropValue::Text(label.to_owned()));
        node.props
            .insert("show_empty".to_owned(), NodePropValue::Boolean(false));
        node
    }

    fn document() -> WorkspaceDocument {
        let mut intro = node("node-intro", "text");
        intro.text = Some("Shift entry".to_owned());
        let mut reviewed = bound("node-reviewed", "reviewed", "Reviewed");
        reviewed.component = "menu_status".to_owned();
        reviewed.props.remove("show_empty");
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
                children: vec![
                    intro,
                    bound("node-note", "note", "Note"),
                    bound("node-hours", "hours", "Hours"),
                    bound("node-amount", "amount", "Amount"),
                    bound("node-secret", "secret", "Secret"),
                    reviewed,
                ],
            }],
        }
    }

    fn form_input() -> WorkspaceFormInput {
        WorkspaceFormInput {
            company_id: "company".to_owned(),
            actor_id: "editor-1".to_owned(),
            expected_menu_version: 1,
            expected_document_version: 1,
            approved_extension_fields: approved(),
            actor_roles: BTreeSet::new(),
            money_write: true,
        }
    }

    fn submit_input(submission: Value) -> WorkspaceFormSubmitInput {
        WorkspaceFormSubmitInput {
            form: form_input(),
            submission,
            branch_id: Some("branch-1".to_owned()),
            department_id: Some("department-1".to_owned()),
            idempotency_key: "form-submit-001".to_owned(),
        }
    }

    fn edit_input(submission: Value) -> WorkspaceFormEditInput {
        WorkspaceFormEditInput {
            form: form_input(),
            submission,
            submission_id: 7,
            write_all_records: false,
        }
    }

    struct Ports {
        published: Option<MenuDefinition>,
        saved: Vec<MenuSubmissionRecord>,
        stored: Vec<StoredMenuSubmission>,
        edits: Vec<MenuSubmissionEditRecord>,
    }

    impl SupplementaryMenuPorts for Ports {
        type Error = BusinessError;

        async fn published(
            &mut self,
            menu_id: &str,
            company_id: &str,
        ) -> Result<Option<MenuDefinition>, BusinessError> {
            Ok(self
                .published
                .clone()
                .filter(|value| value.id == menu_id && value.company_id == company_id))
        }

        async fn pending_review(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, BusinessError> {
            Ok(None)
        }

        async fn save_pending_review(
            &mut self,
            _draft: &MenuDefinition,
            _gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            Ok(())
        }

        async fn save_published(
            &mut self,
            _definition: &MenuDefinition,
            _gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            Ok(())
        }

        async fn save_draft(&mut self, _draft: &MenuDraftRecord) -> Result<(), BusinessError> {
            Ok(())
        }

        async fn load_draft(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<MenuDraftRecord>, BusinessError> {
            Ok(None)
        }

        async fn save_submission(
            &mut self,
            record: &MenuSubmissionRecord,
        ) -> Result<(), BusinessError> {
            self.saved.push(record.clone());
            Ok(())
        }

        async fn stored_submissions(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
            version: i64,
            limit: usize,
        ) -> Result<Vec<StoredMenuSubmission>, BusinessError> {
            let mut rows: Vec<StoredMenuSubmission> = self
                .stored
                .iter()
                .filter(|row| row.version == version)
                .cloned()
                .collect();
            rows.truncate(limit);
            Ok(rows)
        }

        async fn update_submission(
            &mut self,
            record: &MenuSubmissionEditRecord,
        ) -> Result<(), BusinessError> {
            let Some(row) = self.stored.iter_mut().find(|row| {
                row.id == record.submission_id && row.version == record.submission.version
            }) else {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "MENU_SUBMISSION_NOT_FOUND",
                    "No editable supplementary menu submission exists for this menu.",
                ));
            };
            row.values = record
                .submission
                .values
                .iter()
                .map(|(name, value)| (name.clone(), value.as_json()))
                .collect();
            self.edits.push(record.clone());
            Ok(())
        }
    }

    fn store() -> Ports {
        Ports {
            published: Some(menu()),
            saved: Vec::new(),
            stored: vec![StoredMenuSubmission {
                id: 7,
                version: 1,
                actor_id: "editor-1".to_owned(),
                branch_id: Some("branch-1".to_owned()),
                department_id: Some("department-1".to_owned()),
                values: BTreeMap::from([
                    ("note".to_owned(), json!("Morning shift")),
                    ("hours".to_owned(), json!(8)),
                ]),
            }],
            edits: Vec::new(),
        }
    }

    #[test]
    fn form_fields_returns_only_bound_permitted_typed_fields() {
        let fields = workspace_form_fields(&document(), &menu(), &form_input()).unwrap();
        let names: Vec<&str> = fields.iter().map(|field| field.name.as_str()).collect();
        assert_eq!(names, ["note", "hours", "amount"]);
        assert_eq!(fields[0].kind, MenuFieldKind::Text);
        assert_eq!(fields[1].kind, MenuFieldKind::Number);
        assert_eq!(fields[2].kind, MenuFieldKind::Money);
        let mut manager = form_input();
        manager.actor_roles.insert("managers".to_owned());
        let fields = workspace_form_fields(&document(), &menu(), &manager).unwrap();
        let names: Vec<&str> = fields.iter().map(|field| field.name.as_str()).collect();
        assert_eq!(names, ["note", "hours", "amount", "secret"]);
        let mut no_money = form_input();
        no_money.money_write = false;
        let fields = workspace_form_fields(&document(), &menu(), &no_money).unwrap();
        let names: Vec<&str> = fields.iter().map(|field| field.name.as_str()).collect();
        assert_eq!(names, ["note", "hours"]);
    }

    #[test]
    fn form_fields_rejects_unpublished_stale_and_core_documents() {
        let mut draft = document();
        draft.state = MenuDefinitionState::Draft;
        let err = workspace_form_fields(&draft, &menu(), &form_input()).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_DOCUMENT_NOT_PUBLISHED");
        assert_eq!(err.kind, FailureKind::Conflict);
        let mut stale = form_input();
        stale.expected_document_version = 2;
        let err = workspace_form_fields(&document(), &menu(), &stale).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_DOCUMENT_VERSION_MISMATCH");
        let mut core = document();
        let node = &mut core.pages[0].children[2];
        node.field = Some("core_hours".to_owned());
        node.props.insert(
            "field".to_owned(),
            NodePropValue::Text("core_hours".to_owned()),
        );
        let err = workspace_form_fields(&core, &menu(), &form_input()).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_DOCUMENT_CORE_REFERENCE");
        let mut other_menu = document();
        other_menu.menu_id = "menu-other".to_owned();
        let err = workspace_form_fields(&other_menu, &menu(), &form_input()).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_NOT_FOUND");
        assert_eq!(err.kind, FailureKind::NotFound);
        let mut many_roles = form_input();
        many_roles.actor_roles = (0..65).map(|index| format!("role{index}")).collect();
        let err = workspace_form_fields(&document(), &menu(), &many_roles).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_INVALID");
        let mut blank_actor = form_input();
        blank_actor.actor_id = "  ".to_owned();
        let err = workspace_form_fields(&document(), &menu(), &blank_actor).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_INVALID");
    }

    #[tokio::test]
    async fn submit_persists_permitted_bound_fields_with_stable_key() {
        let mut ports = store();
        let validated = submit_workspace_form(
            &mut ports,
            &document(),
            &menu(),
            &submit_input(json!({"note": "Evening shift", "hours": 8})),
        )
        .await
        .unwrap();
        assert_eq!(
            validated.values.get("note"),
            Some(&MenuSubmissionValue::Text("Evening shift".to_owned()))
        );
        assert_eq!(
            validated.values.get("hours"),
            Some(&MenuSubmissionValue::Number(8))
        );
        assert_eq!(validated.menu_id, "menu-shift-record");
        assert_eq!(validated.version, 1);
        assert_eq!(ports.saved.len(), 1);
        assert_eq!(ports.saved[0].submission, validated);
        assert_eq!(ports.saved[0].actor_id, "editor-1");
        assert_eq!(ports.saved[0].branch_id.as_deref(), Some("branch-1"));
        assert_eq!(
            ports.saved[0].department_id.as_deref(),
            Some("department-1")
        );
        assert_eq!(ports.saved[0].idempotency_key, "form-submit-001");
        assert!(ports.edits.is_empty());
    }

    #[tokio::test]
    async fn submit_rejects_mass_assignment_forged_fields_role_change_and_core() {
        let mut ports = store();
        let forged = [
            (
                json!({"note": "x", "extra": "forged"}),
                "WORKSPACE_FORM_FIELD_NOT_PERMITTED",
            ),
            (
                json!({"note": "x", "actor_roles": ["managers"], "secret": "forged"}),
                "WORKSPACE_FORM_FIELD_NOT_PERMITTED",
            ),
            (
                json!({"note": "x", "core_note": "forged"}),
                "WORKSPACE_FORM_CORE_DENIED",
            ),
            (
                json!({"note": "x", "unknown_field": 1}),
                "WORKSPACE_FORM_FIELD_NOT_PERMITTED",
            ),
            (
                json!({"note": "x", "reviewed": true}),
                "WORKSPACE_FORM_FIELD_NOT_PERMITTED",
            ),
        ];
        for (submission, code) in forged {
            let err =
                submit_workspace_form(&mut ports, &document(), &menu(), &submit_input(submission))
                    .await
                    .unwrap_err();
            assert_eq!(err.code, code);
        }
        let err = submit_workspace_form(
            &mut ports,
            &document(),
            &menu(),
            &submit_input(json!({"note": "x", "secret": "forged"})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(err.kind, FailureKind::Forbidden);
        let mut no_money = submit_input(json!({"note": "x", "amount": 500}));
        no_money.form.money_write = false;
        let err = submit_workspace_form(&mut ports, &document(), &menu(), &no_money)
            .await
            .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_MONEY_WRITE_DENIED");
        assert!(ports.saved.is_empty());
    }

    #[tokio::test]
    async fn submit_rejects_stale_revisions_and_bad_idempotency_without_persisting() {
        let mut ports = store();
        let mut stale_menu = submit_input(json!({"note": "x"}));
        stale_menu.form.expected_menu_version = 2;
        let err = submit_workspace_form(&mut ports, &document(), &menu(), &stale_menu)
            .await
            .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_MENU_VERSION_MISMATCH");
        assert_eq!(err.kind, FailureKind::Conflict);
        let mut stale_document = submit_input(json!({"note": "x"}));
        stale_document.form.expected_document_version = 2;
        let err = submit_workspace_form(&mut ports, &document(), &menu(), &stale_document)
            .await
            .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_DOCUMENT_VERSION_MISMATCH");
        for key in ["", "short", "bad key!"] {
            let mut input = submit_input(json!({"note": "x"}));
            input.idempotency_key = key.to_owned();
            let err = submit_workspace_form(&mut ports, &document(), &menu(), &input)
                .await
                .unwrap_err();
            assert_eq!(err.code, "COMMAND_KEY_REQUIRED", "{key}");
        }
        for submission in [json!(["note"]), json!("note"), json!(1)] {
            let err =
                submit_workspace_form(&mut ports, &document(), &menu(), &submit_input(submission))
                    .await
                    .unwrap_err();
            assert_eq!(err.code, "WORKSPACE_FORM_INVALID");
        }
        assert!(ports.saved.is_empty());
    }

    #[tokio::test]
    async fn edit_updates_own_record_through_menu_port() {
        let mut ports = store();
        let validated = edit_workspace_form(
            &mut ports,
            &document(),
            &menu(),
            &edit_input(json!({"note": "Evening shift"})),
        )
        .await
        .unwrap();
        assert_eq!(
            validated.values.get("note"),
            Some(&MenuSubmissionValue::Text("Evening shift".to_owned()))
        );
        assert_eq!(
            validated.values.get("hours"),
            Some(&MenuSubmissionValue::Number(8))
        );
        assert_eq!(ports.stored[0].actor_id, "editor-1");
        assert_eq!(ports.stored[0].values["note"], json!("Evening shift"));
        assert_eq!(ports.stored[0].values["hours"], json!(8));
        assert_eq!(ports.edits.len(), 1);
        assert_eq!(ports.edits[0].submission_id, 7);
        assert_eq!(ports.edits[0].editor_id, "editor-1");
        assert!(ports.saved.is_empty());
    }

    #[tokio::test]
    async fn edit_rejects_forged_fields_and_stale_revision_without_mutating() {
        let mut ports = store();
        let err = edit_workspace_form(
            &mut ports,
            &document(),
            &menu(),
            &edit_input(json!({"note": "x", "extra": "forged"})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        let mut stale = edit_input(json!({"note": "x"}));
        stale.form.expected_menu_version = 2;
        let err = edit_workspace_form(&mut ports, &document(), &menu(), &stale)
            .await
            .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_MENU_VERSION_MISMATCH");
        let mut foreign = edit_input(json!({"note": "x"}));
        foreign.form.actor_id = "colleague-1".to_owned();
        let err = edit_workspace_form(&mut ports, &document(), &menu(), &foreign)
            .await
            .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_NOT_FOUND");
        assert_eq!(ports.stored[0].values["note"], json!("Morning shift"));
        assert!(ports.edits.is_empty());
        assert!(ports.saved.is_empty());
    }
}

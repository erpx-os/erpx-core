use crate::supplementary_menu::application_supplementary_menu::{
    MenuSubmissionEditInput, MenuSubmissionInput, SupplementaryMenuPorts, edit_menu_submission,
    submit_menu_submission,
};
use crate::supplementary_menu::domain_supplementary_menu::{
    ApprovedFields, MAX_APPROVED_FIELDS, MAX_FIELDS, MenuDefinition, MenuDefinitionState,
    MenuField, MenuFieldKind, ValidatedMenuSubmission, core_reference,
};
use crate::workspace::workspace_document::{DocumentNode, NodePropValue, WorkspaceDocument};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceFormInput {
    pub company_id: String,
    pub actor_id: String,
    pub form_id: Option<String>,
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

fn ambiguous_form() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_FORM_AMBIGUOUS",
        "Select an explicit supplementary workspace form by form id when the document contains multiple forms.",
    )
}

fn record_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MENU_SUBMISSION_NOT_FOUND",
        "No editable supplementary menu submission exists for this menu.",
    )
}

const MAX_FORM_FIELDS: usize = 32;
const MAX_VALUE_DEPTH: usize = 32;
const MAX_VALUE_COUNT: usize = 8192;
const MAX_CONTAINER_LEN: usize = 256;
const MAX_VALUE_TEXT: usize = 8192;
const MAX_VALUE_CHARS: usize = 1_048_576;

fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

fn check_value(
    value: &Value,
    authorized_fields: &BTreeSet<String>,
    depth: usize,
    values: &mut usize,
    chars: &mut usize,
) -> Result<(), BusinessError> {
    if depth > MAX_VALUE_DEPTH || *values == 0 {
        return Err(invalid(
            "Provide bounded supplementary workspace form submission values.",
        ));
    }
    *values -= 1;
    match value {
        Value::Object(object) => {
            if object.len() > MAX_CONTAINER_LEN {
                return Err(invalid(
                    "Provide bounded supplementary workspace form submission values.",
                ));
            }
            for (key, item) in object {
                if core_reference(key) {
                    return Err(core_denied());
                }
                if !authorized_fields.contains(key) {
                    return Err(field_not_permitted());
                }
                let key_len = key.chars().count();
                if key_len > MAX_VALUE_TEXT || *chars <= key_len {
                    return Err(invalid(
                        "Provide bounded supplementary workspace form submission values.",
                    ));
                }
                *chars -= key_len;
                check_value(item, authorized_fields, depth + 1, values, chars)?;
            }
            Err(invalid(
                "Provide scalar supplementary workspace form submission values.",
            ))
        }
        Value::Array(items) => {
            if items.len() > MAX_CONTAINER_LEN {
                return Err(invalid(
                    "Provide bounded supplementary workspace form submission values.",
                ));
            }
            for item in items {
                check_value(item, authorized_fields, depth + 1, values, chars)?;
            }
            Err(invalid(
                "Provide scalar supplementary workspace form submission values.",
            ))
        }
        Value::String(text) => {
            let len = text.chars().count();
            if len > MAX_VALUE_TEXT || *chars <= len {
                return Err(invalid(
                    "Provide bounded supplementary workspace form submission values.",
                ));
            }
            *chars -= len;
            Ok(())
        }
        _ => Ok(()),
    }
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

fn collect_forms(
    nodes: &[DocumentNode],
    forms: &mut Vec<(String, BTreeSet<String>)>,
) -> Result<(), BusinessError> {
    for node in nodes {
        if let Some(field) = effective_field(node) {
            if core_reference(&field) {
                return Err(core_denied());
            }
        }
        if node.component == "menu_form" {
            let mut fields = BTreeSet::new();
            for child in &node.children {
                if let Some(field) = effective_field(child) {
                    if core_reference(&field) {
                        return Err(core_denied());
                    }
                    if child.component == "menu_field_value" && child.children.is_empty() {
                        fields.insert(field);
                    }
                }
            }
            forms.push((node.id.clone(), fields));
        }
        collect_forms(&node.children, forms)?;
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
    if let Some(form_id) = &input.form_id {
        if !bounded(form_id, 180) {
            return Err(invalid(
                "Provide a bounded supplementary workspace form id.",
            ));
        }
    }
    let approved = ApprovedFields::new(input.approved_extension_fields.iter().cloned());
    menu.validate_approved(&approved)?;
    let menu_extensions: BTreeSet<String> = menu
        .fields
        .iter()
        .map(|field| field.extension_field.clone())
        .collect();
    if input.approved_extension_fields != menu_extensions {
        return Err(BusinessError::invalid(
            "MENU_DEFINITION_UNAPPROVED_FIELD",
            "A supplementary menu field is not an approved extension field.",
        ));
    }
    document.validate_for_version(menu, &approved, document.version)?;
    let permitted: BTreeSet<String> = menu
        .fields
        .iter()
        .filter(|field| field.write_permitted(&input.actor_roles))
        .map(|field| field.name.clone())
        .collect();
    let mut forms: Vec<(String, BTreeSet<String>)> = Vec::new();
    for page in &document.pages {
        collect_forms(&page.children, &mut forms)?;
    }
    let authorized_fields = if forms.is_empty() {
        if input.form_id.is_some() {
            return Err(invalid(
                "Provide a supplementary workspace form id only for a document with an explicit form.",
            ));
        }
        let mut bound = BTreeSet::new();
        for page in &document.pages {
            collect_bound(&page.children, &mut bound)?;
        }
        bound.intersection(&permitted).cloned().collect()
    } else {
        let selected = match &input.form_id {
            Some(form_id) => forms
                .iter()
                .find(|(id, _)| id == form_id)
                .map(|(_, fields)| fields)
                .ok_or_else(not_found)?,
            None if forms.len() == 1 => &forms[0].1,
            None => return Err(ambiguous_form()),
        };
        let menu_fields: BTreeSet<String> =
            menu.fields.iter().map(|field| field.name.clone()).collect();
        let approved_form: BTreeSet<String> =
            selected.intersection(&menu_fields).cloned().collect();
        if approved_form.is_empty() || approved_form.len() > MAX_FORM_FIELDS {
            return Err(invalid(
                "Provide between 1 and 32 distinct approved fields for an explicit supplementary workspace form.",
            ));
        }
        approved_form.intersection(&permitted).cloned().collect()
    };
    Ok(FormScope {
        menu_id: document.menu_id.clone(),
        company_id: input.company_id.clone(),
        authorized_fields,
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
    if object.len() > MAX_FIELDS {
        return Err(invalid(
            "Provide bounded supplementary workspace form submission fields.",
        ));
    }
    for key in object.keys() {
        if core_reference(key) {
            return Err(core_denied());
        }
        if !authorized_fields.contains(key) {
            return Err(field_not_permitted());
        }
    }
    let mut values = MAX_VALUE_COUNT;
    let mut chars = MAX_VALUE_CHARS;
    for value in object.values() {
        check_value(value, authorized_fields, 1, &mut values, &mut chars)?;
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

fn clear_key(key: &str, cleared: &BTreeSet<String>) -> String {
    if cleared.is_empty() {
        return key.to_owned();
    }
    let joined = cleared.iter().cloned().collect::<Vec<_>>().join(".");
    let direct = format!("{key}:clear.{joined}");
    if direct.len() <= 180 {
        return direct;
    }
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in key.bytes().chain([0xff]).chain(joined.bytes()) {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    let prefix: String = key.chars().take(140).collect();
    format!("{prefix}:clear.{hash:016x}")
}

pub async fn submit_workspace_form<P: SupplementaryMenuPorts>(
    ports: &mut P,
    document: &WorkspaceDocument,
    menu: &MenuDefinition,
    input: &WorkspaceFormSubmitInput,
) -> Result<ValidatedMenuSubmission, P::Error> {
    let idempotency_key = CommandKey::new(input.idempotency_key.clone())?;
    let scope = scope(document, menu, &input.form)?;
    let published = ports
        .published(&scope.menu_id, &scope.company_id)
        .await?
        .ok_or_else(|| not_found().into())?;
    if published.state != MenuDefinitionState::Published {
        return Err(menu_not_published().into());
    }
    if &published != menu {
        return Err(menu_version_mismatch().into());
    }
    check_submission(&scope.authorized_fields, &input.submission)?;
    let mut submission = input.submission.clone();
    let mut authorized_fields = scope.authorized_fields.clone();
    let mut cleared = BTreeSet::new();
    if let Some(object) = submission.as_object_mut() {
        cleared = object
            .iter()
            .filter(|(_, value)| value.is_null())
            .map(|(name, _)| name.clone())
            .collect();
        for name in &cleared {
            object.remove(name);
            authorized_fields.remove(name);
        }
    }
    let idempotency_key = CommandKey::new(clear_key(idempotency_key.as_str(), &cleared))?;
    if !input.form.money_write {
        authorized_fields.extend(
            menu.fields
                .iter()
                .filter(|field| {
                    field.kind == MenuFieldKind::Money
                        && scope.authorized_fields.contains(&field.name)
                })
                .map(|field| field.name.clone()),
        );
    }
    submit_menu_submission(
        ports,
        &MenuSubmissionInput {
            menu_id: scope.menu_id,
            company_id: scope.company_id,
            expected_version: input.form.expected_menu_version,
            approved_extension_fields: input.form.approved_extension_fields.clone(),
            actor_roles: input.form.actor_roles.clone(),
            authorized_fields,
            money_write: input.form.money_write,
            submission,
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
    let published = ports
        .published(&scope.menu_id, &scope.company_id)
        .await?
        .ok_or_else(|| not_found().into())?;
    if published.state != MenuDefinitionState::Published {
        return Err(menu_not_published().into());
    }
    if &published != menu {
        return Err(menu_version_mismatch().into());
    }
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
            if value.is_null() {
                merged.remove(name);
            } else {
                merged.insert(name.clone(), value.clone());
            }
        }
    }
    let mut edit_authorized: BTreeSet<String> = merged.keys().cloned().collect();
    if !input.form.money_write {
        edit_authorized.extend(
            money_fields
                .iter()
                .filter(|name| scope.authorized_fields.contains(**name))
                .map(|name| (*name).to_owned()),
        );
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
            authorized_fields: edit_authorized,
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
    use crate::supplementary_menu::application_supplementary_menu::{
        MenuDraftRecord, MenuPublishGate, MenuSubmissionEditRecord, MenuSubmissionRecord,
        StoredMenuSubmission,
    };
    use crate::supplementary_menu::domain_supplementary_menu::{
        MenuFieldKind, MenuStorageBinding, MenuSubmissionValue,
    };
    use crate::workspace::workspace_document::PageDocument;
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

    fn form_node(id: &str, children: Vec<DocumentNode>) -> DocumentNode {
        let mut node = node(id, "menu_form");
        node.children = children;
        node
    }

    fn form_input() -> WorkspaceFormInput {
        WorkspaceFormInput {
            company_id: "company".to_owned(),
            actor_id: "editor-1".to_owned(),
            form_id: None,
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
    async fn submit_and_edit_reject_nested_smuggling_and_excessive_values() {
        let mut ports = store();
        let forged = [
            (
                json!({"note": {"secret": "forged"}}),
                "WORKSPACE_FORM_FIELD_NOT_PERMITTED",
            ),
            (
                json!({"note": [{"extra": "forged"}]}),
                "WORKSPACE_FORM_FIELD_NOT_PERMITTED",
            ),
            (
                json!({"note": {"core_note": "forged"}}),
                "WORKSPACE_FORM_CORE_DENIED",
            ),
            (
                json!({"hours": [[[{"core_hours": 1}]]]}),
                "WORKSPACE_FORM_CORE_DENIED",
            ),
            (json!({"note": ["Evening", "shift"]}), "WORKSPACE_FORM_INVALID"),
            (json!({"note": {"note": "forged"}}), "WORKSPACE_FORM_INVALID"),
            (json!({"note": {}}), "WORKSPACE_FORM_INVALID"),
        ];
        for (submission, code) in forged {
            let err =
                submit_workspace_form(&mut ports, &document(), &menu(), &submit_input(submission))
                    .await
                    .unwrap_err();
            assert_eq!(err.code, code);
        }
        let mut deep = json!("x");
        for _ in 0..MAX_VALUE_DEPTH + 1 {
            deep = json!([deep]);
        }
        let err = submit_workspace_form(
            &mut ports,
            &document(),
            &menu(),
            &submit_input(json!({"note": deep})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_INVALID");
        let wide: Vec<Value> = (0..MAX_CONTAINER_LEN + 1).map(|_| json!("x")).collect();
        let err = submit_workspace_form(
            &mut ports,
            &document(),
            &menu(),
            &submit_input(json!({"note": wide})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_INVALID");
        let err = submit_workspace_form(
            &mut ports,
            &document(),
            &menu(),
            &submit_input(json!({"note": "x".repeat(MAX_VALUE_TEXT + 1)})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_INVALID");
        let many: BTreeMap<String, Value> = (0..MAX_FIELDS + 1)
            .map(|index| (format!("field{index}"), json!(1)))
            .collect();
        let err = submit_workspace_form(
            &mut ports,
            &document(),
            &menu(),
            &submit_input(json!(many)),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_INVALID");
        let err = edit_workspace_form(
            &mut ports,
            &document(),
            &menu(),
            &edit_input(json!({"note": {"secret": "forged"}})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert!(ports.saved.is_empty());
        assert!(ports.edits.is_empty());
        assert_eq!(ports.stored[0].values["note"], json!("Morning shift"));
    }

    #[tokio::test]
    async fn submit_and_edit_reject_nonidentifier_nested_unknown_and_denied_fields() {
        let mut ports = store();
        let forged = [
            (
                json!({"note": {"Secret": "forged"}}),
                "WORKSPACE_FORM_FIELD_NOT_PERMITTED",
            ),
            (
                json!({"note": {"shift.secret": "forged"}}),
                "WORKSPACE_FORM_FIELD_NOT_PERMITTED",
            ),
            (
                json!({"note": [{"unknown-field": 1}]}),
                "WORKSPACE_FORM_FIELD_NOT_PERMITTED",
            ),
            (
                json!({"note": {"123": 1}}),
                "WORKSPACE_FORM_FIELD_NOT_PERMITTED",
            ),
            (
                json!({"note": {"Core_Note": "forged"}}),
                "WORKSPACE_FORM_CORE_DENIED",
            ),
        ];
        for (submission, code) in forged {
            let err =
                submit_workspace_form(&mut ports, &document(), &menu(), &submit_input(submission))
                    .await
                    .unwrap_err();
            assert_eq!(err.code, code);
        }
        let err = edit_workspace_form(
            &mut ports,
            &document(),
            &menu(),
            &edit_input(json!({"note": {"Secret": "forged"}})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert!(ports.saved.is_empty());
        assert!(ports.edits.is_empty());
        assert_eq!(ports.stored[0].values["note"], json!("Morning shift"));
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
    async fn submit_retry_rejects_republished_menu_before_write() {
        let mut ports = store();
        let mut first = submit_input(json!({"secret": "shift note"}));
        first.form.actor_roles.insert("managers".to_owned());
        submit_workspace_form(&mut ports, &document(), &menu(), &first)
            .await
            .unwrap();
        assert_eq!(ports.saved.len(), 1);
        let mut republished = menu();
        republished.version = 2;
        republished.fields[3].audience = vec!["admins".to_owned()];
        ports.published = Some(republished);
        let err =
            submit_workspace_form(&mut ports, &document(), &menu(), &first)
                .await
                .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_MENU_VERSION_MISMATCH");
        assert_eq!(err.kind, FailureKind::Conflict);
        assert_eq!(ports.saved.len(), 1);
        let mut narrowed = menu();
        narrowed.fields[3].audience = vec!["admins".to_owned()];
        ports.published = Some(narrowed);
        let err =
            submit_workspace_form(&mut ports, &document(), &menu(), &first)
                .await
                .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_MENU_VERSION_MISMATCH");
        assert_eq!(ports.saved.len(), 1);
    }

    #[test]
    fn explicit_form_binds_only_direct_leaf_children() {
        let mut amount = bound("node-amount", "amount", "Amount");
        amount.children = vec![node("node-caption", "text")];
        let mut doc = document();
        doc.pages[0].children = vec![
            form_node("form-main", vec![bound("node-note", "note", "Note")]),
            bound("node-hours", "hours", "Hours"),
            bound("node-secret", "secret", "Secret"),
            amount,
        ];
        let mut manager = form_input();
        manager.actor_roles.insert("managers".to_owned());
        let fields = workspace_form_fields(&doc, &menu(), &manager).unwrap();
        let names: Vec<&str> = fields.iter().map(|field| field.name.as_str()).collect();
        assert_eq!(names, ["note"]);
    }

    #[tokio::test]
    async fn explicit_form_excludes_nested_nonleaf_and_outside_fields_from_writes() {
        let mut amount = bound("node-amount", "amount", "Amount");
        amount.children = vec![node("node-caption", "text")];
        let mut doc = document();
        doc.pages[0].children = vec![
            form_node("form-main", vec![bound("node-note", "note", "Note")]),
            bound("node-hours", "hours", "Hours"),
            amount,
            bound("node-secret", "secret", "Secret"),
        ];
        let mut ports = store();
        let mut input = submit_input(json!({"note": "x", "hours": 8}));
        input.form.actor_roles.insert("managers".to_owned());
        let err = submit_workspace_form(&mut ports, &doc, &menu(), &input)
            .await
            .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        let mut input = submit_input(json!({"note": "x", "amount": 500}));
        let err = submit_workspace_form(&mut ports, &doc, &menu(), &input)
            .await
            .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        let mut input = submit_input(json!({"note": "x", "secret": "forged"}));
        input.form.actor_roles.insert("managers".to_owned());
        let err = submit_workspace_form(&mut ports, &doc, &menu(), &input)
            .await
            .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert!(ports.saved.is_empty());
    }

    #[test]
    fn explicit_forms_reject_ambiguity_without_form_id_and_select_by_id() {
        let mut doc = document();
        doc.pages[0].children = vec![
            form_node("form-a", vec![bound("node-note", "note", "Note")]),
            form_node("form-b", vec![bound("node-hours", "hours", "Hours")]),
        ];
        let err = workspace_form_fields(&doc, &menu(), &form_input()).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_AMBIGUOUS");
        assert_eq!(err.kind, FailureKind::Conflict);
        let mut selected = form_input();
        selected.form_id = Some("form-b".to_owned());
        let fields = workspace_form_fields(&doc, &menu(), &selected).unwrap();
        let names: Vec<&str> = fields.iter().map(|field| field.name.as_str()).collect();
        assert_eq!(names, ["hours"]);
        let mut missing = form_input();
        missing.form_id = Some("form-missing".to_owned());
        let err = workspace_form_fields(&doc, &menu(), &missing).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_NOT_FOUND");
        let mut legacy = form_input();
        legacy.form_id = Some("form-a".to_owned());
        let err = workspace_form_fields(&document(), &menu(), &legacy).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_INVALID");
    }

    #[test]
    fn explicit_form_rejects_zero_approved_direct_leaf_fields() {
        let mut section = node("node-section", "section");
        section.children = vec![bound("node-hours", "hours", "Hours")];
        let mut doc = document();
        doc.pages[0].children = vec![form_node("form-main", vec![section])];
        let err = workspace_form_fields(&doc, &menu(), &form_input()).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_DOCUMENT_INVALID");
        let mut doc = document();
        doc.pages[0].children = vec![form_node("form-main", vec![])];
        let err = workspace_form_fields(&doc, &menu(), &form_input()).unwrap_err();
        assert_eq!(err.code, "WORKSPACE_DOCUMENT_INVALID");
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

    #[tokio::test]
    async fn submit_and_edit_reject_injected_fields_after_revocation_without_persisting() {
        let mut ports = store();
        let mut manager = submit_input(json!({"note": "x", "secret": "shift note"}));
        manager.form.actor_roles.insert("managers".to_owned());
        submit_workspace_form(&mut ports, &document(), &menu(), &manager)
            .await
            .unwrap();
        assert_eq!(ports.saved.len(), 1);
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
        for submission in [
            json!({"note": "x", "extra": "forged"}),
            json!({"note": "x", "reviewed": true}),
        ] {
            let err =
                submit_workspace_form(&mut ports, &document(), &menu(), &submit_input(submission))
                    .await
                    .unwrap_err();
            assert_eq!(err.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        }
        let mut no_money = submit_input(json!({"note": "x", "amount": 500}));
        no_money.form.money_write = false;
        let err = submit_workspace_form(&mut ports, &document(), &menu(), &no_money)
            .await
            .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_MONEY_WRITE_DENIED");
        assert_eq!(ports.saved.len(), 1);
        let err = edit_workspace_form(
            &mut ports,
            &document(),
            &menu(),
            &edit_input(json!({"note": "x", "secret": "forged"})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        let mut edit_no_money = edit_input(json!({"note": "x", "amount": 500}));
        edit_no_money.form.money_write = false;
        let err = edit_workspace_form(&mut ports, &document(), &menu(), &edit_no_money)
            .await
            .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_MONEY_WRITE_DENIED");
        assert_eq!(ports.stored[0].values["note"], json!("Morning shift"));
        assert!(ports.edits.is_empty());
        assert_eq!(ports.saved.len(), 1);
    }

    #[tokio::test]
    async fn revoked_submit_and_edit_omit_hidden_stored_fields_without_injection() {
        let mut definition = menu();
        definition.fields[3].default = Some(json!("fallback"));
        let mut ports = store();
        ports.published = Some(definition.clone());
        let validated = submit_workspace_form(
            &mut ports,
            &document(),
            &definition,
            &submit_input(json!({"note": "Evening shift"})),
        )
        .await
        .unwrap();
        assert!(!validated.values.contains_key("secret"));
        assert!(!validated.extension_values.contains_key("shift.secret"));
        assert_eq!(ports.saved.len(), 1);
        assert!(!ports.saved[0].submission.values.contains_key("secret"));
        let mut ports = store();
        ports.stored[0]
            .values
            .insert("secret".to_owned(), json!("shift note"));
        ports.stored[0]
            .values
            .insert("amount".to_owned(), json!(500));
        let err = edit_workspace_form(
            &mut ports,
            &document(),
            &menu(),
            &edit_input(json!({"note": "x", "secret": "forged"})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(ports.stored[0].values["note"], json!("Morning shift"));
        assert_eq!(ports.stored[0].values["secret"], json!("shift note"));
        assert!(ports.edits.is_empty());
        let mut revoked = edit_input(json!({"note": "Evening shift"}));
        revoked.form.money_write = false;
        let validated = edit_workspace_form(&mut ports, &document(), &menu(), &revoked)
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
        assert!(!validated.values.contains_key("secret"));
        assert!(!validated.values.contains_key("amount"));
        assert!(!validated.extension_values.contains_key("shift.secret"));
        assert!(!validated.extension_values.contains_key("shift.amount"));
        assert_eq!(ports.stored[0].values["note"], json!("Evening shift"));
        assert!(!ports.stored[0].values.contains_key("secret"));
        assert!(!ports.stored[0].values.contains_key("amount"));
        assert_eq!(ports.edits.len(), 1);
        assert!(ports.saved.is_empty());
    }

    #[tokio::test]
    async fn submit_and_edit_reject_stale_field_after_document_hides_it_without_persisting_default() {
        let mut definition = menu();
        definition.fields[3].default = Some(json!("fallback"));
        let mut newer = document();
        newer.version = 2;
        newer.pages[0].children.retain(|child| child.id != "node-secret");
        let mut ports = store();
        ports.published = Some(definition.clone());
        let mut outdated = submit_input(json!({"note": "x", "secret": "stale"}));
        outdated.form.actor_roles.insert("managers".to_owned());
        let err = submit_workspace_form(&mut ports, &newer, &definition, &outdated)
            .await
            .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_DOCUMENT_VERSION_MISMATCH");
        assert_eq!(err.kind, FailureKind::Conflict);
        let mut stale = submit_input(json!({"note": "x", "secret": "stale"}));
        stale.form.expected_document_version = 2;
        stale.form.actor_roles.insert("managers".to_owned());
        let err = submit_workspace_form(&mut ports, &newer, &definition, &stale)
            .await
            .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(err.kind, FailureKind::Forbidden);
        assert!(ports.saved.is_empty());
        let mut clean = submit_input(json!({"note": "Evening shift"}));
        clean.form.expected_document_version = 2;
        clean.form.actor_roles.insert("managers".to_owned());
        let validated = submit_workspace_form(&mut ports, &newer, &definition, &clean)
            .await
            .unwrap();
        assert_eq!(
            validated.values.get("note"),
            Some(&MenuSubmissionValue::Text("Evening shift".to_owned()))
        );
        assert!(!validated.values.contains_key("secret"));
        assert!(!validated.extension_values.contains_key("shift.secret"));
        assert_eq!(ports.saved.len(), 1);
        assert!(!ports.saved[0].submission.values.contains_key("secret"));
        let mut ports = store();
        ports.published = Some(definition.clone());
        ports.stored[0]
            .values
            .insert("secret".to_owned(), json!("shift note"));
        let mut stale_edit = edit_input(json!({"note": "x", "secret": "forged"}));
        stale_edit.form.expected_document_version = 2;
        stale_edit.form.actor_roles.insert("managers".to_owned());
        let err = edit_workspace_form(&mut ports, &newer, &definition, &stale_edit)
            .await
            .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(err.kind, FailureKind::Forbidden);
        assert_eq!(ports.stored[0].values["note"], json!("Morning shift"));
        assert_eq!(ports.stored[0].values["secret"], json!("shift note"));
        assert!(ports.edits.is_empty());
        let mut clean_edit = edit_input(json!({"note": "Evening shift"}));
        clean_edit.form.expected_document_version = 2;
        clean_edit.form.actor_roles.insert("managers".to_owned());
        let validated = edit_workspace_form(&mut ports, &newer, &definition, &clean_edit)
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
        assert!(!validated.values.contains_key("secret"));
        assert!(!validated.extension_values.contains_key("shift.secret"));
        assert_eq!(ports.stored[0].values["note"], json!("Evening shift"));
        assert!(!ports.stored[0].values.contains_key("secret"));
        assert_eq!(ports.edits.len(), 1);
        assert!(ports.saved.is_empty());
    }

    #[tokio::test]
    async fn submit_edit_and_fields_reject_field_removed_by_new_active_approval_without_persisting() {
        let mut ports = store();
        let mut narrowed = submit_input(json!({"note": "x", "hours": 8}));
        narrowed.form.approved_extension_fields.remove("shift.hours");
        let err = submit_workspace_form(&mut ports, &document(), &menu(), &narrowed)
            .await
            .unwrap_err();
        assert_eq!(err.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        assert_eq!(err.kind, FailureKind::InvalidInput);
        assert!(ports.saved.is_empty());
        let mut narrowed_edit = edit_input(json!({"note": "x", "hours": 8}));
        narrowed_edit.form.approved_extension_fields.remove("shift.hours");
        let err = edit_workspace_form(&mut ports, &document(), &menu(), &narrowed_edit)
            .await
            .unwrap_err();
        assert_eq!(err.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        assert_eq!(err.kind, FailureKind::InvalidInput);
        assert_eq!(ports.stored[0].values["note"], json!("Morning shift"));
        assert_eq!(ports.stored[0].values["hours"], json!(8));
        assert!(ports.edits.is_empty());
        let mut narrowed_fields = form_input();
        narrowed_fields
            .approved_extension_fields
            .remove("shift.hours");
        let err = workspace_form_fields(&document(), &menu(), &narrowed_fields).unwrap_err();
        assert_eq!(err.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        assert_eq!(err.kind, FailureKind::InvalidInput);
    }

    #[tokio::test]
    async fn edit_and_submit_reject_stale_superset_approval_after_removed_field_version_advance() {
        let mut advanced_menu = menu();
        advanced_menu.version = 2;
        advanced_menu.fields.retain(|field| field.name != "secret");
        let mut advanced_document = document();
        advanced_document.version = 2;
        advanced_document.pages[0]
            .children
            .retain(|child| child.id != "node-secret");
        let advance_versions = |input: &mut WorkspaceFormInput| {
            input.expected_menu_version = 2;
            input.expected_document_version = 2;
        };
        let mut ports = store();
        ports.published = Some(advanced_menu.clone());
        ports.stored[0].version = 2;
        ports.stored[0]
            .values
            .insert("secret".to_owned(), json!("shift note"));
        let mut stale_submit = submit_input(json!({"note": "x"}));
        advance_versions(&mut stale_submit.form);
        let err = submit_workspace_form(
            &mut ports,
            &advanced_document,
            &advanced_menu,
            &stale_submit,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        assert_eq!(err.kind, FailureKind::InvalidInput);
        assert!(ports.saved.is_empty());
        let mut stale_edit = edit_input(json!({"note": "x", "secret": "forged"}));
        advance_versions(&mut stale_edit.form);
        stale_edit.form.actor_roles.insert("managers".to_owned());
        let err = edit_workspace_form(&mut ports, &advanced_document, &advanced_menu, &stale_edit)
            .await
            .unwrap_err();
        assert_eq!(err.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        assert_eq!(err.kind, FailureKind::InvalidInput);
        assert_eq!(ports.stored[0].values["note"], json!("Morning shift"));
        assert_eq!(ports.stored[0].values["secret"], json!("shift note"));
        assert!(ports.edits.is_empty());
        assert!(ports.saved.is_empty());
        let mut exact_edit = edit_input(json!({"note": "Evening shift"}));
        advance_versions(&mut exact_edit.form);
        exact_edit
            .form
            .approved_extension_fields
            .remove("shift.secret");
        let validated =
            edit_workspace_form(&mut ports, &advanced_document, &advanced_menu, &exact_edit)
                .await
                .unwrap();
        assert_eq!(
            validated.values.get("note"),
            Some(&MenuSubmissionValue::Text("Evening shift".to_owned()))
        );
        assert!(!validated.values.contains_key("secret"));
        assert!(!validated.extension_values.contains_key("shift.secret"));
        assert_eq!(ports.stored[0].values["note"], json!("Evening shift"));
        assert!(!ports.stored[0].values.contains_key("secret"));
        assert_eq!(ports.edits.len(), 1);
        assert!(ports.saved.is_empty());
    }

    #[tokio::test]
    async fn edit_rejects_republished_menu_before_write() {
        let mut ports = store();
        let mut narrowed = menu();
        narrowed.fields[3].audience = vec!["admins".to_owned()];
        ports.published = Some(narrowed);
        let mut input = edit_input(json!({"note": "x", "secret": "forged"}));
        input.form.actor_roles.insert("managers".to_owned());
        let err = edit_workspace_form(&mut ports, &document(), &menu(), &input)
            .await
            .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_MENU_VERSION_MISMATCH");
        assert_eq!(err.kind, FailureKind::Conflict);
        let mut republished = menu();
        republished.version = 2;
        ports.published = Some(republished);
        let err = edit_workspace_form(&mut ports, &document(), &menu(), &input)
            .await
            .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_MENU_VERSION_MISMATCH");
        assert_eq!(err.kind, FailureKind::Conflict);
        assert_eq!(ports.stored[0].values["note"], json!("Morning shift"));
        assert!(ports.edits.is_empty());
        assert!(ports.saved.is_empty());
    }

    #[tokio::test]
    async fn historical_explicit_form_rejects_removed_field_without_persisting() {
        let mut historical = document();
        historical.pages[0].children = vec![form_node(
            "form-main",
            vec![
                bound("node-note", "note", "Note"),
                bound("node-secret", "secret", "Secret"),
            ],
        )];
        let mut republished = menu();
        republished.version = 2;
        republished.fields.retain(|field| field.name != "secret");
        let mut ports = store();
        ports.published = Some(republished);
        let mut submission = submit_input(json!({"note": "x", "secret": "stale"}));
        submission.form.form_id = Some("form-main".to_owned());
        submission.form.actor_roles.insert("managers".to_owned());
        let err = submit_workspace_form(&mut ports, &historical, &menu(), &submission)
            .await
            .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_MENU_VERSION_MISMATCH");
        assert_eq!(err.kind, FailureKind::Conflict);
        assert!(ports.saved.is_empty());
        let mut edit = edit_input(json!({"note": "x", "secret": "stale"}));
        edit.form.form_id = Some("form-main".to_owned());
        edit.form.actor_roles.insert("managers".to_owned());
        let err = edit_workspace_form(&mut ports, &historical, &menu(), &edit)
            .await
            .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_MENU_VERSION_MISMATCH");
        assert_eq!(err.kind, FailureKind::Conflict);
        assert_eq!(ports.stored[0].values["note"], json!("Morning shift"));
        assert!(ports.edits.is_empty());
        assert!(ports.saved.is_empty());
    }

    #[tokio::test]
    async fn submit_applies_defaults_only_to_authorized_bound_fields() {
        let mut definition = menu();
        definition.fields[1].default = Some(json!(8));
        definition.fields[4].default = Some(json!("fallback"));
        let mut ports = store();
        ports.published = Some(definition.clone());
        let validated = submit_workspace_form(
            &mut ports,
            &document(),
            &definition,
            &submit_input(json!({"note": "Evening shift"})),
        )
        .await
        .unwrap();
        assert_eq!(
            validated.values.get("hours"),
            Some(&MenuSubmissionValue::Number(8))
        );
        assert_eq!(
            validated.extension_values.get("shift.hours"),
            Some(&MenuSubmissionValue::Number(8))
        );
        assert!(!validated.values.contains_key("extra"));
        assert!(!validated.extension_values.contains_key("shift.extra"));
        assert_eq!(ports.saved.len(), 1);
        assert_eq!(ports.saved[0].submission, validated);
    }

    #[tokio::test]
    async fn edit_does_not_resurrect_defaults_absent_from_stored_record() {
        let mut definition = menu();
        definition.fields[1].default = Some(json!(8));
        let mut ports = store();
        ports.published = Some(definition.clone());
        ports.stored[0].values.remove("hours");
        let validated = edit_workspace_form(
            &mut ports,
            &document(),
            &definition,
            &edit_input(json!({"note": "Evening shift"})),
        )
        .await
        .unwrap();
        assert_eq!(
            validated.values.get("note"),
            Some(&MenuSubmissionValue::Text("Evening shift".to_owned()))
        );
        assert!(!validated.values.contains_key("hours"));
        assert!(!validated.extension_values.contains_key("shift.hours"));
        assert!(!ports.stored[0].values.contains_key("hours"));
        assert_eq!(ports.edits.len(), 1);
        assert!(ports.saved.is_empty());
    }

    #[tokio::test]
    async fn edit_null_clears_field_without_resurrecting_default_and_required_stays_denied() {
        let mut definition = menu();
        definition.fields[1].default = Some(json!(8));
        let mut ports = store();
        ports.published = Some(definition.clone());
        ports.stored[0]
            .values
            .insert("hours".to_owned(), json!(3));
        let validated = edit_workspace_form(
            &mut ports,
            &document(),
            &definition,
            &edit_input(json!({"note": "Evening shift", "hours": null})),
        )
        .await
        .unwrap();
        assert!(!validated.values.contains_key("hours"));
        assert!(!validated.extension_values.contains_key("shift.hours"));
        assert!(!ports.stored[0].values.contains_key("hours"));
        assert_eq!(ports.edits.len(), 1);
        let mut required = definition.clone();
        required.fields[1].required = true;
        let mut ports = store();
        ports.published = Some(required.clone());
        ports.stored[0]
            .values
            .insert("hours".to_owned(), json!(3));
        let err = submit_workspace_form(
            &mut ports,
            &document(),
            &required,
            &submit_input(json!({"note": "Evening shift"})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_REQUIRED_MISSING");
        assert!(ports.saved.is_empty());
        let err = edit_workspace_form(
            &mut ports,
            &document(),
            &required,
            &edit_input(json!({"note": "Evening shift", "hours": null})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_REQUIRED_MISSING");
        assert_eq!(ports.stored[0].values["note"], json!("Morning shift"));
        assert_eq!(ports.stored[0].values["hours"], json!(3));
        assert!(ports.edits.is_empty());
        assert!(ports.saved.is_empty());
    }

    #[tokio::test]
    async fn submit_explicit_null_clears_default_and_rejects_unauthorized_null() {
        let mut definition = menu();
        definition.fields[1].default = Some(json!(8));
        definition.fields[2].default = Some(json!(500));
        let mut ports = store();
        ports.published = Some(definition.clone());
        let validated = submit_workspace_form(
            &mut ports,
            &document(),
            &definition,
            &submit_input(json!({"note": "Evening shift", "hours": null})),
        )
        .await
        .unwrap();
        assert!(!validated.values.contains_key("hours"));
        assert!(!validated.extension_values.contains_key("shift.hours"));
        assert_eq!(ports.saved.len(), 1);
        assert!(!ports.saved[0].submission.values.contains_key("hours"));
        let forged = [
            (
                json!({"note": "x", "secret": null}),
                "WORKSPACE_FORM_FIELD_NOT_PERMITTED",
            ),
            (
                json!({"note": "x", "unknown_field": null}),
                "WORKSPACE_FORM_FIELD_NOT_PERMITTED",
            ),
            (
                json!({"note": "x", "extra": null}),
                "WORKSPACE_FORM_FIELD_NOT_PERMITTED",
            ),
            (
                json!({"note": "x", "core_note": null}),
                "WORKSPACE_FORM_CORE_DENIED",
            ),
        ];
        for (submission, code) in forged {
            let err = submit_workspace_form(
                &mut ports,
                &document(),
                &definition,
                &submit_input(submission.clone()),
            )
            .await
            .unwrap_err();
            assert_eq!(err.code, code);
            let err =
                edit_workspace_form(&mut ports, &document(), &definition, &edit_input(submission))
                    .await
                    .unwrap_err();
            assert_eq!(err.code, code);
        }
        assert_eq!(ports.saved.len(), 1);
        assert!(ports.edits.is_empty());
        let mut no_money = submit_input(json!({"note": "x", "amount": null}));
        no_money.form.money_write = false;
        let err = submit_workspace_form(&mut ports, &document(), &definition, &no_money)
            .await
            .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_MONEY_WRITE_DENIED");
        assert_eq!(ports.saved.len(), 1);
        let mut required = definition.clone();
        required.fields[1].required = true;
        let mut ports = store();
        ports.published = Some(required.clone());
        let err = submit_workspace_form(
            &mut ports,
            &document(),
            &required,
            &submit_input(json!({"note": "Evening shift", "hours": null})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_REQUIRED_MISSING");
        assert!(ports.saved.is_empty());
        assert!(ports.edits.is_empty());
    }

    #[tokio::test]
    async fn edit_without_money_write_still_denies_absent_money_default() {
        let mut definition = menu();
        definition.fields[2].default = Some(json!(500));
        let mut ports = store();
        ports.published = Some(definition.clone());
        let mut input = edit_input(json!({"note": "Evening shift"}));
        input.form.money_write = false;
        let err = edit_workspace_form(&mut ports, &document(), &definition, &input)
            .await
            .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_MONEY_WRITE_DENIED");
        assert_eq!(err.kind, FailureKind::Forbidden);
        assert_eq!(ports.stored[0].values["note"], json!("Morning shift"));
        assert!(ports.edits.is_empty());
        assert!(ports.saved.is_empty());
    }

    #[tokio::test]
    async fn submit_and_edit_reject_withdrawn_publication_without_persisting() {
        let mut withdrawn = menu();
        withdrawn.state = MenuDefinitionState::Disabled;
        let mut ports = store();
        ports.published = Some(withdrawn.clone());
        let err = submit_workspace_form(
            &mut ports,
            &document(),
            &menu(),
            &submit_input(json!({"note": "x"})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_MENU_NOT_PUBLISHED");
        assert_eq!(err.kind, FailureKind::Conflict);
        let err = edit_workspace_form(
            &mut ports,
            &document(),
            &menu(),
            &edit_input(json!({"note": "x"})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_MENU_NOT_PUBLISHED");
        assert_eq!(err.kind, FailureKind::Conflict);
        assert!(ports.saved.is_empty());
        assert!(ports.edits.is_empty());
        assert_eq!(ports.stored[0].values["note"], json!("Morning shift"));
        let mut stale_withdrawn = withdrawn.clone();
        stale_withdrawn.version = 2;
        ports.published = Some(stale_withdrawn);
        let err = submit_workspace_form(
            &mut ports,
            &document(),
            &menu(),
            &submit_input(json!({"note": "x"})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_MENU_NOT_PUBLISHED");
        assert!(ports.saved.is_empty());
        let mut ports = store();
        let err = submit_workspace_form(
            &mut ports,
            &document(),
            &withdrawn,
            &submit_input(json!({"note": "x"})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_MENU_NOT_PUBLISHED");
        let mut withdrawn_document = document();
        withdrawn_document.state = MenuDefinitionState::Disabled;
        let err = submit_workspace_form(
            &mut ports,
            &withdrawn_document,
            &menu(),
            &submit_input(json!({"note": "x"})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_DOCUMENT_NOT_PUBLISHED");
        let err = edit_workspace_form(
            &mut ports,
            &withdrawn_document,
            &menu(),
            &edit_input(json!({"note": "x"})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_DOCUMENT_NOT_PUBLISHED");
        assert!(ports.saved.is_empty());
        assert!(ports.edits.is_empty());
        let mut ports = store();
        ports.published = None;
        let err = submit_workspace_form(
            &mut ports,
            &document(),
            &menu(),
            &submit_input(json!({"note": "x"})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "WORKSPACE_FORM_NOT_FOUND");
        assert_eq!(err.kind, FailureKind::NotFound);
        assert!(ports.saved.is_empty());
    }

    #[tokio::test]
    async fn submit_explicit_null_clear_replay_identity_differs_from_omission() {
        let mut ports = store();
        let validated = submit_workspace_form(
            &mut ports,
            &document(),
            &menu(),
            &submit_input(json!({"note": "Evening shift", "hours": null})),
        )
        .await
        .unwrap();
        assert!(!validated.values.contains_key("hours"));
        assert_eq!(ports.saved.len(), 1);
        assert!(!ports.saved[0].submission.values.contains_key("hours"));
        let cleared_key = ports.saved[0].idempotency_key.clone();
        assert_eq!(cleared_key, "form-submit-001:clear.hours");
        let mut ports = store();
        submit_workspace_form(
            &mut ports,
            &document(),
            &menu(),
            &submit_input(json!({"note": "Evening shift"})),
        )
        .await
        .unwrap();
        assert_eq!(ports.saved[0].idempotency_key, "form-submit-001");
        assert_ne!(ports.saved[0].idempotency_key, cleared_key);
        let mut ports = store();
        submit_workspace_form(
            &mut ports,
            &document(),
            &menu(),
            &submit_input(json!({"note": "Evening shift", "hours": null})),
        )
        .await
        .unwrap();
        assert_eq!(ports.saved[0].idempotency_key, cleared_key);
    }

    #[tokio::test]
    async fn submit_multiple_and_long_key_clears_keep_bounded_distinct_replay_identity() {
        let mut ports = store();
        let mut input = submit_input(json!({"note": null, "hours": null}));
        input.idempotency_key = "k".repeat(170);
        let validated = submit_workspace_form(&mut ports, &document(), &menu(), &input)
            .await
            .unwrap();
        assert!(validated.values.is_empty());
        let cleared_key = ports.saved[0].idempotency_key.clone();
        assert!(cleared_key.len() <= 180);
        assert_ne!(cleared_key, input.idempotency_key);
        let mut ports = store();
        let mut omission = submit_input(json!({}));
        omission.idempotency_key = "k".repeat(170);
        submit_workspace_form(&mut ports, &document(), &menu(), &omission)
            .await
            .unwrap();
        assert_eq!(ports.saved[0].idempotency_key.len(), 170);
        assert_ne!(ports.saved[0].idempotency_key, cleared_key);
        let mut ports = store();
        submit_workspace_form(&mut ports, &document(), &menu(), &input)
            .await
            .unwrap();
        assert_eq!(ports.saved[0].idempotency_key, cleared_key);
    }
}

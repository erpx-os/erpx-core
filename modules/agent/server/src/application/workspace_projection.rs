use crate::application::supplementary_menu::same_placement;
use crate::domain::supplementary_menu::{
    ApprovedFields, MAX_FIELDS, MenuDefinition, MenuDefinitionState, MenuField, MenuFieldKind,
    MenuSubmissionValue, identifier,
};
use crate::domain::workspace_document::{DocumentNode, NodePropValue, WorkspaceDocument};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub use erpx_contracts::workspace::{
    ProjectedFieldValue, ProjectedWorkspaceDocument, ProjectedWorkspaceNode, ProjectedWorkspacePage,
    parse_projected_document,
};

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceProjectionInput {
    pub company_id: String,
    pub expected_menu_version: i64,
    pub expected_document_version: i64,
    pub approved_extension_fields: BTreeSet<String>,
    pub actor_roles: BTreeSet<String>,
    pub authorized_fields: BTreeSet<String>,
    pub money_allowed: bool,
    pub actor_id: Option<String>,
    pub read_all_records: bool,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub record_actor_id: String,
    pub record_branch_id: Option<String>,
    pub record_department_id: Option<String>,
    pub record_version: i64,
    pub stored_values: BTreeMap<String, Value>,
}

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("WORKSPACE_PROJECTION_INVALID", message)
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "WORKSPACE_PROJECTION_NOT_FOUND",
        "No supplementary workspace view exists for this scope.",
    )
}

fn menu_not_published() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_PROJECTION_MENU_NOT_PUBLISHED",
        "Project a supplementary workspace view only against a published menu version.",
    )
}

fn document_not_published() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_PROJECTION_DOCUMENT_NOT_PUBLISHED",
        "Project a supplementary workspace view only from a published workspace document version.",
    )
}

fn menu_version_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_PROJECTION_MENU_VERSION_MISMATCH",
        "Project a supplementary workspace view only against the current published menu version.",
    )
}

fn document_version_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_PROJECTION_DOCUMENT_VERSION_MISMATCH",
        "Project a supplementary workspace view only from the current workspace document version.",
    )
}

fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

fn placement(value: Option<&str>) -> Option<String> {
    let value = value?.trim();
    if value.is_empty() || value.chars().count() > 180 || value.chars().any(char::is_control) {
        return None;
    }
    Some(value.to_owned())
}

fn actor(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn prop_text(node: &DocumentNode, name: &str) -> Option<String> {
    match node.props.get(name) {
        Some(NodePropValue::Text(text)) => Some(text.clone()),
        _ => None,
    }
}

fn prop_bool(node: &DocumentNode, name: &str) -> Option<bool> {
    match node.props.get(name) {
        Some(NodePropValue::Boolean(flag)) => Some(*flag),
        _ => None,
    }
}

fn prop_int(node: &DocumentNode, name: &str) -> Option<i64> {
    match node.props.get(name) {
        Some(NodePropValue::Number(number)) => Some(*number),
        _ => None,
    }
}

fn effective_field(node: &DocumentNode) -> Option<String> {
    node.field.clone().or_else(|| prop_text(node, "field"))
}

fn effective_label(node: &DocumentNode) -> Option<String> {
    node.label.clone().or_else(|| prop_text(node, "label"))
}

fn field_permitted(field: &MenuField, input: &WorkspaceProjectionInput) -> bool {
    input.authorized_fields.contains(&field.name)
        && field.read_permitted(&input.actor_roles)
        && (field.kind != MenuFieldKind::Money || input.money_allowed)
}

fn view_value(value: &MenuSubmissionValue) -> ProjectedFieldValue {
    match value {
        MenuSubmissionValue::Text(text) | MenuSubmissionValue::Date(text) => {
            ProjectedFieldValue::Text(text.clone())
        }
        MenuSubmissionValue::Number(number) | MenuSubmissionValue::Money(number) => {
            ProjectedFieldValue::Number(*number)
        }
        MenuSubmissionValue::Boolean(flag) => ProjectedFieldValue::Boolean(*flag),
    }
}

struct ProjectCtx<'a> {
    fields: BTreeMap<&'a str, &'a MenuField>,
    visible: &'a BTreeMap<String, MenuSubmissionValue>,
    input: &'a WorkspaceProjectionInput,
}

fn project_nodes(nodes: &[DocumentNode], ctx: &ProjectCtx<'_>, out: &mut Vec<ProjectedWorkspaceNode>) {
    for node in nodes {
        project_node(node, ctx, out);
    }
}

fn project_node(node: &DocumentNode, ctx: &ProjectCtx<'_>, out: &mut Vec<ProjectedWorkspaceNode>) {
    match node.component.as_str() {
        "section" => {
            let mut children = Vec::new();
            project_nodes(&node.children, ctx, &mut children);
            if !children.is_empty() {
                out.push(ProjectedWorkspaceNode::Section {
                    id: node.id.clone(),
                    label: effective_label(node),
                    text: None,
                });
                out.extend(children);
            }
        }
        "text" => {
            let mut children = Vec::new();
            project_nodes(&node.children, ctx, &mut children);
            let text = node.text.clone().unwrap_or_default();
            if !text.trim().is_empty() || !children.is_empty() {
                out.push(ProjectedWorkspaceNode::Text {
                    id: node.id.clone(),
                    label: effective_label(node),
                    text,
                });
                out.extend(children);
            }
        }
        "menu_link" => {
            let label = effective_label(node);
            let url = prop_text(node, "url");
            if let (Some(label), Some(url)) = (label, url) {
                out.push(ProjectedWorkspaceNode::Link {
                    id: node.id.clone(),
                    label,
                    url,
                    new_tab: prop_text(node, "target").as_deref() == Some("_blank"),
                });
                project_nodes(&node.children, ctx, out);
            }
        }
        "menu_field_value" | "menu_field_list" | "menu_status" => {
            let Some(field_name) = effective_field(node) else {
                return;
            };
            let Some(field) = ctx.fields.get(field_name.as_str()) else {
                return;
            };
            if !field_permitted(field, ctx.input) {
                return;
            }
            let visible = ctx.visible.get(&field_name);
            match node.component.as_str() {
                "menu_field_value" => out.push(ProjectedWorkspaceNode::FieldValue {
                    id: node.id.clone(),
                    label: effective_label(node),
                    value: visible.map(view_value),
                    show_empty: prop_bool(node, "show_empty").unwrap_or(false),
                }),
                "menu_field_list" => out.push(ProjectedWorkspaceNode::FieldList {
                    id: node.id.clone(),
                    label: effective_label(node),
                    max_items: prop_int(node, "max_items"),
                    values: visible.map(|value| vec![view_value(value)]).unwrap_or_default(),
                }),
                _ => out.push(ProjectedWorkspaceNode::Status {
                    id: node.id.clone(),
                    label: effective_label(node),
                    true_label: prop_text(node, "true_label"),
                    false_label: prop_text(node, "false_label"),
                    value: match visible {
                        Some(MenuSubmissionValue::Boolean(flag)) => Some(*flag),
                        _ => None,
                    },
                }),
            }
            project_nodes(&node.children, ctx, out);
        }
        _ => project_nodes(&node.children, ctx, out),
    }
}

pub fn project_workspace_view(
    document: &WorkspaceDocument,
    menu: &MenuDefinition,
    input: &WorkspaceProjectionInput,
) -> Result<ProjectedWorkspaceDocument, BusinessError> {
    if !bounded(&input.company_id, 180) {
        return Err(invalid(
            "Provide a bounded supplementary workspace projection for the selected Company.",
        ));
    }
    if input.authorized_fields.len() > MAX_FIELDS
        || input
            .authorized_fields
            .iter()
            .any(|field| !identifier(field))
    {
        return Err(invalid("Provide bounded supplementary workspace authorized fields."));
    }
    if input.company_id != document.company_id || input.company_id != menu.company_id {
        return Err(not_found());
    }
    if input.record_version != menu.version {
        return Err(not_found());
    }
    let reader = actor(input.actor_id.as_deref());
    let disclosed = input.read_all_records
        || reader
            .as_deref()
            .map(|value| value == input.record_actor_id.as_str())
            .unwrap_or(false)
        || same_placement(
            placement(input.branch_id.as_deref()).as_deref(),
            placement(input.department_id.as_deref()).as_deref(),
            placement(input.record_branch_id.as_deref()).as_deref(),
            placement(input.record_department_id.as_deref()).as_deref(),
        );
    if !disclosed {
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
    let mut owned = menu.clone();
    owned.materialize_audiences();
    let visible = owned.visible_values(
        &input.approved_extension_fields,
        &input.actor_roles,
        &input.authorized_fields,
        input.money_allowed,
        false,
        &input.stored_values,
    )?;
    let ctx = ProjectCtx {
        fields: owned
            .fields
            .iter()
            .map(|field| (field.name.as_str(), field))
            .collect(),
        visible: &visible,
        input,
    };
    let mut pages = Vec::new();
    for page in &document.pages {
        let mut nodes = Vec::new();
        project_nodes(&page.children, &ctx, &mut nodes);
        if !nodes.is_empty() {
            pages.push(ProjectedWorkspacePage {
                id: page.id.clone(),
                title: page.title.clone(),
                route: page.route.clone(),
                nodes,
            });
        }
    }
    Ok(ProjectedWorkspaceDocument {
        id: document.id.clone(),
        title: document.title.clone(),
        version: document.version,
        pages,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::supplementary_menu::{MenuField, MenuStorageBinding};
    use crate::domain::workspace_document::PageDocument;
    use serde_json::json;

    fn approved() -> BTreeSet<String> {
        ["shift.note", "shift.hours", "shift.amount", "shift.reviewed"]
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    fn menu_field(
        name: &str,
        label: &str,
        kind: MenuFieldKind,
        extension: &str,
        read_audience: &[&str],
    ) -> MenuField {
        MenuField {
            name: name.to_owned(),
            label: label.to_owned(),
            kind,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: read_audience.iter().map(|tag| tag.to_string()).collect(),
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
                menu_field("note", "Note", MenuFieldKind::Text, "shift.note", &["managers"]),
                menu_field("hours", "Hours", MenuFieldKind::Number, "shift.hours", &[]),
                menu_field("amount", "Amount", MenuFieldKind::Money, "shift.amount", &[]),
                menu_field(
                    "reviewed",
                    "Reviewed",
                    MenuFieldKind::Boolean,
                    "shift.reviewed",
                    &[],
                ),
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

    fn bound(id: &str, component: &str, field: &str, label: &str) -> DocumentNode {
        let mut node = node(id, component);
        node.field = Some(field.to_owned());
        node.label = Some(label.to_owned());
        node.props
            .insert("field".to_owned(), NodePropValue::Text(field.to_owned()));
        node.props
            .insert("label".to_owned(), NodePropValue::Text(label.to_owned()));
        node
    }

    fn document() -> WorkspaceDocument {
        let mut intro = node("node-intro", "text");
        intro.text = Some("Shift summary".to_owned());
        let mut hours = bound("node-hours", "menu_field_value", "hours", "Hours worked");
        hours
            .props
            .insert("show_empty".to_owned(), NodePropValue::Boolean(false));
        let mut amount = bound("node-amount", "menu_field_value", "amount", "Amount");
        amount
            .props
            .insert("show_empty".to_owned(), NodePropValue::Boolean(false));
        let mut reviewed = bound("node-reviewed", "menu_status", "reviewed", "Reviewed");
        reviewed
            .props
            .insert("true_label".to_owned(), NodePropValue::Text("Done".to_owned()));
        reviewed.props.insert(
            "false_label".to_owned(),
            NodePropValue::Text("Open".to_owned()),
        );
        let mut link = node("node-open", "menu_link");
        link.props
            .insert("label".to_owned(), NodePropValue::Text("Open record".to_owned()));
        link.props
            .insert("url".to_owned(), NodePropValue::Text("/menus/shift".to_owned()));
        link.props
            .insert("target".to_owned(), NodePropValue::Text("_self".to_owned()));
        let mut public_section = node("node-details", "section");
        public_section.label = Some("Public details".to_owned());
        public_section.children = vec![intro, hours, amount, reviewed, link];
        let mut note = bound("node-note", "menu_field_value", "note", "Restricted note heading");
        note.props
            .insert("show_empty".to_owned(), NodePropValue::Boolean(true));
        let mut notes = bound("node-notes", "menu_field_list", "note", "Restricted notes");
        notes
            .props
            .insert("max_items".to_owned(), NodePropValue::Number(2));
        let mut manager_section = node("node-manager", "section");
        manager_section.label = Some("Manager notes".to_owned());
        manager_section.children = vec![note, notes];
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
                children: vec![public_section, manager_section],
            }],
        }
    }

    fn base_input() -> WorkspaceProjectionInput {
        WorkspaceProjectionInput {
            company_id: "company".to_owned(),
            expected_menu_version: 1,
            expected_document_version: 1,
            approved_extension_fields: approved(),
            actor_roles: ["managers".to_owned()].into_iter().collect(),
            authorized_fields: ["note", "hours", "amount", "reviewed"]
                .into_iter()
                .map(str::to_owned)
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
                ("note".to_owned(), json!("hello-note")),
                ("hours".to_owned(), json!(987)),
                ("amount".to_owned(), json!(500)),
                ("reviewed".to_owned(), json!(true)),
            ]),
        }
    }

    fn find<'a>(view: &'a ProjectedWorkspaceDocument, id: &str) -> Option<&'a ProjectedWorkspaceNode> {
        view.pages
            .iter()
            .flat_map(|page| page.nodes.iter())
            .find(|node| node.id() == id)
    }

    fn wire(view: &ProjectedWorkspaceDocument) -> String {
        serde_json::to_string(view).unwrap()
    }

    #[test]
    fn authorized_actor_sees_typed_values_in_renderer_shape() {
        let view = project_workspace_view(&document(), &menu(), &base_input()).unwrap();
        assert_eq!(view.id, "workspace-shift");
        assert_eq!(view.title, "Shift workspace");
        assert_eq!(view.version, 1);
        assert_eq!(view.pages.len(), 1);
        assert_eq!(view.pages[0].route, "ext/shift-record");
        assert!(matches!(
            find(&view, "node-hours"),
            Some(ProjectedWorkspaceNode::FieldValue {
                value: Some(ProjectedFieldValue::Number(987)),
                show_empty: false,
                ..
            })
        ));
        assert!(matches!(
            find(&view, "node-amount"),
            Some(ProjectedWorkspaceNode::FieldValue {
                value: Some(ProjectedFieldValue::Number(500)),
                ..
            })
        ));
        assert!(matches!(
            find(&view, "node-reviewed"),
            Some(ProjectedWorkspaceNode::Status {
                value: Some(true),
                ..
            })
        ));
        assert!(matches!(
            find(&view, "node-note"),
            Some(ProjectedWorkspaceNode::FieldValue {
                value: Some(ProjectedFieldValue::Text(text)),
                ..
            }) if text == "hello-note"
        ));
        assert!(matches!(
            find(&view, "node-notes"),
            Some(ProjectedWorkspaceNode::FieldList {
                max_items: Some(2),
                values,
                ..
            }) if values.len() == 1
                && values[0] == ProjectedFieldValue::Text("hello-note".to_owned())
        ));
        assert!(matches!(
            find(&view, "node-open"),
            Some(ProjectedWorkspaceNode::Link {
                label,
                url,
                new_tab: false,
                ..
            }) if label == "Open record" && url == "/menus/shift"
        ));
        assert!(find(&view, "node-details").is_some());
        assert!(find(&view, "node-manager").is_some());
        let value = serde_json::to_value(&view).unwrap();
        assert_eq!(value["pages"][0]["nodes"][0]["kind"], json!("section"));
        assert_eq!(value["pages"][0]["nodes"][2]["kind"], json!("fieldValue"));
        assert_eq!(value["pages"][0]["nodes"][2]["showEmpty"], json!(false));
    }

    #[test]
    fn revoked_role_omits_field_nodes_and_their_labels() {
        let mut input = base_input();
        input.actor_roles = ["staff".to_owned()].into_iter().collect();
        let view = project_workspace_view(&document(), &menu(), &input).unwrap();
        assert!(find(&view, "node-note").is_none());
        assert!(find(&view, "node-notes").is_none());
        assert!(find(&view, "node-manager").is_none());
        assert!(find(&view, "node-hours").is_some());
        let text = wire(&view);
        assert!(!text.contains("hello-note"), "{text}");
        assert!(!text.contains("Restricted"), "{text}");
        assert!(!text.contains("Manager notes"), "{text}");
    }

    #[test]
    fn revoked_authorized_field_omits_only_that_field() {
        let mut input = base_input();
        input.authorized_fields.remove("hours");
        let view = project_workspace_view(&document(), &menu(), &input).unwrap();
        assert!(find(&view, "node-hours").is_none());
        assert!(find(&view, "node-note").is_some());
        let text = wire(&view);
        assert!(!text.contains("987"), "{text}");
        assert!(!text.contains("Hours worked"), "{text}");
    }

    #[test]
    fn revoked_money_omits_money_field_but_keeps_other_values() {
        let mut input = base_input();
        input.money_allowed = false;
        let view = project_workspace_view(&document(), &menu(), &input).unwrap();
        assert!(find(&view, "node-amount").is_none());
        assert!(find(&view, "node-hours").is_some());
        assert!(!wire(&view).contains("500"));
    }

    #[test]
    fn permitted_field_without_value_still_renders_empty() {
        let mut input = base_input();
        input.stored_values.remove("reviewed");
        let view = project_workspace_view(&document(), &menu(), &input).unwrap();
        assert!(matches!(
            find(&view, "node-reviewed"),
            Some(ProjectedWorkspaceNode::Status { value: None, .. })
        ));
    }

    #[test]
    fn revoked_record_is_rejected_and_same_placement_is_allowed() {
        let mut input = base_input();
        input.actor_id = Some("other-1".to_owned());
        assert_eq!(
            project_workspace_view(&document(), &menu(), &input)
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_NOT_FOUND"
        );
        input.branch_id = Some("branch-a".to_owned());
        input.department_id = Some("dept-a".to_owned());
        input.record_branch_id = Some("branch-a".to_owned());
        input.record_department_id = Some("dept-a".to_owned());
        assert!(project_workspace_view(&document(), &menu(), &input).is_ok());
        let mut input = base_input();
        input.read_all_records = true;
        input.branch_id = None;
        input.department_id = None;
        input.record_branch_id = None;
        input.record_department_id = None;
        assert!(project_workspace_view(&document(), &menu(), &input).is_ok());
    }

    #[test]
    fn wrong_tenant_and_revisions_are_rejected() {
        let mut input = base_input();
        input.company_id = "other-company".to_owned();
        assert_eq!(
            project_workspace_view(&document(), &menu(), &input)
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_NOT_FOUND"
        );
        let mut input = base_input();
        input.expected_menu_version = 2;
        assert_eq!(
            project_workspace_view(&document(), &menu(), &input)
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_MENU_VERSION_MISMATCH"
        );
        let mut input = base_input();
        input.expected_document_version = 9;
        assert_eq!(
            project_workspace_view(&document(), &menu(), &input)
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_DOCUMENT_VERSION_MISMATCH"
        );
        let mut input = base_input();
        input.record_version = 2;
        assert_eq!(
            project_workspace_view(&document(), &menu(), &input)
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_NOT_FOUND"
        );
    }

    #[test]
    fn unpublished_or_unapproved_definitions_fail_closed() {
        let mut draft_menu = menu();
        draft_menu.state = MenuDefinitionState::Draft;
        assert_eq!(
            project_workspace_view(&document(), &draft_menu, &base_input())
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_MENU_NOT_PUBLISHED"
        );
        let mut draft_document = document();
        draft_document.state = MenuDefinitionState::Draft;
        assert_eq!(
            project_workspace_view(&draft_document, &menu(), &base_input())
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_DOCUMENT_NOT_PUBLISHED"
        );
        let mut bad_menu = menu();
        bad_menu.fields[0].extension_field = "shift.other".to_owned();
        assert_eq!(
            project_workspace_view(&document(), &bad_menu, &base_input())
                .unwrap_err()
                .code,
            "MENU_DEFINITION_UNAPPROVED_FIELD"
        );
    }

    #[test]
    fn denied_record_never_reveals_menu_or_document_state() {
        let mut input = base_input();
        input.actor_id = Some("other-1".to_owned());
        let mut draft_menu = menu();
        draft_menu.state = MenuDefinitionState::Draft;
        assert_eq!(
            project_workspace_view(&document(), &draft_menu, &input)
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_NOT_FOUND"
        );
        let mut stale = input.clone();
        stale.expected_menu_version = 9;
        stale.expected_document_version = 9;
        assert_eq!(
            project_workspace_view(&document(), &menu(), &stale)
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_NOT_FOUND"
        );
        let mut bad_menu = menu();
        bad_menu.fields[0].extension_field = "shift.other".to_owned();
        assert_eq!(
            project_workspace_view(&document(), &bad_menu, &input)
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_NOT_FOUND"
        );
    }

    #[test]
    fn empty_text_wrapper_does_not_keep_denied_section_label() {
        let mut document = document();
        let mut wrapper = node("node-wrap", "text");
        wrapper.children = vec![bound(
            "node-note",
            "menu_field_value",
            "note",
            "Restricted note heading",
        )];
        document.pages[0].children[1].children = vec![wrapper];
        let mut input = base_input();
        input.actor_roles = ["staff".to_owned()].into_iter().collect();
        let view = project_workspace_view(&document, &menu(), &input).unwrap();
        assert!(find(&view, "node-manager").is_none());
        assert!(find(&view, "node-wrap").is_none());
        let text = wire(&view);
        assert!(!text.contains("Manager notes"), "{text}");
        assert!(!text.contains("Restricted"), "{text}");
    }

    #[test]
    fn link_under_denied_field_is_not_projected() {
        let mut document = document();
        let mut link = node("node-secret-link", "menu_link");
        link.props
            .insert("label".to_owned(), NodePropValue::Text("Secret action".to_owned()));
        link.props
            .insert("url".to_owned(), NodePropValue::Text("/menus/secret".to_owned()));
        let hours = &mut document.pages[0].children[0].children[1];
        hours.children = vec![link];
        let mut input = base_input();
        input.authorized_fields.remove("hours");
        let view = project_workspace_view(&document, &menu(), &input).unwrap();
        assert!(find(&view, "node-hours").is_none());
        assert!(find(&view, "node-secret-link").is_none());
        let text = wire(&view);
        assert!(!text.contains("Secret action"), "{text}");
        assert!(!text.contains("/menus/secret"), "{text}");
    }

    #[test]
    fn authorized_projection_roundtrips_through_shared_parser() {
        let view = project_workspace_view(&document(), &menu(), &base_input()).unwrap();
        let text = wire(&view);
        let parsed = parse_projected_document(&text).unwrap();
        assert_eq!(parsed, view);
        assert_eq!(wire(&parsed), text);
        assert_eq!(ProjectedFieldValue::Text("plain".to_owned()).display(), "plain");
        assert_eq!(ProjectedFieldValue::Number(-42).display(), "-42");
        assert_eq!(ProjectedFieldValue::Boolean(true).display(), "Yes");
        assert_eq!(ProjectedFieldValue::Boolean(false).display(), "No");
        assert_eq!(
            find(&parsed, "node-hours").map(|node| node.id()),
            Some("node-hours")
        );
    }

    #[test]
    fn denied_fields_are_absent_from_serialized_wire_and_roundtrip() {
        let mut input = base_input();
        input.actor_roles = ["staff".to_owned()].into_iter().collect();
        input.money_allowed = false;
        let view = project_workspace_view(&document(), &menu(), &input).unwrap();
        assert!(find(&view, "node-note").is_none());
        assert!(find(&view, "node-notes").is_none());
        assert!(find(&view, "node-amount").is_none());
        let text = wire(&view);
        for denied in ["hello-note", "Restricted", "Manager notes", "\"Amount\"", "500"] {
            assert!(!text.contains(denied), "{denied} in {text}");
        }
        let parsed = parse_projected_document(&text).unwrap();
        assert_eq!(parsed, view);
        let parsed_text = wire(&parsed);
        for denied in ["hello-note", "Restricted", "Manager notes", "\"Amount\"", "500"] {
            assert!(!parsed_text.contains(denied), "{denied} in {parsed_text}");
        }
    }
}

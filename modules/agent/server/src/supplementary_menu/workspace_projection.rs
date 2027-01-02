use crate::supplementary_menu::application_supplementary_menu::same_placement;
use crate::supplementary_menu::domain_supplementary_menu::{
    ApprovedFields, MAX_FIELDS, MenuDefinition, MenuDefinitionState, MenuField, MenuFieldKind,
    MenuSubmissionValue, identifier,
};
use crate::supplementary_menu::schema_projection::{FieldAccess, ProjectedSchema, project_schema};
use crate::supplementary_menu::synthetic_rows::synthetic_rows;
use crate::workspace::workspace_document::{DocumentNode, NodePropValue, WorkspaceDocument};
use erpx_contracts::workspace::safe_href;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub use erpx_contracts::workspace::{
    ProjectedFieldValue, ProjectedWorkspaceDocument, ProjectedWorkspaceNode, ProjectedWorkspacePage,
    PublishedWorkspace, parse_projected_document,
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

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspacePreviewInput {
    pub company_id: String,
    pub expected_menu_version: i64,
    pub expected_document_version: i64,
    pub approved_extension_fields: BTreeSet<String>,
    pub actor_roles: BTreeSet<String>,
    pub authorized_fields: BTreeSet<String>,
    pub money_allowed: bool,
}

const MAX_CHART_SERIES: usize = 8;
const MAX_FORM_FIELDS: usize = 32;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ApprovedChartPoint {
    pub label: String,
    pub value: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ApprovedChartSeries {
    pub id: String,
    pub label: String,
    pub points: Vec<ApprovedChartPoint>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ApprovedChart {
    pub series: Vec<ApprovedChartSeries>,
}

fn chart_rejected() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_CHART_INVALID",
        "Aggregate only over approved supplementary menu fields readable in this scope.",
    )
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

fn preview_invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("WORKSPACE_PREVIEW_INVALID", message)
}

fn preview_not_draft() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_PREVIEW_DOCUMENT_NOT_DRAFT",
        "Preview only a supplementary workspace draft; published documents use the production workspace projection.",
    )
}

fn preview_disabled() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_PREVIEW_MENU_DISABLED",
        "Preview a supplementary workspace draft only for an active supplementary menu.",
    )
}

fn preview_field_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_PREVIEW_FIELD_NOT_PERMITTED",
        "Preview a supplementary workspace draft only from fields permitted in the projected schema for this actor.",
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

fn id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= 180
        && !value.chars().any(char::is_control)
}

fn label_ok(value: &Option<String>) -> bool {
    value.as_ref().is_none_or(|label| {
        label.chars().count() <= 500
            && !label
                .chars()
                .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
    })
}

fn text_ok(value: &str) -> bool {
    value.chars().count() <= 4096
        && !value
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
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

fn field_readable(field: &MenuField, input: &WorkspaceProjectionInput) -> bool {
    input.authorized_fields.contains(&field.name)
        && field.read_permitted(&input.actor_roles)
        && (field.kind != MenuFieldKind::Money || input.money_allowed)
}

fn field_permitted(
    field: &MenuField,
    input: &WorkspaceProjectionInput,
    approved: &ApprovedFields,
) -> bool {
    approved.contains(&field.extension_field) && field_readable(field, input)
}

fn authorized_ok(input: &WorkspaceProjectionInput) -> bool {
    input.authorized_fields.len() <= MAX_FIELDS
        && input
            .authorized_fields
            .iter()
            .all(|field| identifier(field))
}

fn record_disclosed(input: &WorkspaceProjectionInput) -> bool {
    input.read_all_records
        || actor(input.actor_id.as_deref())
            .as_deref()
            .map(|value| value == input.record_actor_id.as_str())
            .unwrap_or(false)
        || same_placement(
            placement(input.branch_id.as_deref()).as_deref(),
            placement(input.department_id.as_deref()).as_deref(),
            placement(input.record_branch_id.as_deref()).as_deref(),
            placement(input.record_department_id.as_deref()).as_deref(),
        )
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
    approved: &'a ApprovedFields,
}

fn project_nodes(nodes: &[DocumentNode], ctx: &ProjectCtx<'_>, out: &mut Vec<ProjectedWorkspaceNode>) {
    for node in nodes {
        project_node(node, ctx, out);
    }
}

fn project_form(node: &DocumentNode, ctx: &ProjectCtx<'_>, out: &mut Vec<ProjectedWorkspaceNode>) {
    if !id_ok(&node.id)
        || node.field.is_some()
        || node.text.is_some()
        || node.props.keys().any(|name| name != "label")
        || node.children.is_empty()
        || node.children.len() > MAX_FORM_FIELDS
    {
        return;
    }
    match node.props.get("label") {
        None => {}
        Some(NodePropValue::Text(text))
            if node.label.as_ref().is_none_or(|label| label == text) => {}
        Some(_) => return,
    }
    let label = effective_label(node);
    if !label_ok(&label) {
        return;
    }
    let mut seen = BTreeSet::new();
    let mut field_ids = Vec::with_capacity(node.children.len());
    let mut projected = Vec::with_capacity(node.children.len());
    for child in &node.children {
        if child.component != "menu_field_value"
            || !child.children.is_empty()
            || child.text.is_some()
            || !id_ok(&child.id)
            || child.id == node.id
            || !seen.insert(child.id.clone())
            || child
                .props
                .keys()
                .any(|name| !matches!(name.as_str(), "field" | "label" | "show_empty"))
        {
            return;
        }
        match child.props.get("field") {
            None => {}
            Some(NodePropValue::Text(text))
                if child.field.as_ref().is_none_or(|field| field == text) => {}
            Some(_) => return,
        }
        match child.props.get("label") {
            None => {}
            Some(NodePropValue::Text(text))
                if child.label.as_ref().is_none_or(|label| label == text) => {}
            Some(_) => return,
        }
        if let Some(value) = child.props.get("show_empty")
            && !matches!(value, NodePropValue::Boolean(_))
        {
            return;
        }
        let Some(field_name) = effective_field(child) else {
            return;
        };
        let Some(field) = ctx.fields.get(field_name.as_str()) else {
            return;
        };
        if !field_permitted(field, ctx.input, ctx.approved) {
            return;
        }
        let child_label = effective_label(child);
        if !label_ok(&child_label) {
            return;
        }
        field_ids.push(child.id.clone());
        projected.push(ProjectedWorkspaceNode::FieldValue {
            id: child.id.clone(),
            label: child_label,
            value: ctx.visible.get(&field_name).map(view_value),
            show_empty: prop_bool(child, "show_empty").unwrap_or(false),
        });
    }
    out.push(ProjectedWorkspaceNode::Form {
        id: node.id.clone(),
        label,
        field_ids,
    });
    out.extend(projected);
}

fn project_node(node: &DocumentNode, ctx: &ProjectCtx<'_>, out: &mut Vec<ProjectedWorkspaceNode>) {
    match node.component.as_str() {
        "section" => {
            let mut children = Vec::new();
            project_nodes(&node.children, ctx, &mut children);
            let label = effective_label(node);
            if !children.is_empty() && id_ok(&node.id) && label_ok(&label) {
                out.push(ProjectedWorkspaceNode::Section {
                    id: node.id.clone(),
                    label,
                    text: None,
                });
            }
            out.extend(children);
        }
        "text" => {
            let mut children = Vec::new();
            project_nodes(&node.children, ctx, &mut children);
            let text = node.text.clone().unwrap_or_default();
            let label = effective_label(node);
            if id_ok(&node.id)
                && label_ok(&label)
                && text_ok(&text)
                && (!text.trim().is_empty() || !children.is_empty())
            {
                out.push(ProjectedWorkspaceNode::Text {
                    id: node.id.clone(),
                    label,
                    text,
                });
            }
            out.extend(children);
        }
        "menu_link" => {
            let label = effective_label(node);
            let url = prop_text(node, "url");
            if let (Some(label), Some(url)) = (label, url)
                && id_ok(&node.id)
                && !label.trim().is_empty()
                && label.trim() == label.as_str()
                && label_ok(&Some(label.clone()))
                && safe_href(&url)
            {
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
            if !id_ok(&node.id) {
                return;
            }
            let Some(field_name) = effective_field(node) else {
                return;
            };
            let Some(field) = ctx.fields.get(field_name.as_str()) else {
                return;
            };
            if !field_permitted(field, ctx.input, ctx.approved) {
                return;
            }
            let label = effective_label(node);
            if !label_ok(&label) {
                return;
            }
            let visible = ctx.visible.get(&field_name);
            match node.component.as_str() {
                "menu_field_value" => out.push(ProjectedWorkspaceNode::FieldValue {
                    id: node.id.clone(),
                    label,
                    value: visible.map(view_value),
                    show_empty: prop_bool(node, "show_empty").unwrap_or(false),
                }),
                "menu_field_list" => {
                    let max_items = prop_int(node, "max_items");
                    let values = match (visible, max_items) {
                        (Some(value), Some(limit)) if limit > 0 => vec![view_value(value)],
                        (Some(value), None) => vec![view_value(value)],
                        _ => Vec::new(),
                    };
                    out.push(ProjectedWorkspaceNode::FieldList {
                        id: node.id.clone(),
                        label,
                        max_items: max_items.filter(|limit| *limit > 0),
                        values,
                    });
                }
                _ => {
                    let true_label = prop_text(node, "true_label");
                    let false_label = prop_text(node, "false_label");
                    if !label_ok(&true_label) || !label_ok(&false_label) {
                        return;
                    }
                    out.push(ProjectedWorkspaceNode::Status {
                        id: node.id.clone(),
                        label,
                        true_label,
                        false_label,
                        value: match visible {
                            Some(MenuSubmissionValue::Boolean(flag)) => Some(*flag),
                            _ => None,
                        },
                    });
                }
            }
            project_nodes(&node.children, ctx, out);
        }
        "menu_form" => project_form(node, ctx, out),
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
    if input.company_id != document.company_id || input.company_id != menu.company_id {
        return Err(not_found());
    }
    if input.record_version != menu.version {
        return Err(not_found());
    }
    if !record_disclosed(input) {
        return Err(not_found());
    }
    if !authorized_ok(input) {
        return Err(invalid("Provide bounded supplementary workspace authorized fields."));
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
    if !id_ok(&document.id) || !id_ok(&document.title) {
        return Err(invalid(
            "Provide a schema-safe supplementary workspace document title.",
        ));
    }
    let mut owned = menu.clone();
    owned.materialize_audiences();
    let visible = owned.visible_values(
        approved.fields(),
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
        approved: &approved,
    };
    let mut pages = Vec::new();
    for page in &document.pages {
        if !id_ok(&page.id) || !id_ok(&page.title) {
            continue;
        }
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

pub fn project_published_workspace(
    document: &WorkspaceDocument,
    menu: &MenuDefinition,
    input: &WorkspaceProjectionInput,
    page_id: &str,
) -> Result<PublishedWorkspace, BusinessError> {
    let document = project_workspace_view(document, menu, input)?;
    if !id_ok(page_id) || !document.pages.iter().any(|page| page.id == page_id) {
        return Err(not_found());
    }
    Ok(PublishedWorkspace {
        document,
        menu_version: menu.version,
        page_id: page_id.to_owned(),
    })
}

fn bound_fields(nodes: &[DocumentNode], bound: &mut BTreeSet<String>) -> bool {
    for node in nodes {
        if let Some(field) = &node.field {
            bound.insert(field.clone());
        }
        match node.props.get("field") {
            Some(NodePropValue::Text(field)) => {
                bound.insert(field.clone());
            }
            Some(_) => return false,
            None => {}
        }
        if !bound_fields(&node.children, bound) {
            return false;
        }
    }
    true
}

fn projected_ok(
    projected: &ProjectedSchema,
    menu: &MenuDefinition,
    approved: &ApprovedFields,
) -> Option<Vec<MenuField>> {
    if projected.fields.is_empty() || projected.fields.len() > MAX_FIELDS {
        return None;
    }
    let access: BTreeMap<String, FieldAccess> = menu
        .fields
        .iter()
        .map(|field| {
            (
                field.name.clone(),
                FieldAccess {
                    locked: false,
                    readable: true,
                },
            )
        })
        .collect();
    let trusted = project_schema(menu, approved, &access, true).ok()?;
    let by_name: BTreeMap<&str, &MenuField> = trusted
        .fields
        .iter()
        .map(|field| (field.name.as_str(), field))
        .collect();
    let expected_types: Vec<_> = trusted
        .field_types
        .iter()
        .filter(|descriptor| {
            projected
                .fields
                .iter()
                .any(|field| field.kind == descriptor.kind)
        })
        .cloned()
        .collect();
    if expected_types.is_empty() || expected_types != projected.field_types {
        return None;
    }
    let mut seen = BTreeSet::new();
    let mut fields = Vec::with_capacity(projected.fields.len());
    for field in &projected.fields {
        if !seen.insert(field.name.as_str()) {
            return None;
        }
        let trusted_field = by_name.get(field.name.as_str())?;
        if field != *trusted_field {
            return None;
        }
        fields.push((*trusted_field).clone());
    }
    Some(fields)
}

pub fn project_workspace_preview(
    document: &WorkspaceDocument,
    menu: &MenuDefinition,
    projected: &ProjectedSchema,
    input: &WorkspacePreviewInput,
) -> Result<ProjectedWorkspaceDocument, BusinessError> {
    let meta_invalid: &'static str =
        "Provide permitted projected schema metadata for the supplementary workspace preview.";
    if !bounded(&input.company_id, 180) {
        return Err(preview_invalid(
            "Provide a bounded supplementary workspace preview for the selected Company.",
        ));
    }
    if input.company_id != document.company_id
        || input.company_id != menu.company_id
        || document.menu_id != menu.id
    {
        return Err(not_found());
    }
    if menu.state == MenuDefinitionState::Disabled {
        return Err(preview_disabled());
    }
    if document.state != MenuDefinitionState::Draft {
        return Err(preview_not_draft());
    }
    if input.expected_menu_version != menu.version {
        return Err(menu_version_mismatch());
    }
    if input.expected_document_version != document.version {
        return Err(document_version_mismatch());
    }
    let approved = ApprovedFields::new(input.approved_extension_fields.iter().cloned());
    let ctx_input = WorkspaceProjectionInput {
        company_id: input.company_id.clone(),
        expected_menu_version: input.expected_menu_version,
        expected_document_version: input.expected_document_version,
        approved_extension_fields: input.approved_extension_fields.clone(),
        actor_roles: input.actor_roles.clone(),
        authorized_fields: input.authorized_fields.clone(),
        money_allowed: input.money_allowed,
        actor_id: None,
        read_all_records: false,
        branch_id: None,
        department_id: None,
        record_actor_id: String::new(),
        record_branch_id: None,
        record_department_id: None,
        record_version: menu.version,
        stored_values: BTreeMap::new(),
    };
    if !authorized_ok(&ctx_input) {
        return Err(preview_invalid(
            "Provide bounded supplementary workspace authorized fields.",
        ));
    }
    menu.validate_approved(&approved)?;
    document.validate(menu, &approved)?;
    if !id_ok(&document.id) || !id_ok(&document.title) {
        return Err(preview_invalid(
            "Provide a schema-safe supplementary workspace document title.",
        ));
    }
    let mut owned = menu.clone();
    owned.materialize_audiences();
    let Some(trusted_fields) = projected_ok(projected, menu, &approved) else {
        return Err(preview_invalid(meta_invalid));
    };
    let permitted: BTreeSet<&str> = trusted_fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    let mut bound = BTreeSet::new();
    for page in &document.pages {
        if !bound_fields(&page.children, &mut bound) {
            return Err(preview_field_denied());
        }
    }
    for name in &bound {
        let Some(field) = owned.fields.iter().find(|field| &field.name == name) else {
            return Err(preview_field_denied());
        };
        if !permitted.contains(name.as_str()) || !field_permitted(field, &ctx_input, &approved) {
            return Err(preview_field_denied());
        }
    }
    let rows = synthetic_rows(&trusted_fields, 1).map_err(|_| preview_invalid(meta_invalid))?;
    let Some(row) = rows.first() else {
        return Err(preview_invalid(meta_invalid));
    };
    let visible = owned.visible_values(
        approved.fields(),
        &ctx_input.actor_roles,
        &ctx_input.authorized_fields,
        ctx_input.money_allowed,
        false,
        &row.values,
    )?;
    let ctx = ProjectCtx {
        fields: owned
            .fields
            .iter()
            .map(|field| (field.name.as_str(), field))
            .collect(),
        visible: &visible,
        input: &ctx_input,
        approved: &approved,
    };
    let mut pages = Vec::new();
    for page in &document.pages {
        if !id_ok(&page.id) || !id_ok(&page.title) {
            continue;
        }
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
    if pages.is_empty() {
        return Err(preview_invalid(
            "Provide a supplementary workspace draft with at least one previewable page.",
        ));
    }
    let view = ProjectedWorkspaceDocument {
        id: document.id.clone(),
        title: document.title.clone(),
        version: document.version,
        pages,
    };
    let wire =
        serde_json::to_string(&view).map_err(|_| preview_invalid(meta_invalid))?;
    let parsed = parse_projected_document(&wire).map_err(|_| preview_invalid(meta_invalid))?;
    if parsed != view {
        return Err(preview_invalid(meta_invalid));
    }
    Ok(view)
}

pub fn project_approved_chart(
    menu: &MenuDefinition,
    input: &WorkspaceProjectionInput,
    requested: &[String],
) -> Result<ApprovedChart, BusinessError> {
    if !bounded(&input.company_id, 180) {
        return Err(invalid(
            "Provide a bounded supplementary workspace projection for the selected Company.",
        ));
    }
    if input.company_id != menu.company_id {
        return Err(not_found());
    }
    if input.record_version != menu.version {
        return Err(not_found());
    }
    if !record_disclosed(input) {
        return Err(not_found());
    }
    if !authorized_ok(input) {
        return Err(invalid("Provide bounded supplementary workspace authorized fields."));
    }
    if menu.state != MenuDefinitionState::Published {
        return Err(menu_not_published());
    }
    if input.expected_menu_version != menu.version {
        return Err(menu_version_mismatch());
    }
    if requested.is_empty() || requested.len() > MAX_CHART_SERIES {
        return Err(chart_rejected());
    }
    let approved = ApprovedFields::new(input.approved_extension_fields.iter().cloned());
    let mut owned = menu.clone();
    owned.materialize_audiences();
    let mut seen = BTreeSet::new();
    let mut fields = Vec::with_capacity(requested.len());
    for name in requested {
        if !identifier(name) || !seen.insert(name.as_str()) {
            return Err(chart_rejected());
        }
        let Some(field) = owned.fields.iter().find(|field| &field.name == name) else {
            return Err(chart_rejected());
        };
        if !field_readable(field, input) {
            return Err(chart_rejected());
        }
        if !matches!(field.kind, MenuFieldKind::Number | MenuFieldKind::Money) {
            return Err(chart_rejected());
        }
        fields.push(field);
    }
    menu.validate_approved(&approved)?;
    let visible = owned.visible_values(
        approved.fields(),
        &input.actor_roles,
        &input.authorized_fields,
        input.money_allowed,
        false,
        &input.stored_values,
    )?;
    let mut series = Vec::with_capacity(fields.len());
    for field in fields {
        let Some(MenuSubmissionValue::Number(value) | MenuSubmissionValue::Money(value)) =
            visible.get(&field.name)
        else {
            return Err(chart_rejected());
        };
        series.push(ApprovedChartSeries {
            id: field.name.clone(),
            label: field.label.clone(),
            points: vec![ApprovedChartPoint {
                label: field.label.clone(),
                value: *value,
            }],
        });
    }
    Ok(ApprovedChart { series })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supplementary_menu::domain_supplementary_menu::{MenuField, MenuFieldRule, MenuStorageBinding};
    use crate::workspace::workspace_document::PageDocument;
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
    fn approval_audience_change_suppresses_revoked_role() {
        let mut legacy = menu();
        legacy.fields[0].audience = vec!["managers".to_owned()];
        legacy.fields[0].read_audience = Vec::new();
        let mut input = base_input();
        input.actor_roles = ["staff".to_owned()].into_iter().collect();
        let view = project_workspace_view(&document(), &legacy, &input).unwrap();
        assert!(find(&view, "node-note").is_none());
        assert!(!wire(&view).contains("hello-note"));
        let mut changed = legacy.clone();
        changed.fields[0].audience = vec!["auditors".to_owned()];
        changed.materialize_audiences();
        let view = project_workspace_view(&document(), &changed, &base_input()).unwrap();
        assert!(find(&view, "node-note").is_none());
        let text = wire(&view);
        assert!(!text.contains("hello-note"), "{text}");
        assert!(!text.contains("Restricted"), "{text}");
        let mut input = base_input();
        input.actor_roles = ["auditors".to_owned()].into_iter().collect();
        let view = project_workspace_view(&document(), &changed, &input).unwrap();
        assert!(matches!(
            find(&view, "node-note"),
            Some(ProjectedWorkspaceNode::FieldValue {
                value: Some(ProjectedFieldValue::Text(text)),
                ..
            }) if text == "hello-note"
        ));
        let mut changed = legacy.clone();
        changed.fields[1].audience = vec!["auditors".to_owned()];
        changed.materialize_audiences();
        let error = project_approved_chart(&changed, &base_input(), &["hours".to_owned()])
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_CHART_INVALID");
        assert!(!error.message.contains("987"), "{}", error.message);
        let chart = project_approved_chart(&changed, &input, &["hours".to_owned()]).unwrap();
        assert_eq!(chart.series[0].points[0].value, 987);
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

    fn form_document(children: Vec<DocumentNode>) -> WorkspaceDocument {
        let mut document = document();
        let mut form = node("node-form", "menu_form");
        form.label = Some("Shift form".to_owned());
        form.props
            .insert("label".to_owned(), NodePropValue::Text("Shift form".to_owned()));
        form.children = children;
        let mut section = node("node-form-section", "section");
        section.label = Some("Form section".to_owned());
        section.children = vec![form];
        document.pages[0].children = vec![section];
        document
    }

    fn assert_form_absent(view: &ProjectedWorkspaceDocument) {
        assert!(find(view, "node-form").is_none());
        assert!(find(view, "node-form-hours").is_none());
        assert!(find(view, "node-form-amount").is_none());
        assert!(find(view, "node-form-note").is_none());
        assert!(find(view, "node-form-reviewed").is_none());
        let text = wire(view);
        for denied in [
            "Shift form",
            "Form section",
            "Form hours label",
            "Form amount label",
            "Form note label",
            "Form reviewed label",
            "hello-note",
        ] {
            assert!(!text.contains(denied), "{denied} in {text}");
        }
    }

    #[test]
    fn menu_form_projects_when_every_child_is_permitted() {
        let document = form_document(vec![
            bound("node-form-hours", "menu_field_value", "hours", "Form hours label"),
            bound(
                "node-form-amount",
                "menu_field_value",
                "amount",
                "Form amount label",
            ),
        ]);
        let view = project_workspace_view(&document, &menu(), &base_input()).unwrap();
        assert!(matches!(
            find(&view, "node-form"),
            Some(ProjectedWorkspaceNode::Form { id, label, field_ids })
                if id.as_str() == "node-form"
                    && label.as_deref() == Some("Shift form")
                    && field_ids.len() == 2
                    && field_ids[0] == "node-form-hours"
                    && field_ids[1] == "node-form-amount"
        ));
        assert!(matches!(
            find(&view, "node-form-hours"),
            Some(ProjectedWorkspaceNode::FieldValue {
                value: Some(ProjectedFieldValue::Number(987)),
                ..
            })
        ));
        assert!(matches!(
            find(&view, "node-form-amount"),
            Some(ProjectedWorkspaceNode::FieldValue {
                value: Some(ProjectedFieldValue::Number(500)),
                ..
            })
        ));
        let nodes = &view.pages[0].nodes;
        let position = nodes.iter().position(|item| item.id() == "node-form").unwrap();
        assert_eq!(nodes[position + 1].id(), "node-form-hours");
        assert_eq!(nodes[position + 2].id(), "node-form-amount");
        let text = wire(&view);
        assert!(text.contains("\"kind\":\"form\""), "{text}");
        assert!(!text.contains("\"field\":"), "{text}");
        assert!(!text.contains("\"hours\""), "{text}");
        assert!(!text.contains("\"amount\""), "{text}");
        let parsed = parse_projected_document(&text).unwrap();
        assert_eq!(parsed, view);
    }

    #[test]
    fn menu_form_drops_entirely_when_any_child_is_denied() {
        let make = || {
            form_document(vec![
                bound("node-form-hours", "menu_field_value", "hours", "Form hours label"),
                bound(
                    "node-form-amount",
                    "menu_field_value",
                    "amount",
                    "Form amount label",
                ),
            ])
        };
        let mut input = base_input();
        input.authorized_fields.remove("amount");
        let view = project_workspace_view(&make(), &menu(), &input).unwrap();
        assert_form_absent(&view);
        let text = wire(&view);
        assert!(!text.contains("987"), "{text}");
        assert!(!text.contains("500"), "{text}");
        let mut input = base_input();
        input.money_allowed = false;
        let view = project_workspace_view(&make(), &menu(), &input).unwrap();
        assert_form_absent(&view);
        let document = form_document(vec![
            bound("node-form-note", "menu_field_value", "note", "Form note label"),
            bound("node-form-hours", "menu_field_value", "hours", "Form hours label"),
        ]);
        let mut input = base_input();
        input.actor_roles = ["staff".to_owned()].into_iter().collect();
        let view = project_workspace_view(&document, &menu(), &input).unwrap();
        assert_form_absent(&view);
        assert!(!wire(&view).contains("987"));
    }

    #[test]
    fn menu_form_drops_entirely_for_malformed_children() {
        let denied = [
            "Shift form",
            "Form section",
            "Form hours label",
            "Form reviewed label",
            "hello-note",
            "Nested",
        ];
        let assert_rejected = |document: &WorkspaceDocument| {
            let error = project_workspace_view(document, &menu(), &base_input()).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_DOCUMENT_INVALID");
            for leak in denied {
                assert!(!error.message.contains(leak), "{leak} in {}", error.message);
            }
        };
        assert_rejected(&form_document(Vec::new()));
        assert_rejected(&form_document(vec![
            bound("node-form-hours", "menu_field_value", "hours", "Form hours label"),
            bound(
                "node-form-reviewed",
                "menu_status",
                "reviewed",
                "Form reviewed label",
            ),
        ]));
        let mut child = bound("node-form-hours", "menu_field_value", "hours", "Form hours label");
        let mut nested = node("node-form-text", "text");
        nested.text = Some("Nested".to_owned());
        child.children = vec![nested];
        assert_rejected(&form_document(vec![child]));
    }

    fn chart_wire(chart: &ApprovedChart) -> String {
        serde_json::to_string(chart).unwrap()
    }

    #[test]
    fn approved_chart_projects_permitted_numeric_bindings_only() {
        let chart = project_approved_chart(
            &menu(),
            &base_input(),
            &["hours".to_owned(), "amount".to_owned()],
        )
        .unwrap();
        assert_eq!(chart.series.len(), 2);
        assert_eq!(chart.series[0].id, "hours");
        assert_eq!(chart.series[0].points[0].value, 987);
        assert_eq!(chart.series[1].id, "amount");
        assert_eq!(chart.series[1].points[0].value, 500);
        let text = chart_wire(&chart);
        assert!(text.contains("987"), "{text}");
        assert!(!text.contains("hello-note"), "{text}");
        assert!(!text.contains("shift.hours"), "{text}");
        assert!(!text.contains("shift.amount"), "{text}");
        let value = serde_json::to_value(&chart).unwrap();
        assert_eq!(value["series"][0]["points"][0]["value"], json!(987));
    }

    #[test]
    fn chart_aggregate_over_hidden_field_fails_without_leaking_value() {
        let mut input = base_input();
        input.authorized_fields.remove("amount");
        let error = project_approved_chart(
            &menu(),
            &input,
            &["hours".to_owned(), "amount".to_owned()],
        )
        .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_CHART_INVALID");
        assert!(!error.message.contains("500"), "{}", error.message);
        let mut input = base_input();
        input.money_allowed = false;
        let error =
            project_approved_chart(&menu(), &input, &["amount".to_owned()]).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_CHART_INVALID");
        let mut staff_menu = menu();
        staff_menu.fields[1].read_audience = vec!["managers".to_owned()];
        let mut input = base_input();
        input.actor_roles = ["staff".to_owned()].into_iter().collect();
        let error =
            project_approved_chart(&staff_menu, &input, &["hours".to_owned()]).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_CHART_INVALID");
        assert!(!error.message.contains("987"), "{}", error.message);
    }

    #[test]
    fn chart_rejects_non_numeric_unknown_unapproved_and_duplicate_fields() {
        let error =
            project_approved_chart(&menu(), &base_input(), &["note".to_owned()]).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_CHART_INVALID");
        let error =
            project_approved_chart(&menu(), &base_input(), &["salary".to_owned()]).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_CHART_INVALID");
        let error = project_approved_chart(
            &menu(),
            &base_input(),
            &["core.salary".to_owned()],
        )
        .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_CHART_INVALID");
        let error = project_approved_chart(
            &menu(),
            &base_input(),
            &["hours".to_owned(), "hours".to_owned()],
        )
        .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_CHART_INVALID");
        let mut bad_menu = menu();
        bad_menu.fields[1].extension_field = "shift.other".to_owned();
        let error =
            project_approved_chart(&bad_menu, &base_input(), &["hours".to_owned()]).unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        let mut input = base_input();
        input.company_id = "other-company".to_owned();
        let error =
            project_approved_chart(&menu(), &input, &["hours".to_owned()]).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PROJECTION_NOT_FOUND");
    }

    #[test]
    fn chart_hidden_field_label_and_kind_are_suppressed() {
        let mut secret_menu = menu();
        secret_menu.fields[2].label = "SecretAmountLabel".to_owned();
        let mut input = base_input();
        input.authorized_fields.remove("amount");
        let error = project_approved_chart(
            &secret_menu,
            &input,
            &["hours".to_owned(), "amount".to_owned()],
        )
        .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_CHART_INVALID");
        assert!(!error.message.contains("SecretAmountLabel"), "{}", error.message);
        assert!(!error.message.contains("500"), "{}", error.message);
        let mut input = base_input();
        input.authorized_fields.remove("note");
        let error =
            project_approved_chart(&menu(), &input, &["note".to_owned()]).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_CHART_INVALID");
        assert!(!error.message.contains("hello-note"), "{}", error.message);
    }

    #[test]
    fn chart_failures_are_indistinguishable_and_leak_no_metadata() {
        let mut secret_menu = menu();
        secret_menu.fields[2].label = "SecretAmountLabel".to_owned();
        let mut hidden = base_input();
        hidden.authorized_fields.remove("amount");
        let hidden_mixed = project_approved_chart(
            &secret_menu,
            &hidden,
            &["hours".to_owned(), "amount".to_owned()],
        )
        .unwrap_err();
        let hidden_first = project_approved_chart(
            &secret_menu,
            &hidden,
            &["amount".to_owned(), "hours".to_owned()],
        )
        .unwrap_err();
        let unknown =
            project_approved_chart(&secret_menu, &hidden, &["salary".to_owned()]).unwrap_err();
        let non_numeric =
            project_approved_chart(&secret_menu, &hidden, &["note".to_owned()]).unwrap_err();
        let mut missing = base_input();
        missing.stored_values.remove("hours");
        let missing_value =
            project_approved_chart(&secret_menu, &missing, &["hours".to_owned()]).unwrap_err();
        for error in [&hidden_first, &unknown, &non_numeric, &missing_value] {
            assert_eq!(error.code, hidden_mixed.code);
            assert_eq!(error.message, hidden_mixed.message);
        }
        for leaked in ["amount", "SecretAmountLabel", "500", "987", "hello-note"] {
            assert!(
                !hidden_mixed.message.contains(leaked),
                "{leaked} in {}",
                hidden_mixed.message
            );
        }
    }

    #[test]
    fn chart_rejects_unpublished_menu_without_leaking_label_or_value() {
        let mut draft_menu = menu();
        draft_menu.state = MenuDefinitionState::Draft;
        let error =
            project_approved_chart(&draft_menu, &base_input(), &["hours".to_owned()])
                .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PROJECTION_MENU_NOT_PUBLISHED");
        assert!(!error.message.contains("Hours"), "{}", error.message);
        assert!(!error.message.contains("987"), "{}", error.message);
    }

    #[test]
    fn chart_rejects_null_missing_and_overflowing_numeric_values() {
        for stored in [
            serde_json::Value::Null,
            serde_json::Value::from(u64::MAX),
            json!(1.5),
        ] {
            let mut input = base_input();
            input.stored_values.insert("hours".to_owned(), stored);
            let error =
                project_approved_chart(&menu(), &input, &["hours".to_owned()])
                    .unwrap_err();
            assert_eq!(error.code, "WORKSPACE_CHART_INVALID");
        }
        let mut input = base_input();
        input.stored_values.remove("hours");
        let error =
            project_approved_chart(&menu(), &input, &["hours".to_owned()]).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_CHART_INVALID");
        let mut input = base_input();
        input
            .stored_values
            .insert("hours".to_owned(), json!(i64::MAX));
        let chart = project_approved_chart(&menu(), &input, &["hours".to_owned()]).unwrap();
        assert_eq!(chart.series[0].points[0].value, i64::MAX);
        let mut input = base_input();
        input
            .stored_values
            .insert("hours".to_owned(), json!(i64::MIN));
        let chart = project_approved_chart(&menu(), &input, &["hours".to_owned()]).unwrap();
        assert_eq!(chart.series[0].points[0].value, i64::MIN);
    }

    #[test]
    fn chart_row_limit_is_eight_series() {
        let mut wide_menu = menu();
        wide_menu.fields = (0..9)
            .map(|index| {
                menu_field(
                    &format!("f{index}"),
                    &format!("F{index}"),
                    MenuFieldKind::Number,
                    &format!("shift.f{index}"),
                    &[],
                )
            })
            .collect();
        let mut input = base_input();
        input.approved_extension_fields = (0..9)
            .map(|index| format!("shift.f{index}"))
            .collect();
        input.authorized_fields = (0..9).map(|index| format!("f{index}")).collect();
        input.stored_values = (0..9)
            .map(|index| (format!("f{index}"), json!(7)))
            .collect();
        let requested: Vec<String> = (0..9).map(|index| format!("f{index}")).collect();
        let error = project_approved_chart(&wide_menu, &input, &requested).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_CHART_INVALID");
        let chart =
            project_approved_chart(&wide_menu, &input, &requested[..8]).unwrap();
        assert_eq!(chart.series.len(), 8);
        assert!(chart
            .series
            .iter()
            .all(|series| series.points.len() == 1 && series.points[0].value == 7));
    }

    #[test]
    fn published_workspace_returns_canonical_projection_with_menu_version_and_page() {
        let published =
            project_published_workspace(&document(), &menu(), &base_input(), "page-main").unwrap();
        let canonical = project_workspace_view(&document(), &menu(), &base_input()).unwrap();
        assert_eq!(published.document, canonical);
        assert_eq!(published.menu_version, 1);
        assert_eq!(published.page_id, "page-main");
    }

    #[test]
    fn published_workspace_rejects_missing_or_malformed_page() {
        for page_id in ["page-absent", "", " page-main", "page-main "] {
            assert_eq!(
                project_published_workspace(&document(), &menu(), &base_input(), page_id)
                    .unwrap_err()
                    .code,
                "WORKSPACE_PROJECTION_NOT_FOUND",
                "{page_id:?}"
            );
        }
    }

    #[test]
    fn published_workspace_rejects_page_filtered_out_by_live_grants() {
        let mut restricted = document();
        let mut section = node("node-restricted-section", "section");
        section.label = Some("Restricted".to_owned());
        section.children = vec![bound(
            "node-restricted-note",
            "menu_field_value",
            "note",
            "Restricted note heading",
        )];
        restricted.pages.push(PageDocument {
            id: "page-restricted".to_owned(),
            title: "Restricted".to_owned(),
            route: "ext/shift-restricted".to_owned(),
            children: vec![section],
        });
        let granted =
            project_published_workspace(&restricted, &menu(), &base_input(), "page-restricted")
                .unwrap();
        assert_eq!(granted.page_id, "page-restricted");
        assert_eq!(granted.menu_version, 1);
        let mut input = base_input();
        input.actor_roles = ["staff".to_owned()].into_iter().collect();
        assert_eq!(
            project_published_workspace(&restricted, &menu(), &input, "page-restricted")
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_NOT_FOUND"
        );
        let main = project_published_workspace(&restricted, &menu(), &input, "page-main").unwrap();
        assert_eq!(main.page_id, "page-main");
    }

    #[test]
    fn chart_denied_record_fails_closed_without_leaking_value_or_state() {
        let mut denied = base_input();
        denied.actor_id = Some("other-1".to_owned());
        let error =
            project_approved_chart(&menu(), &denied, &["hours".to_owned()]).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PROJECTION_NOT_FOUND");
        assert!(!error.message.contains("987"), "{}", error.message);
        assert!(!error.message.contains("500"), "{}", error.message);
        assert!(!error.message.contains("Hours"), "{}", error.message);
        let mut draft_menu = menu();
        draft_menu.state = MenuDefinitionState::Draft;
        assert_eq!(
            project_approved_chart(&draft_menu, &denied, &["hours".to_owned()])
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_NOT_FOUND"
        );
        let mut stale = base_input();
        stale.record_version = 2;
        assert_eq!(
            project_approved_chart(&menu(), &stale, &["hours".to_owned()])
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_NOT_FOUND"
        );
        let mut placed = denied.clone();
        placed.branch_id = Some("branch-a".to_owned());
        placed.department_id = Some("dept-a".to_owned());
        placed.record_branch_id = Some("branch-a".to_owned());
        placed.record_department_id = Some("dept-a".to_owned());
        let chart = project_approved_chart(&menu(), &placed, &["hours".to_owned()]).unwrap();
        assert_eq!(chart.series[0].points[0].value, 987);
        let mut read_all = denied;
        read_all.read_all_records = true;
        let chart = project_approved_chart(&menu(), &read_all, &["hours".to_owned()]).unwrap();
        assert_eq!(chart.series[0].points[0].value, 987);
    }

    #[test]
    fn chart_denied_record_aggregate_is_independent_of_stored_values() {
        let mut denied = base_input();
        denied.actor_id = Some("other-1".to_owned());
        let mut altered = denied.clone();
        altered
            .stored_values
            .insert("hours".to_owned(), json!(1));
        altered
            .stored_values
            .insert("amount".to_owned(), json!(2));
        let requested = ["hours".to_owned(), "amount".to_owned()];
        let first = project_approved_chart(&menu(), &denied, &requested).unwrap_err();
        let second = project_approved_chart(&menu(), &altered, &requested).unwrap_err();
        assert_eq!(first.code, second.code);
        assert_eq!(first.message, second.message);
        assert!(!first.message.contains("987"), "{}", first.message);
        assert!(!second.message.contains('1'), "{}", second.message);
        let mut input = base_input();
        input
            .stored_values
            .insert("amount".to_owned(), json!(999999));
        let chart = project_approved_chart(&menu(), &input, &["hours".to_owned()]).unwrap();
        assert_eq!(chart.series[0].points[0].value, 987);
    }

    #[test]
    fn chart_rejects_menu_version_pin_mismatch_without_leaking_row() {
        let mut stale = base_input();
        stale.expected_menu_version = 9;
        let error =
            project_approved_chart(&menu(), &stale, &["hours".to_owned()]).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PROJECTION_MENU_VERSION_MISMATCH");
        assert!(!error.message.contains("987"), "{}", error.message);
        let mut denied = stale;
        denied.actor_id = Some("other-1".to_owned());
        assert_eq!(
            project_approved_chart(&menu(), &denied, &["hours".to_owned()])
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_NOT_FOUND"
        );
        let chart =
            project_approved_chart(&menu(), &base_input(), &["hours".to_owned()]).unwrap();
        assert_eq!(chart.series[0].points[0].value, 987);
    }

    #[test]
    fn field_list_zero_or_negative_limit_emits_no_values() {
        for limit in [0, -1] {
            let mut limited = document();
            limited.pages[0].children[1].children[1]
                .props
                .insert("max_items".to_owned(), NodePropValue::Number(limit));
            let error = project_workspace_view(&limited, &menu(), &base_input()).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_DOCUMENT_INVALID", "{limit}");
            assert!(!error.message.contains("hello-note"), "{limit} {}", error.message);
            assert!(!error.message.contains("Restricted"), "{limit} {}", error.message);
        }
        for limit in [1, 2] {
            let mut limited = document();
            limited.pages[0].children[1].children[1]
                .props
                .insert("max_items".to_owned(), NodePropValue::Number(limit));
            let view = project_workspace_view(&limited, &menu(), &base_input()).unwrap();
            assert!(
                matches!(
                    find(&view, "node-notes"),
                    Some(ProjectedWorkspaceNode::FieldList {
                        max_items: Some(found),
                        values,
                        ..
                    }) if *found == limit && values.len() == 1
                ),
                "{limit}"
            );
        }
    }

    #[test]
    fn denied_field_list_inside_wrappers_is_fully_masked() {
        let mut masked = document();
        let mut wrapper = node("node-wrap", "text");
        wrapper.children = vec![bound(
            "node-notes-wrapped",
            "menu_field_list",
            "note",
            "Restricted notes",
        )];
        masked.pages[0].children[1].children = vec![wrapper];
        let mut input = base_input();
        input.actor_roles = ["staff".to_owned()].into_iter().collect();
        let view = project_workspace_view(&masked, &menu(), &input).unwrap();
        assert!(find(&view, "node-manager").is_none());
        assert!(find(&view, "node-wrap").is_none());
        assert!(find(&view, "node-notes-wrapped").is_none());
        let text = wire(&view);
        assert!(!text.contains("Manager notes"), "{text}");
        assert!(!text.contains("Restricted"), "{text}");
        assert!(!text.contains("hello-note"), "{text}");
    }

    #[test]
    fn unbounded_authorized_fields_do_not_mask_denied_record() {
        let unbounded: BTreeSet<String> = (0..101).map(|index| format!("f{index}")).collect();
        let mut denied = base_input();
        denied.actor_id = Some("other-1".to_owned());
        denied.authorized_fields = unbounded.clone();
        assert_eq!(
            project_workspace_view(&document(), &menu(), &denied)
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_NOT_FOUND"
        );
        assert_eq!(
            project_approved_chart(&menu(), &denied, &["hours".to_owned()])
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_NOT_FOUND"
        );
        let mut disclosed = base_input();
        disclosed.authorized_fields = unbounded;
        assert_eq!(
            project_workspace_view(&document(), &menu(), &disclosed)
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_INVALID"
        );
        assert_eq!(
            project_approved_chart(&menu(), &disclosed, &["hours".to_owned()])
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_INVALID"
        );
    }

    fn restricted_page() -> PageDocument {
        let mut section = node("node-restricted-section", "section");
        section.label = Some("Restricted".to_owned());
        section.children = vec![bound(
            "node-restricted-note",
            "menu_field_value",
            "note",
            "Restricted note heading",
        )];
        PageDocument {
            id: "page-restricted".to_owned(),
            title: "Restricted".to_owned(),
            route: "ext/shift-restricted".to_owned(),
            children: vec![section],
        }
    }

    fn navigable_document() -> WorkspaceDocument {
        let mut document = document();
        document.pages.push(restricted_page());
        document
    }

    #[test]
    fn revoked_role_suppresses_denied_page_title_and_route() {
        let granted =
            project_workspace_view(&navigable_document(), &menu(), &base_input()).unwrap();
        assert_eq!(granted.pages.len(), 2);
        assert_eq!(granted.pages[1].id, "page-restricted");
        let granted_wire = wire(&granted);
        assert!(granted_wire.contains("ext/shift-restricted"), "{granted_wire}");
        let mut input = base_input();
        input.actor_roles = ["staff".to_owned()].into_iter().collect();
        let view = project_workspace_view(&navigable_document(), &menu(), &input).unwrap();
        assert_eq!(view.pages.len(), 1);
        assert_eq!(view.pages[0].id, "page-main");
        let text = wire(&view);
        for denied in ["page-restricted", "ext/shift-restricted", "Restricted"] {
            assert!(!text.contains(denied), "{denied} in {text}");
        }
        assert!(text.contains("ext/shift-record"), "{text}");
        assert_eq!(parse_projected_document(&text).unwrap(), view);
    }

    #[test]
    fn lost_default_page_falls_to_next_authorized_and_stale_default_is_rejected() {
        let mut document = navigable_document();
        document.pages.reverse();
        let granted = project_workspace_view(&document, &menu(), &base_input()).unwrap();
        assert_eq!(granted.pages[0].id, "page-restricted");
        let mut input = base_input();
        input.actor_roles = ["staff".to_owned()].into_iter().collect();
        let view = project_workspace_view(&document, &menu(), &input).unwrap();
        assert_eq!(view.pages.len(), 1);
        assert_eq!(view.pages[0].id, "page-main");
        let text = wire(&view);
        for denied in ["page-restricted", "ext/shift-restricted", "Restricted"] {
            assert!(!text.contains(denied), "{denied} in {text}");
        }
        let error =
            project_published_workspace(&document, &menu(), &input, "page-restricted")
                .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PROJECTION_NOT_FOUND");
        assert!(!error.message.contains("Restricted"), "{}", error.message);
        assert!(!error.message.contains("ext/shift-restricted"), "{}", error.message);
        let published =
            project_published_workspace(&document, &menu(), &input, "page-main").unwrap();
        assert_eq!(published.page_id, "page-main");
        assert_eq!(published.document.pages.len(), 1);
        assert_eq!(published.document.pages[0].id, "page-main");
    }

    #[test]
    fn losing_every_page_leaves_empty_navigation() {
        let mut document = document();
        document.pages[0].children = vec![bound(
            "node-only-note",
            "menu_field_value",
            "note",
            "Restricted note heading",
        )];
        let mut input = base_input();
        input.actor_roles = ["staff".to_owned()].into_iter().collect();
        let view = project_workspace_view(&document, &menu(), &input).unwrap();
        assert!(view.pages.is_empty());
        let text = wire(&view);
        for denied in ["page-main", "ext/shift-record", "Restricted"] {
            assert!(!text.contains(denied), "{denied} in {text}");
        }
        let error = project_published_workspace(&document, &menu(), &input, "page-main")
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PROJECTION_NOT_FOUND");
        assert!(!error.message.contains("ext/shift-record"), "{}", error.message);
    }

    #[test]
    fn denied_field_nested_under_link_and_field_parents_is_removed() {
        let mut document = document();
        let link = &mut document.pages[0].children[0].children[4];
        link.children = vec![bound(
            "node-link-note",
            "menu_field_value",
            "note",
            "Restricted note heading",
        )];
        let hours = &mut document.pages[0].children[0].children[1];
        hours.children = vec![bound(
            "node-hours-note",
            "menu_field_value",
            "note",
            "Restricted note heading",
        )];
        let mut input = base_input();
        input.actor_roles = ["staff".to_owned()].into_iter().collect();
        let view = project_workspace_view(&document, &menu(), &input).unwrap();
        assert!(matches!(
            find(&view, "node-open"),
            Some(ProjectedWorkspaceNode::Link { url, .. }) if url == "/menus/shift"
        ));
        assert!(matches!(
            find(&view, "node-hours"),
            Some(ProjectedWorkspaceNode::FieldValue {
                value: Some(ProjectedFieldValue::Number(987)),
                ..
            })
        ));
        assert!(find(&view, "node-link-note").is_none());
        assert!(find(&view, "node-hours-note").is_none());
        let text = wire(&view);
        for denied in ["node-link-note", "node-hours-note", "hello-note", "Restricted"] {
            assert!(!text.contains(denied), "{denied} in {text}");
        }
        assert_eq!(parse_projected_document(&text).unwrap(), view);
    }

    #[test]
    fn permitted_field_under_denied_parent_is_not_projected() {
        let mut wrapper = node("node-note-wrap", "text");
        wrapper.children = vec![bound(
            "node-note-amount",
            "menu_field_value",
            "amount",
            "Nested amount label",
        )];
        let mut note = bound("node-note", "menu_field_value", "note", "Restricted note heading");
        note.children = vec![
            bound("node-note-hours", "menu_field_value", "hours", "Nested hours label"),
            wrapper,
        ];
        let mut section = node("node-note-section", "section");
        section.label = Some("Manager notes".to_owned());
        section.children = vec![note];
        let mut document = document();
        document.pages[0].children = vec![section];
        let mut input = base_input();
        input.actor_roles = ["staff".to_owned()].into_iter().collect();
        let view = project_workspace_view(&document, &menu(), &input).unwrap();
        assert!(view.pages.is_empty());
        for id in ["node-note-section", "node-note", "node-note-hours", "node-note-amount"] {
            assert!(find(&view, id).is_none(), "{id}");
        }
        let text = wire(&view);
        for denied in ["987", "500", "hello-note", "Nested hours label", "Nested amount label"] {
            assert!(!text.contains(denied), "{denied} in {text}");
        }
        let granted = project_workspace_view(&document, &menu(), &base_input()).unwrap();
        assert!(find(&granted, "node-note").is_some());
        assert!(matches!(
            find(&granted, "node-note-hours"),
            Some(ProjectedWorkspaceNode::FieldValue {
                value: Some(ProjectedFieldValue::Number(987)),
                ..
            })
        ));
        assert!(matches!(
            find(&granted, "node-note-amount"),
            Some(ProjectedWorkspaceNode::FieldValue {
                value: Some(ProjectedFieldValue::Number(500)),
                ..
            })
        ));
    }

    #[test]
    fn denied_form_inside_text_wrapper_is_removed() {
        let mut form = node("node-form", "menu_form");
        form.label = Some("Shift form".to_owned());
        form.props
            .insert("label".to_owned(), NodePropValue::Text("Shift form".to_owned()));
        form.children = vec![
            bound("node-form-hours", "menu_field_value", "hours", "Form hours label"),
            bound("node-form-note", "menu_field_value", "note", "Form note label"),
        ];
        let mut wrapper = node("node-wrap", "text");
        wrapper.children = vec![form];
        let mut section = node("node-form-section", "section");
        section.label = Some("Form section".to_owned());
        section.children = vec![wrapper];
        let mut document = document();
        document.pages[0].children = vec![section];
        let mut input = base_input();
        input.actor_roles = ["staff".to_owned()].into_iter().collect();
        let view = project_workspace_view(&document, &menu(), &input).unwrap();
        assert!(view.pages.is_empty());
        assert_form_absent(&view);
        assert!(find(&view, "node-wrap").is_none());
        let text = wire(&view);
        assert!(!text.contains("987"), "{text}");
    }

    #[test]
    fn deeply_nested_denied_wrappers_are_suppressed() {
        let mut notes = bound(
            "node-deep-notes",
            "menu_field_list",
            "note",
            "Restricted notes",
        );
        notes
            .props
            .insert("max_items".to_owned(), NodePropValue::Number(2));
        let mut wrapper = node("node-deep-wrap", "text");
        wrapper.children = vec![notes];
        let mut inner = node("node-deep-inner", "section");
        inner.label = Some("Inner restricted".to_owned());
        inner.children = vec![wrapper];
        let mut outer = node("node-deep-outer", "section");
        outer.label = Some("Outer restricted".to_owned());
        outer.children = vec![inner];
        let mut document = document();
        document.pages[0].children = vec![outer];
        let mut input = base_input();
        input.actor_roles = ["staff".to_owned()].into_iter().collect();
        let view = project_workspace_view(&document, &menu(), &input).unwrap();
        assert!(view.pages.is_empty());
        for id in [
            "node-deep-outer",
            "node-deep-inner",
            "node-deep-wrap",
            "node-deep-notes",
        ] {
            assert!(find(&view, id).is_none(), "{id}");
        }
        let text = wire(&view);
        for denied in ["Outer restricted", "Inner restricted", "Restricted", "hello-note"] {
            assert!(!text.contains(denied), "{denied} in {text}");
        }
    }

    #[test]
    fn overlong_titles_never_reach_the_wire() {
        let mut doc = document();
        doc.title = "x".repeat(181);
        let error = project_workspace_view(&doc, &menu(), &base_input()).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PROJECTION_INVALID");
        assert!(!error.message.contains("xxx"), "{}", error.message);
        let mut doc = document();
        doc.pages[0].title = "y".repeat(181);
        let view = project_workspace_view(&doc, &menu(), &base_input()).unwrap();
        assert!(view.pages.is_empty());
        let text = wire(&view);
        assert!(!text.contains("ext/shift-record"), "{text}");
        assert!(!text.contains("yyy"), "{text}");
    }

    #[test]
    fn unsafe_ids_and_link_labels_are_suppressed() {
        let mut doc = document();
        doc.pages[0].children[0].id = " node-details ".to_owned();
        let view = project_workspace_view(&doc, &menu(), &base_input()).unwrap();
        assert!(find(&view, "node-hours").is_some());
        let text = wire(&view);
        assert!(!text.contains("node-details"), "{text}");
        assert_eq!(parse_projected_document(&text).unwrap(), view);
        let mut doc = document();
        let link = &mut doc.pages[0].children[0].children[4];
        link.props.insert(
            "label".to_owned(),
            NodePropValue::Text(" Open record ".to_owned()),
        );
        let view = project_workspace_view(&doc, &menu(), &base_input()).unwrap();
        assert!(find(&view, "node-open").is_none());
        let text = wire(&view);
        assert!(!text.contains("/menus/shift"), "{text}");
        assert_eq!(parse_projected_document(&text).unwrap(), view);
    }

    #[test]
    fn denied_field_bound_only_via_props_is_omitted_from_node_and_form() {
        let mut document = document();
        document.pages[0].children[1].children[0].field = None;
        let granted = project_workspace_view(&document, &menu(), &base_input()).unwrap();
        assert!(matches!(
            find(&granted, "node-note"),
            Some(ProjectedWorkspaceNode::FieldValue {
                value: Some(ProjectedFieldValue::Text(text)),
                ..
            }) if text == "hello-note"
        ));
        let mut input = base_input();
        input.actor_roles = ["staff".to_owned()].into_iter().collect();
        let view = project_workspace_view(&document, &menu(), &input).unwrap();
        assert!(find(&view, "node-note").is_none());
        assert!(find(&view, "node-manager").is_none());
        let text = wire(&view);
        for denied in ["hello-note", "Restricted", "Manager notes"] {
            assert!(!text.contains(denied), "{denied} in {text}");
        }
        let mut hours = bound("node-form-hours", "menu_field_value", "hours", "Form hours label");
        hours.field = None;
        let mut note = bound("node-form-note", "menu_field_value", "note", "Form note label");
        note.field = None;
        let grouped = form_document(vec![hours, note]);
        let granted = project_workspace_view(&grouped, &menu(), &base_input()).unwrap();
        assert!(matches!(
            find(&granted, "node-form-hours"),
            Some(ProjectedWorkspaceNode::FieldValue {
                value: Some(ProjectedFieldValue::Number(987)),
                ..
            })
        ));
        let view = project_workspace_view(&grouped, &menu(), &input).unwrap();
        assert_form_absent(&view);
        assert!(!wire(&view).contains("987"));
    }

    #[test]
    fn conflicting_field_alias_locations_fail_closed_without_leaking() {
        for (field, prop) in [("hours", "note"), ("note", "hours")] {
            let mut document = document();
            let node = &mut document.pages[0].children[0].children[1];
            node.field = Some(field.to_owned());
            node.props
                .insert("field".to_owned(), NodePropValue::Text(prop.to_owned()));
            let error = project_workspace_view(&document, &menu(), &base_input()).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_DOCUMENT_INVALID", "{field}/{prop}");
            assert!(!error.message.contains("987"), "{}", error.message);
            assert!(!error.message.contains("hello-note"), "{}", error.message);
        }
    }

    #[test]
    fn chart_rejects_extension_and_label_aliases_indistinguishably() {
        let unknown = project_approved_chart(&menu(), &base_input(), &["salary".to_owned()])
            .unwrap_err();
        for requested in [
            vec!["shift.hours".to_owned()],
            vec!["Hours".to_owned()],
            vec!["hours".to_owned(), "shift.amount".to_owned()],
        ] {
            let error = project_approved_chart(&menu(), &base_input(), &requested).unwrap_err();
            assert_eq!(error.code, unknown.code);
            assert_eq!(error.message, unknown.message);
            assert!(!error.message.contains("987"), "{}", error.message);
        }
    }

    #[test]
    fn approved_mask_gates_field_permission_before_nested_or_chart_output() {
        let hours = menu()
            .fields
            .into_iter()
            .find(|field| field.name == "hours")
            .unwrap();
        let approved = ApprovedFields::new(["shift.hours".to_owned()]);
        assert!(field_permitted(&hours, &base_input(), &approved));
        let revoked = ApprovedFields::new(["shift.amount".to_owned()]);
        assert!(!field_permitted(&hours, &base_input(), &revoked));
        let mut narrower = base_input();
        narrower.authorized_fields.remove("hours");
        assert!(!field_permitted(&hours, &narrower, &approved));
    }

    #[test]
    fn chart_mask_failures_precede_unapproved_menu_state_without_leaking() {
        let mut bad_menu = menu();
        bad_menu.fields[1].extension_field = "shift.other".to_owned();
        bad_menu.fields[2].label = "SecretAmountLabel".to_owned();
        let unknown =
            project_approved_chart(&bad_menu, &base_input(), &["salary".to_owned()])
                .unwrap_err();
        assert_eq!(unknown.code, "WORKSPACE_CHART_INVALID");
        let mut hidden = base_input();
        hidden.authorized_fields.remove("amount");
        let error =
            project_approved_chart(&bad_menu, &hidden, &["amount".to_owned()]).unwrap_err();
        assert_eq!(error.code, unknown.code);
        assert_eq!(error.message, unknown.message);
        for leaked in ["500", "987", "SecretAmountLabel", "shift.other"] {
            assert!(!error.message.contains(leaked), "{leaked} in {}", error.message);
            assert!(!unknown.message.contains(leaked), "{leaked} in {}", unknown.message);
        }
        let unapproved = project_approved_chart(&bad_menu, &base_input(), &["amount".to_owned()])
            .unwrap_err();
        assert_eq!(unapproved.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
    }

    #[test]
    fn field_nodes_with_unsafe_labels_are_dropped_before_derivation() {
        let mut owned = menu();
        owned.materialize_audiences();
        let approved = ApprovedFields::new(approved());
        let input = base_input();
        let visible = owned
            .visible_values(
                approved.fields(),
                &input.actor_roles,
                &input.authorized_fields,
                input.money_allowed,
                false,
                &input.stored_values,
            )
            .unwrap();
        let ctx = ProjectCtx {
            fields: owned
                .fields
                .iter()
                .map(|field| (field.name.as_str(), field))
                .collect(),
            visible: &visible,
            input: &input,
            approved: &approved,
        };
        let unsafe_hours = bound(
            "node-unsafe-hours",
            "menu_field_value",
            "hours",
            &"x".repeat(501),
        );
        let amount = bound("node-amount", "menu_field_value", "amount", "Amount");
        let mut unsafe_status = bound("node-unsafe-status", "menu_status", "reviewed", "Reviewed");
        unsafe_status.props.insert(
            "true_label".to_owned(),
            NodePropValue::Text("y".repeat(501)),
        );
        let mut safe_status = bound("node-safe-status", "menu_status", "reviewed", "Reviewed");
        safe_status
            .props
            .insert("true_label".to_owned(), NodePropValue::Text("Done".to_owned()));
        let nodes = vec![unsafe_hours, amount, unsafe_status, safe_status];
        let mut out = Vec::new();
        project_nodes(&nodes, &ctx, &mut out);
        assert_eq!(out.len(), 2, "{out:?}");
        assert!(matches!(
            &out[0],
            ProjectedWorkspaceNode::FieldValue {
                label,
                value: Some(ProjectedFieldValue::Number(500)),
                ..
            } if label.as_deref() == Some("Amount")
        ));
        assert!(matches!(
            &out[1],
            ProjectedWorkspaceNode::Status { value: Some(true), .. }
        ));
        let text = serde_json::to_string(&out).unwrap();
        assert!(!text.contains("987"), "{text}");
        assert!(!text.contains("xxxxx"), "{text}");
        assert!(!text.contains("yyyyy"), "{text}");
    }

    fn draft_document() -> WorkspaceDocument {
        let mut document = document();
        document.state = MenuDefinitionState::Draft;
        document
    }

    fn projected() -> ProjectedSchema {
        let fields: Vec<MenuField> = menu()
            .fields
            .iter()
            .map(|field| MenuField {
                label: field.name.clone(),
                default: None,
                audience: Vec::new(),
                read_audience: Vec::new(),
                export_audience: Vec::new(),
                ..field.clone()
            })
            .collect();
        let field_types = crate::supplementary_menu::schema_projection::field_types()
            .into_iter()
            .filter(|descriptor| fields.iter().any(|field| field.kind == descriptor.kind))
            .collect();
        ProjectedSchema { fields, field_types }
    }

    fn preview_input() -> WorkspacePreviewInput {
        WorkspacePreviewInput {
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
        }
    }

    #[test]
    fn draft_preview_serves_synthetic_values_only() {
        let view = project_workspace_preview(
            &draft_document(),
            &menu(),
            &projected(),
            &preview_input(),
        )
        .unwrap();
        assert_eq!(view.pages.len(), 1);
        assert!(matches!(
            find(&view, "node-hours"),
            Some(ProjectedWorkspaceNode::FieldValue {
                value: Some(ProjectedFieldValue::Number(10)),
                ..
            })
        ));
        assert!(matches!(
            find(&view, "node-amount"),
            Some(ProjectedWorkspaceNode::FieldValue {
                value: Some(ProjectedFieldValue::Number(1250)),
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
            }) if text == "synthetic note 1"
        ));
        let text = wire(&view);
        assert!(text.contains("synthetic note 1"), "{text}");
        for denied in ["hello-note", "987", ":500"] {
            assert!(!text.contains(denied), "{denied} in {text}");
        }
        assert_eq!(parse_projected_document(&text).unwrap(), view);
        assert_eq!(
            project_workspace_view(&draft_document(), &menu(), &base_input())
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_DOCUMENT_NOT_PUBLISHED"
        );
    }

    #[test]
    fn draft_preview_accepts_draft_menu() {
        let mut draft_menu = menu();
        draft_menu.state = MenuDefinitionState::Draft;
        assert!(project_workspace_preview(
            &draft_document(),
            &draft_menu,
            &projected(),
            &preview_input()
        )
        .is_ok());
    }

    #[test]
    fn preview_rejects_published_document_and_disabled_menu() {
        assert_eq!(
            project_workspace_preview(&document(), &menu(), &projected(), &preview_input())
                .unwrap_err()
                .code,
            "WORKSPACE_PREVIEW_DOCUMENT_NOT_DRAFT"
        );
        let mut disabled = menu();
        disabled.state = MenuDefinitionState::Disabled;
        assert_eq!(
            project_workspace_preview(
                &draft_document(),
                &disabled,
                &projected(),
                &preview_input()
            )
            .unwrap_err()
            .code,
            "WORKSPACE_PREVIEW_MENU_DISABLED"
        );
    }

    #[test]
    fn preview_rejects_tenant_and_version_mismatch() {
        let mut input = preview_input();
        input.company_id = "other-company".to_owned();
        assert_eq!(
            project_workspace_preview(&draft_document(), &menu(), &projected(), &input)
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_NOT_FOUND"
        );
        let mut foreign = draft_document();
        foreign.menu_id = "menu-other".to_owned();
        assert_eq!(
            project_workspace_preview(&foreign, &menu(), &projected(), &preview_input())
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_NOT_FOUND"
        );
        let mut input = preview_input();
        input.expected_menu_version = 2;
        assert_eq!(
            project_workspace_preview(&draft_document(), &menu(), &projected(), &input)
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_MENU_VERSION_MISMATCH"
        );
        let mut input = preview_input();
        input.expected_document_version = 9;
        assert_eq!(
            project_workspace_preview(&draft_document(), &menu(), &projected(), &input)
                .unwrap_err()
                .code,
            "WORKSPACE_PROJECTION_DOCUMENT_VERSION_MISMATCH"
        );
    }

    #[test]
    fn preview_rejects_revoked_fields_without_leaking() {
        let mut input = preview_input();
        input.authorized_fields.remove("hours");
        let error =
            project_workspace_preview(&draft_document(), &menu(), &projected(), &input)
                .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PREVIEW_FIELD_NOT_PERMITTED");
        assert!(!error.message.contains("987"), "{}", error.message);
        assert!(!error.message.contains("Hours worked"), "{}", error.message);
        let mut narrowed = projected();
        narrowed.fields.retain(|field| field.name != "hours");
        narrowed
            .field_types
            .retain(|descriptor| descriptor.kind != MenuFieldKind::Number);
        assert_eq!(
            project_workspace_preview(&draft_document(), &menu(), &narrowed, &preview_input())
                .unwrap_err()
                .code,
            "WORKSPACE_PREVIEW_FIELD_NOT_PERMITTED"
        );
        let mut input = preview_input();
        input.actor_roles = ["staff".to_owned()].into_iter().collect();
        let error =
            project_workspace_preview(&draft_document(), &menu(), &projected(), &input)
                .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PREVIEW_FIELD_NOT_PERMITTED");
        assert!(!error.message.contains("hello-note"), "{}", error.message);
        let mut input = preview_input();
        input.money_allowed = false;
        assert_eq!(
            project_workspace_preview(&draft_document(), &menu(), &projected(), &input)
                .unwrap_err()
                .code,
            "WORKSPACE_PREVIEW_FIELD_NOT_PERMITTED"
        );
    }

    #[test]
    fn preview_rejects_unknown_component_and_overlong_title() {
        let mut document = draft_document();
        document.pages[0].children[0]
            .children
            .push(node("node-evil", "evil_widget"));
        let error =
            project_workspace_preview(&document, &menu(), &projected(), &preview_input())
                .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_DOCUMENT_INVALID");
        assert!(!error.message.contains("evil"), "{}", error.message);
        let mut document = draft_document();
        document.title = "x".repeat(181);
        let error =
            project_workspace_preview(&document, &menu(), &projected(), &preview_input())
                .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PREVIEW_INVALID");
        assert!(!error.message.contains("xxx"), "{}", error.message);
    }

    #[test]
    fn preview_rejects_forged_projected_metadata() {
        let mut forged = projected();
        forged.fields[1].kind = MenuFieldKind::Text;
        assert_eq!(
            project_workspace_preview(&draft_document(), &menu(), &forged, &preview_input())
                .unwrap_err()
                .code,
            "WORKSPACE_PREVIEW_INVALID"
        );
        let mut planted = projected();
        planted.fields[0].default = Some(json!("planted"));
        assert_eq!(
            project_workspace_preview(&draft_document(), &menu(), &planted, &preview_input())
                .unwrap_err()
                .code,
            "WORKSPACE_PREVIEW_INVALID"
        );
        let mut duplicate = projected();
        let copy = duplicate.fields[0].clone();
        duplicate.fields.push(copy);
        assert_eq!(
            project_workspace_preview(&draft_document(), &menu(), &duplicate, &preview_input())
                .unwrap_err()
                .code,
            "WORKSPACE_PREVIEW_INVALID"
        );
        let mut forged = projected();
        forged.fields[1].validation = Some(MenuFieldRule {
            min_length: None,
            max_length: None,
            min_value: Some(999_999),
            max_value: Some(999_999),
        });
        assert_eq!(
            project_workspace_preview(&draft_document(), &menu(), &forged, &preview_input())
                .unwrap_err()
                .code,
            "WORKSPACE_PREVIEW_INVALID"
        );
        let mut forged = projected();
        forged.fields[0].validation = Some(MenuFieldRule::default());
        assert_eq!(
            project_workspace_preview(&draft_document(), &menu(), &forged, &preview_input())
                .unwrap_err()
                .code,
            "WORKSPACE_PREVIEW_INVALID"
        );
        let mut forged = projected();
        forged.fields[1].required = true;
        assert_eq!(
            project_workspace_preview(&draft_document(), &menu(), &forged, &preview_input())
                .unwrap_err()
                .code,
            "WORKSPACE_PREVIEW_INVALID"
        );
        let mut forged = projected();
        forged.fields[1].extension_field = "shift.other".to_owned();
        assert_eq!(
            project_workspace_preview(&draft_document(), &menu(), &forged, &preview_input())
                .unwrap_err()
                .code,
            "WORKSPACE_PREVIEW_INVALID"
        );
        let mut forged = projected();
        let mut salary = forged.fields[0].clone();
        salary.name = "salary".to_owned();
        salary.label = "salary".to_owned();
        salary.extension_field = "shift.salary".to_owned();
        forged.fields.push(salary);
        assert_eq!(
            project_workspace_preview(&draft_document(), &menu(), &forged, &preview_input())
                .unwrap_err()
                .code,
            "WORKSPACE_PREVIEW_INVALID"
        );
    }

    #[test]
    fn preview_rejects_empty_projected_metadata() {
        let mut forged = projected();
        forged.field_types.clear();
        assert_eq!(
            project_workspace_preview(&draft_document(), &menu(), &forged, &preview_input())
                .unwrap_err()
                .code,
            "WORKSPACE_PREVIEW_INVALID"
        );
        let mut forged = projected();
        forged.fields.clear();
        forged.field_types.clear();
        assert_eq!(
            project_workspace_preview(&draft_document(), &menu(), &forged, &preview_input())
                .unwrap_err()
                .code,
            "WORKSPACE_PREVIEW_INVALID"
        );
        let mut forged = projected();
        forged.field_types[0].money = true;
        assert_eq!(
            project_workspace_preview(&draft_document(), &menu(), &forged, &preview_input())
                .unwrap_err()
                .code,
            "WORKSPACE_PREVIEW_INVALID"
        );
    }

    #[test]
    fn preview_uses_trusted_validation_for_synthetic_values() {
        let mut validated_menu = menu();
        validated_menu.fields[0].validation = Some(MenuFieldRule {
            min_length: Some(30),
            max_length: None,
            min_value: None,
            max_value: None,
        });
        validated_menu.fields[1].validation = Some(MenuFieldRule {
            min_length: None,
            max_length: None,
            min_value: Some(5),
            max_value: Some(9),
        });
        let access: BTreeMap<String, crate::supplementary_menu::schema_projection::FieldAccess> =
            validated_menu
                .fields
                .iter()
                .map(|field| {
                    (
                        field.name.clone(),
                        crate::supplementary_menu::schema_projection::FieldAccess {
                            locked: false,
                            readable: true,
                        },
                    )
                })
                .collect();
        let trusted = crate::supplementary_menu::schema_projection::project_schema(
            &validated_menu,
            &ApprovedFields::new(approved()),
            &access,
            true,
        )
        .unwrap();
        let view = project_workspace_preview(
            &draft_document(),
            &validated_menu,
            &trusted,
            &preview_input(),
        )
        .unwrap();
        assert!(matches!(
            find(&view, "node-hours"),
            Some(ProjectedWorkspaceNode::FieldValue {
                value: Some(ProjectedFieldValue::Number(5)),
                ..
            })
        ));
        assert!(matches!(
            find(&view, "node-note"),
            Some(ProjectedWorkspaceNode::FieldValue {
                value: Some(ProjectedFieldValue::Text(text)),
                ..
            }) if text.chars().count() >= 30
        ));
        let mut forged = trusted.clone();
        forged.fields[1].validation = Some(MenuFieldRule {
            min_length: None,
            max_length: None,
            min_value: Some(999),
            max_value: Some(999),
        });
        assert_eq!(
            project_workspace_preview(
                &draft_document(),
                &validated_menu,
                &forged,
                &preview_input()
            )
            .unwrap_err()
            .code,
            "WORKSPACE_PREVIEW_INVALID"
        );
    }

    #[test]
    fn preview_rejects_field_bound_only_via_component_props() {
        let mut note = bound(
            "node-note",
            "menu_field_value",
            "note",
            "Restricted note heading",
        );
        note.field = None;
        let mut section = node("node-manager", "section");
        section.label = Some("Manager notes".to_owned());
        section.children = vec![note];
        let mut document = draft_document();
        document.pages[0].children = vec![section.clone()];
        let view =
            project_workspace_preview(&document, &menu(), &projected(), &preview_input())
                .unwrap();
        assert!(matches!(
            find(&view, "node-note"),
            Some(ProjectedWorkspaceNode::FieldValue {
                value: Some(ProjectedFieldValue::Text(text)),
                ..
            }) if text == "synthetic note 1"
        ));
        let mut input = preview_input();
        input.actor_roles = ["staff".to_owned()].into_iter().collect();
        let error =
            project_workspace_preview(&document, &menu(), &projected(), &input).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PREVIEW_FIELD_NOT_PERMITTED");
        assert!(!error.message.contains("hello-note"), "{}", error.message);
        assert!(!error.message.contains("Restricted"), "{}", error.message);
        let mut salary = bound(
            "node-salary",
            "menu_field_value",
            "salary",
            "Salary heading",
        );
        salary.field = None;
        section.children = vec![salary];
        document.pages[0].children = vec![section];
        let error =
            project_workspace_preview(&document, &menu(), &projected(), &preview_input())
                .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_DOCUMENT_UNKNOWN_FIELD");
        assert!(!error.message.contains("Salary"), "{}", error.message);
    }
}

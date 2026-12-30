use crate::port::types::{
    DEFINITION_STATES, FIELD_KINDS, MAX_AUDIENCE, MAX_AUDIENCE_CHARS, MAX_BINDING_CHARS,
    MAX_CHILDREN, MAX_DEPTH, MAX_FIELDS, MAX_ID_CHARS, MAX_INSTRUCTION_CHARS, MAX_LABEL_CHARS,
    MAX_NAME_CHARS, MAX_NODES, MAX_PAGES, MAX_PROPS, MAX_ROUTE_CHARS, MAX_TEXT_CHARS,
    MAX_TITLE_CHARS, MenuDefinition, MenuEditorError, WorkspaceDocument, WorkspaceNode,
    WorkspacePropValue,
};
use serde_json::Value;
use std::collections::BTreeSet;

pub(crate) fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

pub(crate) fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_NAME_CHARS
        && value.as_bytes()[0].is_ascii_lowercase()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

pub(crate) fn binding(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_BINDING_CHARS
        && value.as_bytes()[0].is_ascii_lowercase()
        && !matches!(value.chars().next_back(), Some('.' | '_' | '-'))
        && !value.contains("..")
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || byte == b'_'
                || byte == b'.'
                || byte == b'-'
        })
}

pub(crate) fn core_ref(value: &str) -> bool {
    value.split('.').enumerate().any(|(index, segment)| {
        segment == "core" || (index == 0 && segment.split(['_', '-']).next() == Some("core"))
    })
}

pub fn menu_id_ok(value: &str) -> bool {
    bounded(value, MAX_ID_CHARS)
}

fn default_matches(kind: &str, value: &Value) -> bool {
    match kind {
        "text" | "date" => value.is_string(),
        "number" | "money" => value.as_i64().is_some(),
        "boolean" => value.is_boolean(),
        _ => false,
    }
}

fn audience_ok(tags: &[String]) -> bool {
    if tags.len() > MAX_AUDIENCE {
        return false;
    }
    let mut seen = BTreeSet::new();
    tags.iter()
        .all(|tag| bounded(tag, MAX_AUDIENCE_CHARS) && seen.insert(tag.as_str()))
}

pub fn validate_definition(definition: &MenuDefinition) -> Result<(), MenuEditorError> {
    let invalid = |message: &str| MenuEditorError::Invalid(message.to_owned());
    if !bounded(&definition.id, MAX_ID_CHARS)
        || !bounded(&definition.company_id, MAX_ID_CHARS)
        || !bounded(&definition.title, MAX_TITLE_CHARS)
    {
        return Err(invalid(
            "Provide a supplementary menu id, Company scope, and title.",
        ));
    }
    if definition.version < 1 {
        return Err(invalid(
            "Provide a supplementary menu version of at least 1.",
        ));
    }
    if !DEFINITION_STATES.contains(&definition.state.as_str()) {
        return Err(invalid("Provide a valid menu state."));
    }
    if !binding(&definition.storage.collection) || core_ref(&definition.storage.collection) {
        return Err(invalid("Provide an extension collection name."));
    }
    if definition.fields.is_empty() || definition.fields.len() > MAX_FIELDS {
        return Err(invalid(
            "Provide between 1 and 100 supplementary menu fields.",
        ));
    }
    let mut names = BTreeSet::new();
    let mut bindings = BTreeSet::new();
    for field in &definition.fields {
        if !identifier(&field.name) || !names.insert(field.name.as_str()) {
            return Err(invalid(
                "Provide unique snake_case supplementary menu field names.",
            ));
        }
        if !bounded(&field.label, MAX_LABEL_CHARS) {
            return Err(invalid(
                "Provide a label for every supplementary menu field.",
            ));
        }
        if !FIELD_KINDS.contains(&field.kind.as_str()) {
            return Err(invalid(
                "Provide a supported supplementary menu field kind.",
            ));
        }
        if !binding(&field.extension_field)
            || core_ref(&field.extension_field)
            || !bindings.insert(field.extension_field.as_str())
        {
            return Err(invalid(
                "Provide a distinct extension field for every supplementary menu field.",
            ));
        }
        if !audience_ok(&field.audience)
            || !audience_ok(&field.read_audience)
            || !audience_ok(&field.export_audience)
        {
            return Err(invalid(
                "Provide at most eight unique bounded audience tags per supplementary menu field.",
            ));
        }
        if let Some(rule) = &field.validation {
            let values = [
                rule.min_length,
                rule.max_length,
                rule.min_value,
                rule.max_value,
            ];
            if values.iter().flatten().any(|value| *value < 0) {
                return Err(invalid(
                    "Provide valid supplementary menu field validation bounds.",
                ));
            }
            let inverted = rule
                .min_length
                .zip(rule.max_length)
                .is_some_and(|(min, max)| min > max)
                || rule
                    .min_value
                    .zip(rule.max_value)
                    .is_some_and(|(min, max)| min > max);
            if inverted {
                return Err(invalid(
                    "Provide valid supplementary menu field validation bounds.",
                ));
            }
        }
        if let Some(default) = &field.default {
            if !default_matches(&field.kind, default) {
                return Err(invalid(
                    "Provide a default value matching the supplementary menu field kind.",
                ));
            }
        }
    }
    Ok(())
}

pub(crate) fn definition_value(value: &Value) -> Option<MenuDefinition> {
    let mut definition: MenuDefinition = serde_json::from_value(value.clone()).ok()?;
    if definition.state.is_empty() {
        definition.state = "draft".to_owned();
    }
    Some(definition)
}

pub fn parse_definition(value: &Value) -> Result<MenuDefinition, MenuEditorError> {
    let definition = definition_value(value).ok_or_else(|| {
        MenuEditorError::Invalid(
            "Provide a declarative supplementary menu definition without executable content."
                .to_owned(),
        )
    })?;
    validate_definition(&definition)?;
    Ok(definition)
}

fn core_segment(segment: &str) -> bool {
    segment == "core"
        || segment.starts_with("core_")
        || segment.starts_with("core-")
        || segment.starts_with("core.")
        || segment.ends_with(".core")
        || segment.contains(".core.")
}

fn plain_text(value: &str, max: usize) -> bool {
    let lower = value.to_lowercase();
    !value.trim().is_empty()
        && value.chars().count() <= max
        && !value.contains(['<', '>', '\\'])
        && !value.contains("{{")
        && !value.contains("}}")
        && !value.contains("://")
        && !lower.contains("javascript:")
        && !lower.contains("vbscript:")
        && !lower.contains("data:text/html")
        && !value
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\t'))
}

fn workspace_route_ok(route: &str) -> bool {
    !route.is_empty()
        && route.chars().count() <= MAX_ROUTE_CHARS
        && !route.starts_with('/')
        && !route.ends_with('/')
        && !route.contains("//")
        && !route.contains("..")
        && !core_ref(&route.replace('/', "."))
        && route.split('/').all(|segment| {
            !segment.is_empty()
                && !core_segment(segment)
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        })
}

fn workspace_nodes_ok(
    nodes: &[WorkspaceNode],
    fields: &BTreeSet<String>,
    ids: &mut BTreeSet<String>,
    count: &mut usize,
    depth: usize,
) -> bool {
    if depth > MAX_DEPTH && !nodes.is_empty() {
        return false;
    }
    if nodes.len() > MAX_CHILDREN {
        return false;
    }
    for node in nodes {
        *count += 1;
        if *count > MAX_NODES
            || !bounded(&node.id, MAX_ID_CHARS)
            || !ids.insert(node.id.clone())
            || !identifier(&node.component)
            || core_ref(&node.component)
            || core_segment(&node.component)
        {
            return false;
        }
        if let Some(field) = &node.field {
            if !identifier(field)
                || core_ref(field)
                || core_segment(field)
                || !fields.contains(field)
            {
                return false;
            }
        }
        if node
            .label
            .as_deref()
            .is_some_and(|label| !plain_text(label, MAX_LABEL_CHARS))
        {
            return false;
        }
        if node
            .text
            .as_deref()
            .is_some_and(|text| !plain_text(text, MAX_TEXT_CHARS))
        {
            return false;
        }
        if node.props.len() > MAX_PROPS {
            return false;
        }
        for (name, value) in &node.props {
            if !identifier(name) || core_ref(name) || core_segment(name) {
                return false;
            }
            if name == "field"
                && let WorkspacePropValue::Text(text) = value
                && (core_ref(text) || core_segment(text))
            {
                return false;
            }
        }
        if !workspace_nodes_ok(&node.children, fields, ids, count, depth + 1) {
            return false;
        }
    }
    true
}

pub fn validate_workspace_document(
    document: &WorkspaceDocument,
    menu: &MenuDefinition,
) -> Result<(), MenuEditorError> {
    let invalid = |message: &str| MenuEditorError::Invalid(message.to_owned());
    if !bounded(&document.id, MAX_ID_CHARS)
        || !bounded(&document.company_id, MAX_ID_CHARS)
        || !bounded(&document.title, MAX_TITLE_CHARS)
    {
        return Err(invalid(
            "Provide a supplementary workspace document id, Company scope, and title.",
        ));
    }
    if document.version < 1 {
        return Err(invalid(
            "Provide a supplementary workspace document version of at least 1.",
        ));
    }
    if !DEFINITION_STATES.contains(&document.state.as_str()) {
        return Err(invalid("Provide a valid workspace document state."));
    }
    if !bounded(&document.menu_id, MAX_ID_CHARS) || core_ref(&document.menu_id) {
        return Err(invalid(
            "Provide the supplementary menu id this workspace document extends.",
        ));
    }
    if document.menu_id != menu.id || document.company_id != menu.company_id {
        return Err(invalid(
            "Bind a supplementary workspace document only to its own Company menu.",
        ));
    }
    if document.id.eq_ignore_ascii_case(&document.menu_id) {
        return Err(invalid(
            "Provide distinct ids for a supplementary workspace document, its menu, pages, and nodes.",
        ));
    }
    if document.pages.is_empty() || document.pages.len() > MAX_PAGES {
        return Err(invalid(
            "Provide between 1 and 20 pages in a supplementary workspace document.",
        ));
    }
    let fields: BTreeSet<String> = menu.fields.iter().map(|field| field.name.clone()).collect();
    let mut ids: BTreeSet<String> = BTreeSet::from([document.id.clone(), document.menu_id.clone()]);
    let mut routes: BTreeSet<String> = BTreeSet::new();
    let mut count = 0usize;
    for page in &document.pages {
        if !bounded(&page.id, MAX_ID_CHARS)
            || !ids.insert(page.id.clone())
            || !bounded(&page.title, MAX_TITLE_CHARS)
            || !workspace_route_ok(&page.route)
            || !routes.insert(page.route.clone())
            || page.children.is_empty()
            || !workspace_nodes_ok(&page.children, &fields, &mut ids, &mut count, 1)
        {
            return Err(invalid(
                "Provide unique bounded pages, routes, and nodes for the supplementary workspace document.",
            ));
        }
    }
    Ok(())
}

pub(crate) fn workspace_value(value: &Value) -> Option<WorkspaceDocument> {
    let mut document: WorkspaceDocument = serde_json::from_value(value.clone()).ok()?;
    if document.state.is_empty() {
        document.state = "draft".to_owned();
    }
    Some(document)
}

pub fn parse_workspace_document(
    value: &Value,
    menu: &MenuDefinition,
) -> Result<WorkspaceDocument, MenuEditorError> {
    let document = workspace_value(value).ok_or_else(|| {
        MenuEditorError::Invalid(
            "Provide a declarative supplementary workspace document without executable content."
                .to_owned(),
        )
    })?;
    validate_workspace_document(&document, menu)?;
    Ok(document)
}

pub(crate) fn instruction_ok(instruction: &str) -> bool {
    !instruction.trim().is_empty() && instruction.chars().count() <= MAX_INSTRUCTION_CHARS
}

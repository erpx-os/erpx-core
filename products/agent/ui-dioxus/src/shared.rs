use crate::port::{
    MenuDefinition, MenuEditorError, MenuField, PublishGate, WorkspaceDocument, WorkspaceNode,
    WorkspacePropValue, definition_value,
};
use dioxus::prelude::*;

const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

pub(crate) const UNKNOWN_TEXT: &str = "Outcome unknown — the request may have reached the server and been recorded. Check before submitting again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftFieldRow {
    pub name: String,
    pub label: String,
    pub detail: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a MenuEditorError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, MenuEditorError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn completion_current(fetch: u64, current: u64) -> bool {
    fetch == current
}

pub fn scoped<'a, T>(value: Option<&'a (u64, T)>, current: u64) -> Option<&'a T> {
    value.and_then(|(fetch, result)| {
        if completion_current(*fetch, current) {
            Some(result)
        } else {
            None
        }
    })
}

pub fn error_line(error: &MenuEditorError) -> String {
    match error {
        MenuEditorError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        MenuEditorError::Forbidden(message) => message.clone(),
        MenuEditorError::NotFound => {
            "That supplementary menu was not found. It may belong to another Company scope."
                .to_owned()
        }
        MenuEditorError::Conflict(message) => message.clone(),
        MenuEditorError::Unavailable(message) => message.clone(),
        MenuEditorError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &MenuEditorError) -> bool {
    matches!(
        error,
        MenuEditorError::Unauthorized | MenuEditorError::Unavailable(_)
    )
}

pub fn outcome_unknown(error: &MenuEditorError) -> bool {
    matches!(error, MenuEditorError::Unavailable(_))
}

pub fn mutation_ready(uncertain: bool, pending: bool) -> bool {
    !uncertain && !pending
}

pub fn publish_verify_visible(uncertain: bool, _generated_present: bool) -> bool {
    uncertain
}

pub(crate) const CORE_BINDING_TEXT: &str = "A supplementary menu may reference only approved extension fields and its own extension collection, never a Core screen, command, or table.";

pub fn core_reference(value: &str) -> bool {
    value.split('.').enumerate().any(|(index, segment)| {
        segment == "core" || (index == 0 && segment.split(['_', '-']).next() == Some("core"))
    })
}

pub fn protected_core_definition(definition: &MenuDefinition) -> bool {
    core_reference(&definition.storage.collection)
        || definition
            .fields
            .iter()
            .any(|field| core_reference(&field.extension_field))
}

pub(crate) fn core_bound_value(value: &serde_json::Value) -> bool {
    definition_value(value).is_some_and(|d| protected_core_definition(&d))
}

fn workspace_node_protected(node: &WorkspaceNode) -> bool {
    core_reference(&node.component)
        || node.field.as_deref().is_some_and(core_reference)
        || node.props.iter().any(|(name, value)| {
            core_reference(name)
                || matches!(value, WorkspacePropValue::Text(text) if core_reference(text))
        })
        || node.children.iter().any(workspace_node_protected)
}

pub fn workspace_protected(document: &WorkspaceDocument) -> bool {
    core_reference(&document.menu_id)
        || document.pages.iter().any(|page| {
            core_reference(&page.route.replace('/', "."))
                || page.children.iter().any(workspace_node_protected)
        })
}

fn field_detail(field: &MenuField) -> String {
    let mut parts = vec![field.kind.clone()];
    if field.required {
        parts.push("required".to_owned());
    }
    if let Some(rule) = &field.validation {
        if let Some(value) = rule.min_length {
            parts.push(format!("minLength {value}"));
        }
        if let Some(value) = rule.max_length {
            parts.push(format!("maxLength {value}"));
        }
        if let Some(value) = rule.min_value {
            parts.push(format!("minValue {value}"));
        }
        if let Some(value) = rule.max_value {
            parts.push(format!("maxValue {value}"));
        }
    }
    if let Some(default) = &field.default {
        parts.push(format!("default {}", default));
    }
    for tag in &field.audience {
        parts.push(format!("audience {tag}"));
    }
    for tag in &field.read_audience {
        parts.push(format!("read {tag}"));
    }
    for tag in &field.export_audience {
        parts.push(format!("export {tag}"));
    }
    parts.join(" · ")
}

fn draft_field_row(field: &MenuField) -> DraftFieldRow {
    DraftFieldRow {
        name: field.name.clone(),
        label: field.label.clone(),
        detail: field_detail(field),
    }
}

pub fn draft_field_rows(definition: &MenuDefinition) -> Vec<DraftFieldRow> {
    definition.fields.iter().map(draft_field_row).collect()
}

pub fn definition_line(definition: &MenuDefinition) -> String {
    format!(
        "{} · v{} · {} · {}",
        definition.title, definition.version, definition.state, definition.storage.collection
    )
}

pub fn gate_line(gate: &PublishGate) -> String {
    let mut line = format!(
        "{} · {} · decision {} · published v{} → draft v{} · impact {}",
        gate.outcome,
        gate.reason,
        gate.decision,
        gate.published_version,
        gate.draft_version,
        gate.impact_level
    );
    if !gate.reasons.is_empty() {
        line.push_str(&format!(" · reasons {}", gate.reasons.join(", ")));
    }
    line
}

pub fn parse_version(text: &str) -> Result<i64, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("Provide the menu version in use.".to_owned());
    }
    let value: i64 = trimmed
        .parse()
        .map_err(|_| "Menu version must be a whole number.".to_owned())?;
    if value < 0 {
        return Err("Provide a menu version in use of at least 0.".to_owned());
    }
    Ok(value)
}

pub(crate) fn fail_block(error: &MenuEditorError, retry: Callback<()>) -> Element {
    if *error == MenuEditorError::Unauthorized {
        rsx! {
            div { class: "me-card", role: "alert",
                p { class: "me-error", "{SIGN_IN_TEXT}" }
                button {
                    class: "me-btn me-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "me-card", role: "alert",
                p { class: "me-error", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "me-btn me-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

pub(crate) fn field_rows(definition: &MenuDefinition) -> Element {
    rsx! {
        div {
            for row in draft_field_rows(definition) {
                div { class: "me-row", key: "{row.name}",
                    span { "{row.label}" }
                    span { class: "me-muted", "{row.name} · {row.detail}" }
                }
            }
        }
    }
}

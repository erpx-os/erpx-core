use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    AffectedField, DECISIONS, DEFAULT_SYNTHETIC_ROWS, GenerateInput, GenerationRecord,
    InvocationEvidence, MenuDefinition, MenuEditorError, MenuEditorPort, MenuField,
    PermissionImpact, PermissionImpactChange, PermissionImpactInput, PublishGate, PublishInput,
    REVIEW_DECISIONS, ReviewInput, SubmissionInput, SubmissionReceipt, SubmissionRow,
    WorkspaceDocument, WorkspaceDraftProvenance, WorkspaceGenerateInput, WorkspaceGenerationRecord,
    WorkspaceNode, WorkspacePropValue, WorkspaceSubmissionInput, definition_value,
    parse_definition, parse_workspace_document,
};

const CSS: &str = ".me-root{font-family:system-ui,sans-serif;max-width:56rem;margin:0 auto;padding:1rem;display:grid;gap:1rem}.me-card{border:1px solid #d4d4d8;border-radius:.5rem;padding:1rem;display:grid;gap:.75rem}.me-field{display:grid;gap:.25rem}.me-label{font-weight:600}.me-input{padding:.4rem;border:1px solid #a1a1aa;border-radius:.375rem}.me-area{min-height:7rem}.me-btn{padding:.5rem 1rem;border-radius:.375rem;border:1px solid #18181b;background:#18181b;color:#fff;cursor:pointer}.me-btn-ghost{background:#fff;color:#18181b}.me-btn[disabled]{opacity:.5;cursor:default}.me-error{color:#b91c1c}.me-muted{color:#52525b}.me-row{display:flex;justify-content:space-between;gap:1rem;flex-wrap:wrap;border-top:1px solid #e4e4e7;padding:.5rem 0}.me-row>span{min-width:0;overflow-wrap:anywhere}.me-actions{display:flex;gap:.5rem;flex-wrap:wrap}h1{font-size:1.4rem}h2{font-size:1.1rem;margin:0}.me-drawer{position:fixed;top:0;right:0;height:100dvh;width:min(28rem,100vw);background:#fff;border-left:1px solid #d4d4d8;overflow-y:auto;padding:1rem;z-index:20;display:grid;gap:.75rem;align-content:start;box-shadow:-.5rem 0 1.5rem rgba(0,0,0,.18)}";
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";
const UNKNOWN_TEXT: &str = "Outcome unknown — the request may have reached the server and been recorded. Check before submitting again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftFieldRow {
    pub name: String,
    pub label: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubmissionRowLine {
    pub id: i64,
    pub head: String,
    pub values: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspacePageRow {
    pub id: String,
    pub title: String,
    pub route: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceNodeRow {
    pub page_id: String,
    pub id: String,
    pub component: String,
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

const CORE_BINDING_TEXT: &str = "A supplementary menu may reference only approved extension fields and its own extension collection, never a Core screen, command, or table.";

pub fn core_reference(value: &str) -> bool {
    value.split('.').enumerate().any(|(index, segment)| {
        segment == "core"
            || (index == 0 && segment.split(['_', '-']).next() == Some("core"))
    })
}

pub fn protected_core_definition(definition: &MenuDefinition) -> bool {
    core_reference(&definition.storage.collection)
        || definition
            .fields
            .iter()
            .any(|field| core_reference(&field.extension_field))
}

fn core_bound_value(value: &serde_json::Value) -> bool {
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

pub fn workspace_target(workspace: &str, form: &str) -> Option<(String, String)> {
    let workspace = workspace.trim();
    let form = form.trim();
    if workspace.is_empty() || form.is_empty() {
        return None;
    }
    if [workspace, form].iter().any(|target| {
        target.chars().count() > 180
            || target.chars().any(|character| {
                character.is_control()
                    || character.is_whitespace()
                    || matches!(character, '/' | '?' | '#' | '\\')
            })
    }) {
        return None;
    }
    Some((workspace.to_owned(), form.to_owned()))
}

pub fn workspace_nonce_ok(nonce: &str) -> bool {
    nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub fn mint_workspace_nonce() -> Option<String> {
    erpx_client::new_intent_nonce().filter(|nonce| workspace_nonce_ok(nonce))
}

pub fn nonce_after_workspace_error(current: &str, error: &MenuEditorError) -> String {
    if outcome_unknown(error) {
        current.to_owned()
    } else {
        String::new()
    }
}

pub fn workspace_form_ready(
    published: bool,
    target: Option<&(String, String)>,
    document_version: &str,
) -> bool {
    published
        && target.is_some()
        && parse_version(document_version).is_ok_and(|version| {
            (1..=erpx_client::legal_wire::SAFE_INT).contains(&version)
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

pub fn funding_line(record: &GenerationRecord) -> String {
    format!(
        "Funding {} · {} · {} · {} input tokens · {} output tokens",
        record.funding, record.provider, record.model, record.input_tokens, record.output_tokens
    )
}

pub fn workspace_definition_line(document: &WorkspaceDocument) -> String {
    format!(
        "{} · v{} · {} · menu {} · {} pages",
        document.title,
        document.version,
        document.state,
        document.menu_id,
        document.pages.len()
    )
}

pub fn workspace_provenance_line(provenance: &WorkspaceDraftProvenance) -> String {
    format!(
        "Funding {} · {} · {} · {} · snapshot {} · menu v{} · source v{}",
        provenance.funding,
        provenance.provider,
        provenance.model,
        provenance.feature,
        provenance.snapshot_id,
        provenance.menu_version,
        provenance.source_version
    )
}

fn workspace_node_count(nodes: &[WorkspaceNode]) -> usize {
    nodes
        .iter()
        .map(|node| 1 + workspace_node_count(&node.children))
        .sum()
}

pub fn workspace_page_rows(document: &WorkspaceDocument) -> Vec<WorkspacePageRow> {
    document
        .pages
        .iter()
        .map(|page| WorkspacePageRow {
            id: page.id.clone(),
            title: page.title.clone(),
            route: page.route.clone(),
            detail: format!("{} nodes", workspace_node_count(&page.children)),
        })
        .collect()
}

fn workspace_collect_nodes(
    page_id: &str,
    nodes: &[WorkspaceNode],
    rows: &mut Vec<WorkspaceNodeRow>,
) {
    for node in nodes {
        let mut parts = Vec::new();
        if let Some(field) = &node.field {
            parts.push(format!("field {field}"));
        }
        if let Some(label) = &node.label {
            parts.push(label.clone());
        }
        if let Some(text) = &node.text {
            parts.push(text.clone());
        }
        rows.push(WorkspaceNodeRow {
            page_id: page_id.to_owned(),
            id: node.id.clone(),
            component: node.component.clone(),
            detail: parts.join(" · "),
        });
        workspace_collect_nodes(page_id, &node.children, rows);
    }
}

pub fn workspace_node_rows(document: &WorkspaceDocument) -> Vec<WorkspaceNodeRow> {
    let mut rows = Vec::new();
    for page in &document.pages {
        workspace_collect_nodes(&page.id, &page.children, &mut rows);
    }
    rows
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

pub fn impact_headline(impact: &PermissionImpact) -> String {
    format!(
        "{} · impact {} · published v{} → draft v{}",
        impact.menu_id, impact.impact_level, impact.published_version, impact.draft_version
    )
}

pub fn affected_field_line(field: &AffectedField) -> String {
    let mut line = field.name.clone();
    if field.sensitive {
        line.push_str(" (money)");
    }
    if field.added {
        line.push_str(" (added)");
    }
    if field.removed {
        line.push_str(" (removed)");
    }
    line
}

pub fn affected_fields_line(impact: &PermissionImpact) -> String {
    if impact.affected_fields.is_empty() {
        return "none".to_owned();
    }
    impact
        .affected_fields
        .iter()
        .map(affected_field_line)
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn impact_reasons_line(impact: &PermissionImpact) -> String {
    if impact.reasons.is_empty() {
        "none".to_owned()
    } else {
        impact.reasons.join(", ")
    }
}

pub fn access_change_line(change: &PermissionImpactChange, gained: bool) -> String {
    let verb = if gained { "gains" } else { "loses" };
    let money = if change.sensitive { " (money field)" } else { "" };
    format!(
        "{} {}{} — {} {}",
        change.field,
        change.action,
        money,
        verb,
        change.tags.join(", ")
    )
}

pub fn impact_records_line(impact: &PermissionImpact) -> String {
    format!(
        "Stored records using an affected field: {} of {} examined",
        impact.affected_records, impact.records_examined
    )
}

pub fn receipt_line(receipt: &SubmissionReceipt) -> String {
    format!(
        "{} · v{} · {}",
        receipt.menu_id, receipt.version, receipt.collection
    )
}

pub fn submission_rows(rows: &[SubmissionRow]) -> Vec<SubmissionRowLine> {
    rows.iter()
        .map(|row| SubmissionRowLine {
            id: row.id,
            head: format!("{} · v{} · {}", row.menu_id, row.version, row.actor_id),
            values: serde_json::to_string(&row.values).unwrap_or_default(),
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubmissionFieldSpec {
    pub name: String,
    pub label: String,
    pub kind: String,
    pub required: bool,
    pub min_length: Option<i64>,
    pub max_length: Option<i64>,
    pub min_value: Option<i64>,
    pub max_value: Option<i64>,
    pub default_text: Option<String>,
}

pub const LONG_FORM_FIELDS: usize = 6;
const MAX_TEXT_CHARS: usize = 4000;

pub fn long_submission_form(count: usize) -> bool {
    count > LONG_FORM_FIELDS
}

fn write_permitted(field: &MenuField, roles: &BTreeSet<String>) -> bool {
    field.audience.is_empty() || field.audience.iter().any(|tag| roles.contains(tag))
}

fn read_permitted(field: &MenuField, roles: &BTreeSet<String>) -> bool {
    let tags = if field.read_audience.is_empty() {
        &field.audience
    } else {
        &field.read_audience
    };
    tags.is_empty() || tags.iter().any(|tag| roles.contains(tag))
}

fn default_text(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Bool(flag) => flag.to_string(),
        serde_json::Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}

pub fn submission_field(
    field: &MenuField,
    roles: &BTreeSet<String>,
    money_allowed: bool,
) -> Option<SubmissionFieldSpec> {
    if !write_permitted(field, roles) {
        return None;
    }
    if field.kind == "money" && !money_allowed {
        return None;
    }
    if !matches!(field.kind.as_str(), "text" | "number" | "money" | "boolean" | "date") {
        return None;
    }
    let readable = read_permitted(field, roles) && (field.kind != "money" || money_allowed);
    let rule = field.validation.as_ref();
    Some(SubmissionFieldSpec {
        name: field.name.clone(),
        label: field.label.clone(),
        kind: field.kind.clone(),
        required: field.required,
        min_length: rule.and_then(|rule| rule.min_length),
        max_length: rule.and_then(|rule| rule.max_length),
        min_value: rule.and_then(|rule| rule.min_value),
        max_value: rule.and_then(|rule| rule.max_value),
        default_text: if readable {
            field.default.as_ref().map(default_text)
        } else {
            None
        },
    })
}

pub fn submission_fields(
    definition: &MenuDefinition,
    roles: &BTreeSet<String>,
    money_allowed: bool,
) -> Vec<SubmissionFieldSpec> {
    definition
        .fields
        .iter()
        .filter_map(|field| submission_field(field, roles, money_allowed))
        .collect()
}

pub fn submission_detail(spec: &SubmissionFieldSpec) -> String {
    let mut parts = vec![spec.kind.clone()];
    if spec.required {
        parts.push("required".to_owned());
    }
    if let Some(value) = spec.min_length {
        parts.push(format!("minLength {value}"));
    }
    if let Some(value) = spec.max_length {
        parts.push(format!("maxLength {value}"));
    }
    if let Some(value) = spec.min_value {
        parts.push(format!("minValue {value}"));
    }
    if let Some(value) = spec.max_value {
        parts.push(format!("maxValue {value}"));
    }
    parts.join(" · ")
}

fn date_ok(value: &str) -> bool {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() != 10 || chars[4] != '-' || chars[7] != '-' {
        return false;
    }
    if !chars
        .iter()
        .enumerate()
        .all(|(index, character)| index == 4 || index == 7 || character.is_ascii_digit())
    {
        return false;
    }
    let year: i64 = chars[..4].iter().collect::<String>().parse().unwrap_or(0);
    let month: u32 = chars[5..7].iter().collect::<String>().parse().unwrap_or(0);
    let day: u32 = chars[8..].iter().collect::<String>().parse().unwrap_or(0);
    if year < 1 || !(1..=12).contains(&month) || day < 1 {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if leap {
                29
            } else {
                28
            }
        }
    };
    day <= days
}

fn length_ok(spec: &SubmissionFieldSpec, text: &str) -> bool {
    let len = text.chars().count() as i64;
    !(spec.min_length.is_some_and(|min| len < min)
        || spec.max_length.is_some_and(|max| len > max))
}

fn numeric_ok(spec: &SubmissionFieldSpec, value: i64) -> bool {
    !(spec.min_value.is_some_and(|min| value < min)
        || spec.max_value.is_some_and(|max| value > max))
}

fn typed_input(
    spec: &SubmissionFieldSpec,
    raw: &str,
) -> Result<Option<serde_json::Value>, String> {
    if raw.is_empty() {
        return Ok(None);
    }
    match spec.kind.as_str() {
        "text" => {
            if raw.chars().count() > MAX_TEXT_CHARS
                || raw
                    .chars()
                    .any(|character| character.is_control() && character != '\n' && character != '\t')
                || !length_ok(spec, raw)
            {
                return Err(format!(
                    "{} does not match its published constraints.",
                    spec.label
                ));
            }
            Ok(Some(serde_json::Value::String(raw.to_owned())))
        }
        "date" => {
            if !date_ok(raw) || !length_ok(spec, raw) {
                return Err(format!(
                    "{} must be a valid date in YYYY-MM-DD form.",
                    spec.label
                ));
            }
            Ok(Some(serde_json::Value::String(raw.to_owned())))
        }
        "number" | "money" => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            let value: i64 = trimmed
                .parse()
                .map_err(|_| format!("{} must be a whole number.", spec.label))?;
            if !numeric_ok(spec, value) {
                return Err(format!(
                    "{} does not match its published constraints.",
                    spec.label
                ));
            }
            Ok(Some(serde_json::Value::from(value)))
        }
        "boolean" => match raw {
            "true" => Ok(Some(serde_json::Value::Bool(true))),
            "false" => Ok(Some(serde_json::Value::Bool(false))),
            _ => Err(format!("{} must be true or false.", spec.label)),
        },
        _ => Err(format!("{} has an unsupported kind.", spec.label)),
    }
}

pub fn field_value_error(spec: &SubmissionFieldSpec, raw: &str) -> Option<String> {
    if raw.is_empty() {
        return None;
    }
    typed_input(spec, raw).err()
}

pub fn build_submission_values(
    specs: &[SubmissionFieldSpec],
    raw: &BTreeMap<String, String>,
) -> Result<serde_json::Value, String> {
    let mut values = serde_json::Map::new();
    for spec in specs {
        let text = raw.get(&spec.name).map(String::as_str).unwrap_or("");
        match typed_input(spec, text)? {
            Some(value) => {
                values.insert(spec.name.clone(), value);
            }
            None if spec.required => {
                return Err(format!("{} is required.", spec.label));
            }
            None => {}
        }
    }
    Ok(serde_json::Value::Object(values))
}

pub fn submission_ready(specs: &[SubmissionFieldSpec], raw: &BTreeMap<String, String>) -> bool {
    !specs.is_empty() && build_submission_values(specs, raw).is_ok()
}

pub fn parse_count(text: &str) -> Result<Option<i64>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let value: i64 = trimmed
        .parse()
        .map_err(|_| "Synthetic row count must be a whole number.".to_owned())?;
    if !(0..=100).contains(&value) {
        return Err("Provide a synthetic row count between 0 and 100.".to_owned());
    }
    Ok(Some(value))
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

pub fn generate_ready(instruction: &str, count_text: &str) -> bool {
    !instruction.trim().is_empty()
        && instruction.chars().count() <= crate::port::MAX_INSTRUCTION_CHARS
        && parse_count(count_text).is_ok()
}

fn published_menu(value: &serde_json::Value) -> Result<MenuDefinition, MenuEditorError> {
    let menu = parse_definition(value)?;
    if menu.state != "published" {
        return Err(MenuEditorError::Invalid(
            "Load the published supplementary menu definition before generating a workspace draft."
                .to_owned(),
        ));
    }
    if protected_core_definition(&menu) {
        return Err(MenuEditorError::Invalid(CORE_BINDING_TEXT.to_owned()));
    }
    Ok(menu)
}

pub fn workspace_input(
    source_json: &str,
    workspace_json: &str,
    instruction: &str,
    count_text: &str,
) -> Result<WorkspaceGenerateInput, String> {
    let source: serde_json::Value = serde_json::from_str(source_json)
        .map_err(|_| "Source menu definition is not valid JSON.".to_owned())?;
    if core_bound_value(&source) {
        return Err(CORE_BINDING_TEXT.to_owned());
    }
    let menu = published_menu(&source).map_err(|error| error_line(&error))?;
    let workspace_draft: serde_json::Value = serde_json::from_str(workspace_json)
        .map_err(|_| "Supplementary workspace draft is not valid JSON.".to_owned())?;
    parse_workspace_document(&workspace_draft, &menu).map_err(|error| error_line(&error))?;
    let synthetic_row_count = parse_count(count_text)?;
    if !generate_ready(instruction, count_text) {
        return Err(
            "Provide a bounded generation instruction of at most 4000 characters.".to_owned(),
        );
    }
    Ok(WorkspaceGenerateInput {
        source,
        workspace_draft,
        instruction: instruction.trim().to_owned(),
        synthetic_row_count,
    })
}

pub fn workspace_ready(
    source_json: &str,
    workspace_json: &str,
    instruction: &str,
    count_text: &str,
) -> bool {
    workspace_input(source_json, workspace_json, instruction, count_text).is_ok()
}

pub fn decision_options(review: bool) -> &'static [&'static str] {
    if review {
        &REVIEW_DECISIONS
    } else {
        &DECISIONS
    }
}

pub fn initial_publish_ready(decision: &str) -> bool {
    decision == "publish-approved"
}

fn review_bound(menu_text: &str, definition_id: &str) -> bool {
    menu_text.trim() == definition_id
}

fn specs_current(loaded_definition: &str, definition_json: &str) -> bool {
    !loaded_definition.is_empty() && loaded_definition == definition_json
}

fn fail_block(error: &MenuEditorError, retry: Callback<()>) -> Element {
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

fn field_rows(definition: &MenuDefinition) -> Element {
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

#[allow(non_snake_case)]
pub fn GeneratePanel(port: Arc<dyn MenuEditorPort>) -> Element {
    let mut source_json = use_signal(String::new);
    let mut instruction = use_signal(String::new);
    let mut count_text = use_signal(|| DEFAULT_SYNTHETIC_ROWS.to_string());
    let mut intent = use_signal(|| None::<GenerateInput>);
    let mut generated = use_signal(|| None::<GenerationRecord>);
    let mut decision = use_signal(|| "publish-approved".to_owned());
    let mut version_text = use_signal(String::new);
    let mut pub_intent = use_signal(|| None::<(bool, PublishInput)>);
    let mut gate = use_signal(|| None::<PublishGate>);
    let mut problem = use_signal(String::new);
    let mut gen_uncertain = use_signal(|| false);
    let mut pub_uncertain = use_signal(|| false);
    let mut workspace_json = use_signal(String::new);
    let mut ws_intent = use_signal(|| None::<WorkspaceGenerateInput>);
    let mut ws_generated = use_signal(|| None::<WorkspaceGenerationRecord>);
    let mut ws_uncertain = use_signal(|| false);
    let mut live_port = use_signal(|| port.clone());
    let mut applied_port = use_signal(|| port.clone());
    let mut gen_stamp = use_signal(|| 0u64);
    let mut pub_stamp = use_signal(|| 0u64);
    let mut ws_stamp = use_signal(|| 0u64);
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let gen_result = use_resource(move || async move {
        let fetch = *gen_stamp.read();
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(input) => (fetch, p.generate(&input).await.map(Some)),
            None => (fetch, Ok(None)),
        }
    });
    use_effect(move || match scoped(gen_result.read().as_ref(), *gen_stamp.read()) {
        Some(Ok(Some(record))) if intent.read().is_some() => {
            version_text.set(String::new());
            generated.set(Some(record.clone()));
            problem.set(String::new());
            gen_uncertain.set(false);
            intent.set(None);
        }
        Some(Ok(Some(_))) => {}
        Some(Ok(None)) => {
            if intent.read().is_some() {
                intent.set(None);
            }
        }
        Some(Err(error)) if intent.read().is_some() => {
            problem.set(error_line(error));
            if outcome_unknown(error) {
                gen_uncertain.set(true);
            }
            generated.set(None);
            gate.set(None);
            intent.set(None);
        }
        Some(Err(_)) => {}
        None => {}
    });
    let pub_result = use_resource(move || async move {
        let fetch = *pub_stamp.read();
        let p = live_port.read().clone();
        match pub_intent.read().clone() {
            Some((initial, input)) => {
                if initial {
                    (fetch, p.publish_initial(&input).await.map(Some))
                } else {
                    (fetch, p.publish(&input).await.map(Some))
                }
            }
            None => (fetch, Ok(None)),
        }
    });
    use_effect(move || match scoped(pub_result.read().as_ref(), *pub_stamp.read()) {
        Some(Ok(Some(done))) if pub_intent.read().is_some() => {
            gate.set(Some(done.clone()));
            problem.set(String::new());
            pub_uncertain.set(false);
            pub_intent.set(None);
        }
        Some(Ok(Some(_))) => {}
        Some(Ok(None)) => {
            if pub_intent.read().is_some() {
                pub_intent.set(None);
            }
        }
        Some(Err(error)) if pub_intent.read().is_some() => {
            problem.set(error_line(error));
            if outcome_unknown(error) {
                pub_uncertain.set(true);
            }
            gate.set(None);
            pub_intent.set(None);
        }
        Some(Err(_)) => {}
        None => {}
    });
    let ws_result = use_resource(move || async move {
        let fetch = *ws_stamp.read();
        let p = live_port.read().clone();
        match ws_intent.read().clone() {
            Some(input) => (fetch, p.generate_workspace(&input).await.map(Some)),
            None => (fetch, Ok(None)),
        }
    });
    use_effect(move || match scoped(ws_result.read().as_ref(), *ws_stamp.read()) {
        Some(Ok(Some(record))) if ws_intent.read().is_some() => {
            ws_generated.set(Some(record.clone()));
            problem.set(String::new());
            ws_uncertain.set(false);
            ws_intent.set(None);
        }
        Some(Ok(Some(_))) => {}
        Some(Ok(None)) => {
            if ws_intent.read().is_some() {
                ws_intent.set(None);
            }
        }
        Some(Err(error)) if ws_intent.read().is_some() => {
            problem.set(error_line(error));
            if outcome_unknown(error) {
                ws_uncertain.set(true);
            }
            ws_generated.set(None);
            ws_intent.set(None);
        }
        Some(Err(_)) => {}
        None => {}
    });
    use_effect(move || {
        if Arc::ptr_eq(&applied_port.read().clone(), &live_port.read().clone()) {
            return;
        }
        applied_port.set(live_port.read().clone());
        let next = *gen_stamp.read() + 1;
        gen_stamp.set(next);
        let next = *pub_stamp.read() + 1;
        pub_stamp.set(next);
        let next = *ws_stamp.read() + 1;
        ws_stamp.set(next);
        intent.set(None);
        generated.set(None);
        gate.set(None);
        decision.set("publish-approved".to_owned());
        version_text.set(String::new());
        problem.set(String::new());
        gen_uncertain.set(false);
        pub_uncertain.set(false);
        pub_intent.set(None);
        ws_intent.set(None);
        ws_generated.set(None);
        ws_uncertain.set(false);
        let mut r = gen_result;
        r.restart();
        let mut r = pub_result;
        r.restart();
        let mut r = ws_result;
        r.restart();
    });
    let submit = Callback::new(move |_: MouseEvent| {
        if !mutation_ready(*gen_uncertain.read(), intent.read().is_some()) {
            return;
        }
        if ws_intent.read().is_some() {
            return;
        }
        let source: serde_json::Value = match serde_json::from_str(&source_json.read()) {
            Ok(value) => value,
            Err(_) => {
                problem.set("Source menu definition is not valid JSON.".to_owned());
                generated.set(None);
                gate.set(None);
                return;
            }
        };
        if core_bound_value(&source) {
            problem.set(CORE_BINDING_TEXT.to_owned());
            generated.set(None);
            gate.set(None);
            return;
        }
        let count = match parse_count(&count_text.read()) {
            Ok(value) => value,
            Err(message) => {
                problem.set(message);
                generated.set(None);
                gate.set(None);
                return;
            }
        };
        let input = GenerateInput {
            source,
            instruction: instruction.read().trim().to_owned(),
            synthetic_row_count: count,
        };
        if !generate_ready(&input.instruction, &count_text.read()) {
            return;
        }
        problem.set(String::new());
        generated.set(None);
        gate.set(None);
        intent.set(Some(input));
        let next = *gen_stamp.read() + 1;
        gen_stamp.set(next);
        let mut r = gen_result;
        r.restart();
    });
    let publish_initial_submit = Callback::new(move |_: MouseEvent| {
        if !mutation_ready(*pub_uncertain.read(), pub_intent.read().is_some()) {
            return;
        }
        if !initial_publish_ready(&decision.read()) {
            problem.set(
                "Publishing initially requires the publish-approved decision.".to_owned(),
            );
            gate.set(None);
            return;
        }
        let record = match generated.read().clone() {
            Some(record) => record,
            None => return,
        };
        if protected_core_definition(&record.draft.definition) {
            problem.set(CORE_BINDING_TEXT.to_owned());
            gate.set(None);
            return;
        }
        let draft = match serde_json::to_value(&record.draft.definition) {
            Ok(value) => value,
            Err(_) => {
                problem.set("The generated draft could not be read.".to_owned());
                gate.set(None);
                return;
            }
        };
        let version = if version_text.read().trim().is_empty() {
            None
        } else {
            match parse_version(&version_text.read()) {
                Ok(value) => Some(value),
                Err(message) => {
                    problem.set(message);
                    gate.set(None);
                    return;
                }
            }
        };
        problem.set(String::new());
        gate.set(None);
        pub_intent.set(Some((
            true,
            PublishInput {
                draft,
                decision: decision.read().clone(),
                version_in_use: version,
            },
        )));
        let next = *pub_stamp.read() + 1;
        pub_stamp.set(next);
        let mut r = pub_result;
        r.restart();
    });
    let publish_submit = Callback::new(move |_: MouseEvent| {
        if !mutation_ready(*pub_uncertain.read(), pub_intent.read().is_some()) {
            return;
        }
        let record = match generated.read().clone() {
            Some(record) => record,
            None => return,
        };
        if protected_core_definition(&record.draft.definition) {
            problem.set(CORE_BINDING_TEXT.to_owned());
            gate.set(None);
            return;
        }
        let draft = match serde_json::to_value(&record.draft.definition) {
            Ok(value) => value,
            Err(_) => {
                problem.set("The generated draft could not be read.".to_owned());
                gate.set(None);
                return;
            }
        };
        let version = match parse_version(&version_text.read()) {
            Ok(value) => Some(value),
            Err(message) => {
                problem.set(message);
                gate.set(None);
                return;
            }
        };
        problem.set(String::new());
        gate.set(None);
        pub_intent.set(Some((
            false,
            PublishInput {
                draft,
                decision: decision.read().clone(),
                version_in_use: version,
            },
        )));
        let next = *pub_stamp.read() + 1;
        pub_stamp.set(next);
        let mut r = pub_result;
        r.restart();
    });
    let workspace_submit = Callback::new(move |_: MouseEvent| {
        if !mutation_ready(*ws_uncertain.read(), ws_intent.read().is_some()) {
            return;
        }
        if intent.read().is_some() {
            return;
        }
        let input = match workspace_input(
            &source_json.read(),
            &workspace_json.read(),
            &instruction.read(),
            &count_text.read(),
        ) {
            Ok(input) => input,
            Err(message) => {
                problem.set(message);
                ws_generated.set(None);
                return;
            }
        };
        problem.set(String::new());
        ws_generated.set(None);
        ws_intent.set(Some(input));
        let next = *ws_stamp.read() + 1;
        ws_stamp.set(next);
        let mut r = ws_result;
        r.restart();
    });
    let source_now = source_json.read().clone();
    let instruction_now = instruction.read().clone();
    let count_now = count_text.read().clone();
    let generated_now = generated.read().clone();
    let decision_now = decision.read().clone();
    let version_now = version_text.read().clone();
    let gate_now = gate.read().clone();
    let problem_now = problem.read().clone();
    let gen_busy = intent.read().is_some() && gen_result.read().is_none();
    let pub_busy = pub_intent.read().is_some() && pub_result.read().is_none();
    let gen_blocked = *gen_uncertain.read();
    let pub_blocked = *pub_uncertain.read();
    let ready_now = generate_ready(&instruction_now, &count_now) && !source_now.trim().is_empty();
    let workspace_now = workspace_json.read().clone();
    let ws_generated_now = ws_generated.read().clone();
    let ws_busy = ws_intent.read().is_some() && ws_result.read().is_none();
    let ws_blocked = *ws_uncertain.read();
    rsx! {
        div { class: "me-card",
            h2 { "Generate a supplementary menu draft" }
            p { class: "me-muted", "Funding, provider, and model come from the server provider selection on the returned draft." }
            if !problem_now.is_empty() {
                p { class: "me-error", role: "alert", "{problem_now}" }
            }
            if gen_blocked {
                div { class: "me-actions",
                    p { class: "me-error", role: "alert", "{UNKNOWN_TEXT}" }
                    button {
                        class: "me-btn me-btn-ghost",
                        onclick: move |_| gen_uncertain.set(false),
                        "I verified it was not recorded"
                    }
                }
            }
            if publish_verify_visible(pub_blocked, generated_now.is_some()) {
                div { class: "me-actions",
                    p { class: "me-error", role: "alert", "{UNKNOWN_TEXT}" }
                    button {
                        class: "me-btn me-btn-ghost",
                        onclick: move |_| pub_uncertain.set(false),
                        "I verified it was not recorded"
                    }
                }
            }
            if ws_blocked {
                div { class: "me-actions",
                    p { class: "me-error", role: "alert", "{UNKNOWN_TEXT}" }
                    button {
                        class: "me-btn me-btn-ghost",
                        onclick: move |_| ws_uncertain.set(false),
                        "I verified it was not recorded"
                    }
                }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-source", "Source menu definition JSON" }
                textarea {
                    id: "me-source",
                    class: "me-input me-area",
                    placeholder: "Supplementary menu definition JSON",
                    value: "{source_now}",
                    disabled: gen_busy || ws_busy,
                    oninput: move |evt| {
                        source_json.set(evt.value());
                        if generated.read().is_some() {
                            generated.set(None);
                            gate.set(None);
                            version_text.set(String::new());
                        }
                        if ws_generated.read().is_some() {
                            ws_generated.set(None);
                        }
                        let next = *ws_stamp.read() + 1;
                        ws_stamp.set(next);
                    },
                }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-instruction", "Instruction" }
                textarea {
                    id: "me-instruction",
                    class: "me-input",
                    placeholder: "Describe the supplementary menu draft to generate",
                    value: "{instruction_now}",
                    disabled: gen_busy || ws_busy,
                    oninput: move |evt| {
                        instruction.set(evt.value());
                        if ws_generated.read().is_some() {
                            ws_generated.set(None);
                        }
                        let next = *ws_stamp.read() + 1;
                        ws_stamp.set(next);
                    },
                }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-count", "Synthetic rows" }
                input {
                    id: "me-count",
                    class: "me-input",
                    r#type: "number",
                    min: "0",
                    max: "100",
                    value: "{count_now}",
                    disabled: gen_busy || ws_busy,
                    oninput: move |evt| {
                        count_text.set(evt.value());
                        if ws_generated.read().is_some() {
                            ws_generated.set(None);
                        }
                        let next = *ws_stamp.read() + 1;
                        ws_stamp.set(next);
                    },
                }
            }
            div { class: "me-actions",
                button {
                    class: "me-btn",
                    disabled: gen_busy || ws_busy || gen_blocked || !ready_now,
                    onclick: submit,
                    if gen_busy { "Generating…" } else { "Generate draft" }
                }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-workspace-draft", "Supplementary workspace draft JSON" }
                textarea {
                    id: "me-workspace-draft",
                    class: "me-input me-area",
                    placeholder: "Supplementary workspace draft JSON bound to the published source menu",
                    value: "{workspace_now}",
                    disabled: gen_busy || ws_busy,
                    oninput: move |evt| {
                        workspace_json.set(evt.value());
                        if ws_generated.read().is_some() {
                            ws_generated.set(None);
                        }
                        let next = *ws_stamp.read() + 1;
                        ws_stamp.set(next);
                    },
                }
            }
            p { class: "me-muted", "Generation uses the published source menu above and returns a draft only. It does not publish." }
            div { class: "me-actions",
                button {
                    class: "me-btn",
                    disabled: gen_busy || ws_busy || ws_blocked,
                    onclick: workspace_submit,
                    if ws_busy { "Generating workspace…" } else { "Generate workspace draft" }
                }
            }
            if let Some(record) = &generated_now {
                div { class: "me-card",
                    p { "{funding_line(record)}" }
                    p { class: "me-muted", "{definition_line(&record.draft.definition)}" }
                    {field_rows(&record.draft.definition)}
                    div { class: "me-field",
                        label { class: "me-label", r#for: "me-publish-decision", "Publish decision" }
                        select {
                            id: "me-publish-decision",
                            class: "me-input",
                            disabled: pub_busy,
                            onchange: move |evt| decision.set(evt.value()),
                            for opt in DECISIONS {
                                option { value: "{opt}", selected: decision_now == opt, "{opt}" }
                            }
                        }
                    }
                    div { class: "me-field",
                        label { class: "me-label", r#for: "me-publish-version", "Version in use" }
                        input {
                            id: "me-publish-version",
                            class: "me-input",
                            r#type: "number",
                            min: "0",
                            value: "{version_now}",
                            disabled: pub_busy,
                            oninput: move |evt| version_text.set(evt.value()),
                        }
                    }
                    div { class: "me-actions",
                        button {
                            class: "me-btn",
                            disabled: pub_busy || pub_blocked || !initial_publish_ready(&decision_now),
                            onclick: publish_initial_submit,
                            "Publish initially"
                        }
                        button {
                            class: "me-btn me-btn-ghost",
                            disabled: pub_busy || pub_blocked,
                            onclick: publish_submit,
                            "Publish"
                        }
                    }
                    if !initial_publish_ready(&decision_now) {
                        p { class: "me-muted", "Publishing initially requires the publish-approved decision." }
                    }
                    if pub_busy {
                        p { class: "me-muted", "Publishing…" }
                    }
                }
            }
            if let Some(record) = &ws_generated_now {
                if workspace_protected(&record.draft.definition) {
                    p { class: "me-error", role: "alert", "{CORE_BINDING_TEXT}" }
                }
                if !workspace_protected(&record.draft.definition) {
                    div { class: "me-card",
                        p { "{workspace_provenance_line(&record.draft.provenance)}" }
                        p { class: "me-muted", "{workspace_definition_line(&record.draft.definition)}" }
                        for row in workspace_page_rows(&record.draft.definition) {
                            div { class: "me-row", key: "{row.id}",
                                span { "{row.title}" }
                                span { class: "me-muted", "{row.id} · {row.route} · {row.detail}" }
                            }
                        }
                        for row in workspace_node_rows(&record.draft.definition) {
                            div { class: "me-row", key: "{row.id}",
                                span { "{row.component}" }
                                span { class: "me-muted", "{row.page_id} · {row.id} · {row.detail}" }
                            }
                        }
                        p { class: "me-muted", "Draft preview only — review before any separate publish step." }
                    }
                }
            }
            if let Some(done) = &gate_now {
                p { role: "status", "{gate_line(done)}" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PendingReviewPanel(port: Arc<dyn MenuEditorPort>) -> Element {
    let mut menu_id = use_signal(String::new);
    let mut load_intent = use_signal(|| None::<String>);
    let mut version_text = use_signal(String::new);
    let mut synced = use_signal(|| false);
    let mut decision = use_signal(|| "publish-approved".to_owned());
    let mut decide_intent = use_signal(|| None::<(String, ReviewInput)>);
    let mut decided = use_signal(|| None::<PublishGate>);
    let mut problem = use_signal(String::new);
    let mut decide_uncertain = use_signal(|| false);
    let mut live_port = use_signal(|| port.clone());
    let mut applied_port = use_signal(|| port.clone());
    let mut load_stamp = use_signal(|| 0u64);
    let mut decide_stamp = use_signal(|| 0u64);
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let load_result = use_resource(move || async move {
        let fetch = *load_stamp.read();
        let p = live_port.read().clone();
        match load_intent.read().clone() {
            Some(id) => (fetch, p.pending_review(&id).await.map(Some)),
            None => (fetch, Ok(None)),
        }
    });
    use_effect(move || match scoped(load_result.read().as_ref(), *load_stamp.read()) {
        Some(Ok(Some(pending))) => {
            if !*synced.read()
                && load_intent
                    .read()
                    .as_ref()
                    .is_some_and(|id| id == &pending.definition.id)
            {
                version_text.set(pending.gate.published_version.to_string());
                synced.set(true);
            }
        }
        Some(Ok(None)) => {}
        Some(Err(_)) => {}
        None => {}
    });
    let decide_result = use_resource(move || async move {
        let fetch = *decide_stamp.read();
        let p = live_port.read().clone();
        match decide_intent.read().clone() {
            Some((id, input)) => (fetch, p.review_decision(&id, &input).await.map(Some)),
            None => (fetch, Ok(None)),
        }
    });
    use_effect(move || match scoped(decide_result.read().as_ref(), *decide_stamp.read()) {
        Some(Ok(Some(done))) if decide_intent.read().is_some() => {
            decided.set(Some(done.clone()));
            problem.set(String::new());
            decide_uncertain.set(false);
            decide_intent.set(None);
        }
        Some(Ok(Some(_))) => {}
        Some(Ok(None)) => {
            if decide_intent.read().is_some() {
                decide_intent.set(None);
            }
        }
        Some(Err(error)) if decide_intent.read().is_some() => {
            problem.set(error_line(error));
            if outcome_unknown(error) {
                decide_uncertain.set(true);
            }
            decided.set(None);
            decide_intent.set(None);
        }
        Some(Err(_)) => {}
        None => {}
    });
    use_effect(move || {
        if Arc::ptr_eq(&applied_port.read().clone(), &live_port.read().clone()) {
            return;
        }
        applied_port.set(live_port.read().clone());
        let next = *load_stamp.read() + 1;
        load_stamp.set(next);
        let next = *decide_stamp.read() + 1;
        decide_stamp.set(next);
        load_intent.set(None);
        decide_intent.set(None);
        decided.set(None);
        version_text.set(String::new());
        synced.set(false);
        decision.set("publish-approved".to_owned());
        problem.set(String::new());
        decide_uncertain.set(false);
        let mut r = load_result;
        r.restart();
        let mut r = decide_result;
        r.restart();
    });
    let load_submit = Callback::new(move |_: MouseEvent| {
        if load_intent.read().is_some() && load_result.read().is_none() {
            return;
        }
        let id = menu_id.read().trim().to_owned();
        if id.is_empty() {
            return;
        }
        synced.set(false);
        decided.set(None);
        problem.set(String::new());
        load_intent.set(Some(id));
        let next = *load_stamp.read() + 1;
        load_stamp.set(next);
        let mut r = load_result;
        r.restart();
    });
    let retry_load = Callback::new(move |_: ()| {
        if load_intent.read().is_some() && load_result.read().is_none() {
            return;
        }
        let next = *load_stamp.read() + 1;
        load_stamp.set(next);
        let mut r = load_result;
        r.restart();
    });
    let decide_submit = Callback::new(move |_: MouseEvent| {
        if !mutation_ready(*decide_uncertain.read(), decide_intent.read().is_some()) {
            return;
        }
        let id = match load_intent.read().clone() {
            Some(id) => id,
            None => return,
        };
        if !review_bound(&menu_id.read(), &id) {
            problem.set(
                "Load the pending review for this menu before recording a decision.".to_owned(),
            );
            decided.set(None);
            return;
        }
        let loaded_now = load_result.read();
        if let Some(Ok(Some(pending))) = scoped(loaded_now.as_ref(), *load_stamp.read()) {
            if protected_core_definition(&pending.definition) {
                problem.set(CORE_BINDING_TEXT.to_owned());
                decided.set(None);
                return;
            }
        }
        let version = match parse_version(&version_text.read()) {
            Ok(value) => value,
            Err(message) => {
                problem.set(message);
                decided.set(None);
                return;
            }
        };
        problem.set(String::new());
        decided.set(None);
        decide_intent.set(Some((
            id,
            ReviewInput {
                decision: decision.read().clone(),
                version_in_use: version,
            },
        )));
        let next = *decide_stamp.read() + 1;
        decide_stamp.set(next);
        let mut r = decide_result;
        r.restart();
    });
    let menu_now = menu_id.read().clone();
    let version_now = version_text.read().clone();
    let decision_now = decision.read().clone();
    let decided_now = decided.read().clone();
    let problem_now = problem.read().clone();
    let load_busy = load_intent.read().is_some() && load_result.read().is_none();
    let decide_busy = decide_intent.read().is_some() && decide_result.read().is_none();
    let decide_blocked = *decide_uncertain.read();
    let loaded_now = load_result.read();
    let loaded = scoped(loaded_now.as_ref(), *load_stamp.read());
    rsx! {
        div { class: "me-card",
            h2 { "Pending menu review" }
            p { class: "me-muted", "Load the pending review for one menu, then record an approval or denial decision." }
            if !problem_now.is_empty() {
                p { class: "me-error", role: "alert", "{problem_now}" }
            }
            if decide_blocked {
                div { class: "me-actions",
                    p { class: "me-error", role: "alert", "{UNKNOWN_TEXT}" }
                    button {
                        class: "me-btn me-btn-ghost",
                        onclick: move |_| decide_uncertain.set(false),
                        "I verified it was not recorded"
                    }
                }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-review-menu", "Menu ID" }
                input {
                    id: "me-review-menu",
                    class: "me-input",
                    r#type: "text",
                    placeholder: "Supplementary menu ID",
                    value: "{menu_now}",
                    disabled: load_busy,
                    oninput: move |evt| menu_id.set(evt.value()),
                }
            }
            div { class: "me-actions",
                button {
                    class: "me-btn",
                    disabled: load_busy || menu_now.trim().is_empty(),
                    onclick: load_submit,
                    "Load pending review"
                }
            }
            match view(loaded) {
                View::Wait => rsx! {
                    p { class: "me-muted", "Enter a menu ID and load its pending review." }
                },
                View::Fail(error) => fail_block(error, retry_load),
                View::Ready(pending) => rsx! {
                    match pending {
                        Some(review) if protected_core_definition(&review.definition) => rsx! {
                            p { class: "me-error", role: "alert", "{CORE_BINDING_TEXT}" }
                        },
                        Some(review) if review_bound(&menu_now, &review.definition.id) => rsx! {
                            p { class: "me-muted", "{definition_line(&review.definition)}" }
                            {field_rows(&review.definition)}
                            p { role: "status", "{gate_line(&review.gate)}" }
                            div { class: "me-field",
                                label { class: "me-label", r#for: "me-review-decision", "Review decision" }
                                select {
                                    id: "me-review-decision",
                                    class: "me-input",
                                    disabled: decide_busy,
                                    onchange: move |evt| decision.set(evt.value()),
                                    for opt in REVIEW_DECISIONS {
                                        option { value: "{opt}", selected: decision_now == opt, "{opt}" }
                                    }
                                }
                            }
                            div { class: "me-field",
                                label { class: "me-label", r#for: "me-review-version", "Version in use" }
                                input {
                                    id: "me-review-version",
                                    class: "me-input",
                                    r#type: "number",
                                    min: "0",
                                    value: "{version_now}",
                                    disabled: decide_busy,
                                    oninput: move |evt| version_text.set(evt.value()),
                                }
                            }
                            div { class: "me-actions",
                                button {
                                    class: "me-btn",
                                    disabled: decide_busy || decide_blocked,
                                    onclick: decide_submit,
                                    if decide_busy { "Saving decision…" } else { "Record decision" }
                                }
                            }
                        },
                        Some(_) => rsx! {
                            p { class: "me-muted", "Load the pending review for the menu shown above." }
                        },
                        None => rsx! {
                            p { class: "me-muted", "Enter a menu ID and load its pending review." }
                        },
                    }
                },
            }
            if let Some(done) = &decided_now {
                p { role: "status", "{gate_line(done)}" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PermissionImpactPanel(port: Arc<dyn MenuEditorPort>) -> Element {
    let mut menu_id = use_signal(String::new);
    let mut definition_json = use_signal(String::new);
    let mut intent = use_signal(|| None::<(String, PermissionImpactInput)>);
    let mut impact = use_signal(|| None::<PermissionImpact>);
    let mut problem = use_signal(String::new);
    let mut live_port = use_signal(|| port.clone());
    let mut applied_port = use_signal(|| port.clone());
    let mut impact_stamp = use_signal(|| 0u64);
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let impact_result = use_resource(move || async move {
        let fetch = *impact_stamp.read();
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some((id, input)) => (fetch, p.permission_impact(&id, &input).await.map(Some)),
            None => (fetch, Ok(None)),
        }
    });
    use_effect(move || match scoped(impact_result.read().as_ref(), *impact_stamp.read()) {
        Some(Ok(Some(done))) if intent.read().is_some() => {
            impact.set(Some(done.clone()));
            problem.set(String::new());
            intent.set(None);
        }
        Some(Ok(Some(_))) => {}
        Some(Ok(None)) => {
            if intent.read().is_some() {
                intent.set(None);
            }
        }
        Some(Err(error)) if intent.read().is_some() => {
            problem.set(error_line(error));
            impact.set(None);
            intent.set(None);
        }
        Some(Err(_)) => {}
        None => {}
    });
    use_effect(move || {
        if Arc::ptr_eq(&applied_port.read().clone(), &live_port.read().clone()) {
            return;
        }
        applied_port.set(live_port.read().clone());
        let next = *impact_stamp.read() + 1;
        impact_stamp.set(next);
        intent.set(None);
        impact.set(None);
        problem.set(String::new());
        let mut r = impact_result;
        r.restart();
    });
    let submit = Callback::new(move |_: MouseEvent| {
        if intent.read().is_some() {
            return;
        }
        let id = menu_id.read().trim().to_owned();
        if id.is_empty() {
            problem.set("Provide the supplementary menu ID.".to_owned());
            impact.set(None);
            return;
        }
        let definition: serde_json::Value = match serde_json::from_str(&definition_json.read()) {
            Ok(value) => value,
            Err(_) => {
                problem.set("Paste a valid menu definition as JSON.".to_owned());
                impact.set(None);
                return;
            }
        };
        if core_bound_value(&definition) {
            problem.set(CORE_BINDING_TEXT.to_owned());
            impact.set(None);
            return;
        }
        problem.set(String::new());
        impact.set(None);
        intent.set(Some((
            id,
            PermissionImpactInput { definition },
        )));
        let next = *impact_stamp.read() + 1;
        impact_stamp.set(next);
        let mut r = impact_result;
        r.restart();
    });
    let menu_now = menu_id.read().clone();
    let definition_now = definition_json.read().clone();
    let impact_now = impact.read().clone();
    let problem_now = problem.read().clone();
    let busy = intent.read().is_some() && impact_result.read().is_none();
    rsx! {
        div { class: "me-card",
            h2 { "Menu permission impact" }
            p { class: "me-muted", "Compare a draft menu definition with the published version before publishing. Shows which fields change read, write, or export access, who loses access, and how many stored records use an affected field." }
            if !problem_now.is_empty() {
                p { class: "me-error", role: "alert", "{problem_now}" }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-impact-menu", "Menu ID" }
                input {
                    id: "me-impact-menu",
                    class: "me-input",
                    r#type: "text",
                    placeholder: "Supplementary menu ID",
                    value: "{menu_now}",
                    disabled: busy,
                    oninput: move |evt| menu_id.set(evt.value()),
                }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-impact-definition", "Draft definition (JSON)" }
                textarea {
                    id: "me-impact-definition",
                    class: "me-input me-area",
                    placeholder: "Draft menu definition JSON",
                    value: "{definition_now}",
                    disabled: busy,
                    oninput: move |evt| definition_json.set(evt.value()),
                }
            }
            div { class: "me-actions",
                button {
                    class: "me-btn",
                    disabled: busy,
                    onclick: submit,
                    if busy { "Checking…" } else { "Check permission impact" }
                }
            }
            if let Some(done) = &impact_now {
                div { role: "status",
                    p { "{impact_headline(done)}" }
                    p { "Reasons: {impact_reasons_line(done)}" }
                    p { "Affected fields: {affected_fields_line(done)}" }
                    p { "{impact_records_line(done)}" }
                    h3 { "Denied by this change" }
                    if done.denied_by_change.is_empty() {
                        p { class: "me-muted", "Nothing loses access." }
                    } else {
                        ul {
                            for change in done.denied_by_change.clone() {
                                li { key: "{change.field}-{change.action}", "{access_change_line(&change, false)}" }
                            }
                        }
                    }
                    h3 { "Gained by this change" }
                    if done.gained_by_change.is_empty() {
                        p { class: "me-muted", "Nothing gains access." }
                    } else {
                        ul {
                            for change in done.gained_by_change.clone() {
                                li { key: "{change.field}-{change.action}", "{access_change_line(&change, true)}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn submission_aria(id: &str, invalid: bool) -> (String, String, String) {
    let hint = format!("{id}-hint");
    let error = format!("{id}-error");
    let describedby = if invalid {
        format!("{hint} {error}")
    } else {
        hint.clone()
    };
    (hint, error, describedby)
}

fn submission_control(
    spec: SubmissionFieldSpec,
    current: String,
    busy: bool,
    on_change: Callback<(String, String)>,
) -> Element {
    let id = format!("me-sub-{}", spec.name);
    let detail = submission_detail(&spec);
    let problem = field_value_error(&spec, &current);
    let invalid = problem.is_some();
    let (hint_id, error_id, describedby) = submission_aria(&id, invalid);
    let name = spec.name.clone();
    let label = spec.label.clone();
    match spec.kind.as_str() {
        "boolean" => {
            let picked = current.clone();
            rsx! {
                div { class: "me-field", key: "{spec.name}",
                    label { class: "me-label", r#for: "{id}", "{label}" }
                    select {
                        id: "{id}",
                        class: "me-input",
                        disabled: busy,
                        aria_invalid: invalid,
                        aria_describedby: "{describedby}",
                        onchange: move |evt| on_change.call((name.clone(), evt.value())),
                        option { value: "", selected: picked.is_empty(), "Not set" }
                        option { value: "true", selected: picked == "true", "true" }
                        option { value: "false", selected: picked == "false", "false" }
                    }
                    span { id: "{hint_id}", class: "me-muted", "{detail}" }
                    if let Some(message) = &problem {
                        p { id: "{error_id}", class: "me-error", "{message}" }
                    }
                }
            }
        }
        "number" | "money" => rsx! {
            div { class: "me-field", key: "{spec.name}",
                label { class: "me-label", r#for: "{id}", "{label}" }
                input {
                    id: "{id}",
                    class: "me-input",
                    r#type: "number",
                    step: "1",
                    value: "{current}",
                    disabled: busy,
                    aria_invalid: invalid,
                    aria_describedby: "{describedby}",
                    oninput: move |evt| on_change.call((name.clone(), evt.value())),
                }
                span { id: "{hint_id}", class: "me-muted", "{detail}" }
                if let Some(message) = &problem {
                    p { id: "{error_id}", class: "me-error", "{message}" }
                }
            }
        },
        "date" => rsx! {
            div { class: "me-field", key: "{spec.name}",
                label { class: "me-label", r#for: "{id}", "{label}" }
                input {
                    id: "{id}",
                    class: "me-input",
                    r#type: "date",
                    value: "{current}",
                    disabled: busy,
                    aria_invalid: invalid,
                    aria_describedby: "{describedby}",
                    oninput: move |evt| on_change.call((name.clone(), evt.value())),
                }
                span { id: "{hint_id}", class: "me-muted", "{detail}" }
                if let Some(message) = &problem {
                    p { id: "{error_id}", class: "me-error", "{message}" }
                }
            }
        },
        _ => rsx! {
            div { class: "me-field", key: "{spec.name}",
                label { class: "me-label", r#for: "{id}", "{label}" }
                input {
                    id: "{id}",
                    class: "me-input",
                    r#type: "text",
                    placeholder: "{label}",
                    value: "{current}",
                    disabled: busy,
                    aria_invalid: invalid,
                    aria_describedby: "{describedby}",
                    oninput: move |evt| on_change.call((name.clone(), evt.value())),
                }
                span { id: "{hint_id}", class: "me-muted", "{detail}" }
                if let Some(message) = &problem {
                    p { id: "{error_id}", class: "me-error", "{message}" }
                }
            }
        },
    }
}

#[allow(non_snake_case)]
pub fn SubmissionsPanel(port: Arc<dyn MenuEditorPort>) -> Element {
    let mut menu_id = use_signal(String::new);
    let mut version_text = use_signal(String::new);
    let mut definition_json = use_signal(String::new);
    let mut specs = use_signal(Vec::<SubmissionFieldSpec>::new);
    let mut typed = use_signal(BTreeMap::<String, String>::new);
    let mut drawer_open = use_signal(|| false);
    let mut submit_intent = use_signal(|| None::<(String, SubmissionInput)>);
    let mut receipt = use_signal(|| None::<SubmissionReceipt>);
    let mut list_intent = use_signal(|| None::<(String, i64)>);
    let mut rows = use_signal(Vec::<SubmissionRow>::new);
    let mut problem = use_signal(String::new);
    let mut submit_uncertain = use_signal(|| false);
    let mut loaded_definition = use_signal(String::new);
    let mut live_port = use_signal(|| port.clone());
    let mut applied_port = use_signal(|| port.clone());
    let mut submit_stamp = use_signal(|| 0u64);
    let mut list_stamp = use_signal(|| 0u64);
    let mut workspace_text = use_signal(String::new);
    let mut form_text = use_signal(String::new);
    let mut document_version_text = use_signal(String::new);
    let mut workspace_intent = use_signal(|| None::<WorkspaceSubmissionInput>);
    let mut workspace_receipt = use_signal(|| None::<SubmissionReceipt>);
    let mut workspace_uncertain = use_signal(|| false);
    let mut workspace_nonce = use_signal(String::new);
    let mut loaded_state = use_signal(String::new);
    let mut workspace_stamp = use_signal(|| 0u64);
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let submit_result = use_resource(move || async move {
        let fetch = *submit_stamp.read();
        let p = live_port.read().clone();
        match submit_intent.read().clone() {
            Some((id, input)) => (fetch, p.submit(&id, &input).await.map(Some)),
            None => (fetch, Ok(None)),
        }
    });
    use_effect(move || match scoped(submit_result.read().as_ref(), *submit_stamp.read()) {
        Some(Ok(Some(done))) if submit_intent.read().is_some() => {
            receipt.set(Some(done.clone()));
            problem.set(String::new());
            submit_uncertain.set(false);
            drawer_open.set(false);
            submit_intent.set(None);
        }
        Some(Ok(Some(_))) => {}
        Some(Ok(None)) => {
            if submit_intent.read().is_some() {
                submit_intent.set(None);
            }
        }
        Some(Err(error)) if submit_intent.read().is_some() => {
            problem.set(error_line(error));
            if outcome_unknown(error) {
                submit_uncertain.set(true);
            }
            receipt.set(None);
            submit_intent.set(None);
        }
        Some(Err(_)) => {}
        None => {}
    });
    let workspace_result = use_resource(move || async move {
        let fetch = *workspace_stamp.read();
        let p = live_port.read().clone();
        match workspace_intent.read().clone() {
            Some(input) => (fetch, p.submit_workspace_form(&input).await.map(Some)),
            None => (fetch, Ok(None)),
        }
    });
    use_effect(move || match scoped(workspace_result.read().as_ref(), *workspace_stamp.read()) {
        Some(Ok(Some(done))) if workspace_intent.read().is_some() => {
            workspace_receipt.set(Some(done.clone()));
            problem.set(String::new());
            workspace_uncertain.set(false);
            workspace_nonce.set(String::new());
            workspace_intent.set(None);
        }
        Some(Ok(Some(_))) => {}
        Some(Ok(None)) => {
            if workspace_intent.read().is_some() {
                workspace_intent.set(None);
            }
        }
        Some(Err(error)) if workspace_intent.read().is_some() => {
            problem.set(error_line(error));
            if outcome_unknown(error) {
                workspace_uncertain.set(true);
            }
            let current = workspace_nonce.read().clone();
            workspace_nonce.set(nonce_after_workspace_error(&current, error));
            workspace_receipt.set(None);
            workspace_intent.set(None);
        }
        Some(Err(_)) => {}
        None => {}
    });
    let list_result = use_resource(move || async move {
        let fetch = *list_stamp.read();
        let p = live_port.read().clone();
        match list_intent.read().clone() {
            Some((id, version)) => (fetch, p.list_submissions(&id, version).await.map(Some)),
            None => (fetch, Ok(None)),
        }
    });
    use_effect(move || match scoped(list_result.read().as_ref(), *list_stamp.read()) {
        Some(Ok(Some(found))) if list_intent.read().is_some() => {
            rows.set(found.clone());
            problem.set(String::new());
            list_intent.set(None);
        }
        Some(Ok(Some(_))) => {}
        Some(Ok(None)) => {
            if list_intent.read().is_some() {
                list_intent.set(None);
            }
        }
        Some(Err(error)) if list_intent.read().is_some() => {
            problem.set(error_line(error));
            rows.set(Vec::new());
            list_intent.set(None);
        }
        Some(Err(_)) => {}
        None => {}
    });
    use_effect(move || {
        if Arc::ptr_eq(&applied_port.read().clone(), &live_port.read().clone()) {
            return;
        }
        applied_port.set(live_port.read().clone());
        let next = *submit_stamp.read() + 1;
        submit_stamp.set(next);
        let next = *list_stamp.read() + 1;
        list_stamp.set(next);
        let next = *workspace_stamp.read() + 1;
        workspace_stamp.set(next);
        submit_intent.set(None);
        list_intent.set(None);
        workspace_intent.set(None);
        receipt.set(None);
        workspace_receipt.set(None);
        rows.set(Vec::new());
        specs.set(Vec::new());
        typed.set(BTreeMap::new());
        loaded_definition.set(String::new());
        loaded_state.set(String::new());
        workspace_nonce.set(String::new());
        drawer_open.set(false);
        problem.set(String::new());
        submit_uncertain.set(false);
        workspace_uncertain.set(false);
        let mut r = submit_result;
        r.restart();
        let mut r = list_result;
        r.restart();
        let mut r = workspace_result;
        r.restart();
    });
    let set_value = Callback::new(move |(name, value): (String, String)| {
        typed.write().insert(name, value);
    });
    let load_definition = Callback::new(move |_: MouseEvent| {
        let parsed: Result<serde_json::Value, _> = serde_json::from_str(&definition_json.read());
        let value = match parsed {
            Ok(value) => value,
            Err(_) => {
                problem.set("Published menu definition is not valid JSON.".to_owned());
                specs.set(Vec::new());
                typed.set(BTreeMap::new());
                loaded_definition.set(String::new());
                loaded_state.set(String::new());
                receipt.set(None);
                workspace_receipt.set(None);
                return;
            }
        };
        match parse_definition(&value) {
            Ok(loaded) => {
                if protected_core_definition(&loaded) {
                    problem.set(CORE_BINDING_TEXT.to_owned());
                    specs.set(Vec::new());
                    typed.set(BTreeMap::new());
                    loaded_definition.set(String::new());
                    loaded_state.set(String::new());
                    receipt.set(None);
                    workspace_receipt.set(None);
                    return;
                }
                let roles = BTreeSet::new();
                let found = submission_fields(&loaded, &roles, false);
                let mut seeded = BTreeMap::new();
                for spec in &found {
                    if let Some(default) = &spec.default_text {
                        seeded.insert(spec.name.clone(), default.clone());
                    }
                }
                specs.set(found);
                typed.set(seeded);
                loaded_definition.set(definition_json.read().clone());
                loaded_state.set(loaded.state.clone());
                drawer_open.set(false);
                receipt.set(None);
                workspace_receipt.set(None);
                problem.set(String::new());
            }
            Err(error) => {
                problem.set(error_line(&error));
                specs.set(Vec::new());
                typed.set(BTreeMap::new());
                loaded_definition.set(String::new());
                loaded_state.set(String::new());
                receipt.set(None);
                workspace_receipt.set(None);
            }
        }
    });
    let submit = Callback::new(move |_: MouseEvent| {
        if !mutation_ready(*submit_uncertain.read(), submit_intent.read().is_some()) {
            return;
        }
        if workspace_intent.read().is_some() {
            return;
        }
        let id = menu_id.read().trim().to_owned();
        if id.is_empty() {
            problem.set("Provide the supplementary menu ID.".to_owned());
            receipt.set(None);
            return;
        }
        let version = match parse_version(&version_text.read()) {
            Ok(value) if value >= 1 => value,
            Ok(_) => {
                problem.set("Provide the published supplementary menu version.".to_owned());
                receipt.set(None);
                return;
            }
            Err(message) => {
                problem.set(message);
                receipt.set(None);
                return;
            }
        };
        let loaded = specs.read().clone();
        if loaded.is_empty() {
            problem.set(
                "Load a published menu definition with permitted fields before submitting."
                    .to_owned(),
            );
            receipt.set(None);
            return;
        }
        if !specs_current(&loaded_definition.read(), &definition_json.read()) {
            problem.set(
                "Load the published menu definition for these fields before submitting."
                    .to_owned(),
            );
            specs.set(Vec::new());
            typed.set(BTreeMap::new());
            loaded_definition.set(String::new());
            drawer_open.set(false);
            receipt.set(None);
            return;
        }
        let values = match build_submission_values(&loaded, &typed.read()) {
            Ok(value) => value,
            Err(message) => {
                problem.set(message);
                receipt.set(None);
                return;
            }
        };
        problem.set(String::new());
        receipt.set(None);
        submit_intent.set(Some((
            id,
            SubmissionInput {
                expected_version: version,
                values,
            },
        )));
        let next = *submit_stamp.read() + 1;
        submit_stamp.set(next);
        let mut r = submit_result;
        r.restart();
    });
    let workspace_submit = Callback::new(move |_: MouseEvent| {
        if !mutation_ready(*workspace_uncertain.read(), workspace_intent.read().is_some()) {
            return;
        }
        if submit_intent.read().is_some() {
            return;
        }
        let (workspace, form) = match workspace_target(&workspace_text.read(), &form_text.read()) {
            Some(target) => target,
            None => {
                problem.set(
                    "Provide the workspace and form for the published supplementary form."
                        .to_owned(),
                );
                workspace_receipt.set(None);
                return;
            }
        };
        let version = match parse_version(&version_text.read()) {
            Ok(value) if value >= 1 => value,
            Ok(_) => {
                problem.set("Provide the published supplementary menu version.".to_owned());
                workspace_receipt.set(None);
                return;
            }
            Err(message) => {
                problem.set(message);
                workspace_receipt.set(None);
                return;
            }
        };
        let document_version = match parse_version(&document_version_text.read()) {
            Ok(value) if value >= 1 => value,
            _ => {
                problem.set("Provide the workspace document version.".to_owned());
                workspace_receipt.set(None);
                return;
            }
        };
        if loaded_state.read().as_str() != "published" {
            problem.set(
                "Load the published supplementary menu definition before submitting the workspace form."
                    .to_owned(),
            );
            workspace_receipt.set(None);
            return;
        }
        let loaded = specs.read().clone();
        if loaded.is_empty() {
            problem.set(
                "Load a published menu definition with permitted fields before submitting."
                    .to_owned(),
            );
            workspace_receipt.set(None);
            return;
        }
        if !specs_current(&loaded_definition.read(), &definition_json.read()) {
            problem.set(
                "Load the published menu definition for these fields before submitting."
                    .to_owned(),
            );
            specs.set(Vec::new());
            typed.set(BTreeMap::new());
            loaded_definition.set(String::new());
            loaded_state.set(String::new());
            drawer_open.set(false);
            workspace_receipt.set(None);
            return;
        }
        let values = match build_submission_values(&loaded, &typed.read()) {
            Ok(value) => value,
            Err(message) => {
                problem.set(message);
                workspace_receipt.set(None);
                return;
            }
        };
        let stored = workspace_nonce.read().clone();
        let nonce = if workspace_nonce_ok(&stored) {
            stored
        } else {
            match mint_workspace_nonce() {
                Some(minted) => minted,
                None => {
                    problem.set(
                        "Workspace submission nonce is unavailable. Try again.".to_owned(),
                    );
                    workspace_receipt.set(None);
                    return;
                }
            }
        };
        workspace_nonce.set(nonce.clone());
        problem.set(String::new());
        workspace_receipt.set(None);
        workspace_intent.set(Some(WorkspaceSubmissionInput {
            workspace,
            form,
            expected_menu_version: version,
            expected_document_version: document_version,
            values,
            nonce,
        }));
        let next = *workspace_stamp.read() + 1;
        workspace_stamp.set(next);
        let mut r = workspace_result;
        r.restart();
    });
    let list_submit = Callback::new(move |_: MouseEvent| {
        if list_intent.read().is_some() {
            return;
        }
        let id = menu_id.read().trim().to_owned();
        if id.is_empty() {
            problem.set("Provide the supplementary menu ID.".to_owned());
            rows.set(Vec::new());
            return;
        }
        let version = match parse_version(&version_text.read()) {
            Ok(value) if value >= 1 => value,
            Ok(_) => {
                problem.set("Provide the published supplementary menu version.".to_owned());
                rows.set(Vec::new());
                return;
            }
            Err(message) => {
                problem.set(message);
                rows.set(Vec::new());
                return;
            }
        };
        problem.set(String::new());
        rows.set(Vec::new());
        list_intent.set(Some((id, version)));
        let next = *list_stamp.read() + 1;
        list_stamp.set(next);
        let mut r = list_result;
        r.restart();
    });
    let menu_now = menu_id.read().clone();
    let version_now = version_text.read().clone();
    let definition_now = definition_json.read().clone();
    let specs_now = specs.read().clone();
    let typed_now = typed.read().clone();
    let drawer_now = *drawer_open.read();
    let long_now = long_submission_form(specs_now.len());
    let ready_now = submission_ready(&specs_now, &typed_now);
    let receipt_now = receipt.read().clone();
    let rows_now = rows.read().clone();
    let problem_now = problem.read().clone();
    let submit_busy = submit_intent.read().is_some() && submit_result.read().is_none();
    let list_busy = list_intent.read().is_some() && list_result.read().is_none();
    let submit_blocked = *submit_uncertain.read();
    let workspace_now = workspace_text.read().clone();
    let form_now = form_text.read().clone();
    let document_version_now = document_version_text.read().clone();
    let workspace_receipt_now = workspace_receipt.read().clone();
    let workspace_busy = workspace_intent.read().is_some() && workspace_result.read().is_none();
    let workspace_blocked = *workspace_uncertain.read();
    let loaded_state_now = loaded_state.read().clone();
    let workspace_ready_now = workspace_form_ready(
        loaded_state_now == "published",
        workspace_target(&workspace_now, &form_now).as_ref(),
        &document_version_now,
    );
    rsx! {
        div { class: "me-card",
            h2 { "Menu submissions" }
            p { class: "me-muted", "Submit values for the published menu version, then list the recorded submissions for that version." }
            if !problem_now.is_empty() {
                p { class: "me-error", role: "alert", "{problem_now}" }
            }
            if submit_blocked {
                div { class: "me-actions",
                    p { class: "me-error", role: "alert", "{UNKNOWN_TEXT}" }
                    button {
                        class: "me-btn me-btn-ghost",
                        onclick: move |_| submit_uncertain.set(false),
                        "I verified it was not recorded"
                    }
                }
            }
            if workspace_blocked {
                div { class: "me-actions",
                    p { class: "me-error", role: "alert", "{UNKNOWN_TEXT}" }
                    button {
                        class: "me-btn me-btn-ghost",
                        onclick: move |_| workspace_uncertain.set(false),
                        "I verified it was not recorded"
                    }
                }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-submit-menu", "Menu ID" }
                input {
                    id: "me-submit-menu",
                    class: "me-input",
                    r#type: "text",
                    placeholder: "Supplementary menu ID",
                    value: "{menu_now}",
                    disabled: submit_busy || workspace_busy || list_busy,
                    oninput: move |evt| menu_id.set(evt.value()),
                }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-submit-version", "Published version" }
                input {
                    id: "me-submit-version",
                    class: "me-input",
                    r#type: "number",
                    min: "1",
                    value: "{version_now}",
                    disabled: submit_busy || workspace_busy || list_busy,
                    oninput: move |evt| version_text.set(evt.value()),
                }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-submit-workspace", "Workspace ID" }
                input {
                    id: "me-submit-workspace",
                    class: "me-input",
                    r#type: "text",
                    placeholder: "Workspace ID for the workspace form",
                    value: "{workspace_now}",
                    disabled: submit_busy || workspace_busy || list_busy,
                    oninput: move |evt| workspace_text.set(evt.value()),
                }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-submit-form", "Form ID" }
                input {
                    id: "me-submit-form",
                    class: "me-input",
                    r#type: "text",
                    placeholder: "Form ID for the workspace form",
                    value: "{form_now}",
                    disabled: submit_busy || workspace_busy || list_busy,
                    oninput: move |evt| form_text.set(evt.value()),
                }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-submit-document-version", "Workspace document version" }
                input {
                    id: "me-submit-document-version",
                    class: "me-input",
                    r#type: "number",
                    min: "1",
                    value: "{document_version_now}",
                    disabled: submit_busy || workspace_busy || list_busy,
                    oninput: move |evt| document_version_text.set(evt.value()),
                }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-submit-definition", "Published menu definition JSON" }
                textarea {
                    id: "me-submit-definition",
                    class: "me-input me-area",
                    placeholder: "Published supplementary menu definition JSON",
                    value: "{definition_now}",
                    disabled: submit_busy || workspace_busy || list_busy,
                    oninput: move |evt| {
                        definition_json.set(evt.value());
                        if !specs.read().is_empty()
                            && !specs_current(
                                &loaded_definition.read(),
                                &definition_json.read(),
                            )
                        {
                            specs.set(Vec::new());
                            typed.set(BTreeMap::new());
                            loaded_definition.set(String::new());
                            loaded_state.set(String::new());
                            drawer_open.set(false);
                            receipt.set(None);
                            workspace_receipt.set(None);
                        }
                    },
                }
            }
            div { class: "me-actions",
                button {
                    class: "me-btn me-btn-ghost",
                    disabled: submit_busy || workspace_busy || list_busy || definition_now.trim().is_empty(),
                    onclick: load_definition,
                    "Load permitted fields"
                }
            }
            p { class: "me-muted", "Only fields your role permits are shown. The server checks permission, version, and values again when you submit." }
            if specs_now.is_empty() {
                p { class: "me-muted", "No permitted fields loaded yet. Load the published menu definition above to fill in its fields." }
            }
            if long_now {
                div { class: "me-actions",
                    button {
                        class: "me-btn me-btn-ghost",
                        disabled: specs_now.is_empty(),
                        onclick: move |_| drawer_open.set(true),
                        "Open submission form"
                    }
                }
                if drawer_now {
                    div { class: "me-drawer", role: "dialog",
                        div { class: "me-actions",
                            strong { "Submission form" }
                            button {
                                class: "me-btn me-btn-ghost",
                                onclick: move |_| drawer_open.set(false),
                                "Close"
                            }
                        }
                        if !problem_now.is_empty() {
                            p { class: "me-error", role: "alert", "{problem_now}" }
                        }
                        for spec in specs_now.clone() {
                            {
                                let current = typed_now.get(&spec.name).cloned().unwrap_or_default();
                                submission_control(spec, current, submit_busy || workspace_busy || list_busy, set_value.clone())
                            }
                        }
                        div { class: "me-actions",
                            button {
                                class: "me-btn",
                                disabled: submit_busy || workspace_busy || submit_blocked || list_busy || !ready_now,
                                onclick: submit.clone(),
                                if submit_busy { "Submitting…" } else { "Submit values" }
                            }
                        }
                    }
                }
            } else {
                for spec in specs_now.clone() {
                    {
                        let current = typed_now.get(&spec.name).cloned().unwrap_or_default();
                        submission_control(spec, current, submit_busy || workspace_busy || list_busy, set_value.clone())
                    }
                }
            }
            div { class: "me-actions",
                button {
                    class: "me-btn",
                    disabled: submit_busy || workspace_busy || submit_blocked || list_busy || !ready_now,
                    onclick: submit,
                    if submit_busy { "Submitting…" } else { "Submit values" }
                }
                button {
                    class: "me-btn me-btn-ghost",
                    disabled: workspace_busy || workspace_blocked || submit_busy || list_busy || !ready_now || !workspace_ready_now,
                    onclick: workspace_submit,
                    if workspace_busy { "Submitting workspace form…" } else { "Submit workspace form" }
                }
                button {
                    class: "me-btn me-btn-ghost",
                    disabled: submit_busy || workspace_busy || list_busy,
                    onclick: list_submit,
                    if list_busy { "Loading…" } else { "List submissions" }
                }
            }
            if !specs_now.is_empty() && !ready_now {
                p { class: "me-muted", "Complete the required fields within their published constraints to submit." }
            }
            if let Some(done) = &receipt_now {
                p { role: "status", "{receipt_line(done)}" }
            }
            if let Some(done) = &workspace_receipt_now {
                p { role: "status", "Workspace form {receipt_line(done)}" }
            }
            for line in submission_rows(&rows_now) {
                div { class: "me-row", key: "{line.id}",
                    span { "{line.head}" }
                    span { class: "me-muted", "{line.values}" }
                }
            }
        }
    }
}

pub fn invocation_line(row: &InvocationEvidence) -> String {
    format!("{} · {}", row.outcome, row.turn_id)
}

pub fn InvocationEvidencePanel(port: Arc<dyn MenuEditorPort>) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let mut applied_port = use_signal(|| port.clone());
    let mut stamp = use_signal(|| 0u64);
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let result = use_resource(move || async move {
        let fetch = *stamp.read();
        let p = live_port.read().clone();
        (fetch, p.invocation_evidence().await)
    });
    use_effect(move || {
        if Arc::ptr_eq(&applied_port.read().clone(), &live_port.read().clone()) {
            return;
        }
        applied_port.set(live_port.read().clone());
        let next = *stamp.read() + 1;
        stamp.set(next);
        let mut r = result;
        r.restart();
    });
    let refresh = Callback::new(move |_: MouseEvent| {
        let next = *stamp.read() + 1;
        stamp.set(next);
        let mut r = result;
        r.restart();
    });
    let current = result.read();
    let body = match scoped(current.as_ref(), *stamp.read()) {
        Some(Ok(rows)) => {
            let rows = rows.clone();
            if rows.is_empty() {
                rsx! {
                    p { class: "me-muted", "No invocation evidence yet." }
                }
            } else {
                rsx! {
                    for row in rows.iter() {
                        div { class: "me-row", key: "{row.id}",
                            span { "{invocation_line(row)}" }
                            span { class: "me-muted", "{row.created_at}" }
                        }
                    }
                }
            }
        }
        Some(Err(error)) => {
            let message = error_line(error);
            let retry = retryable(error);
            rsx! {
                p { class: "me-error", role: "alert", "{message}" }
                if retry {
                    button { class: "me-btn me-btn-ghost", onclick: refresh, "Retry" }
                }
            }
        }
        None => rsx! {
            p { class: "me-muted", "Loading invocation evidence…" }
        },
    };
    rsx! {
        section { class: "me-card", aria_label: "Invocation evidence",
            div { class: "me-row",
                h2 { "Recent invocation evidence" }
                button { class: "me-btn me-btn-ghost", onclick: refresh, "Refresh" }
            }
            p { class: "me-muted", "Immutable attributable agent activity for this Company." }
            {body}
        }
    }
}

#[derive(Clone)]
struct PortRef(Arc<dyn MenuEditorPort>);

impl PartialEq for PortRef {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn GenerateView(port: PortRef) -> Element {
    GeneratePanel(port.0)
}

#[component]
fn ReviewView(port: PortRef) -> Element {
    PendingReviewPanel(port.0)
}

#[component]
fn ImpactView(port: PortRef) -> Element {
    PermissionImpactPanel(port.0)
}

#[component]
fn SubmissionsView(port: PortRef) -> Element {
    SubmissionsPanel(port.0)
}

#[component]
fn EvidenceView(port: PortRef) -> Element {
    InvocationEvidencePanel(port.0)
}

#[allow(non_snake_case)]
pub fn MenuEditor(port: Arc<dyn MenuEditorPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "me-root", style { "{CSS}" }
            div {
                p { class: "me-muted", "Supplementary menus · {holding_slug}" }
                h1 { "Supplementary menu editor" }
            }
            GenerateView { port: PortRef(port.clone()) }
            ReviewView { port: PortRef(port.clone()) }
            ImpactView { port: PortRef(port.clone()) }
            SubmissionsView { port: PortRef(port.clone()) }
            EvidenceView { port: PortRef(port) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::{
        MenuDraftProvenance, MenuDraftRecord, MenuField, MenuFieldRule, MenuStorage,
        parse_definition,
    };

    fn field(name: &str, kind: &str) -> MenuField {
        MenuField {
            name: name.to_owned(),
            label: name.to_owned(),
            kind: kind.to_owned(),
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: format!("shift.{name}"),
        }
    }

    fn definition() -> MenuDefinition {
        let mut note = field("note", "text");
        note.label = "Note".to_owned();
        note.required = true;
        note.validation = Some(MenuFieldRule {
            min_length: Some(2),
            max_length: Some(9),
            min_value: None,
            max_value: None,
        });
        let mut amount = field("amount", "money");
        amount.label = "Amount".to_owned();
        amount.audience = vec!["managers".to_owned()];
        MenuDefinition {
            id: "shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version: 3,
            state: "draft".to_owned(),
            storage: MenuStorage {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![note, amount],
        }
    }

    #[test]
    fn error_line_surfaces_generation_permission_denial() {
        let denied = MenuEditorError::Forbidden(
            "MENU_GENERATION_PUBLISH_PERMISSION_REQUIRED: Generating a supplementary menu draft requires menu publish permission."
                .to_owned(),
        );
        let line = error_line(&denied);
        assert!(line.contains("MENU_GENERATION_PUBLISH_PERMISSION_REQUIRED"));
        assert!(line.contains("requires menu publish permission"));
        assert!(!retryable(&denied));
        assert!(retryable(&MenuEditorError::Unauthorized));
        assert!(retryable(&MenuEditorError::Unavailable("down".to_owned())));
        assert!(error_line(&MenuEditorError::Unauthorized).contains("Sign-in required"));
        assert!(error_line(&MenuEditorError::NotFound).contains("not found"));
    }

    #[test]
    fn unknown_outcome_blocks_mutation_until_verified() {
        assert!(outcome_unknown(&MenuEditorError::Unavailable(
            "down".to_owned()
        )));
        for error in [
            MenuEditorError::Unauthorized,
            MenuEditorError::Forbidden("no".to_owned()),
            MenuEditorError::NotFound,
            MenuEditorError::Conflict("stale".to_owned()),
            MenuEditorError::Invalid("bad".to_owned()),
        ] {
            assert!(!outcome_unknown(&error), "{error}");
        }
        assert!(mutation_ready(false, false));
        assert!(!mutation_ready(true, false));
        assert!(!mutation_ready(false, true));
        assert!(!mutation_ready(true, true));
        assert!(UNKNOWN_TEXT.contains("Outcome unknown"));
    }

    #[test]
    fn publish_verify_survives_generated_draft_clearing() {
        assert!(publish_verify_visible(true, false));
        assert!(publish_verify_visible(true, true));
        assert!(!publish_verify_visible(false, false));
        assert!(!publish_verify_visible(false, true));
    }

    #[test]
    fn draft_field_rows_render_only_returned_fields() {
        let rows = draft_field_rows(&definition());
        let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, vec!["note", "amount"]);
        assert_eq!(rows[0].label, "Note");
        assert!(rows[0].detail.contains("text"));
        assert!(rows[0].detail.contains("required"));
        assert!(rows[0].detail.contains("minLength 2"));
        assert!(rows[0].detail.contains("maxLength 9"));
        assert!(rows[1].detail.contains("money"));
        assert!(rows[1].detail.contains("audience managers"));
        let joined = rows
            .iter()
            .map(|row| format!("{} {}", row.name, row.detail))
            .collect::<Vec<_>>()
            .join(" ");
        for fabricated in ["companyId", "actorId", "hasPublishPermission", "funding"] {
            assert!(!joined.contains(fabricated), "fabricated {fabricated}");
        }
    }

    #[test]
    fn draft_rows_from_parsed_fixture_match_definition() {
        let parsed = parse_definition(&serde_json::json!({
            "id": "shift-record",
            "companyId": "company",
            "title": "Shift record",
            "version": 3,
            "state": "draft",
            "storage": {"collection": "ext_shift_records"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": true, "extensionField": "shift.note"}
            ]
        }))
        .expect("fixture definition");
        let rows = draft_field_rows(&parsed);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "note");
        assert_eq!(rows[0].detail, "text · required");
        assert_eq!(
            definition_line(&parsed),
            "Shift record · v3 · draft · ext_shift_records"
        );
    }

    #[test]
    fn funding_and_gate_lines_come_from_response() {
        let record = GenerationRecord {
            draft: MenuDraftRecord {
                definition: definition(),
                provenance: MenuDraftProvenance {
                    snapshot_id: "snap-1".to_owned(),
                    funding: "local".to_owned(),
                    provider: "prov".to_owned(),
                    model: "m1".to_owned(),
                    feature: "menu-generation".to_owned(),
                    connection_id: None,
                    revision: 3,
                    settings_version: 1,
                    source_version: 2,
                },
            },
            funding: "local".to_owned(),
            provider: "prov".to_owned(),
            model: "m1".to_owned(),
            input_tokens: 120,
            output_tokens: 45,
        };
        assert_eq!(
            funding_line(&record),
            "Funding local · prov · m1 · 120 input tokens · 45 output tokens"
        );
        let gate = PublishGate {
            outcome: "requires-review".to_owned(),
            reason: "awaiting-decision".to_owned(),
            decision: "pending".to_owned(),
            version_in_use: 2,
            has_publish_permission: true,
            actor_id: None,
            published_version: 2,
            draft_version: 3,
            impact_level: "medium".to_owned(),
            reasons: vec!["field-added".to_owned()],
        };
        let line = gate_line(&gate);
        assert!(line.contains("requires-review"));
        assert!(line.contains("awaiting-decision"));
        assert!(line.contains("published v2"));
        assert!(line.contains("draft v3"));
        assert!(line.contains("field-added"));
    }

    #[test]
    fn generate_ready_mirrors_server_bounds() {
        assert!(generate_ready("Draft a menu", "2"));
        assert!(generate_ready("Draft a menu", ""));
        assert!(generate_ready("Draft a menu", "0"));
        assert!(generate_ready("Draft a menu", "100"));
        assert!(!generate_ready("", "2"));
        assert!(!generate_ready("   ", "2"));
        assert!(!generate_ready("Draft a menu", "101"));
        assert!(!generate_ready("Draft a menu", "-1"));
        assert!(!generate_ready("Draft a menu", "many"));
        assert!(!generate_ready(&"x".repeat(4001), "2"));
        assert!(generate_ready(&"x".repeat(4000), "2"));
    }

    #[test]
    fn parse_count_and_version_bounds() {
        assert_eq!(parse_count(""), Ok(None));
        assert_eq!(parse_count("  "), Ok(None));
        assert_eq!(parse_count(" 3 "), Ok(Some(3)));
        assert!(parse_count("abc").is_err());
        assert!(parse_count("-1").is_err());
        assert!(parse_count("101").is_err());
        assert_eq!(parse_version("2"), Ok(2));
        assert_eq!(parse_version("0"), Ok(0));
        assert!(parse_version("").is_err());
        assert!(parse_version("-1").is_err());
        assert!(parse_version("v2").is_err());
    }

    #[test]
    fn decision_options_split_publish_and_review() {
        assert_eq!(
            decision_options(true).to_vec(),
            vec!["publish-approved", "publish-denied"]
        );
        assert_eq!(decision_options(false).len(), 4);
        assert!(decision_options(false).contains(&"sent-for-review"));
        assert!(decision_options(false).contains(&"pending"));
    }

    #[test]
    fn initial_publish_ready_requires_approved_decision() {
        assert!(initial_publish_ready("publish-approved"));
        for decision in ["pending", "publish-denied", "sent-for-review"] {
            assert!(!initial_publish_ready(decision), "{decision}");
        }
    }

    #[test]
    fn core_reference_mirrors_server_predicate() {
        for value in [
            "core",
            "core.note",
            "core_note",
            "core-note",
            "core.note.x",
            "ext.core",
            "ext.core.note",
            "ext_core.core",
        ] {
            assert!(core_reference(value), "{value}");
        }
        for value in [
            "ext.note",
            "ext.core_note",
            "ext.core-note",
            "corex.note",
            "score.note",
            "ext_shift_records",
        ] {
            assert!(!core_reference(value), "{value}");
        }
    }

    #[test]
    fn protected_core_definition_covers_collection_and_field_bindings() {
        assert!(!protected_core_definition(&definition()));
        let mut collection = definition();
        collection.storage.collection = "ext.core".to_owned();
        assert!(protected_core_definition(&collection));
        let mut field = definition();
        field.fields[0].extension_field = "shift.core".to_owned();
        assert!(protected_core_definition(&field));
        let mut permitted = definition();
        permitted.fields[0].extension_field = "shift.core_note".to_owned();
        assert!(!protected_core_definition(&permitted));
        let core_json = serde_json::json!({
            "id": "shift-record",
            "companyId": "company",
            "title": "Shift record",
            "version": 3,
            "state": "draft",
            "storage": {"collection": "ext_shift_records"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": true, "extensionField": "shift.core"}
            ]
        });
        assert!(core_bound_value(&core_json));
        let core_collection_json = serde_json::json!({
            "id": "shift-record",
            "companyId": "company",
            "title": "Shift record",
            "version": 3,
            "state": "draft",
            "storage": {"collection": "ext.core"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": true, "extensionField": "shift.note"}
            ]
        });
        assert!(core_bound_value(&core_collection_json));
        let clean_json = serde_json::json!({
            "id": "shift-record",
            "companyId": "company",
            "title": "Shift record",
            "version": 3,
            "state": "draft",
            "storage": {"collection": "ext_shift_records"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": true, "extensionField": "shift.note"}
            ]
        });
        assert!(!core_bound_value(&clean_json));
    }

    #[test]
    fn submission_lines_come_from_rows_only() {
        let rows = vec![SubmissionRow {
            id: 7,
            menu_id: "shift-record".to_owned(),
            company_id: "company".to_owned(),
            version: 2,
            actor_id: "actor-1".to_owned(),
            values: serde_json::json!({"note": "done"}),
        }];
        let lines = submission_rows(&rows);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].id, 7);
        assert_eq!(lines[0].head, "shift-record · v2 · actor-1");
        assert_eq!(lines[0].values, "{\"note\":\"done\"}");
        let receipt = SubmissionReceipt {
            menu_id: "shift-record".to_owned(),
            company_id: "company".to_owned(),
            version: 2,
            collection: "ext_shift_records".to_owned(),
            values: serde_json::json!({"note": "done"}),
            extension_values: serde_json::json!({"shift.note": "done"}),
        };
        assert_eq!(
            receipt_line(&receipt),
            "shift-record · v2 · ext_shift_records"
        );
    }

    struct Fake;

    impl MenuEditorPort for Fake {}

    #[derive(Clone, PartialEq)]
    struct EditorProps {
        port: PortRef,
    }

    fn editor_root(props: EditorProps) -> Element {
        MenuEditor(props.port.0, "acme".to_owned())
    }

    #[test]
    fn impact_lines_mirror_ts_rendering() {
        let impact = PermissionImpact {
            menu_id: "shift-record".to_owned(),
            company_id: "company".to_owned(),
            published_version: 2,
            draft_version: 3,
            impact_level: "high".to_owned(),
            reasons: vec!["audience-narrowed".to_owned()],
            affected_fields: vec![
                AffectedField {
                    name: "note".to_owned(),
                    sensitive: false,
                    added: false,
                    removed: false,
                },
                AffectedField {
                    name: "amount".to_owned(),
                    sensitive: true,
                    added: true,
                    removed: false,
                },
            ],
            denied_by_change: vec![PermissionImpactChange {
                field: "note".to_owned(),
                action: "write".to_owned(),
                sensitive: false,
                tags: vec!["*".to_owned()],
            }],
            gained_by_change: vec![PermissionImpactChange {
                field: "amount".to_owned(),
                action: "write".to_owned(),
                sensitive: true,
                tags: vec!["managers".to_owned()],
            }],
            affected_records: 1,
            records_examined: 2,
        };
        assert_eq!(
            impact_headline(&impact),
            "shift-record · impact high · published v2 → draft v3"
        );
        assert_eq!(impact_reasons_line(&impact), "audience-narrowed");
        assert_eq!(
            affected_fields_line(&impact),
            "note, amount (money) (added)"
        );
        assert_eq!(
            impact_records_line(&impact),
            "Stored records using an affected field: 1 of 2 examined"
        );
        assert_eq!(
            access_change_line(&impact.denied_by_change[0], false),
            "note write — loses *"
        );
        assert_eq!(
            access_change_line(&impact.gained_by_change[0], true),
            "amount write (money field) — gains managers"
        );
        let empty = PermissionImpact {
            reasons: Vec::new(),
            affected_fields: Vec::new(),
            ..impact
        };
        assert_eq!(impact_reasons_line(&empty), "none");
        assert_eq!(affected_fields_line(&empty), "none");
    }

    #[test]
    fn menu_editor_mounts_all_panels() {
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            editor_root,
            EditorProps {
                port: PortRef(Arc::new(Fake)),
            },
        );
        let mutations = dom.rebuild_to_vec();
        let text = format!("{mutations:?}");
        assert!(text.contains("Supplementary menu editor"));
        assert!(text.contains("Generate a supplementary menu draft"));
        assert!(text.contains("Supplementary workspace draft JSON"));
        assert!(text.contains("Generate workspace draft"));
        assert!(text.contains("does not publish"));
        assert!(text.contains("Pending menu review"));
        assert!(text.contains("Menu permission impact"));
        assert!(text.contains("Menu submissions"));
        assert!(text.contains("Recent invocation evidence"));
        assert!(!text.contains("Supplementary page"));
    }

    #[test]
    fn invocation_line_uses_outcome_and_turn_only() {
        let row = InvocationEvidence {
            id: "ai-1".to_owned(),
            turn_id: "turn-1".to_owned(),
            outcome: "succeeded".to_owned(),
            created_at: 1700000000000,
            agent_version_id: Some("av-1".to_owned()),
        };
        assert_eq!(invocation_line(&row), "succeeded · turn-1");
    }

    #[test]
    fn context_switch_guards_bind_results_to_their_selection() {
        assert!(review_bound(" shift-record ", "shift-record"));
        assert!(!review_bound("other-record", "shift-record"));
        assert!(specs_current("{\"id\":\"x\"}", "{\"id\":\"x\"}"));
        assert!(!specs_current("{\"id\":\"x\"}", "{\"id\":\"y\"}"));
        assert!(!specs_current("", ""));
    }

    #[test]
    fn stale_completion_never_applies_to_a_newer_selection() {
        assert!(completion_current(2, 2));
        assert!(!completion_current(1, 2));
        let data: Option<(u64, Result<i64, MenuEditorError>)> = Some((1, Ok(7)));
        assert!(matches!(scoped(data.as_ref(), 1), Some(Ok(found)) if *found == 7));
        assert!(matches!(scoped(data.as_ref(), 2), None));
        let failed: Option<(u64, Result<i64, MenuEditorError>)> = Some((
            1,
            Err(MenuEditorError::Unavailable("down".to_owned())),
        ));
        assert!(matches!(scoped(failed.as_ref(), 1), Some(Err(_))));
        assert!(matches!(scoped(failed.as_ref(), 2), None));
        let none: Option<(u64, Result<Option<i64>, MenuEditorError>)> = Some((3, Ok(None)));
        assert!(matches!(scoped(none.as_ref(), 3), Some(Ok(inner)) if inner.is_none()));
        assert!(matches!(scoped(none.as_ref(), 4), None));
    }

    fn submission_definition() -> MenuDefinition {
        let mut reviewed = field("reviewed", "boolean");
        reviewed.label = "Reviewed".to_owned();
        reviewed.default = Some(serde_json::Value::Bool(false));
        let mut starts = field("starts_on", "date");
        starts.label = "Starts on".to_owned();
        let mut hours = field("hours", "number");
        hours.label = "Hours".to_owned();
        hours.validation = Some(MenuFieldRule {
            min_length: None,
            max_length: None,
            min_value: Some(1),
            max_value: Some(24),
        });
        let mut secret = field("secret", "text");
        secret.label = "Secret".to_owned();
        secret.audience = vec!["managers".to_owned()];
        let mut base = definition();
        base.fields.push(reviewed);
        base.fields.push(starts);
        base.fields.push(hours);
        base.fields.push(secret);
        base
    }

    #[test]
    fn submission_fields_show_only_permitted_fields() {
        let definition = submission_definition();
        let none = BTreeSet::new();
        let specs = submission_fields(&definition, &none, false);
        let names: Vec<&str> = specs.iter().map(|spec| spec.name.as_str()).collect();
        assert_eq!(names, vec!["note", "reviewed", "starts_on", "hours"]);
        assert_eq!(
            submission_detail(&specs[0]),
            "text · required · minLength 2 · maxLength 9"
        );
        assert_eq!(specs[1].default_text.as_deref(), Some("false"));
        let managers: BTreeSet<String> = ["managers".to_owned()].into_iter().collect();
        let with_role = submission_fields(&definition, &managers, false);
        assert!(with_role.iter().any(|spec| spec.name == "secret"));
        let with_money = submission_fields(&definition, &managers, true);
        assert!(with_money.iter().any(|spec| spec.name == "amount"));
        assert_eq!(with_money.last().map(|spec| spec.name.as_str()), Some("secret"));
    }

    #[test]
    fn submission_defaults_hide_unreadable_money() {
        let mut amount = field("amount", "money");
        amount.label = "Amount".to_owned();
        amount.default = Some(serde_json::json!(500));
        let spec = submission_field(&amount, &BTreeSet::new(), true).expect("money allowed");
        assert_eq!(spec.default_text.as_deref(), Some("500"));
        assert!(submission_field(&amount, &BTreeSet::new(), false).is_none());
        let mut guarded = field("guarded", "text");
        guarded.label = "Guarded".to_owned();
        guarded.default = Some(serde_json::json!("draft"));
        guarded.read_audience = vec!["auditors".to_owned()];
        let hidden = submission_field(&guarded, &BTreeSet::new(), false).expect("write open");
        assert_eq!(hidden.default_text, None);
    }

    #[test]
    fn build_submission_values_types_and_bounds() {
        let specs = submission_fields(&submission_definition(), &BTreeSet::new(), false);
        let raw: BTreeMap<String, String> = [
            ("note", "done"),
            ("reviewed", "true"),
            ("starts_on", "2024-02-29"),
            ("hours", "8"),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
        let values = build_submission_values(&specs, &raw).expect("valid submission");
        assert_eq!(
            values,
            serde_json::json!({
                "note": "done",
                "reviewed": true,
                "starts_on": "2024-02-29",
                "hours": 8
            })
        );
    }

    #[test]
    fn build_submission_values_rejects_bad_and_extra_data() {
        let specs = submission_fields(&submission_definition(), &BTreeSet::new(), false);
        let base: BTreeMap<String, String> = [("note".to_owned(), "done".to_owned())]
            .into_iter()
            .collect();
        let mut with_extra = base.clone();
        with_extra.insert("company_id".to_owned(), "other".to_owned());
        with_extra.insert("secret".to_owned(), "forged".to_owned());
        with_extra.insert("core.evil".to_owned(), "x".to_owned());
        let values = build_submission_values(&specs, &with_extra).expect("extra keys dropped");
        assert_eq!(values, serde_json::json!({"note": "done"}));
        assert!(build_submission_values(&specs, &BTreeMap::new()).is_err());
        for (name, value) in [
            ("note", "x"),
            ("note", "0123456789"),
            ("starts_on", "2023-02-29"),
            ("starts_on", "2024-13-01"),
            ("starts_on", "29-02-2024"),
            ("hours", "0"),
            ("hours", "25"),
            ("hours", "1.5"),
            ("hours", "many"),
            ("reviewed", "yes"),
        ] {
            let mut raw = base.clone();
            raw.insert(name.to_owned(), value.to_owned());
            assert!(
                build_submission_values(&specs, &raw).is_err(),
                "{name}={value}"
            );
        }
        let mut overlong = base.clone();
        overlong.insert("note".to_owned(), "x".repeat(4001));
        assert!(build_submission_values(&specs, &overlong).is_err());
        let mut control = base.clone();
        control.insert("note".to_owned(), "bad\u{1}value".to_owned());
        assert!(build_submission_values(&specs, &control).is_err());
    }

    #[test]
    fn field_errors_skip_empty_optional_values() {
        let specs = submission_fields(&submission_definition(), &BTreeSet::new(), false);
        let hours = specs.iter().find(|spec| spec.name == "hours").expect("hours spec");
        assert_eq!(field_value_error(hours, ""), None);
        assert_eq!(field_value_error(hours, "8"), None);
        assert!(field_value_error(hours, "99").is_some());
        let note = specs.iter().find(|spec| spec.name == "note").expect("note spec");
        assert_eq!(field_value_error(note, ""), None);
        assert!(field_value_error(note, "x").is_some());
    }

    #[test]
    fn submission_field_errors_are_associated() {
        let (hint, error, described) = submission_aria("me-sub-hours", true);
        assert_eq!(hint, "me-sub-hours-hint");
        assert_eq!(error, "me-sub-hours-error");
        assert_eq!(described, "me-sub-hours-hint me-sub-hours-error");
        let (_, _, valid) = submission_aria("me-sub-hours", false);
        assert_eq!(valid, "me-sub-hours-hint");
    }

    #[test]
    fn long_forms_use_the_drawer() {
        assert!(!long_submission_form(0));
        assert!(!long_submission_form(LONG_FORM_FIELDS));
        assert!(long_submission_form(LONG_FORM_FIELDS + 1));
    }

    #[test]
    fn submission_ready_gates_on_typed_validity() {
        let specs = submission_fields(&submission_definition(), &BTreeSet::new(), false);
        let empty: Vec<SubmissionFieldSpec> = Vec::new();
        assert!(!submission_ready(&empty, &BTreeMap::new()));
        assert!(!submission_ready(&specs, &BTreeMap::new()));
        let valid: BTreeMap<String, String> = [
            ("note", "done"),
            ("reviewed", "true"),
            ("starts_on", "2024-02-29"),
            ("hours", "8"),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
        assert!(submission_ready(&specs, &valid));
        let mut short_note = valid.clone();
        short_note.insert("note".to_owned(), "x".to_owned());
        assert!(!submission_ready(&specs, &short_note));
        let mut over_hours = valid.clone();
        over_hours.insert("hours".to_owned(), "99".to_owned());
        assert!(!submission_ready(&specs, &over_hours));
        let mut bad_bool = valid.clone();
        bad_bool.insert("reviewed".to_owned(), "yes".to_owned());
        assert!(!submission_ready(&specs, &bad_bool));
        let mut cleared_optional = valid.clone();
        cleared_optional.insert("hours".to_owned(), String::new());
        assert!(submission_ready(&specs, &cleared_optional));
    }

    #[test]
    fn pasted_published_definition_cannot_launch_a_page() {
        let pasted = parse_definition(&serde_json::json!({
            "id": "shift-record",
            "companyId": "company",
            "title": "Shift record",
            "version": 3,
            "state": "published",
            "storage": {"collection": "ext_shift_records"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": true, "extensionField": "shift.note"}
            ]
        }))
        .expect("pasted definition parses as data");
        assert_eq!(pasted.state, "published");
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            submissions_root,
            SubmissionsProps {
                port: PortRef(Arc::new(Fake)),
            },
        );
        let text = format!("{:?}", dom.rebuild_to_vec());
        assert!(text.contains("Menu submissions"));
        assert!(text.contains("Load permitted fields"));
        assert!(!text.contains("Supplementary page"));
        assert!(!text.contains("not available for your role"));
        assert!(!text.contains("Shift record"));
    }

    #[test]
    fn workspace_target_requires_a_real_target() {
        assert_eq!(
            workspace_target(" hr ", " leave-form "),
            Some(("hr".to_owned(), "leave-form".to_owned()))
        );
        assert_eq!(workspace_target("", "leave-form"), None);
        assert_eq!(workspace_target("hr", "  "), None);
        assert_eq!(workspace_target("hr/main", "leave-form"), None);
        assert_eq!(workspace_target(r"hr\main", "leave-form"), None);
        assert_eq!(workspace_target("hr?x", "leave-form"), None);
        assert_eq!(workspace_target("hr#x", "leave-form"), None);
        assert_eq!(workspace_target("hr", r"leave\form"), None);
        assert_eq!(workspace_target("hr", "leave?form"), None);
        assert_eq!(workspace_target("hr", "leave#form"), None);
        assert_eq!(workspace_target("hr", &"x".repeat(181)), None);
    }

    #[test]
    fn workspace_nonce_preserved_only_when_outcome_unknown() {
        let nonce = "0123456789abcdef0123456789abcdef";
        assert!(workspace_nonce_ok(nonce));
        assert!(!workspace_nonce_ok("nonce-1"));
        assert!(!workspace_nonce_ok(""));
        assert_eq!(
            nonce_after_workspace_error(
                nonce,
                &MenuEditorError::Unavailable("down".to_owned())
            ),
            nonce
        );
        for error in [
            MenuEditorError::Unauthorized,
            MenuEditorError::Forbidden("no".to_owned()),
            MenuEditorError::NotFound,
            MenuEditorError::Conflict("stale".to_owned()),
            MenuEditorError::Invalid("bad".to_owned()),
        ] {
            assert_eq!(nonce_after_workspace_error(nonce, &error), "", "{error}");
        }
        if let Some(minted) = mint_workspace_nonce() {
            assert!(workspace_nonce_ok(&minted));
        }
    }

    #[test]
    fn workspace_form_ready_requires_published_target_and_document_version() {
        let target = workspace_target("hr", "leave-form");
        assert!(workspace_form_ready(true, target.as_ref(), "7"));
        assert!(!workspace_form_ready(false, target.as_ref(), "7"));
        assert!(!workspace_form_ready(true, None, "7"));
        assert!(!workspace_form_ready(true, target.as_ref(), "0"));
        assert!(!workspace_form_ready(true, target.as_ref(), ""));
        assert!(!workspace_form_ready(true, target.as_ref(), "many"));
        assert!(workspace_form_ready(
            true,
            target.as_ref(),
            &erpx_client::legal_wire::SAFE_INT.to_string()
        ));
        assert!(!workspace_form_ready(
            true,
            target.as_ref(),
            &(erpx_client::legal_wire::SAFE_INT + 1).to_string()
        ));
    }

    fn published_source_json() -> String {
        serde_json::json!({
            "id": "shift-record",
            "companyId": "company",
            "title": "Shift record",
            "version": 3,
            "state": "published",
            "storage": {"collection": "ext_shift_records"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": true, "extensionField": "shift.note"},
                {"name": "amount", "label": "Amount", "kind": "money", "audience": ["managers"], "extensionField": "shift.amount"}
            ]
        })
        .to_string()
    }

    fn workspace_value() -> serde_json::Value {
        serde_json::json!({
            "id": "shift-workspace",
            "companyId": "company",
            "title": "Shift workspace",
            "version": 1,
            "state": "draft",
            "menuId": "shift-record",
            "pages": [{
                "id": "shift-page",
                "title": "Shift page",
                "route": "shift-record",
                "children": [
                    {"id": "shift-heading", "component": "heading", "text": "Shift details", "children": [
                        {"id": "shift-hint", "component": "hint", "text": "Fill the note"}
                    ]},
                    {"id": "shift-note", "component": "text_input", "field": "note", "label": "Note"}
                ]
            }]
        })
    }

    fn workspace_fixture() -> WorkspaceDocument {
        let mut menu = definition();
        menu.state = "published".to_owned();
        crate::port::parse_workspace_document(&workspace_value(), &menu).expect("workspace fixture")
    }

    #[test]
    fn workspace_input_requires_published_menu_and_valid_schema() {
        let published = published_source_json();
        let workspace = workspace_value().to_string();
        let input = workspace_input(&published, &workspace, " Draft workspace ", "2")
            .expect("valid workspace generation input");
        assert_eq!(input.instruction, "Draft workspace");
        assert_eq!(input.synthetic_row_count, Some(2));
        assert_eq!(input.source["id"].as_str(), Some("shift-record"));
        assert_eq!(input.workspace_draft["id"].as_str(), Some("shift-workspace"));
        let body = crate::port::workspace_generate_body(&input).expect("workspace body");
        assert_eq!(body["syntheticRowCount"].as_i64(), Some(2));
        assert_eq!(body["workspaceDraft"]["id"].as_str(), Some("shift-workspace"));
        assert!(body.get("values").is_none());
        assert!(body.get("extensionValues").is_none());
        assert!(workspace_ready(&published, &workspace, "Draft", "2"));
        let draft_source = published.replace("published", "draft");
        let rejected = workspace_input(&draft_source, &workspace, "Draft", "2")
            .expect_err("draft menu rejected");
        assert!(rejected.contains("published supplementary menu"), "{rejected}");
        assert!(!workspace_ready(&draft_source, &workspace, "Draft", "2"));
        assert!(
            workspace_input(&published, "{", "Draft", "2")
                .expect_err("invalid workspace JSON")
                .contains("not valid JSON")
        );
        let mut scripted = workspace_value();
        scripted["pages"][0]["children"][0]["text"] =
            serde_json::json!("<script>alert(1)</script>");
        assert!(workspace_input(&published, &scripted.to_string(), "Draft", "2").is_err());
        let mut mismatched = workspace_value();
        mismatched["menuId"] = serde_json::json!("other-menu");
        assert!(
            workspace_input(&published, &mismatched.to_string(), "Draft", "2")
                .expect_err("mismatched menu rejected")
                .contains("only to its own Company menu")
        );
        let core_source = published.replace("ext_shift_records", "core.records");
        assert!(
            workspace_input(&core_source, &workspace, "Draft", "2")
                .expect_err("Core-bound source rejected")
                .contains("never a Core screen")
        );
        assert!(workspace_input(&published, &workspace, "  ", "2").is_err());
        assert!(
            workspace_input(&published, &workspace, "Draft", "101")
                .expect_err("oversized count rejected")
                .contains("between 0 and 100")
        );
        assert!(!workspace_ready(&published, &workspace, "", "2"));
    }

    #[test]
    fn workspace_preview_lines_come_from_draft_only() {
        let document = workspace_fixture();
        assert_eq!(
            workspace_definition_line(&document),
            "Shift workspace · v1 · draft · menu shift-record · 1 pages"
        );
        let provenance = WorkspaceDraftProvenance {
            snapshot_id: "snap-ws-1".to_owned(),
            funding: "local".to_owned(),
            provider: "prov".to_owned(),
            model: "m1".to_owned(),
            feature: "workspace-generation".to_owned(),
            connection_id: None,
            revision: 3,
            settings_version: 1,
            source_version: 3,
            menu_version: 3,
        };
        assert_eq!(
            workspace_provenance_line(&provenance),
            "Funding local · prov · m1 · workspace-generation · snapshot snap-ws-1 · menu v3 · source v3"
        );
        let pages = workspace_page_rows(&document);
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].id, "shift-page");
        assert_eq!(pages[0].route, "shift-record");
        assert_eq!(pages[0].detail, "3 nodes");
        let nodes = workspace_node_rows(&document);
        let ids: Vec<&str> = nodes.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, vec!["shift-heading", "shift-hint", "shift-note"]);
        assert_eq!(nodes[0].detail, "Shift details");
        assert_eq!(nodes[2].component, "text_input");
        assert_eq!(nodes[2].detail, "field note · Note");
        let joined = format!(
            "{} {} {}",
            workspace_definition_line(&document),
            pages[0].title,
            nodes
                .iter()
                .map(|row| format!("{} {}", row.component, row.detail))
                .collect::<Vec<_>>()
                .join(" ")
        );
        for fabricated in ["companyId", "actorId", "extensionField", "\"values\""] {
            assert!(!joined.contains(fabricated), "fabricated {fabricated}");
        }
        assert!(!workspace_protected(&document));
        let mut core_component = document.clone();
        core_component.pages[0].children[0].component = "core.heading".to_owned();
        assert!(workspace_protected(&core_component));
        let mut core_menu = document;
        core_menu.menu_id = "core.menu".to_owned();
        assert!(workspace_protected(&core_menu));
    }

    #[test]
    fn workspace_stale_completion_is_discarded() {
        let done: Option<(u64, Result<Option<WorkspaceGenerationRecord>, MenuEditorError>)> =
            Some((1, Ok(None)));
        assert!(matches!(scoped(done.as_ref(), 1), Some(Ok(inner)) if inner.is_none()));
        assert!(matches!(scoped(done.as_ref(), 2), None));
        let failed: Option<(u64, Result<Option<WorkspaceGenerationRecord>, MenuEditorError>)> =
            Some((1, Err(MenuEditorError::Unavailable("down".to_owned()))));
        assert!(matches!(scoped(failed.as_ref(), 1), Some(Err(_))));
        assert!(matches!(scoped(failed.as_ref(), 2), None));
        let denied = MenuEditorError::Forbidden("denied".to_owned());
        assert!(!outcome_unknown(&denied));
        assert!(!retryable(&denied));
        assert!(outcome_unknown(&MenuEditorError::Unavailable(
            "down".to_owned()
        )));
        assert!(!mutation_ready(true, false));
        assert!(mutation_ready(false, false));
    }

    #[derive(Clone, PartialEq)]
    struct SubmissionsProps {
        port: PortRef,
    }

    fn submissions_root(props: SubmissionsProps) -> Element {
        SubmissionsPanel(props.port.0)
    }
}

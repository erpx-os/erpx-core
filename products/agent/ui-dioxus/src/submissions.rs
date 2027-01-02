use crate::port::{
    MenuDefinition, MenuEditorError, MenuEditorPort, MenuField, SubmissionInput, SubmissionReceipt,
    SubmissionRow, WorkspaceSubmissionInput, parse_definition,
};
use crate::shared::{
    CORE_BINDING_TEXT, UNKNOWN_TEXT, error_line, mutation_ready, outcome_unknown, parse_version,
    protected_core_definition, scoped,
};
use dioxus::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubmissionRowLine {
    pub id: i64,
    pub head: String,
    pub values: String,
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
        && parse_version(document_version)
            .is_ok_and(|version| (1..=erpx_client::legal_wire::SAFE_INT).contains(&version))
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

pub(crate) fn default_text(value: &serde_json::Value) -> String {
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
    if !matches!(
        field.kind.as_str(),
        "text" | "number" | "money" | "boolean" | "date"
    ) {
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
    !(spec.min_length.is_some_and(|min| len < min) || spec.max_length.is_some_and(|max| len > max))
}

fn numeric_ok(spec: &SubmissionFieldSpec, value: i64) -> bool {
    !(spec.min_value.is_some_and(|min| value < min)
        || spec.max_value.is_some_and(|max| value > max))
}

fn typed_input(spec: &SubmissionFieldSpec, raw: &str) -> Result<Option<serde_json::Value>, String> {
    if raw.is_empty() {
        return Ok(None);
    }
    match spec.kind.as_str() {
        "text" => {
            if raw.chars().count() > MAX_TEXT_CHARS
                || raw.chars().any(|character| {
                    character.is_control() && character != '\n' && character != '\t'
                })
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

pub(crate) fn specs_current(loaded_definition: &str, definition_json: &str) -> bool {
    !loaded_definition.is_empty() && loaded_definition == definition_json
}

pub(crate) fn submission_aria(id: &str, invalid: bool) -> (String, String, String) {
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
    use_effect(
        move || match scoped(submit_result.read().as_ref(), *submit_stamp.read()) {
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
        },
    );
    let workspace_result = use_resource(move || async move {
        let fetch = *workspace_stamp.read();
        let p = live_port.read().clone();
        match workspace_intent.read().clone() {
            Some(input) => (fetch, p.submit_workspace_form(&input).await.map(Some)),
            None => (fetch, Ok(None)),
        }
    });
    use_effect(
        move || match scoped(workspace_result.read().as_ref(), *workspace_stamp.read()) {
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
        },
    );
    let list_result = use_resource(move || async move {
        let fetch = *list_stamp.read();
        let p = live_port.read().clone();
        match list_intent.read().clone() {
            Some((id, version)) => (fetch, p.list_submissions(&id, version).await.map(Some)),
            None => (fetch, Ok(None)),
        }
    });
    use_effect(
        move || match scoped(list_result.read().as_ref(), *list_stamp.read()) {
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
        },
    );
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
                "Load the published menu definition for these fields before submitting.".to_owned(),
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
        if !mutation_ready(
            *workspace_uncertain.read(),
            workspace_intent.read().is_some(),
        ) {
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
                "Load the published menu definition for these fields before submitting.".to_owned(),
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
                    problem.set("Workspace submission nonce is unavailable. Try again.".to_owned());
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

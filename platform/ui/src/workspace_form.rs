use std::fmt;
use std::sync::Arc;

use dioxus::prelude::*;
use erpx_contracts::workspace::{MAX_ID_CHARS, MAX_LABEL_CHARS, MAX_TEXT_CHARS};

use crate::workspace_renderer::FieldValueView;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormFieldKind {
    Text,
    Number,
    Boolean,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormField {
    pub id: String,
    pub label: String,
    pub kind: FormFieldKind,
    pub required: bool,
    pub hint: Option<String>,
}

impl FormField {
    pub fn new(id: impl Into<String>, label: impl Into<String>, kind: FormFieldKind) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            kind,
            required: false,
            hint: None,
        }
    }

    pub fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormError {
    Schema(String),
    Unknown(String),
    Mismatch(String),
    Busy,
    Required,
    NotNumber,
    TooLong,
}

impl fmt::Display for FormError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", form_error_copy(self))
    }
}

impl std::error::Error for FormError {}

pub fn form_error_copy(error: &FormError) -> String {
    match error {
        FormError::Schema(message) => message.clone(),
        FormError::Unknown(id) => format!("Unknown field: {id}."),
        FormError::Mismatch(id) => format!("Field {id} has the wrong value type."),
        FormError::Busy => "Wait for the current save to finish.".to_owned(),
        FormError::Required => "This field is required.".to_owned(),
        FormError::NotNumber => "Enter a whole number.".to_owned(),
        FormError::TooLong => format!("Use at most {MAX_TEXT_CHARS} characters."),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FormStatus {
    #[default]
    Editing,
    Submitting,
    Failed,
    Submitted,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FormPresentation {
    #[default]
    Inline,
    Drawer,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Draft {
    Raw(String),
    Bool(bool),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormSubmission {
    pub key: String,
    pub values: Vec<(String, FieldValueView)>,
}

pub trait FormPort: Send + Sync {
    fn submit(&self, submission: &FormSubmission) -> Result<(), String>;
}

#[derive(Clone)]
pub struct FormPortHandle(pub Arc<dyn FormPort>);

impl PartialEq for FormPortHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn bounded(value: &str, max: usize) -> bool {
    value.chars().count() <= max
        && !value
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
}

fn id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= MAX_ID_CHARS
        && !value.chars().any(char::is_control)
        && !value.chars().any(char::is_whitespace)
}

fn label_ok(value: &str) -> bool {
    !value.trim().is_empty() && value.trim() == value && bounded(value, MAX_LABEL_CHARS)
}

fn seed_ok(value: &str) -> bool {
    !value.trim().is_empty()
        && value.trim() == value
        && value.chars().count() <= MAX_ID_CHARS
        && !value.chars().any(char::is_control)
}

pub fn dom_id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= 64
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '-'
        })
}

fn schema_error(
    fields: &[FormField],
    initial: &[(String, Option<FieldValueView>)],
    seed: &str,
) -> Option<FormError> {
    if !seed_ok(seed) {
        return Some(FormError::Schema("Form key seed is invalid.".to_owned()));
    }
    if fields.is_empty() {
        return Some(FormError::Schema("Form has no writable fields.".to_owned()));
    }
    if fields.len() > 512 {
        return Some(FormError::Schema("Form has too many fields.".to_owned()));
    }
    let mut seen: Vec<&str> = Vec::with_capacity(fields.len());
    for field in fields {
        if !id_ok(&field.id) {
            return Some(FormError::Schema(format!(
                "Field id is invalid: {}.",
                field.id
            )));
        }
        if seen.contains(&field.id.as_str()) {
            return Some(FormError::Schema(format!(
                "Duplicate field id: {}.",
                field.id
            )));
        }
        seen.push(field.id.as_str());
        if !label_ok(&field.label) {
            return Some(FormError::Schema(format!(
                "Field {} label is invalid.",
                field.id
            )));
        }
        if let Some(hint) = field.hint.as_deref() {
            if hint.trim().is_empty() || hint.trim() != hint || !bounded(hint, MAX_LABEL_CHARS) {
                return Some(FormError::Schema(format!(
                    "Field {} hint is invalid.",
                    field.id
                )));
            }
        }
    }
    let mut initial_seen: Vec<&str> = Vec::with_capacity(initial.len());
    for (id, value) in initial {
        let Some(field) = fields.iter().find(|field| &field.id == id) else {
            return Some(FormError::Schema(format!("Unknown field: {id}.")));
        };
        if initial_seen.contains(&id.as_str()) {
            return Some(FormError::Schema(format!("Duplicate field id: {id}.")));
        }
        initial_seen.push(id.as_str());
        if let Some(current) = value {
            let kind_ok = matches!(
                (field.kind, current),
                (FormFieldKind::Text, FieldValueView::Text(_))
                    | (FormFieldKind::Number, FieldValueView::Number(_))
                    | (FormFieldKind::Boolean, FieldValueView::Boolean(_))
            );
            if !kind_ok {
                return Some(FormError::Schema(format!(
                    "Field {id} has the wrong value type."
                )));
            }
            if let FieldValueView::Text(text) = current {
                if !bounded(text, MAX_TEXT_CHARS) {
                    return Some(FormError::Schema(format!("Field {id} value is invalid.")));
                }
            }
        }
    }
    None
}

fn draft_from(kind: FormFieldKind, value: &Option<FieldValueView>) -> Draft {
    match kind {
        FormFieldKind::Boolean => match value {
            Some(FieldValueView::Boolean(current)) => Draft::Bool(*current),
            _ => Draft::Bool(false),
        },
        FormFieldKind::Text => match value {
            Some(FieldValueView::Text(current)) => Draft::Raw(current.clone()),
            Some(other) => Draft::Raw(other.display()),
            None => Draft::Raw(String::new()),
        },
        FormFieldKind::Number => match value {
            Some(FieldValueView::Number(current)) => Draft::Raw(current.to_string()),
            Some(FieldValueView::Text(current)) => Draft::Raw(current.clone()),
            Some(other) => Draft::Raw(other.display()),
            None => Draft::Raw(String::new()),
        },
    }
}

fn parse_draft(field: &FormField, draft: &Draft) -> Result<Option<FieldValueView>, FormError> {
    match field.kind {
        FormFieldKind::Text => match draft {
            Draft::Raw(raw) => {
                if raw.trim().is_empty() {
                    if field.required {
                        Err(FormError::Required)
                    } else {
                        Ok(None)
                    }
                } else if raw.chars().count() > MAX_TEXT_CHARS {
                    Err(FormError::TooLong)
                } else {
                    Ok(Some(FieldValueView::Text(raw.clone())))
                }
            }
            Draft::Bool(_) => Err(FormError::Mismatch(field.id.clone())),
        },
        FormFieldKind::Number => match draft {
            Draft::Raw(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    if field.required {
                        Err(FormError::Required)
                    } else {
                        Ok(None)
                    }
                } else if trimmed.chars().count() > 32 {
                    Err(FormError::NotNumber)
                } else {
                    trimmed
                        .parse::<i64>()
                        .map(|number| Some(FieldValueView::Number(number)))
                        .map_err(|_| FormError::NotNumber)
                }
            }
            Draft::Bool(_) => Err(FormError::Mismatch(field.id.clone())),
        },
        FormFieldKind::Boolean => match draft {
            Draft::Bool(current) => Ok(Some(FieldValueView::Boolean(*current))),
            Draft::Raw(_) => Err(FormError::Mismatch(field.id.clone())),
        },
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Source {
    seed: String,
    fields: Vec<FormField>,
    base: Vec<Option<FieldValueView>>,
    extra: Vec<(String, Option<FieldValueView>)>,
    schema: Option<FormError>,
}

fn source_of(
    fields: &[FormField],
    initial: &[(String, Option<FieldValueView>)],
    seed: &str,
) -> Source {
    let base = fields
        .iter()
        .map(|field| {
            initial
                .iter()
                .find(|(id, _)| id == &field.id)
                .map(|(_, value)| value.clone())
                .unwrap_or(None)
        })
        .collect();
    let mut seen: Vec<&str> = Vec::new();
    let mut extra: Vec<(String, Option<FieldValueView>)> = Vec::new();
    for (id, value) in initial {
        if seen.contains(&id.as_str()) || !fields.iter().any(|field| &field.id == id) {
            extra.push((id.clone(), value.clone()));
        } else {
            seen.push(id.as_str());
        }
    }
    extra.sort_by(|left, right| left.0.cmp(&right.0));
    Source {
        seed: seed.to_owned(),
        fields: fields.to_vec(),
        base,
        extra,
        schema: schema_error(fields, initial, seed),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormState {
    fields: Vec<FormField>,
    base: Vec<Option<FieldValueView>>,
    draft: Vec<Draft>,
    errors: Vec<Option<FormError>>,
    schema: Option<FormError>,
    form_error: Option<String>,
    status: FormStatus,
    seed: String,
    attempt: u64,
    sent: Option<Vec<(String, FieldValueView)>>,
    pending: Option<Vec<Option<FieldValueView>>>,
    source: Source,
}

impl FormState {
    pub fn new(
        fields: Vec<FormField>,
        initial: Vec<(String, Option<FieldValueView>)>,
        seed: impl Into<String>,
    ) -> Self {
        let seed = seed.into();
        let schema = schema_error(&fields, &initial, &seed);
        let source = source_of(&fields, &initial, &seed);
        let base: Vec<Option<FieldValueView>> = fields
            .iter()
            .map(|field| {
                initial
                    .iter()
                    .find(|(id, _)| id == &field.id)
                    .map(|(_, value)| value.clone())
                    .unwrap_or(None)
            })
            .collect();
        let draft: Vec<Draft> = fields
            .iter()
            .zip(base.iter())
            .map(|(field, value)| draft_from(field.kind, value))
            .collect();
        let errors = vec![None; fields.len()];
        Self {
            fields,
            base,
            draft,
            errors,
            schema,
            form_error: None,
            status: FormStatus::Editing,
            seed,
            attempt: 0,
            sent: None,
            pending: None,
            source,
        }
    }

    pub fn sync(
        &mut self,
        fields: Vec<FormField>,
        initial: Vec<(String, Option<FieldValueView>)>,
        seed: impl Into<String>,
    ) -> bool {
        let seed = seed.into();
        if source_of(&fields, &initial, &seed) == self.source {
            return false;
        }
        *self = Self::new(fields, initial, seed);
        true
    }

    pub fn fields(&self) -> &[FormField] {
        &self.fields
    }

    pub fn status(&self) -> FormStatus {
        self.status
    }

    pub fn is_submitting(&self) -> bool {
        self.status == FormStatus::Submitting
    }

    pub fn schema_error(&self) -> Option<&FormError> {
        self.schema.as_ref()
    }

    pub fn form_error(&self) -> Option<&str> {
        self.form_error.as_deref()
    }

    pub fn seed(&self) -> &str {
        &self.seed
    }

    pub fn key(&self) -> String {
        format!("{}:{}", self.seed, self.attempt)
    }

    fn stamp(&self) -> (String, Vec<String>) {
        (
            self.seed.clone(),
            self.fields.iter().map(|field| field.id.clone()).collect(),
        )
    }

    fn matches_stamp(&self, stamp: &(String, Vec<String>)) -> bool {
        self.seed == stamp.0
            && self.fields.len() == stamp.1.len()
            && self
                .fields
                .iter()
                .zip(stamp.1.iter())
                .all(|(field, id)| &field.id == id)
    }

    pub fn field_error(&self, id: &str) -> Option<&FormError> {
        let index = self.index(id)?;
        self.errors.get(index).and_then(|error| error.as_ref())
    }

    pub fn error_count(&self) -> usize {
        self.errors.iter().filter(|error| error.is_some()).count()
    }

    pub fn raw(&self, id: &str) -> Option<&str> {
        let index = self.index(id)?;
        match self.draft.get(index) {
            Some(Draft::Raw(raw)) => Some(raw.as_str()),
            _ => None,
        }
    }

    pub fn boolean(&self, id: &str) -> Option<bool> {
        let index = self.index(id)?;
        match self.draft.get(index) {
            Some(Draft::Bool(current)) => Some(*current),
            _ => None,
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.fields.iter().enumerate().any(|(index, field)| {
            let from_base = draft_from(field.kind, &self.base[index]);
            self.draft[index] != from_base
        })
    }

    pub fn values(&self) -> Result<Vec<(String, FieldValueView)>, Vec<(String, FormError)>> {
        let mut values = Vec::with_capacity(self.fields.len());
        let mut failures = Vec::new();
        for (index, field) in self.fields.iter().enumerate() {
            match parse_draft(field, &self.draft[index]) {
                Ok(Some(value)) => values.push((field.id.clone(), value)),
                Ok(None) => {}
                Err(error) => failures.push((field.id.clone(), error)),
            }
        }
        if failures.is_empty() {
            Ok(values)
        } else {
            Err(failures)
        }
    }

    pub fn set_text(&mut self, id: &str, raw: String) -> Result<bool, FormError> {
        let index = self.guard(id, FormFieldKind::Text)?;
        let changed = self.draft[index] != Draft::Raw(raw.clone());
        if changed {
            self.draft[index] = Draft::Raw(raw);
            self.touch(index);
        }
        Ok(changed)
    }

    pub fn set_bool(&mut self, id: &str, value: bool) -> Result<bool, FormError> {
        let index = self.guard(id, FormFieldKind::Boolean)?;
        let changed = self.draft[index] != Draft::Bool(value);
        if changed {
            self.draft[index] = Draft::Bool(value);
            self.touch(index);
        }
        Ok(changed)
    }

    pub fn validate(&mut self) -> bool {
        if self.schema.is_some() {
            return false;
        }
        let mut valid = true;
        for (index, field) in self.fields.iter().enumerate() {
            match parse_draft(field, &self.draft[index]) {
                Ok(_) => self.errors[index] = None,
                Err(error) => {
                    self.errors[index] = Some(error);
                    valid = false;
                }
            }
        }
        valid
    }

    pub fn submit(&mut self) -> Option<FormSubmission> {
        if self.schema.is_some() {
            return None;
        }
        if matches!(self.status, FormStatus::Submitting | FormStatus::Submitted) {
            return None;
        }
        if !self.validate() {
            self.status = FormStatus::Editing;
            self.form_error = None;
            return None;
        }
        let values = self.values().ok()?;
        let pending: Vec<Option<FieldValueView>> = self
            .fields
            .iter()
            .enumerate()
            .map(|(index, field)| parse_draft(field, &self.draft[index]).ok().flatten())
            .collect();
        self.sent = Some(values.clone());
        self.pending = Some(pending);
        self.status = FormStatus::Submitting;
        self.form_error = None;
        Some(FormSubmission {
            key: self.key(),
            values,
        })
    }

    pub fn fail(&mut self, message: impl Into<String>) -> bool {
        if self.status != FormStatus::Submitting {
            return false;
        }
        let message = message.into();
        let cleaned = message.trim();
        self.form_error = Some(
            if cleaned.is_empty()
                || cleaned.chars().count() > MAX_TEXT_CHARS
                || cleaned.chars().any(char::is_control)
            {
                "The save could not be completed. Try again.".to_owned()
            } else {
                cleaned.to_owned()
            },
        );
        self.pending = None;
        self.status = FormStatus::Failed;
        true
    }

    pub fn succeed(&mut self) -> bool {
        if self.status != FormStatus::Submitting {
            return false;
        }
        if let Some(pending) = self.pending.take() {
            self.base = pending;
        }
        for slot in self.errors.iter_mut() {
            *slot = None;
        }
        self.form_error = None;
        self.status = FormStatus::Submitted;
        true
    }

    pub fn reset(&mut self) -> bool {
        let changed = self.is_dirty()
            || self.status != FormStatus::Editing
            || self.form_error.is_some()
            || self.error_count() > 0;
        self.draft = self
            .fields
            .iter()
            .enumerate()
            .map(|(index, field)| draft_from(field.kind, &self.base[index]))
            .collect();
        for slot in self.errors.iter_mut() {
            *slot = None;
        }
        self.form_error = None;
        if matches!(self.status, FormStatus::Failed | FormStatus::Submitted) && self.sent.is_some()
        {
            self.attempt = self.attempt.saturating_add(1);
        }
        self.sent = None;
        self.pending = None;
        self.status = FormStatus::Editing;
        changed
    }

    fn index(&self, id: &str) -> Option<usize> {
        self.fields.iter().position(|field| field.id == id)
    }

    fn guard(&self, id: &str, kind: FormFieldKind) -> Result<usize, FormError> {
        if let Some(error) = self.schema.as_ref() {
            return Err(error.clone());
        }
        if self.status == FormStatus::Submitting {
            return Err(FormError::Busy);
        }
        let index = self
            .index(id)
            .ok_or_else(|| FormError::Unknown(id.to_owned()))?;
        let field = &self.fields[index];
        let kind_ok = match kind {
            FormFieldKind::Boolean => field.kind == FormFieldKind::Boolean,
            _ => field.kind != FormFieldKind::Boolean,
        };
        if !kind_ok {
            return Err(FormError::Mismatch(id.to_owned()));
        }
        Ok(index)
    }

    fn touch(&mut self, index: usize) {
        self.errors[index] = None;
        if matches!(self.status, FormStatus::Failed | FormStatus::Submitted) {
            self.status = FormStatus::Editing;
            self.form_error = None;
            if self.payload_differs() {
                self.attempt = self.attempt.saturating_add(1);
            }
        }
    }

    fn payload_differs(&self) -> bool {
        match self.sent.as_ref() {
            None => false,
            Some(sent) => self.values().map(|values| values != *sent).unwrap_or(true),
        }
    }
}

fn trap_next(current: usize, count: usize, reverse: bool) -> usize {
    if count == 0 {
        return 0;
    }
    if reverse {
        if current == 0 || current >= count {
            count - 1
        } else {
            current - 1
        }
    } else if current + 1 >= count {
        0
    } else {
        current + 1
    }
}

#[cfg(target_arch = "wasm32")]
fn focus_id(id: &str) {
    use web_sys::wasm_bindgen::JsCast;
    if let Some(el) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id(id))
    {
        if !el.has_attribute("disabled") {
            if let Ok(el) = el.dyn_into::<web_sys::HtmlElement>() {
                let _ = el.focus();
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn focus_id(_id: &str) {}

fn submit_form(
    mut state: Signal<FormState>,
    port: Option<FormPortHandle>,
    on_submit: Option<EventHandler<FormSubmission>>,
    stamp: (String, Vec<String>),
) {
    let current = state.peek().matches_stamp(&stamp);
    if !current {
        return;
    }
    let Some(port) = port else {
        state.write().validate();
        return;
    };
    let payload = {
        let mut form = state.write();
        form.submit()
    };
    let Some(payload) = payload else {
        return;
    };
    if let Some(handler) = on_submit.as_ref() {
        handler.call(payload.clone());
    }
    match port.0.submit(&payload) {
        Ok(()) => {
            let mut form = state.write();
            form.succeed();
        }
        Err(message) => {
            let mut form = state.write();
            form.fail(message);
        }
    }
}

fn close_form(state: Signal<FormState>, on_close: &Option<EventHandler<()>>) {
    if state.read().is_submitting() {
        return;
    }
    if let Some(handler) = on_close {
        handler.call(());
    }
}

fn submit_keys(
    evt: &KeyboardEvent,
    state: Signal<FormState>,
    port: &Option<FormPortHandle>,
    on_submit: &Option<EventHandler<FormSubmission>>,
    stamp: (String, Vec<String>),
) -> bool {
    let modifiers = evt.modifiers();
    let shortcut = evt.key() == Key::Named(NamedKey::Enter)
        && (modifiers.contains(Modifiers::CONTROL) || modifiers.contains(Modifiers::META));
    if shortcut {
        evt.prevent_default();
        submit_form(state, port.clone(), on_submit.clone(), stamp);
        true
    } else {
        false
    }
}

#[allow(clippy::too_many_arguments)]
fn field_row(
    field: &FormField,
    dom_id: &str,
    state: Signal<FormState>,
    port: Option<FormPortHandle>,
    on_submit: Option<EventHandler<FormSubmission>>,
    focus: Option<Signal<usize>>,
    target: usize,
) -> Element {
    let fid = field.id.clone();
    let input_id = format!("{dom_id}-{fid}");
    let hint_id = format!("{input_id}-hint");
    let error_id = format!("{input_id}-error");
    let snapshot = state.read();
    let error = snapshot.field_error(&fid).cloned();
    let raw = snapshot.raw(&fid).unwrap_or_default().to_owned();
    let flag = snapshot.boolean(&fid).unwrap_or(false);
    let busy = snapshot.is_submitting();
    let stamp = snapshot.stamp();
    drop(snapshot);
    let mut described_parts: Vec<String> = Vec::new();
    if field.hint.is_some() {
        described_parts.push(hint_id.clone());
    }
    if error.is_some() {
        described_parts.push(error_id.clone());
    }
    let described = described_parts.join(" ");
    let invalid = if error.is_some() { "true" } else { "false" };
    let req = if field.required { "true" } else { "false" };
    let label_text = field.label.clone();
    let required = field.required;
    let mut input_state = state;
    let input_focus = focus;
    let enter_state = state;
    let enter_port = port.clone();
    let enter_submit = on_submit.clone();
    let text_id = fid.clone();
    let check_id = fid.clone();
    let number_id = fid.clone();
    let text_seed = stamp.0.clone();
    let number_seed = stamp.0.clone();
    let check_seed = stamp.0.clone();
    let enter_stamp = stamp;
    let control = match field.kind {
        FormFieldKind::Text => rsx! {
            input {
                id: "{input_id}",
                class: "fx-input",
                r#type: "text",
                autocomplete: "off",
                disabled: busy,
                value: "{raw}",
                aria_invalid: "{invalid}",
                aria_required: "{req}",
                aria_describedby: "{described}",
                oninput: move |evt| {
                    if input_state.peek().seed() != text_seed {
                        return;
                    }
                    let mut form = input_state.write();
                    let _ = form.set_text(&text_id, evt.value());
                },
                onfocus: move |_| {
                    if let Some(mut fx) = input_focus {
                        fx.set(target);
                    }
                },
                onkeydown: move |evt| {
                    if evt.key() == Key::Named(NamedKey::Enter) {
                        evt.prevent_default();
                        submit_form(
                            enter_state,
                            enter_port.clone(),
                            enter_submit.clone(),
                            enter_stamp.clone(),
                        );
                    }
                },
            }
        },
        FormFieldKind::Number => rsx! {
            input {
                id: "{input_id}",
                class: "fx-input",
                r#type: "text",
                inputmode: "numeric",
                autocomplete: "off",
                disabled: busy,
                value: "{raw}",
                aria_invalid: "{invalid}",
                aria_required: "{req}",
                aria_describedby: "{described}",
                oninput: move |evt| {
                    if input_state.peek().seed() != number_seed {
                        return;
                    }
                    let mut form = input_state.write();
                    let _ = form.set_text(&number_id, evt.value());
                },
                onfocus: move |_| {
                    if let Some(mut fx) = input_focus {
                        fx.set(target);
                    }
                },
                onkeydown: move |evt| {
                    if evt.key() == Key::Named(NamedKey::Enter) {
                        evt.prevent_default();
                        submit_form(
                            enter_state,
                            enter_port.clone(),
                            enter_submit.clone(),
                            enter_stamp.clone(),
                        );
                    }
                },
            }
        },
        FormFieldKind::Boolean => rsx! {
            input {
                id: "{input_id}",
                class: "fx-input",
                r#type: "checkbox",
                checked: flag,
                disabled: busy,
                aria_invalid: "{invalid}",
                aria_required: "{req}",
                aria_describedby: "{described}",
                onfocus: move |_| {
                    if let Some(mut fx) = input_focus {
                        fx.set(target);
                    }
                },
                onclick: move |_| {
                    let (stale, current) = {
                        let form = input_state.peek();
                        (form.seed() != check_seed, form.boolean(&check_id))
                    };
                    if stale {
                        return;
                    }
                    let mut form = input_state.write();
                    let _ = form.set_bool(&check_id, !current.unwrap_or(false));
                },
            }
        },
    };
    rsx! {
        div { class: "fx-field",
            label { class: "fx-label", r#for: "{input_id}",
                "{label_text}"
                if required {
                    span { aria_hidden: "true", " *" }
                }
            }
            {control}
            if let Some(hint) = field.hint.as_deref() {
                p { id: "{hint_id}", class: "fx-muted", "{hint}" }
            }
            if let Some(message) = error.as_ref() {
                p { id: "{error_id}", class: "fx-error", "{form_error_copy(message)}" }
            }
        }
    }
}

#[component]
pub fn WorkspaceForm(
    dom_id: String,
    title: String,
    fields: Vec<FormField>,
    values: Vec<(String, Option<FieldValueView>)>,
    seed: String,
    presentation: FormPresentation,
    port: Option<FormPortHandle>,
    on_submit: Option<EventHandler<FormSubmission>>,
    on_close: Option<EventHandler<()>>,
) -> Element {
    let state = use_signal(|| FormState::new(fields.clone(), values.clone(), seed.clone()));
    let mut focus_idx = use_signal(|| 0usize);
    let mut sync_state = state;
    if sync_state
        .write()
        .sync(fields.clone(), values.clone(), seed.clone())
    {
        focus_idx.set(0);
    }
    let dom_ok = dom_id_ok(&dom_id);
    let snapshot = state.read();
    let schema = snapshot.schema_error().cloned();
    let status = snapshot.status();
    let busy = snapshot.is_submitting();
    let failed = status == FormStatus::Failed;
    let form_message = snapshot.form_error().map(str::to_owned);
    let error_count = snapshot.error_count();
    let dirty = snapshot.is_dirty();
    let field_list = snapshot.fields().to_vec();
    let stamp = snapshot.stamp();
    drop(snapshot);
    let blocked = if !dom_ok {
        Some("Form identifier is invalid.".to_owned())
    } else {
        schema.as_ref().map(form_error_copy)
    };
    let has_port = port.is_some();
    let save_disabled = busy || blocked.is_some() || !has_port || status == FormStatus::Submitted;
    let save_label = if busy {
        "Saving…"
    } else if failed {
        "Retry save"
    } else {
        "Save"
    };
    let can_reset = !busy
        && blocked.is_none()
        && (dirty
            || status == FormStatus::Failed
            || status == FormStatus::Submitted
            || error_count > 0
            || form_message.is_some());
    let busy_text = if busy { "true" } else { "false" };
    let dom = if dom_ok {
        dom_id.clone()
    } else {
        "wf".to_owned()
    };
    let title_id = format!("{dom}-title");
    let close_id = format!("{dom}-close");
    let cancel_id = format!("{dom}-cancel");
    let save_id = format!("{dom}-save");
    let mut targets: Vec<String> = vec![close_id.clone()];
    if blocked.is_none() {
        for field in &field_list {
            targets.push(format!("{dom}-{}", field.id));
        }
    }
    targets.push(cancel_id.clone());
    targets.push(save_id.clone());
    let field_count = field_list.len();
    let save_state = state;
    let save_port = port.clone();
    let save_submit = on_submit.clone();
    let mut reset_state = state;
    let close_state = state;
    let close_handler = on_close.clone();
    let cancel_handler = on_close.clone();
    let target_len = targets.len();
    let backdrop_state = state;
    let backdrop_handler = on_close.clone();
    let key_state = state;
    let key_port = port.clone();
    let key_submit = on_submit.clone();
    let drawer_keys = on_close.clone();
    let drawer_targets = targets.clone();
    let drawer_key_stamp = stamp.clone();
    let drawer_save_stamp = stamp.clone();
    let inline_key_stamp = stamp.clone();
    let inline_save_stamp = stamp;
    let rows: Vec<Element> = if blocked.is_none() {
        field_list
            .iter()
            .enumerate()
            .map(|(index, field)| {
                field_row(
                    field,
                    &dom,
                    state,
                    port.clone(),
                    on_submit.clone(),
                    Some(focus_idx),
                    index + 1,
                )
            })
            .collect()
    } else {
        Vec::new()
    };
    let summary = if error_count > 0 {
        if error_count == 1 {
            "1 field needs attention.".to_owned()
        } else {
            format!("{error_count} fields need attention.")
        }
    } else {
        String::new()
    };
    let body = rsx! {
        if let Some(message) = blocked.as_ref() {
            p { class: "fx-error", role: "alert", "{message}" }
        }
        if blocked.is_none() && error_count > 0 {
            p { class: "fx-error", role: "alert", "{summary}" }
        }
        if let Some(message) = form_message.as_ref() {
            p { class: "fx-error", role: "alert", "{message}" }
        }
        if status == FormStatus::Submitted {
            p { class: "fx-muted", role: "status", aria_live: "polite", "Saved." }
        }
        for row in rows {
            {row}
        }
        if blocked.is_none() && field_count == 0 {
            p { class: "fx-muted", "Nothing to edit" }
        }
    };
    match presentation {
        FormPresentation::Drawer => rsx! {
            div {
                class: "fx-backdrop",
                aria_hidden: "true",
                onclick: move |_| close_form(backdrop_state, &backdrop_handler),
            }
            aside {
                class: "fx-drawer",
                role: "dialog",
                aria_modal: "true",
                aria_labelledby: "{title_id}",
                aria_busy: "{busy_text}",
                onkeydown: move |evt| {
                    if evt.key() == Key::Named(NamedKey::Escape) {
                        close_form(key_state, &drawer_keys);
                        return;
                    }
                    if submit_keys(&evt, key_state, &key_port, &key_submit, drawer_key_stamp.clone()) {
                        return;
                    }
                    if evt.key() == Key::Named(NamedKey::Tab) {
                        evt.prevent_default();
                        let next = trap_next(
                            *focus_idx.read(),
                            drawer_targets.len(),
                            evt.modifiers().contains(Modifiers::SHIFT),
                        );
                        focus_idx.set(next);
                        if let Some(id) = drawer_targets.get(next) {
                            focus_id(id);
                        }
                    }
                },
                div { class: "fx-drawer-head",
                    h2 { id: "{title_id}", class: "fx-h2", "{title}" }
                    button {
                        id: "{close_id}",
                        class: "fx-close",
                        r#type: "button",
                        aria_label: "Close {title}",
                        disabled: busy,
                        autofocus: true,
                        onfocus: move |_| focus_idx.set(0),
                        onclick: move |_| close_form(close_state, &close_handler),
                        "×"
                    }
                }
                div { class: "fx-drawer-body", {body} }
                div { class: "fx-drawer-foot",
                    button {
                        id: "{cancel_id}",
                        class: "fx-btn fx-btn-ghost",
                        r#type: "button",
                        disabled: busy,
                        onfocus: move |_| focus_idx.set(target_len.saturating_sub(2)),
                        onclick: move |_| close_form(close_state, &cancel_handler),
                        "Cancel"
                    }
                    button {
                        id: "{save_id}",
                        class: "fx-btn fx-btn-primary",
                        r#type: "button",
                        disabled: save_disabled,
                        onfocus: move |_| focus_idx.set(target_len.saturating_sub(1)),
                        onclick: move |_| {
                            submit_form(
                                save_state,
                                save_port.clone(),
                                save_submit.clone(),
                                drawer_save_stamp.clone(),
                            )
                        },
                        "{save_label}"
                    }
                }
            }
        },
        FormPresentation::Inline => rsx! {
            section {
                class: "fx-card",
                aria_labelledby: "{title_id}",
                aria_busy: "{busy_text}",
                onkeydown: move |evt| {
                    submit_keys(&evt, key_state, &key_port, &key_submit, inline_key_stamp.clone());
                },
                h2 { id: "{title_id}", class: "fx-h2", "{title}" }
                div {
                    style: "display:flex;flex-direction:column;gap:14px;margin-top:12px;",
                    {body}
                }
                div { class: "fx-actions",
                    button {
                        class: "fx-btn fx-btn-ghost",
                        r#type: "button",
                        disabled: !can_reset,
                        onclick: move |_| {
                            let mut form = reset_state.write();
                            form.reset();
                        },
                        "Reset"
                    }
                    button {
                        class: "fx-btn fx-btn-primary",
                        r#type: "button",
                        disabled: save_disabled,
                        onclick: move |_| {
                            submit_form(
                                save_state,
                                save_port.clone(),
                                save_submit.clone(),
                                inline_save_stamp.clone(),
                            )
                        },
                        "{save_label}"
                    }
                }
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_field(id: &str) -> FormField {
        FormField::new(id, "Note", FormFieldKind::Text).required(true)
    }

    fn number_field(id: &str) -> FormField {
        FormField::new(id, "Quantity", FormFieldKind::Number)
    }

    fn bool_field(id: &str) -> FormField {
        FormField::new(id, "Reviewed", FormFieldKind::Boolean)
    }

    fn trio() -> Vec<FormField> {
        vec![
            text_field("note"),
            number_field("qty"),
            bool_field("reviewed"),
        ]
    }

    fn seeded() -> FormState {
        FormState::new(trio(), seeded_values(), "menu-1:record-9")
    }

    fn seeded_values() -> Vec<(String, Option<FieldValueView>)> {
        vec![
            (
                "note".to_owned(),
                Some(FieldValueView::Text("start".to_owned())),
            ),
            ("qty".to_owned(), Some(FieldValueView::Number(2))),
            ("reviewed".to_owned(), Some(FieldValueView::Boolean(false))),
        ]
    }

    #[test]
    fn forged_initial_field_fails_closed() {
        let mut state = FormState::new(
            trio(),
            vec![("core_salary".to_owned(), Some(FieldValueView::Number(10)))],
            "menu-1:record-9",
        );
        assert!(matches!(
            state.schema_error(),
            Some(FormError::Schema(message)) if message.contains("core_salary")
        ));
        assert_eq!(state.submit(), None);
        assert!(matches!(
            state.set_text("note", "x".to_owned()),
            Err(FormError::Schema(_))
        ));
        assert_eq!(state.raw("note"), Some(""));
    }

    #[test]
    fn invalid_schemas_are_rejected() {
        let dup = FormState::new(vec![text_field("note"), text_field("note")], vec![], "seed");
        assert!(matches!(dup.schema_error(), Some(FormError::Schema(_))));
        let empty = FormState::new(vec![], vec![], "seed");
        assert!(matches!(empty.schema_error(), Some(FormError::Schema(_))));
        let bad_seed = FormState::new(trio(), vec![], "  ");
        assert!(matches!(
            bad_seed.schema_error(),
            Some(FormError::Schema(_))
        ));
        let bad_label = FormState::new(
            vec![FormField::new("note", "  ", FormFieldKind::Text)],
            vec![],
            "seed",
        );
        assert!(matches!(
            bad_label.schema_error(),
            Some(FormError::Schema(_))
        ));
        let mismatch = FormState::new(
            trio(),
            vec![(
                "qty".to_owned(),
                Some(FieldValueView::Text("two".to_owned())),
            )],
            "seed",
        );
        assert!(matches!(
            mismatch.schema_error(),
            Some(FormError::Schema(_))
        ));
    }

    #[test]
    fn typed_values_preserve_text_and_parse_numbers() {
        let mut state = seeded();
        assert_eq!(
            state.set_text("note", "  padded note  ".to_owned()),
            Ok(true)
        );
        assert_eq!(state.set_text("qty", " 042 ".to_owned()), Ok(true));
        assert_eq!(state.set_bool("reviewed", true), Ok(true));
        let submission = state.submit().expect("valid draft submits");
        assert_eq!(submission.key, "menu-1:record-9:0");
        assert_eq!(
            submission.values,
            vec![
                (
                    "note".to_owned(),
                    FieldValueView::Text("  padded note  ".to_owned())
                ),
                ("qty".to_owned(), FieldValueView::Number(42)),
                ("reviewed".to_owned(), FieldValueView::Boolean(true)),
            ]
        );
    }

    #[test]
    fn invalid_number_keeps_entered_text() {
        let mut state = seeded();
        assert_eq!(state.set_text("qty", "12x".to_owned()), Ok(true));
        assert_eq!(state.submit(), None);
        assert_eq!(state.raw("qty"), Some("12x"));
        assert_eq!(state.field_error("qty"), Some(&FormError::NotNumber));
        assert_eq!(state.status(), FormStatus::Editing);
        assert_eq!(state.error_count(), 1);
    }

    #[test]
    fn required_and_optional_empty_rules() {
        let mut state = FormState::new(
            vec![text_field("note"), number_field("qty")],
            vec![],
            "seed",
        );
        assert_eq!(state.submit(), None);
        assert_eq!(state.field_error("note"), Some(&FormError::Required));
        assert_eq!(state.field_error("qty"), None);
        assert_eq!(state.set_text("note", "ready".to_owned()), Ok(true));
        let submission = state.submit().expect("optional empty is omitted");
        assert_eq!(
            submission.values,
            vec![("note".to_owned(), FieldValueView::Text("ready".to_owned()))]
        );
    }

    #[test]
    fn server_failure_preserves_draft_and_retry_reuses_key() {
        let mut state = seeded();
        assert_eq!(state.set_text("note", "changed".to_owned()), Ok(true));
        let first = state.submit().expect("first submit");
        assert!(state.fail("Record was locked by another user."));
        assert_eq!(state.status(), FormStatus::Failed);
        assert_eq!(
            state.form_error(),
            Some("Record was locked by another user.")
        );
        assert_eq!(state.raw("note"), Some("changed"));
        let retry = state.submit().expect("retry submits");
        assert_eq!(retry.key, first.key);
        assert_eq!(retry.values, first.values);
        assert!(state.succeed());
        assert_eq!(state.status(), FormStatus::Submitted);
        assert!(!state.is_dirty());
        assert_eq!(state.form_error(), None);
        assert_eq!(state.submit(), None);
    }

    #[test]
    fn editing_after_failure_rotates_the_key_once() {
        let mut state = seeded();
        let first = state.submit().expect("submit");
        assert!(state.fail("offline"));
        assert_eq!(state.set_text("note", "start".to_owned()), Ok(false));
        assert_eq!(state.key(), first.key);
        assert_eq!(state.set_text("note", "next".to_owned()), Ok(true));
        let rotated = state.key();
        assert_ne!(rotated, first.key);
        assert_eq!(rotated, "menu-1:record-9:1");
        assert_eq!(state.set_text("note", "next again".to_owned()), Ok(true));
        assert_eq!(state.key(), rotated);
        assert_eq!(state.status(), FormStatus::Editing);
        assert_eq!(state.form_error(), None);
    }

    #[test]
    fn pending_submit_blocks_edits_and_double_submit() {
        let mut state = seeded();
        assert!(state.submit().is_some());
        assert_eq!(state.submit(), None);
        assert_eq!(
            state.set_text("note", "late".to_owned()),
            Err(FormError::Busy)
        );
        assert_eq!(state.set_bool("reviewed", true), Err(FormError::Busy));
        assert!(state.succeed());
        assert!(!state.succeed());
        assert!(!state.fail("late"));
    }

    #[test]
    fn unknown_and_mismatched_writes_are_rejected() {
        let mut state = seeded();
        assert_eq!(
            state.set_text("missing", "x".to_owned()),
            Err(FormError::Unknown("missing".to_owned()))
        );
        assert_eq!(
            state.set_text("reviewed", "true".to_owned()),
            Err(FormError::Mismatch("reviewed".to_owned()))
        );
        assert_eq!(
            state.set_bool("note", true),
            Err(FormError::Mismatch("note".to_owned()))
        );
        assert_eq!(state.field_error("missing"), None);
        assert!(!state.is_dirty());
    }

    #[test]
    fn reset_restores_base_and_clears_errors() {
        let mut state = seeded();
        assert!(!state.reset());
        assert_eq!(state.set_text("qty", "bad".to_owned()), Ok(true));
        assert_eq!(state.submit(), None);
        assert_eq!(state.error_count(), 1);
        assert!(state.reset());
        assert_eq!(state.raw("qty"), Some("2"));
        assert_eq!(state.error_count(), 0);
        assert!(!state.is_dirty());
        assert_eq!(state.status(), FormStatus::Editing);
    }

    #[test]
    fn reset_after_failure_rotates_the_key() {
        let mut state = seeded();
        let first = state.submit().expect("submit");
        assert!(state.fail("offline"));
        assert!(state.reset());
        assert_ne!(state.key(), first.key);
        assert_eq!(state.raw("note"), Some("start"));
    }

    #[test]
    fn overlong_text_and_numbers_are_rejected() {
        let mut state = FormState::new(
            vec![text_field("note"), number_field("qty")],
            vec![],
            "seed",
        );
        let long = "a".repeat(MAX_TEXT_CHARS + 1);
        assert_eq!(state.set_text("note", long.clone()), Ok(true));
        assert_eq!(state.set_text("qty", "9".repeat(33)), Ok(true));
        assert_eq!(state.submit(), None);
        assert_eq!(state.field_error("note"), Some(&FormError::TooLong));
        assert_eq!(state.field_error("qty"), Some(&FormError::NotNumber));
        assert_eq!(state.raw("note"), Some(long.as_str()));
        assert_eq!(state.set_text("note", "a".repeat(MAX_TEXT_CHARS)), Ok(true));
        assert_eq!(
            state.set_text("qty", "9999999999999999999999".to_owned()),
            Ok(true)
        );
        assert_eq!(state.submit(), None);
        assert_eq!(state.field_error("qty"), Some(&FormError::NotNumber));
    }

    #[test]
    fn sync_replaces_schema_values_and_key() {
        let mut state = seeded();
        assert!(state.submit().is_some());
        assert!(state.succeed());
        state.sync(
            vec![text_field("note")],
            vec![(
                "note".to_owned(),
                Some(FieldValueView::Text("fresh".to_owned())),
            )],
            "other-seed",
        );
        assert_eq!(state.fields().len(), 1);
        assert_eq!(state.raw("note"), Some("fresh"));
        assert_eq!(state.key(), "other-seed:0");
        assert_eq!(state.status(), FormStatus::Editing);
        assert!(!state.is_dirty());
    }

    #[test]
    fn sync_same_source_preserves_draft_and_errors() {
        let mut state = seeded();
        assert_eq!(state.set_text("note", "draft".to_owned()), Ok(true));
        assert_eq!(state.set_text("qty", "bad".to_owned()), Ok(true));
        assert_eq!(state.submit(), None);
        assert_eq!(state.error_count(), 1);
        let changed = state.sync(trio(), seeded_values(), "menu-1:record-9");
        assert!(!changed);
        assert_eq!(state.raw("note"), Some("draft"));
        assert_eq!(state.raw("qty"), Some("bad"));
        assert_eq!(state.field_error("qty"), Some(&FormError::NotNumber));
        assert_eq!(state.key(), "menu-1:record-9:0");
        assert!(state.is_dirty());
    }

    #[test]
    fn sync_missing_and_explicit_none_are_same_source() {
        let fields = || vec![text_field("note"), number_field("qty")];
        let mut state = FormState::new(fields(), vec![], "seed");
        assert_eq!(state.set_text("qty", "7".to_owned()), Ok(true));
        let changed = state.sync(
            fields(),
            vec![("note".to_owned(), None), ("qty".to_owned(), None)],
            "seed",
        );
        assert!(!changed);
        assert_eq!(state.raw("qty"), Some("7"));
    }

    #[test]
    fn sync_changed_seed_resets_draft() {
        let mut state = seeded();
        assert_eq!(state.set_text("note", "draft".to_owned()), Ok(true));
        assert!(state.sync(trio(), seeded_values(), "menu-1:record-10"));
        assert_eq!(state.raw("note"), Some("start"));
        assert_eq!(state.key(), "menu-1:record-10:0");
        assert!(!state.is_dirty());
        assert_eq!(state.status(), FormStatus::Editing);
    }

    #[test]
    fn sync_changed_initial_resets_draft() {
        let mut state = seeded();
        assert_eq!(state.set_text("note", "draft".to_owned()), Ok(true));
        let mut values = seeded_values();
        values[0] = (
            "note".to_owned(),
            Some(FieldValueView::Text("next".to_owned())),
        );
        assert!(state.sync(trio(), values, "menu-1:record-9"));
        assert_eq!(state.raw("note"), Some("next"));
        assert!(!state.is_dirty());
    }

    #[test]
    fn sync_changed_fields_drops_hidden_values() {
        let mut state = seeded();
        assert_eq!(state.set_text("qty", "99".to_owned()), Ok(true));
        assert!(state.sync(
            vec![text_field("note")],
            vec![(
                "note".to_owned(),
                Some(FieldValueView::Text("fresh".to_owned())),
            )],
            "menu-1:record-9",
        ));
        assert_eq!(state.fields().len(), 1);
        assert_eq!(state.raw("qty"), None);
        assert_eq!(state.boolean("reviewed"), None);
        assert_eq!(
            state.set_text("qty", "1".to_owned()),
            Err(FormError::Unknown("qty".to_owned()))
        );
        let submission = state.submit().expect("visible fields submit");
        assert_eq!(
            submission.values,
            vec![(
                "note".to_owned(),
                FieldValueView::Text("fresh".to_owned())
            )]
        );
    }

    #[test]
    fn sync_same_source_after_save_keeps_submitted_state() {
        let mut state = seeded();
        assert!(state.submit().is_some());
        assert!(state.succeed());
        assert!(!state.sync(trio(), seeded_values(), "menu-1:record-9"));
        assert_eq!(state.status(), FormStatus::Submitted);
        assert_eq!(state.raw("note"), Some("start"));
        assert!(!state.is_dirty());
    }

    #[test]
    fn stamp_matches_only_current_source() {
        let mut state = seeded();
        let stamp = state.stamp();
        assert!(state.matches_stamp(&stamp));
        assert_eq!(state.set_text("note", "draft".to_owned()), Ok(true));
        assert!(!state.sync(trio(), seeded_values(), "menu-1:record-9"));
        assert!(state.matches_stamp(&stamp));
        assert!(state.sync(trio(), seeded_values(), "menu-1:record-10"));
        assert!(!state.matches_stamp(&stamp));
        let stamp = state.stamp();
        assert!(state.matches_stamp(&stamp));
        assert!(state.sync(
            vec![text_field("note")],
            vec![(
                "note".to_owned(),
                Some(FieldValueView::Text("start".to_owned())),
            )],
            "menu-1:record-10",
        ));
        assert!(!state.matches_stamp(&stamp));
    }

    #[test]
    fn sync_during_submit_invalidates_pending_outcome() {
        let mut state = seeded();
        assert!(state.submit().is_some());
        assert!(state.sync(trio(), seeded_values(), "menu-1:record-10"));
        assert!(!state.succeed());
        assert!(!state.fail("late"));
        assert_eq!(state.status(), FormStatus::Editing);
        assert_eq!(state.key(), "menu-1:record-10:0");
    }

    #[test]
    fn raw_port_errors_are_sanitized() {
        let mut state = seeded();
        assert!(state.submit().is_some());
        assert!(state.fail("bad\u{1}news"));
        assert_eq!(
            state.form_error(),
            Some("The save could not be completed. Try again.")
        );
        assert!(state.submit().is_some());
        assert!(state.fail("x".repeat(MAX_TEXT_CHARS + 1)));
        assert_eq!(
            state.form_error(),
            Some("The save could not be completed. Try again.")
        );
        assert!(state.submit().is_some());
        assert!(state.fail("   "));
        assert_eq!(
            state.form_error(),
            Some("The save could not be completed. Try again.")
        );
        assert!(state.submit().is_some());
        assert!(state.fail("Record was locked."));
        assert_eq!(state.form_error(), Some("Record was locked."));
    }

    #[test]
    fn dom_ids_and_trap_wrap() {
        assert!(dom_id_ok("shift-form-1"));
        assert!(dom_id_ok("a_b"));
        assert!(!dom_id_ok(""));
        assert!(!dom_id_ok(" has space"));
        assert!(!dom_id_ok("bad/slash"));
        assert_eq!(trap_next(0, 0, false), 0);
        assert_eq!(trap_next(0, 3, false), 1);
        assert_eq!(trap_next(2, 3, false), 0);
        assert_eq!(trap_next(0, 3, true), 2);
        assert_eq!(trap_next(2, 3, true), 1);
        assert_eq!(trap_next(9, 3, true), 2);
    }

    #[test]
    fn error_copy_covers_each_variant() {
        assert_eq!(
            form_error_copy(&FormError::Schema("bad schema".to_owned())),
            "bad schema"
        );
        assert_eq!(
            form_error_copy(&FormError::Unknown("x".to_owned())),
            "Unknown field: x."
        );
        assert_eq!(
            form_error_copy(&FormError::Mismatch("x".to_owned())),
            "Field x has the wrong value type."
        );
        assert_eq!(
            form_error_copy(&FormError::Busy),
            "Wait for the current save to finish."
        );
        assert_eq!(
            form_error_copy(&FormError::Required),
            "This field is required."
        );
        assert_eq!(
            form_error_copy(&FormError::NotNumber),
            "Enter a whole number."
        );
        assert_eq!(
            form_error_copy(&FormError::TooLong),
            format!("Use at most {MAX_TEXT_CHARS} characters.")
        );
        assert_eq!(FormError::Required.to_string(), "This field is required.");
    }
}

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
    pub read_only: bool,
    pub hint: Option<String>,
}

impl FormField {
    pub fn new(id: impl Into<String>, label: impl Into<String>, kind: FormFieldKind) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            kind,
            required: false,
            read_only: false,
            hint: None,
        }
    }

    pub fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }

    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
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
    ReadOnly,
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
        FormError::Unknown(id) => match shown_id(id) {
            Some(id) => format!("Unknown field: {id}."),
            None => "Unknown field.".to_owned(),
        },
        FormError::Mismatch(id) => match shown_id(id) {
            Some(id) => format!("Field {id} has the wrong value type."),
            None => "This field has the wrong value type.".to_owned(),
        },
        FormError::Busy => "Wait for the current save to finish.".to_owned(),
        FormError::Required => "This field is required.".to_owned(),
        FormError::NotNumber => "Enter a whole number.".to_owned(),
        FormError::TooLong => format!("Use at most {MAX_TEXT_CHARS} characters."),
        FormError::ReadOnly => "This field is read-only.".to_owned(),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FormStatus {
    #[default]
    Editing,
    Submitting,
    Failed,
    Uncertain,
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
    Bool(Option<bool>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormSubmission {
    pub key: String,
    pub values: Vec<(String, FieldValueView)>,
    pub cleared: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SubmitOutcome {
    Delivered,
    Rejected(String),
    Uncertain(String),
}

pub trait FormPort: Send + Sync {
    fn submit(&self, submission: &FormSubmission) -> Result<(), String>;

    fn submit_outcome(&self, submission: &FormSubmission) -> SubmitOutcome {
        match self.submit(submission) {
            Ok(()) => SubmitOutcome::Delivered,
            Err(message) => SubmitOutcome::Rejected(message),
        }
    }

    fn submit_widget(
        &self,
        _widget: &str,
        submission: &FormSubmission,
        complete: Box<dyn FnOnce(SubmitOutcome)>,
    ) {
        complete(self.submit_outcome(submission));
    }
}

#[derive(Clone)]
pub struct FormPortHandle(pub Arc<dyn FormPort>);

impl PartialEq for FormPortHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn clean_message(message: &str, fallback: &str) -> String {
    let cleaned = message.trim();
    if cleaned.is_empty()
        || cleaned.chars().count() > MAX_TEXT_CHARS
        || cleaned.chars().any(char::is_control)
    {
        fallback.to_owned()
    } else {
        cleaned.to_owned()
    }
}

fn bounded(value: &str, max: usize) -> bool {
    value.chars().count() <= max
        && !value
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
}

fn shown_id(value: &str) -> Option<&str> {
    id_ok(value).then_some(value)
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
    if !fields.iter().any(|field| !field.read_only) {
        return Some(FormError::Schema("Form has no writable fields.".to_owned()));
    }
    if fields.len() > 512 {
        return Some(FormError::Schema("Form has too many fields.".to_owned()));
    }
    let mut seen: Vec<&str> = Vec::with_capacity(fields.len());
    for field in fields {
        if !id_ok(&field.id) {
            return Some(FormError::Schema("Field id is invalid.".to_owned()));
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
            return Some(FormError::Schema(match shown_id(id) {
                Some(id) => format!("Unknown field: {id}."),
                None => "Unknown field.".to_owned(),
            }));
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
            Some(FieldValueView::Boolean(current)) => Draft::Bool(Some(*current)),
            _ => Draft::Bool(None),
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
            Draft::Bool(Some(current)) => Ok(Some(FieldValueView::Boolean(*current))),
            Draft::Bool(None) => {
                if field.required {
                    Err(FormError::Required)
                } else {
                    Ok(None)
                }
            }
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
    epoch: u64,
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
        epoch: 0,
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
    sent_cleared: Option<Vec<String>>,
    delivered: Option<Vec<(String, FieldValueView)>>,
    pending: Option<Vec<Option<FieldValueView>>>,
    pending_key: Option<String>,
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
            sent_cleared: None,
            delivered: None,
            pending: None,
            pending_key: None,
            source,
        }
    }

    fn needs_sync(
        &self,
        fields: &[FormField],
        initial: &[(String, Option<FieldValueView>)],
        seed: &str,
    ) -> bool {
        let mut candidate = source_of(fields, initial, seed);
        candidate.epoch = self.source.epoch;
        candidate != self.source
    }

    pub fn sync(
        &mut self,
        fields: Vec<FormField>,
        initial: Vec<(String, Option<FieldValueView>)>,
        seed: impl Into<String>,
    ) -> bool {
        let seed = seed.into();
        if !self.needs_sync(&fields, &initial, &seed) {
            return false;
        }
        let epoch = self.source.epoch.saturating_add(1);
        let attempt = self.attempt.saturating_add(u64::from(
            self.sent.is_some() || self.pending_key.is_some(),
        ));
        let kept: Vec<Option<Draft>> = fields
            .iter()
            .map(|field| {
                if self.seed != seed || self.schema.is_some() || field.read_only {
                    return None;
                }
                let index = self.index(&field.id)?;
                let old = &self.fields[index];
                if old.kind != field.kind || old.read_only != field.read_only {
                    return None;
                }
                let base = initial
                    .iter()
                    .find(|(id, _)| id == &field.id)
                    .map(|(_, value)| value.clone())
                    .unwrap_or_default();
                (self.base[index] == base).then(|| self.draft[index].clone())
            })
            .collect();
        *self = Self::new(fields, initial, seed);
        self.source.epoch = epoch;
        self.attempt = attempt;
        if self.schema.is_none() {
            for (index, draft) in kept.into_iter().enumerate() {
                if let Some(draft) = draft {
                    let error = parse_draft(&self.fields[index], &draft).err();
                    self.draft[index] = draft;
                    self.errors[index] = error;
                }
            }
        }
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

    pub fn is_uncertain(&self) -> bool {
        self.status == FormStatus::Uncertain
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

    fn stamp(&self) -> Source {
        self.source.clone()
    }

    fn matches_stamp(&self, stamp: &Source) -> bool {
        &self.source == stamp
    }

    fn key_matches(&self, key: &str) -> bool {
        self.pending_key.as_deref() == Some(key)
    }

    fn is_current_submission(&self, stamp: &Source, key: &str) -> bool {
        self.matches_stamp(stamp)
            && self.status == FormStatus::Submitting
            && self.key_matches(key)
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
            Some(Draft::Bool(current)) => *current,
            _ => None,
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.fields.iter().enumerate().any(|(index, field)| {
            !field.read_only && self.draft[index] != draft_from(field.kind, &self.base[index])
        })
    }

    pub fn values(&self) -> Result<Vec<(String, FieldValueView)>, Vec<(String, FormError)>> {
        let mut values = Vec::with_capacity(self.fields.len());
        let mut failures = Vec::new();
        for (index, field) in self.fields.iter().enumerate() {
            if field.read_only {
                continue;
            }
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
        let changed = self.draft[index] != Draft::Bool(Some(value));
        if changed {
            self.draft[index] = Draft::Bool(Some(value));
            self.touch(index);
        }
        Ok(changed)
    }

    fn set_text_if_current(&mut self, stamp: &Source, id: &str, raw: String) -> bool {
        if !self.matches_stamp(stamp) {
            return false;
        }
        matches!(self.set_text(id, raw), Ok(_))
    }

    fn toggle_bool_if_current(&mut self, stamp: &Source, id: &str) -> bool {
        if !self.matches_stamp(stamp) {
            return false;
        }
        let current = self.boolean(id).unwrap_or(false);
        matches!(self.set_bool(id, !current), Ok(_))
    }

    fn reset_if_current(&mut self, stamp: &Source) -> bool {
        if !self.matches_stamp(stamp) {
            return false;
        }
        self.reset()
    }

    pub fn validate(&mut self) -> bool {
        if self.schema.is_some() {
            return false;
        }
        let mut valid = true;
        for (index, field) in self.fields.iter().enumerate() {
            if field.read_only {
                self.errors[index] = None;
                continue;
            }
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

    fn validate_if_current(&mut self, stamp: &Source) -> bool {
        if !self.matches_stamp(stamp) {
            return false;
        }
        self.validate()
    }

    pub fn submit(&mut self) -> Option<FormSubmission> {
        if self.schema.is_some() {
            return None;
        }
        if matches!(
            self.status,
            FormStatus::Submitting | FormStatus::Submitted | FormStatus::Uncertain
        ) {
            return None;
        }
        if !self.validate() {
            self.status = FormStatus::Editing;
            self.form_error = None;
            return None;
        }
        let values = self.values().ok()?;
        if self.delivered.as_ref() == Some(&values) {
            self.status = FormStatus::Submitted;
            self.form_error = None;
            return None;
        }
        let pending: Vec<Option<FieldValueView>> = self
            .fields
            .iter()
            .enumerate()
            .map(|(index, field)| {
                if field.read_only {
                    self.base[index].clone()
                } else {
                    parse_draft(field, &self.draft[index]).ok().flatten()
                }
            })
            .collect();
        let cleared = self.cleared_now();
        self.sent = Some(values.clone());
        self.sent_cleared = Some(cleared.clone());
        self.pending = Some(pending);
        self.pending_key = Some(self.key());
        self.status = FormStatus::Submitting;
        self.form_error = None;
        Some(FormSubmission {
            key: self.key(),
            values,
            cleared,
        })
    }

    fn submit_if_current(&mut self, stamp: &Source) -> Option<FormSubmission> {
        if !self.matches_stamp(stamp) {
            return None;
        }
        self.submit()
    }

    fn succeed_if_current(&mut self, stamp: &Source) -> bool {
        if !self.matches_stamp(stamp) {
            return false;
        }
        self.succeed()
    }

    fn fail_if_current(&mut self, stamp: &Source, message: impl Into<String>) -> bool {
        if !self.matches_stamp(stamp) {
            return false;
        }
        self.fail(message)
    }

    fn fail_uncertain_if_current(&mut self, stamp: &Source, message: impl Into<String>) -> bool {
        if !self.matches_stamp(stamp) {
            return false;
        }
        self.fail_uncertain(message)
    }

    pub fn fail(&mut self, message: impl Into<String>) -> bool {
        let Some(key) = self.pending_key.clone() else {
            return false;
        };
        self.fail_for(&key, message)
    }

    pub fn fail_for(&mut self, key: &str, message: impl Into<String>) -> bool {
        if self.status != FormStatus::Submitting || !self.key_matches(key) {
            return false;
        }
        self.form_error = Some(clean_message(
            &message.into(),
            "The save could not be completed. Try again.",
        ));
        self.pending = None;
        self.pending_key = None;
        self.status = FormStatus::Failed;
        true
    }

    pub fn fail_uncertain(&mut self, message: impl Into<String>) -> bool {
        let Some(key) = self.pending_key.clone() else {
            return false;
        };
        self.fail_uncertain_for(&key, message)
    }

    pub fn fail_uncertain_for(&mut self, key: &str, message: impl Into<String>) -> bool {
        if self.status != FormStatus::Submitting || !self.key_matches(key) {
            return false;
        }
        self.form_error = Some(clean_message(
            &message.into(),
            "We could not confirm this save completed. Retry the same save to check safely, or discard it.",
        ));
        self.status = FormStatus::Uncertain;
        true
    }

    pub fn succeed(&mut self) -> bool {
        let Some(key) = self.pending_key.clone() else {
            return false;
        };
        self.succeed_for(&key)
    }

    pub fn succeed_for(&mut self, key: &str) -> bool {
        if self.status != FormStatus::Submitting || !self.key_matches(key) {
            return false;
        }
        if let Some(pending) = self.pending.take() {
            self.base = pending;
            self.draft = self
                .fields
                .iter()
                .enumerate()
                .map(|(index, field)| draft_from(field.kind, &self.base[index]))
                .collect();
        }
        self.delivered = self.sent.clone();
        for slot in self.errors.iter_mut() {
            *slot = None;
        }
        self.pending_key = None;
        self.form_error = None;
        self.status = FormStatus::Submitted;
        true
    }

    pub fn retry_uncertain(&mut self) -> Option<FormSubmission> {
        if self.status != FormStatus::Uncertain {
            return None;
        }
        let key = self.pending_key.clone()?;
        let values = self.sent.clone()?;
        let cleared = self.sent_cleared.clone().unwrap_or_default();
        self.form_error = None;
        self.status = FormStatus::Submitting;
        Some(FormSubmission {
            key,
            values,
            cleared,
        })
    }

    fn retry_uncertain_if_current(&mut self, stamp: &Source) -> Option<FormSubmission> {
        if !self.matches_stamp(stamp) {
            return None;
        }
        self.retry_uncertain()
    }

    pub fn discard_uncertain(&mut self) -> bool {
        if self.status != FormStatus::Uncertain {
            return false;
        }
        self.attempt = self.attempt.saturating_add(1);
        self.sent = None;
        self.sent_cleared = None;
        self.pending = None;
        self.pending_key = None;
        for slot in self.errors.iter_mut() {
            *slot = None;
        }
        self.form_error = None;
        self.status = FormStatus::Editing;
        true
    }

    fn discard_uncertain_if_current(&mut self, stamp: &Source) -> bool {
        if !self.matches_stamp(stamp) {
            return false;
        }
        self.discard_uncertain()
    }

    pub fn revoke(&mut self) -> bool {
        let changed = self.pending_key.is_some()
            || self.sent.is_some()
            || self.is_dirty()
            || self.status != FormStatus::Editing
            || self.form_error.is_some()
            || self.error_count() > 0;
        if !changed {
            return false;
        }
        if self.sent.is_some() || self.pending_key.is_some() {
            self.attempt = self.attempt.saturating_add(1);
        }
        self.draft = self
            .fields
            .iter()
            .enumerate()
            .map(|(index, field)| draft_from(field.kind, &self.base[index]))
            .collect();
        for slot in self.errors.iter_mut() {
            *slot = None;
        }
        self.sent = None;
        self.sent_cleared = None;
        self.pending = None;
        self.pending_key = None;
        self.form_error = None;
        self.status = FormStatus::Editing;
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
        if matches!(
            self.status,
            FormStatus::Submitting
                | FormStatus::Failed
                | FormStatus::Uncertain
                | FormStatus::Submitted
        ) && self.sent.is_some()
        {
            self.attempt = self.attempt.saturating_add(1);
        }
        self.sent = None;
        self.sent_cleared = None;
        self.pending = None;
        self.pending_key = None;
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
        if matches!(self.status, FormStatus::Submitting | FormStatus::Uncertain) {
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
        if field.read_only {
            return Err(FormError::ReadOnly);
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

    fn cleared_now(&self) -> Vec<String> {
        self.fields
            .iter()
            .enumerate()
            .filter_map(|(index, field)| {
                if field.read_only || self.base[index].is_none() {
                    return None;
                }
                match parse_draft(field, &self.draft[index]) {
                    Ok(None) => Some(field.id.clone()),
                    _ => None,
                }
            })
            .collect()
    }

    fn payload_differs(&self) -> bool {
        match self.sent.as_ref() {
            None => false,
            Some(sent) => {
                let cleared = self.sent_cleared.as_deref().unwrap_or_default();
                self.values()
                    .map(|values| values != *sent || self.cleared_now().as_slice() != cleared)
                    .unwrap_or(true)
            }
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
    stamp: Source,
) {
    if !state.peek().matches_stamp(&stamp) {
        return;
    }
    let Some(port) = port else {
        let mut form = state.write();
        if form.validate_if_current(&stamp)
            && matches!(form.status(), FormStatus::Editing | FormStatus::Failed)
        {
            form.form_error = Some("Saving is unavailable.".to_owned());
        }
        return;
    };
    let payload = {
        let mut form = state.write();
        if form.status() == FormStatus::Uncertain {
            form.retry_uncertain_if_current(&stamp)
        } else {
            form.submit_if_current(&stamp)
        }
    };
    let Some(payload) = payload else {
        return;
    };
    if !state.peek().is_current_submission(&stamp, &payload.key) {
        return;
    }
    let key = payload.key.clone();
    let mut complete_state = state;
    let complete_stamp = stamp;
    let complete_payload = payload.clone();
    port.0.submit_widget(
        "",
        &payload,
        Box::new(move |outcome| {
            let delivered = {
                let mut form = complete_state.write();
                if !form.is_current_submission(&complete_stamp, &key) {
                    return;
                }
                match outcome {
                    SubmitOutcome::Delivered => form.succeed_if_current(&complete_stamp),
                    SubmitOutcome::Rejected(message) => {
                        form.fail_if_current(&complete_stamp, message);
                        false
                    }
                    SubmitOutcome::Uncertain(message) => {
                        form.fail_uncertain_if_current(&complete_stamp, message);
                        false
                    }
                }
            };
            if delivered {
                if let Some(handler) = on_submit.as_ref() {
                    handler.call(complete_payload);
                }
            }
        }),
    );
}

fn close_form(
    state: Signal<FormState>,
    on_close: &Option<EventHandler<()>>,
    stamp: &Source,
) {
    let form = state.read();
    if form.is_submitting() || !form.matches_stamp(stamp) {
        return;
    }
    drop(form);
    if let Some(handler) = on_close {
        handler.call(());
    }
}

fn submit_keys(
    evt: &KeyboardEvent,
    state: Signal<FormState>,
    port: &Option<FormPortHandle>,
    on_submit: &Option<EventHandler<FormSubmission>>,
    stamp: Source,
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
    let check_state = match snapshot.boolean(&fid) {
        Some(true) => "true",
        Some(false) => "false",
        None => "mixed",
    };
    let busy = snapshot.is_submitting();
    let read_only = field.read_only;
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
    let text_stamp = stamp.clone();
    let number_stamp = stamp.clone();
    let check_stamp = stamp.clone();
    let enter_stamp = stamp;
    let control = match field.kind {
        FormFieldKind::Text => rsx! {
            input {
                id: "{input_id}",
                class: "fx-input",
                r#type: "text",
                autocomplete: "off",
                disabled: busy || read_only,
                value: "{raw}",
                aria_invalid: "{invalid}",
                aria_required: "{req}",
                aria_describedby: "{described}",
                oninput: move |evt| {
                    let mut form = input_state.write();
                    form.set_text_if_current(&text_stamp, &text_id, evt.value());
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
                disabled: busy || read_only,
                value: "{raw}",
                aria_invalid: "{invalid}",
                aria_required: "{req}",
                aria_describedby: "{described}",
                oninput: move |evt| {
                    let mut form = input_state.write();
                    form.set_text_if_current(&number_stamp, &number_id, evt.value());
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
                aria_checked: "{check_state}",
                disabled: busy || read_only,
                aria_invalid: "{invalid}",
                aria_required: "{req}",
                aria_describedby: "{described}",
                onfocus: move |_| {
                    if let Some(mut fx) = input_focus {
                        fx.set(target);
                    }
                },
                onclick: move |_| {
                    let mut form = input_state.write();
                    form.toggle_bool_if_current(&check_stamp, &check_id);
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
    let mut state = use_signal(|| FormState::new(fields.clone(), values.clone(), seed.clone()));
    let mut focus_idx = use_signal(|| 0usize);
    let mut had_port = use_signal(|| port.is_some());
    let needs_sync = state.peek().needs_sync(&fields, &values, &seed);
    let changed =
        needs_sync && state.write().sync(fields.clone(), values.clone(), seed.clone());
    if *had_port.peek() != port.is_some() {
        let now = port.is_some();
        had_port.set(now);
        if !now {
            state.write().revoke();
        }
    }
    if changed && *focus_idx.peek() != 0 {
        focus_idx.set(0);
    }
    let dom_ok = dom_id_ok(&dom_id);
    let snapshot = state.read();
    let schema = snapshot.schema_error().cloned();
    let status = snapshot.status();
    let busy = snapshot.is_submitting();
    let failed = status == FormStatus::Failed;
    let uncertain = status == FormStatus::Uncertain;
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
    } else if failed || uncertain {
        "Retry save"
    } else {
        "Save"
    };
    let can_reset = !busy
        && blocked.is_none()
        && (dirty
            || status == FormStatus::Failed
            || status == FormStatus::Uncertain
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
    let backdrop_stamp = stamp.clone();
    let escape_stamp = stamp.clone();
    let close_stamp = stamp.clone();
    let cancel_stamp = stamp.clone();
    let reset_stamp = stamp.clone();
    let discard_stamp = stamp.clone();
    let mut discard_state = state;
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
        if uncertain {
            button {
                class: "fx-btn fx-btn-ghost",
                r#type: "button",
                onclick: move |_| {
                    let mut form = discard_state.write();
                    form.discard_uncertain_if_current(&discard_stamp);
                },
                "Discard uncertain save"
            }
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
                onclick: move |_| close_form(backdrop_state, &backdrop_handler, &backdrop_stamp),
            }
            aside {
                class: "fx-drawer",
                role: "dialog",
                aria_modal: "true",
                aria_labelledby: "{title_id}",
                aria_busy: "{busy_text}",
                onkeydown: move |evt| {
                    if evt.key() == Key::Named(NamedKey::Escape) {
                        close_form(key_state, &drawer_keys, &escape_stamp);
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
                        onclick: move |_| close_form(close_state, &close_handler, &close_stamp),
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
                        onclick: move |_| close_form(close_state, &cancel_handler, &cancel_stamp),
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
                            form.reset_if_current(&reset_stamp);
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
    fn required_boolean_needs_explicit_value() {
        let reviewed =
            FormField::new("reviewed", "Reviewed", FormFieldKind::Boolean).required(true);
        let mut state = FormState::new(vec![reviewed], vec![], "seed");
        assert_eq!(state.submit(), None);
        assert_eq!(state.field_error("reviewed"), Some(&FormError::Required));
        assert_eq!(state.set_bool("reviewed", false), Ok(true));
        let submission = state.submit().expect("explicit false satisfies required");
        assert_eq!(
            submission.values,
            vec![(
                "reviewed".to_owned(),
                FieldValueView::Boolean(false)
            )]
        );
    }

    #[test]
    fn schema_errors_do_not_echo_hostile_ids() {
        let hostile = "x".repeat(MAX_ID_CHARS + 1);
        let state = FormState::new(
            vec![FormField::new(hostile.clone(), "Note", FormFieldKind::Text)],
            vec![],
            "seed",
        );
        assert!(matches!(
            state.schema_error(),
            Some(FormError::Schema(message)) if message.as_str() == "Field id is invalid."
        ));
        let state = FormState::new(
            vec![text_field("note")],
            vec![(hostile.clone(), None)],
            "seed",
        );
        assert!(matches!(
            state.schema_error(),
            Some(FormError::Schema(message)) if message.as_str() == "Unknown field."
        ));
        assert_eq!(
            form_error_copy(&FormError::Unknown(hostile.clone())),
            "Unknown field."
        );
        assert_eq!(
            form_error_copy(&FormError::Mismatch(hostile)),
            "This field has the wrong value type."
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
    fn delivered_payload_cannot_resubmit_after_edit_revert() {
        let mut state = seeded();
        assert!(state.submit().is_some());
        assert!(state.succeed());
        assert_eq!(state.set_text("note", "other".to_owned()), Ok(true));
        assert_eq!(state.set_text("note", "start".to_owned()), Ok(true));
        assert_eq!(state.submit(), None);
        assert_eq!(state.status(), FormStatus::Submitted);
        assert!(state.reset());
        assert_eq!(state.submit(), None);
        assert_eq!(state.set_text("note", "next".to_owned()), Ok(true));
        let next = state.submit().expect("changed payload submits");
        assert_eq!(
            next.values[0],
            ("note".to_owned(), FieldValueView::Text("next".to_owned()))
        );
        assert!(state.succeed());
        assert_eq!(state.set_bool("reviewed", true), Ok(true));
        assert!(state.submit().is_some());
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
        assert_eq!(state.key(), "other-seed:1");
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
    fn role_removal_preserves_permitted_drafts_and_drops_hidden() {
        let mut state = seeded();
        assert_eq!(state.set_text("note", "draft note".to_owned()), Ok(true));
        assert_eq!(state.set_text("qty", "99".to_owned()), Ok(true));
        assert_eq!(state.set_bool("reviewed", true), Ok(true));
        assert!(state.sync(
            vec![text_field("note"), bool_field("reviewed")],
            vec![
                (
                    "note".to_owned(),
                    Some(FieldValueView::Text("start".to_owned())),
                ),
                ("reviewed".to_owned(), Some(FieldValueView::Boolean(false))),
            ],
            "menu-1:record-9",
        ));
        assert_eq!(state.raw("note"), Some("draft note"));
        assert_eq!(state.boolean("reviewed"), Some(true));
        assert_eq!(state.raw("qty"), None);
        assert_eq!(
            state.set_text("qty", "1".to_owned()),
            Err(FormError::Unknown("qty".to_owned()))
        );
        assert!(state.is_dirty());
        let submission = state.submit().expect("permitted drafts submit");
        assert_eq!(
            submission.values,
            vec![
                (
                    "note".to_owned(),
                    FieldValueView::Text("draft note".to_owned())
                ),
                ("reviewed".to_owned(), FieldValueView::Boolean(true)),
            ]
        );
        let mut state = seeded();
        assert_eq!(state.set_bool("reviewed", true), Ok(true));
        assert_eq!(state.set_text("qty", "7".to_owned()), Ok(true));
        assert!(state.sync(
            vec![text_field("note"), number_field("qty")],
            vec![
                (
                    "note".to_owned(),
                    Some(FieldValueView::Text("start".to_owned())),
                ),
                ("qty".to_owned(), Some(FieldValueView::Number(2))),
            ],
            "menu-1:record-9",
        ));
        assert_eq!(state.boolean("reviewed"), None);
        assert_eq!(state.raw("qty"), Some("7"));
        assert_eq!(
            state.set_bool("reviewed", false),
            Err(FormError::Unknown("reviewed".to_owned()))
        );
        let submission = state.submit().expect("submit without hidden bool");
        assert_eq!(
            submission.values,
            vec![
                (
                    "note".to_owned(),
                    FieldValueView::Text("start".to_owned())
                ),
                ("qty".to_owned(), FieldValueView::Number(7)),
            ]
        );
    }

    #[test]
    fn sync_conditional_change_revalidates_kept_drafts() {
        let mut state = seeded();
        assert_eq!(state.set_text("note", "draft note".to_owned()), Ok(true));
        assert_eq!(state.set_text("qty", "bad".to_owned()), Ok(true));
        assert!(!state.validate());
        assert_eq!(state.field_error("qty"), Some(&FormError::NotNumber));
        assert!(state.sync(
            vec![text_field("note"), number_field("qty")],
            vec![
                (
                    "note".to_owned(),
                    Some(FieldValueView::Text("start".to_owned())),
                ),
                ("qty".to_owned(), Some(FieldValueView::Number(2))),
            ],
            "menu-1:record-9",
        ));
        assert_eq!(state.raw("note"), Some("draft note"));
        assert_eq!(state.raw("qty"), Some("bad"));
        assert_eq!(state.field_error("qty"), Some(&FormError::NotNumber));
        assert_eq!(state.error_count(), 1);
        assert_eq!(state.submit(), None);
        assert_eq!(state.set_text("qty", "7".to_owned()), Ok(true));
        let submission = state.submit().expect("fixed draft submits without hidden field");
        assert_eq!(
            submission.values,
            vec![
                (
                    "note".to_owned(),
                    FieldValueView::Text("draft note".to_owned())
                ),
                ("qty".to_owned(), FieldValueView::Number(7)),
            ]
        );
        let mut state = FormState::new(
            vec![FormField::new("note", "Note", FormFieldKind::Text)],
            vec![],
            "seed",
        );
        assert_eq!(state.error_count(), 0);
        assert!(state.sync(
            vec![FormField::new("note", "Note", FormFieldKind::Text).required(true)],
            vec![],
            "seed",
        ));
        assert_eq!(state.field_error("note"), Some(&FormError::Required));
        assert_eq!(state.submit(), None);
        assert_eq!(state.set_text("note", "ready".to_owned()), Ok(true));
        assert!(state.submit().is_some());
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
        assert_eq!(state.key(), "menu-1:record-10:1");
    }

    #[test]
    fn stale_receipt_rejected_after_same_seed_revision_change() {
        let mut state = seeded();
        assert_eq!(state.set_text("note", "draft".to_owned()), Ok(true));
        let stale = state.submit().expect("first submit");
        assert_eq!(stale.key, "menu-1:record-9:0");
        let mut values = seeded_values();
        values[0] = (
            "note".to_owned(),
            Some(FieldValueView::Text("next".to_owned())),
        );
        assert!(state.sync(trio(), values, "menu-1:record-9"));
        assert_eq!(state.raw("note"), Some("next"));
        assert!(!state.is_dirty());
        assert_eq!(state.status(), FormStatus::Editing);
        assert!(state.pending_key.is_none());
        let current = state.submit().expect("submit after revision change");
        assert_ne!(current.key, stale.key);
        assert_eq!(current.key, "menu-1:record-9:1");
        assert!(!state.succeed_for(&stale.key));
        assert_eq!(state.status(), FormStatus::Submitting);
        assert!(!state.fail_for(&stale.key, "late"));
        assert!(!state.fail_uncertain_for(&stale.key, "late"));
        assert_eq!(state.status(), FormStatus::Submitting);
        assert_eq!(state.form_error(), None);
        assert!(state.succeed_for(&current.key));
        assert_eq!(state.status(), FormStatus::Submitted);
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

    #[test]
    fn stale_stamp_rejects_resubmit_after_schema_change() {
        let mut state = seeded();
        let stamp = state.stamp();
        assert_eq!(state.set_text("note", "draft".to_owned()), Ok(true));
        let changed = FormField::new("qty", "Quantity", FormFieldKind::Boolean);
        assert!(state.sync(
            vec![text_field("note"), changed, bool_field("reviewed")],
            vec![
                (
                    "note".to_owned(),
                    Some(FieldValueView::Text("start".to_owned())),
                ),
                ("qty".to_owned(), Some(FieldValueView::Boolean(false))),
                ("reviewed".to_owned(), Some(FieldValueView::Boolean(false))),
            ],
            "menu-1:record-9",
        ));
        assert!(!state.matches_stamp(&stamp));
        assert_eq!(state.submit_if_current(&stamp), None);
        assert_eq!(state.status(), FormStatus::Editing);
        assert!(state.submit().is_some());
    }

    #[test]
    fn stale_stamp_rejects_resubmit_after_record_change() {
        let mut state = seeded();
        let stamp = state.stamp();
        assert_eq!(state.set_text("note", "draft".to_owned()), Ok(true));
        let mut values = seeded_values();
        values[0] = (
            "note".to_owned(),
            Some(FieldValueView::Text("next".to_owned())),
        );
        assert!(state.sync(trio(), values, "menu-1:record-9"));
        assert!(!state.matches_stamp(&stamp));
        assert_eq!(state.submit_if_current(&stamp), None);
        assert_eq!(state.status(), FormStatus::Editing);
        assert!(state.submit().is_some());
    }

    #[test]
    fn grants_change_hides_field_from_open_drawer() {
        let mut state = FormState::new(
            vec![text_field("note"), number_field("qty")],
            vec![
                (
                    "note".to_owned(),
                    Some(FieldValueView::Text("start".to_owned())),
                ),
                ("qty".to_owned(), Some(FieldValueView::Number(2))),
            ],
            "menu-1:record-9",
        );
        let stamp = state.stamp();
        assert_eq!(state.set_text("qty", "99".to_owned()), Ok(true));
        assert!(state.sync(
            vec![text_field("note")],
            vec![(
                "note".to_owned(),
                Some(FieldValueView::Text("start".to_owned())),
            )],
            "menu-1:record-9",
        ));
        assert!(!state.matches_stamp(&stamp));
        assert_eq!(state.submit_if_current(&stamp), None);
        assert_eq!(
            state.set_text("qty", "1".to_owned()),
            Err(FormError::Unknown("qty".to_owned()))
        );
        let submission = state.submit().expect("visible fields submit");
        assert_eq!(
            submission.values,
            vec![(
                "note".to_owned(),
                FieldValueView::Text("start".to_owned())
            )]
        );
    }

    #[test]
    fn stale_reply_cannot_complete_switched_submission() {
        let mut state = seeded();
        let stamp = state.stamp();
        assert!(state.submit().is_some());
        assert!(state.sync(trio(), seeded_values(), "menu-1:record-10"));
        assert!(state.submit().is_some());
        assert!(!state.succeed_if_current(&stamp));
        assert_eq!(state.status(), FormStatus::Submitting);
        assert!(!state.fail_if_current(&stamp, "late"));
        assert_eq!(state.status(), FormStatus::Submitting);
        assert_eq!(state.form_error(), None);
        let current = state.stamp();
        assert!(state.succeed_if_current(&current));
        assert_eq!(state.status(), FormStatus::Submitted);
    }

    #[test]
    fn sync_round_trip_clears_pending_and_invalidates_stamp() {
        let mut state = seeded();
        let stamp = state.stamp();
        assert_eq!(state.set_text("note", "draft".to_owned()), Ok(true));
        assert!(state.submit().is_some());
        assert!(state.sync(trio(), seeded_values(), "menu-1:record-10"));
        assert!(state.sync(trio(), seeded_values(), "menu-1:record-9"));
        assert!(!state.matches_stamp(&stamp));
        assert_eq!(state.raw("note"), Some("start"));
        assert_eq!(state.status(), FormStatus::Editing);
        assert!(state.sent.is_none());
        assert!(state.pending.is_none());
        assert!(!state.succeed_if_current(&stamp));
        assert!(!state.fail_if_current(&stamp, "late"));
        assert_eq!(state.status(), FormStatus::Editing);
    }

    #[test]
    fn rerender_same_props_preserves_draft_and_pending() {
        let mut state = seeded();
        assert_eq!(state.set_text("note", "draft".to_owned()), Ok(true));
        assert!(state.submit().is_some());
        let stamp = state.stamp();
        for _ in 0..3 {
            assert!(!state.needs_sync(&trio(), &seeded_values(), "menu-1:record-9"));
            assert!(!state.sync(trio(), seeded_values(), "menu-1:record-9"));
        }
        assert_eq!(state.raw("note"), Some("draft"));
        assert_eq!(state.status(), FormStatus::Submitting);
        assert_eq!(state.key(), "menu-1:record-9:0");
        assert!(state.matches_stamp(&stamp));
        assert!(state.succeed_if_current(&stamp));
        assert_eq!(state.status(), FormStatus::Submitted);
    }

    #[test]
    fn rerender_changed_props_syncs_once_then_preserves_draft() {
        let mut state = seeded();
        assert_eq!(state.set_text("note", "draft".to_owned()), Ok(true));
        let stamp = state.stamp();
        assert!(state.needs_sync(&trio(), &seeded_values(), "menu-1:record-10"));
        assert!(state.sync(trio(), seeded_values(), "menu-1:record-10"));
        assert!(!state.matches_stamp(&stamp));
        assert_eq!(state.raw("note"), Some("start"));
        assert_eq!(state.status(), FormStatus::Editing);
        assert_eq!(state.set_text("note", "after".to_owned()), Ok(true));
        for _ in 0..3 {
            assert!(!state.needs_sync(&trio(), &seeded_values(), "menu-1:record-10"));
            assert!(!state.sync(trio(), seeded_values(), "menu-1:record-10"));
        }
        assert_eq!(state.raw("note"), Some("after"));
        assert_eq!(state.key(), "menu-1:record-10:0");
    }

    #[test]
    fn uncertain_delivery_blocks_new_submission_and_retry_reuses_key() {
        let mut state = seeded();
        assert_eq!(state.set_text("note", "changed".to_owned()), Ok(true));
        let first = state.submit().expect("first submit");
        assert!(state.fail_uncertain("Connection dropped."));
        assert_eq!(state.status(), FormStatus::Uncertain);
        assert!(state.is_uncertain());
        assert_eq!(state.form_error(), Some("Connection dropped."));
        assert_eq!(state.submit(), None);
        assert_eq!(
            state.set_text("note", "other".to_owned()),
            Err(FormError::Busy)
        );
        assert_eq!(state.set_bool("reviewed", true), Err(FormError::Busy));
        let retry = state.retry_uncertain().expect("uncertain retry");
        assert_eq!(retry.key, first.key);
        assert_eq!(retry.values, first.values);
        assert_eq!(state.status(), FormStatus::Submitting);
        assert!(state.succeed_for(&retry.key));
        assert_eq!(state.status(), FormStatus::Submitted);
        assert!(!state.is_dirty());
        assert_eq!(state.retry_uncertain(), None);
    }

    #[test]
    fn uncertain_fallback_copy_when_message_is_unusable() {
        let mut state = seeded();
        assert!(state.submit().is_some());
        assert!(state.fail_uncertain("  "));
        assert_eq!(
            state.form_error(),
            Some(
                "We could not confirm this save completed. Retry the same save to check safely, or discard it."
            )
        );
    }

    #[test]
    fn stale_stamp_cannot_retry_or_discard_after_sync() {
        let mut state = seeded();
        let stamp = state.stamp();
        assert!(state.submit().is_some());
        assert!(state.fail_uncertain("timeout"));
        assert!(state.sync(trio(), seeded_values(), "menu-1:record-10"));
        assert!(!state.matches_stamp(&stamp));
        assert_eq!(state.retry_uncertain_if_current(&stamp), None);
        assert_eq!(state.retry_uncertain(), None);
        assert!(!state.discard_uncertain_if_current(&stamp));
        assert!(!state.discard_uncertain());
        assert_eq!(state.status(), FormStatus::Editing);
        assert_eq!(state.key(), "menu-1:record-10:1");
        assert!(state.submit().is_some());
    }

    #[test]
    fn revoke_clears_pending_dirty_and_rotates_key() {
        let mut state = seeded();
        assert_eq!(state.set_text("note", "changed".to_owned()), Ok(true));
        let first = state.submit().expect("submit");
        assert!(state.fail_uncertain("timeout"));
        assert!(state.revoke());
        assert_eq!(state.status(), FormStatus::Editing);
        assert_eq!(state.raw("note"), Some("start"));
        assert_eq!(state.retry_uncertain(), None);
        assert!(!state.revoke());
        let next = state.submit().expect("submit after revoke");
        assert_eq!(next.key, "menu-1:record-9:1");
        assert_ne!(next.key, first.key);
        assert_eq!(
            next.values[0],
            ("note".to_owned(), FieldValueView::Text("start".to_owned()))
        );
        let mut state = seeded();
        assert!(state.submit().is_some());
        assert!(state.succeed());
        assert_eq!(state.set_text("note", "other".to_owned()), Ok(true));
        assert!(state.revoke());
        assert_eq!(state.raw("note"), Some("start"));
        assert_eq!(state.submit(), None);
        assert_eq!(state.status(), FormStatus::Submitted);
    }

    #[test]
    fn uncertain_discard_rotates_key_and_keeps_draft() {
        let mut state = seeded();
        assert_eq!(state.set_text("note", "changed".to_owned()), Ok(true));
        let first = state.submit().expect("submit");
        assert!(state.fail_uncertain("timeout"));
        assert!(state.discard_uncertain());
        assert_eq!(state.status(), FormStatus::Editing);
        assert_eq!(state.raw("note"), Some("changed"));
        assert_eq!(state.form_error(), None);
        assert_ne!(state.key(), first.key);
        assert_eq!(state.key(), "menu-1:record-9:1");
        let next = state.submit().expect("submit after discard");
        assert_eq!(next.key, "menu-1:record-9:1");
        assert!(!state.discard_uncertain());
    }

    #[test]
    fn reset_while_uncertain_abandons_attempt() {
        let mut state = seeded();
        let first = state.submit().expect("submit");
        assert!(state.fail_uncertain("timeout"));
        assert!(state.reset());
        assert_eq!(state.status(), FormStatus::Editing);
        assert_eq!(state.retry_uncertain(), None);
        assert_ne!(state.key(), first.key);
        assert!(state.pending_key.is_none());
    }

    #[test]
    fn receipt_for_other_key_cannot_complete_current_submission() {
        let mut state = seeded();
        let first = state.submit().expect("first submit");
        assert!(state.sync(trio(), seeded_values(), "menu-1:record-10"));
        let second = state.submit().expect("second submit");
        assert_ne!(first.key, second.key);
        assert!(!state.succeed_for(&first.key));
        assert_eq!(state.status(), FormStatus::Submitting);
        assert!(!state.fail_for(&first.key, "late"));
        assert!(!state.fail_uncertain_for(&first.key, "late"));
        assert_eq!(state.status(), FormStatus::Submitting);
        assert_eq!(state.form_error(), None);
        assert!(state.succeed_for(&second.key));
        assert_eq!(state.status(), FormStatus::Submitted);
        assert!(!state.succeed_for(&second.key));
    }

    #[test]
    fn stale_stamp_edit_toggle_and_reset_do_not_cross_version_or_role_scope() {
        let mut state = seeded();
        let stamp = state.stamp();
        assert!(state.sync(
            vec![text_field("note")],
            vec![(
                "note".to_owned(),
                Some(FieldValueView::Text("fresh".to_owned())),
            )],
            "menu-1:record-10",
        ));
        assert!(!state.set_text_if_current(&stamp, "note", "stale".to_owned()));
        assert_eq!(state.raw("note"), Some("fresh"));
        assert!(!state.set_text_if_current(&stamp, "qty", "9".to_owned()));
        assert_eq!(state.raw("qty"), None);
        assert!(!state.toggle_bool_if_current(&stamp, "reviewed"));
        assert_eq!(state.boolean("reviewed"), None);
        let current = state.stamp();
        assert!(state.set_text_if_current(&current, "note", "next".to_owned()));
        assert_eq!(state.raw("note"), Some("next"));
        assert!(!state.reset_if_current(&stamp));
        assert_eq!(state.raw("note"), Some("next"));
        assert!(state.reset_if_current(&current));
        assert_eq!(state.raw("note"), Some("fresh"));
    }

    #[test]
    fn port_outcome_defaults_to_rejected_and_can_stay_uncertain() {
        struct RejectPort;
        impl FormPort for RejectPort {
            fn submit(&self, _submission: &FormSubmission) -> Result<(), String> {
                Err("definitely rejected".to_owned())
            }
        }
        struct UncertainPort;
        impl FormPort for UncertainPort {
            fn submit(&self, _submission: &FormSubmission) -> Result<(), String> {
                Err("definitely rejected".to_owned())
            }
            fn submit_outcome(&self, _submission: &FormSubmission) -> SubmitOutcome {
                SubmitOutcome::Uncertain("no reply".to_owned())
            }
        }
        let submission = FormSubmission {
            key: "menu-1:record-9:0".to_owned(),
            values: vec![(
                "note".to_owned(),
                FieldValueView::Text("start".to_owned()),
            )],
            cleared: vec![],
        };
        assert_eq!(
            RejectPort.submit_outcome(&submission),
            SubmitOutcome::Rejected("definitely rejected".to_owned())
        );
        assert_eq!(
            UncertainPort.submit_outcome(&submission),
            SubmitOutcome::Uncertain("no reply".to_owned())
        );
    }

    #[test]
    fn stale_stamp_validate_cannot_touch_switched_record() {
        let mut state = seeded();
        let stamp = state.stamp();
        assert_eq!(state.set_text("qty", "bad".to_owned()), Ok(true));
        assert!(state.sync(trio(), seeded_values(), "menu-1:record-10"));
        assert!(!state.validate_if_current(&stamp));
        assert_eq!(state.error_count(), 0);
        assert_eq!(state.raw("qty"), Some("2"));
        assert_eq!(state.raw("note"), Some("start"));
        assert!(state.sync(trio(), seeded_values(), "menu-1:record-9"));
        assert!(!state.matches_stamp(&stamp));
        assert_eq!(state.set_text("qty", "bad".to_owned()), Ok(true));
        assert_eq!(state.error_count(), 0);
        assert!(!state.validate_if_current(&stamp));
        assert_eq!(state.error_count(), 0);
        assert_eq!(state.raw("qty"), Some("bad"));
        let current = state.stamp();
        assert!(!state.validate_if_current(&current));
        assert_eq!(state.field_error("qty"), Some(&FormError::NotNumber));
    }

    #[test]
    fn stale_stamp_validate_cannot_resurrect_hidden_field() {
        let mut state = FormState::new(
            vec![text_field("note"), number_field("qty")],
            vec![
                (
                    "note".to_owned(),
                    Some(FieldValueView::Text("start".to_owned())),
                ),
                ("qty".to_owned(), Some(FieldValueView::Number(2))),
            ],
            "menu-1:record-9",
        );
        let stamp = state.stamp();
        assert_eq!(state.set_text("qty", "bad".to_owned()), Ok(true));
        assert!(!state.validate());
        assert_eq!(state.error_count(), 1);
        assert!(state.sync(
            vec![text_field("note")],
            vec![(
                "note".to_owned(),
                Some(FieldValueView::Text("start".to_owned())),
            )],
            "menu-1:record-9",
        ));
        assert!(!state.validate_if_current(&stamp));
        assert_eq!(state.error_count(), 0);
        assert_eq!(state.raw("qty"), None);
        assert_eq!(state.field_error("qty"), None);
        let submission = state.submit().expect("visible fields submit");
        assert_eq!(
            submission.values,
            vec![(
                "note".to_owned(),
                FieldValueView::Text("start".to_owned())
            )]
        );
    }

    #[test]
    fn stale_validation_on_newly_read_only_field_cannot_enable_submit() {
        let mut state = FormState::new(
            vec![text_field("note"), number_field("qty")],
            vec![
                (
                    "note".to_owned(),
                    Some(FieldValueView::Text("start".to_owned())),
                ),
                ("qty".to_owned(), Some(FieldValueView::Number(2))),
            ],
            "menu-1:record-9",
        );
        let stamp = state.stamp();
        assert_eq!(state.set_text("qty", "bad".to_owned()), Ok(true));
        assert!(!state.validate());
        assert_eq!(state.field_error("qty"), Some(&FormError::NotNumber));
        assert!(state.sync(
            vec![text_field("note"), number_field("qty").read_only(true)],
            vec![("qty".to_owned(), Some(FieldValueView::Number(2)))],
            "menu-1:record-9",
        ));
        assert!(!state.matches_stamp(&stamp));
        assert_eq!(state.raw("qty"), Some("2"));
        assert_eq!(state.submit(), None);
        assert_eq!(state.field_error("note"), Some(&FormError::Required));
        assert!(!state.validate_if_current(&stamp));
        assert_eq!(state.field_error("note"), Some(&FormError::Required));
        assert_eq!(state.field_error("qty"), None);
        assert_eq!(state.error_count(), 1);
        assert_eq!(state.submit_if_current(&stamp), None);
        assert_eq!(state.status(), FormStatus::Editing);
        assert_eq!(
            state.set_text("qty", "1".to_owned()),
            Err(FormError::ReadOnly)
        );
        assert_eq!(state.set_text("note", "ready".to_owned()), Ok(true));
        let submission = state.submit().expect("current schema submits without read-only qty");
        assert_eq!(
            submission.values,
            vec![(
                "note".to_owned(),
                FieldValueView::Text("ready".to_owned())
            )]
        );
    }

    #[test]
    fn forbidden_field_removed_on_failed_and_uncertain_resubmit() {
        let two_fields = || {
            FormState::new(
                vec![text_field("note"), number_field("qty")],
                vec![
                    (
                        "note".to_owned(),
                        Some(FieldValueView::Text("start".to_owned())),
                    ),
                    ("qty".to_owned(), Some(FieldValueView::Number(2))),
                ],
                "menu-1:record-9",
            )
        };
        let note_only = || {
            (
                vec![text_field("note")],
                vec![(
                    "note".to_owned(),
                    Some(FieldValueView::Text("start".to_owned())),
                )],
            )
        };
        let mut state = two_fields();
        assert_eq!(state.set_text("qty", "99".to_owned()), Ok(true));
        let first = state.submit().expect("first submit");
        assert!(state.fail("Record was locked."));
        assert_eq!(state.set_text("qty", "bad".to_owned()), Ok(true));
        let (fields, values) = note_only();
        assert!(state.sync(fields, values, "menu-1:record-9"));
        assert_eq!(state.raw("qty"), None);
        assert_eq!(state.field_error("qty"), None);
        assert_eq!(
            state.set_text("qty", "1".to_owned()),
            Err(FormError::Unknown("qty".to_owned()))
        );
        assert!(state.validate());
        assert_eq!(state.error_count(), 0);
        let retry = state.submit().expect("resubmit without forbidden field");
        assert_ne!(retry.key, first.key);
        assert_eq!(
            retry.values,
            vec![(
                "note".to_owned(),
                FieldValueView::Text("start".to_owned())
            )]
        );
        assert!(state.succeed());
        let mut state = two_fields();
        assert_eq!(state.set_text("qty", "99".to_owned()), Ok(true));
        let first = state.submit().expect("uncertain submit");
        assert!(state.fail_uncertain("timeout"));
        let (fields, values) = note_only();
        assert!(state.sync(fields, values, "menu-1:record-9"));
        assert_eq!(state.retry_uncertain(), None);
        let retry = state.submit().expect("resubmit after uncertain removal");
        assert_ne!(retry.key, first.key);
        assert_eq!(
            retry.values,
            vec![(
                "note".to_owned(),
                FieldValueView::Text("start".to_owned())
            )]
        );
    }

    fn salary_field() -> FormField {
        FormField::new("salary", "Salary", FormFieldKind::Number).read_only(true)
    }

    fn salary_values() -> Vec<(String, Option<FieldValueView>)> {
        vec![
            (
                "note".to_owned(),
                Some(FieldValueView::Text("start".to_owned())),
            ),
            ("salary".to_owned(), Some(FieldValueView::Number(90000))),
        ]
    }

    #[test]
    fn read_only_field_excluded_from_submit_and_failed_resubmit() {
        let mut state = FormState::new(
            vec![text_field("note"), salary_field()],
            salary_values(),
            "menu-1:record-9",
        );
        assert_eq!(state.schema_error(), None);
        assert_eq!(state.set_text("salary", "1".to_owned()), Err(FormError::ReadOnly));
        assert_eq!(
            form_error_copy(&FormError::ReadOnly),
            "This field is read-only."
        );
        assert_eq!(state.raw("salary"), Some("90000"));
        assert!(!state.is_dirty());
        assert_eq!(state.set_text("note", "changed".to_owned()), Ok(true));
        let first = state.submit().expect("submit without read-only field");
        assert_eq!(
            first.values,
            vec![(
                "note".to_owned(),
                FieldValueView::Text("changed".to_owned())
            )]
        );
        assert!(state.fail("Record was locked."));
        let retry = state.submit().expect("resubmit without read-only field");
        assert_eq!(retry.key, first.key);
        assert_eq!(retry.values, first.values);
        assert!(state.succeed());
        assert!(state.reset());
        assert_eq!(state.raw("salary"), Some("90000"));
        assert_eq!(state.raw("note"), Some("changed"));
    }

    #[test]
    fn field_becoming_read_only_drops_from_uncertain_and_failed_resubmit() {
        let writable = || vec![text_field("note"), number_field("qty")];
        let read_only = || vec![text_field("note"), number_field("qty").read_only(true)];
        let values = || {
            vec![
                (
                    "note".to_owned(),
                    Some(FieldValueView::Text("start".to_owned())),
                ),
                ("qty".to_owned(), Some(FieldValueView::Number(99))),
            ]
        };
        let mut state = FormState::new(writable(), values(), "menu-1:record-9");
        let first = state.submit().expect("uncertain submit");
        assert!(state.fail_uncertain("timeout"));
        assert!(state.sync(read_only(), values(), "menu-1:record-9"));
        assert_eq!(state.retry_uncertain(), None);
        assert_eq!(
            state.set_text("qty", "1".to_owned()),
            Err(FormError::ReadOnly)
        );
        assert!(state.validate());
        let retry = state.submit().expect("resubmit without newly read-only field");
        assert_ne!(retry.key, first.key);
        assert_eq!(
            retry.values,
            vec![(
                "note".to_owned(),
                FieldValueView::Text("start".to_owned())
            )]
        );
        assert!(state.fail("offline"));
        let again = state.submit().expect("failed resubmit still excludes field");
        assert_eq!(again.key, retry.key);
        assert_eq!(again.values, retry.values);
    }

    #[test]
    fn read_only_required_empty_skips_validation_and_all_read_only_is_rejected() {
        let mut state = FormState::new(
            vec![
                text_field("note"),
                FormField::new("code", "Code", FormFieldKind::Text)
                    .required(true)
                    .read_only(true),
            ],
            vec![(
                "note".to_owned(),
                Some(FieldValueView::Text("ready".to_owned())),
            )],
            "seed",
        );
        assert!(state.validate());
        assert_eq!(state.error_count(), 0);
        assert_eq!(state.field_error("code"), None);
        let submission = state.submit().expect("read-only required empty does not block");
        assert_eq!(
            submission.values,
            vec![(
                "note".to_owned(),
                FieldValueView::Text("ready".to_owned())
            )]
        );
        let locked = FormState::new(vec![salary_field()], salary_values()[1..].to_vec(), "seed");
        assert!(matches!(locked.schema_error(), Some(FormError::Schema(_))));
    }

    #[test]
    fn stale_inflight_result_dropped_after_schema_revision_and_reset() {
        let mut state = seeded();
        assert_eq!(state.set_text("note", "v1".to_owned()), Ok(true));
        let stale = state.submit().expect("inflight submit");
        assert_eq!(stale.key, "menu-1:record-9:0");
        assert_eq!(state.status(), FormStatus::Submitting);
        assert!(state.reset());
        assert_eq!(state.status(), FormStatus::Editing);
        assert_eq!(state.key(), "menu-1:record-9:1");
        assert!(state.sync(
            vec![
                text_field("note"),
                FormField::new("qty", "Quantity", FormFieldKind::Boolean),
                bool_field("reviewed"),
            ],
            vec![
                (
                    "note".to_owned(),
                    Some(FieldValueView::Text("start".to_owned())),
                ),
                ("qty".to_owned(), Some(FieldValueView::Boolean(false))),
                ("reviewed".to_owned(), Some(FieldValueView::Boolean(false))),
            ],
            "menu-1:record-9",
        ));
        assert_eq!(state.set_text("note", "v2".to_owned()), Ok(true));
        let current = state.submit().expect("submit after schema revision");
        assert_ne!(current.key, stale.key);
        assert_eq!(current.key, "menu-1:record-9:1");
        assert!(!state.succeed_for(&stale.key));
        assert_eq!(state.status(), FormStatus::Submitting);
        assert_eq!(state.raw("note"), Some("v2"));
        assert!(!state.fail_for(&stale.key, "late"));
        assert!(!state.fail_uncertain_for(&stale.key, "late"));
        assert_eq!(state.status(), FormStatus::Submitting);
        assert_eq!(state.raw("note"), Some("v2"));
        assert_eq!(state.form_error(), None);
        assert!(state.succeed_for(&current.key));
        assert_eq!(state.status(), FormStatus::Submitted);
        assert!(!state.is_dirty());
    }

    struct CapturePort(std::sync::Arc<std::sync::Mutex<Vec<FormSubmission>>>);

    impl FormPort for CapturePort {
        fn submit(&self, submission: &FormSubmission) -> Result<(), String> {
            self.0
                .lock()
                .expect("capture lock")
                .push(submission.clone());
            Ok(())
        }
    }

    #[derive(Clone, PartialEq)]
    struct FormSwitchPayload {
        fields: Vec<FormField>,
        values: Vec<(String, Option<FieldValueView>)>,
    }

    #[derive(Clone, PartialEq)]
    struct FormSwitchProps {
        held: std::rc::Rc<std::cell::RefCell<Option<Signal<FormSwitchPayload>>>>,
        initial: FormSwitchPayload,
        port: FormPortHandle,
    }

    fn form_switch_root(props: FormSwitchProps) -> Element {
        let current = use_signal(|| props.initial.clone());
        *props.held.borrow_mut() = Some(current);
        let payload = current.read().clone();
        rsx! {
            WorkspaceForm {
                dom_id: "wf",
                title: "Record",
                fields: payload.fields,
                values: payload.values,
                seed: "menu-1:record-9",
                presentation: FormPresentation::Inline,
                port: Some(props.port),
                on_submit: None,
                on_close: None,
            }
        }
    }

    #[test]
    fn mounted_field_removed_by_role_transition_cannot_leak_into_submit() {
        use crate::graph_editor::render_harness::{held, Live};
        let sent = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let held = held();
        let mut live = Live::start(
            form_switch_root,
            FormSwitchProps {
                held: held.clone(),
                initial: FormSwitchPayload {
                    fields: vec![text_field("note"), number_field("qty")],
                    values: vec![
                        (
                            "note".to_owned(),
                            Some(FieldValueView::Text("start".to_owned())),
                        ),
                        ("qty".to_owned(), Some(FieldValueView::Number(99))),
                    ],
                },
                port: FormPortHandle(std::sync::Arc::new(CapturePort(sent.clone()))),
            },
            held,
        );
        assert!(live.text().contains("Quantity"));
        live.set(FormSwitchPayload {
            fields: vec![text_field("note")],
            values: vec![(
                "note".to_owned(),
                Some(FieldValueView::Text("start".to_owned())),
            )],
        });
        assert!(!live.text().contains("Quantity"));
        live.click("Save");
        let sent = sent.lock().expect("capture lock");
        assert_eq!(sent.len(), 1);
        assert_eq!(
            sent[0].values,
            vec![(
                "note".to_owned(),
                FieldValueView::Text("start".to_owned())
            )]
        );
    }

    #[test]
    fn mounted_role_removal_keeps_permitted_checkbox_draft() {
        use crate::graph_editor::render_harness::{held, Live};
        let sent = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let held = held();
        let mut live = Live::start(
            form_switch_root,
            FormSwitchProps {
                held: held.clone(),
                initial: FormSwitchPayload {
                    fields: trio(),
                    values: seeded_values(),
                },
                port: FormPortHandle(std::sync::Arc::new(CapturePort(sent.clone()))),
            },
            held,
        );
        live.pointer("click", "wf-reviewed");
        live.set(FormSwitchPayload {
            fields: vec![text_field("note"), bool_field("reviewed")],
            values: vec![
                (
                    "note".to_owned(),
                    Some(FieldValueView::Text("start".to_owned())),
                ),
                ("reviewed".to_owned(), Some(FieldValueView::Boolean(false))),
            ],
        });
        assert!(!live.text().contains("Quantity"));
        live.click("Save");
        let sent = sent.lock().expect("capture lock");
        assert_eq!(sent.len(), 1);
        assert_eq!(
            sent[0].values,
            vec![
                (
                    "note".to_owned(),
                    FieldValueView::Text("start".to_owned())
                ),
                ("reviewed".to_owned(), FieldValueView::Boolean(true)),
            ]
        );
    }

    struct CaptureUncertainPort(std::sync::Arc<std::sync::Mutex<Vec<FormSubmission>>>);

    impl FormPort for CaptureUncertainPort {
        fn submit(&self, _submission: &FormSubmission) -> Result<(), String> {
            Err("no reply".to_owned())
        }

        fn submit_outcome(&self, submission: &FormSubmission) -> SubmitOutcome {
            self.0
                .lock()
                .expect("capture lock")
                .push(submission.clone());
            SubmitOutcome::Uncertain("no reply".to_owned())
        }
    }

    #[derive(Clone, PartialEq)]
    struct FormRevokePayload {
        port: Option<FormPortHandle>,
    }

    #[derive(Clone, PartialEq)]
    struct FormRevokeProps {
        held: std::rc::Rc<std::cell::RefCell<Option<Signal<FormRevokePayload>>>>,
        initial: FormRevokePayload,
    }

    fn form_revoke_root(props: FormRevokeProps) -> Element {
        let current = use_signal(|| props.initial.clone());
        *props.held.borrow_mut() = Some(current);
        let payload = current.read().clone();
        rsx! {
            WorkspaceForm {
                dom_id: "wf",
                title: "Record",
                fields: trio(),
                values: seeded_values(),
                seed: "menu-1:record-9",
                presentation: FormPresentation::Inline,
                port: payload.port,
                on_submit: None,
                on_close: None,
            }
        }
    }

    #[test]
    fn mounted_port_revocation_clears_uncertain_payload_without_replay() {
        use crate::graph_editor::render_harness::{held, Live};
        let sent = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let held = held();
        let mut live = Live::start(
            form_revoke_root,
            FormRevokeProps {
                held: held.clone(),
                initial: FormRevokePayload {
                    port: Some(FormPortHandle(std::sync::Arc::new(
                        CaptureUncertainPort(sent.clone()),
                    ))),
                },
            },
            held,
        );
        live.pointer("click", "wf-reviewed");
        live.click("Save");
        {
            let sent = sent.lock().expect("capture lock");
            assert_eq!(sent.len(), 1);
            assert_eq!(
                sent[0].values[2],
                ("reviewed".to_owned(), FieldValueView::Boolean(true))
            );
        }
        assert!(live.text().contains("Discard uncertain save"));
        live.set(FormRevokePayload { port: None });
        assert!(!live.text().contains("Discard uncertain save"));
        assert!(live.button_disabled("Save"));
        let restored = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        live.set(FormRevokePayload {
            port: Some(FormPortHandle(std::sync::Arc::new(CapturePort(
                restored.clone(),
            )))),
        });
        live.click("Save");
        let restored = restored.lock().expect("capture lock");
        assert_eq!(restored.len(), 1);
        assert_eq!(
            restored[0].values,
            vec![
                (
                    "note".to_owned(),
                    FieldValueView::Text("start".to_owned())
                ),
                ("qty".to_owned(), FieldValueView::Number(2)),
                ("reviewed".to_owned(), FieldValueView::Boolean(false)),
            ]
        );
        let sent = sent.lock().expect("capture lock");
        assert_ne!(restored[0].key, sent[0].key);
    }

    struct FailPort;

    impl FormPort for FailPort {
        fn submit(&self, _submission: &FormSubmission) -> Result<(), String> {
            Err("pending".to_owned())
        }
    }

    #[derive(Clone)]
    struct HandlerBox(std::sync::Arc<std::sync::Mutex<Vec<FormSubmission>>>);

    impl PartialEq for HandlerBox {
        fn eq(&self, other: &Self) -> bool {
            std::sync::Arc::ptr_eq(&self.0, &other.0)
        }
    }

    #[derive(Clone, PartialEq)]
    struct FormHandlerPayload {
        port: FormPortHandle,
        handler: HandlerBox,
    }

    #[derive(Clone, PartialEq)]
    struct FormHandlerProps {
        held: std::rc::Rc<std::cell::RefCell<Option<Signal<FormHandlerPayload>>>>,
        initial: FormHandlerPayload,
    }

    fn form_handler_root(props: FormHandlerProps) -> Element {
        let current = use_signal(|| props.initial.clone());
        *props.held.borrow_mut() = Some(current);
        let payload = current.read().clone();
        let captured = payload.handler.0.clone();
        let on_submit = EventHandler::new(move |submission: FormSubmission| {
            captured
                .lock()
                .expect("handler capture lock")
                .push(submission);
        });
        rsx! {
            WorkspaceForm {
                dom_id: "wf",
                title: "Record",
                fields: trio(),
                values: seeded_values(),
                seed: "menu-1:record-9",
                presentation: FormPresentation::Inline,
                port: Some(payload.port),
                on_submit: Some(on_submit),
                on_close: None,
            }
        }
    }

    #[test]
    fn handler_fires_only_after_port_delivers() {
        use crate::graph_editor::render_harness::{held, Live};
        let handled = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let held = held();
        let mut live = Live::start(
            form_handler_root,
            FormHandlerProps {
                held: held.clone(),
                initial: FormHandlerPayload {
                    port: FormPortHandle(std::sync::Arc::new(FailPort)),
                    handler: HandlerBox(handled.clone()),
                },
            },
            held,
        );
        live.click("Save");
        assert!(handled.lock().expect("handler capture lock").is_empty());
        assert!(live.text().contains("pending"));
        assert!(!live.text().contains("Saved."));
        drop(live);
        let handled = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sent = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let held = crate::graph_editor::render_harness::held();
        let mut live = Live::start(
            form_handler_root,
            FormHandlerProps {
                held: held.clone(),
                initial: FormHandlerPayload {
                    port: FormPortHandle(std::sync::Arc::new(CapturePort(sent.clone()))),
                    handler: HandlerBox(handled.clone()),
                },
            },
            held,
        );
        live.click("Save");
        assert_eq!(sent.lock().expect("capture lock").len(), 1);
        assert_eq!(
            handled.lock().expect("handler capture lock").len(),
            1
        );
        assert!(live.text().contains("Saved."));
    }

    thread_local! {
        static DEFERRED_COMPLETE: std::cell::RefCell<Option<Box<dyn FnOnce(SubmitOutcome)>>> =
            const { std::cell::RefCell::new(None) };
    }

    fn deferred_pending() -> bool {
        DEFERRED_COMPLETE.with(|pending| pending.borrow().is_some())
    }

    fn take_deferred() -> Option<Box<dyn FnOnce(SubmitOutcome)>> {
        DEFERRED_COMPLETE.with(|pending| pending.borrow_mut().take())
    }

    fn clear_deferred() {
        let _ = take_deferred();
    }

    struct DeferredPort {
        seen: std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>,
    }

    impl FormPort for DeferredPort {
        fn submit(&self, _submission: &FormSubmission) -> Result<(), String> {
            Err("deferred port never submits synchronously".to_owned())
        }

        fn submit_widget(
            &self,
            widget: &str,
            submission: &FormSubmission,
            complete: Box<dyn FnOnce(SubmitOutcome)>,
        ) {
            self.seen.lock().expect("seen lock").push((
                widget.to_owned(),
                submission.key.clone(),
            ));
            DEFERRED_COMPLETE.with(|pending| *pending.borrow_mut() = Some(complete));
        }
    }

    #[test]
    fn deferred_completion_guards_key_and_retains_uncertain_retry() {
        use crate::graph_editor::render_harness::{held, Live};
        clear_deferred();
        let handled = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = FormPortHandle(std::sync::Arc::new(DeferredPort {
            seen: seen.clone(),
        }));
        let payload = FormHandlerPayload {
            port: port.clone(),
            handler: HandlerBox(handled.clone()),
        };
        let held = held();
        let mut live = Live::start(
            form_handler_root,
            FormHandlerProps {
                held: held.clone(),
                initial: payload.clone(),
            },
            held,
        );
        live.click("Save");
        {
            let seen = seen.lock().expect("seen lock");
            assert_eq!(seen.len(), 1);
            assert_eq!(seen[0].0, "");
        }
        assert!(deferred_pending());
        assert!(handled.lock().expect("handler capture lock").is_empty());
        assert!(live.text().contains("Saving…"));
        assert!(live.button_disabled("Saving…"));
        let complete = take_deferred().expect("deferred completion");
        complete(SubmitOutcome::Uncertain("timeout".to_owned()));
        live.set(payload.clone());
        assert!(handled.lock().expect("handler capture lock").is_empty());
        assert!(live.text().contains("Discard uncertain save"));
        assert!(!live.text().contains("Saved."));
        live.click("Retry save");
        {
            let seen = seen.lock().expect("seen lock");
            assert_eq!(seen.len(), 2);
            assert_eq!(seen[1], seen[0]);
        }
        let complete = take_deferred().expect("retry completion");
        complete(SubmitOutcome::Delivered);
        assert_eq!(handled.lock().expect("handler capture lock").len(), 1);
        live.set(payload);
        assert!(live.text().contains("Saved."));
        assert!(live.button_disabled("Save"));
    }

    #[test]
    fn explicit_clear_differs_from_omitted_defaults() {
        let optional_note = || FormField::new("note", "Note", FormFieldKind::Text);
        let mut cleared = FormState::new(
            vec![optional_note(), number_field("qty")],
            vec![
                (
                    "note".to_owned(),
                    Some(FieldValueView::Text("start".to_owned())),
                ),
                ("qty".to_owned(), Some(FieldValueView::Number(2))),
            ],
            "seed",
        );
        assert!(!cleared.is_dirty());
        assert_eq!(cleared.set_text("note", String::new()), Ok(true));
        assert_eq!(cleared.set_text("qty", "  ".to_owned()), Ok(true));
        assert!(cleared.is_dirty());
        let submission = cleared.submit().expect("explicit clear submits");
        assert_eq!(submission.values, vec![]);
        assert_eq!(
            submission.cleared,
            vec!["note".to_owned(), "qty".to_owned()]
        );
        assert!(cleared.fail_uncertain("timeout"));
        assert!(cleared.is_dirty());
        let retry = cleared.retry_uncertain().expect("uncertain retry");
        assert_eq!(retry.key, submission.key);
        assert_eq!(retry.values, submission.values);
        assert_eq!(retry.cleared, submission.cleared);
        assert!(cleared.succeed());
        assert_eq!(cleared.base[0], None);
        assert_eq!(cleared.base[1], None);
        assert!(!cleared.is_dirty());
        let mut untouched =
            FormState::new(vec![optional_note(), number_field("qty")], vec![], "seed");
        assert!(!untouched.is_dirty());
        assert_eq!(untouched.values(), Ok(vec![]));
        let submission = untouched.submit().expect("untouched defaults submit");
        assert_eq!(submission.values, vec![]);
        assert_eq!(submission.cleared, Vec::<String>::new());
        let mut omitted_bool = FormState::new(
            vec![optional_note(), bool_field("reviewed")],
            vec![("note".to_owned(), None)],
            "seed",
        );
        assert_eq!(omitted_bool.boolean("reviewed"), None);
        assert!(!omitted_bool.is_dirty());
        assert_eq!(omitted_bool.values(), Ok(vec![]));
        assert_eq!(omitted_bool.set_bool("reviewed", false), Ok(true));
        assert!(omitted_bool.is_dirty());
        assert_eq!(
            omitted_bool.values(),
            Ok(vec![(
                "reviewed".to_owned(),
                FieldValueView::Boolean(false)
            )])
        );
        assert_eq!(omitted_bool.set_bool("reviewed", true), Ok(true));
        let submission = omitted_bool.submit().expect("explicit bool submits");
        assert_eq!(
            submission.values,
            vec![("reviewed".to_owned(), FieldValueView::Boolean(true))]
        );
        assert_eq!(submission.cleared, Vec::<String>::new());
        assert!(omitted_bool.succeed());
        assert_eq!(omitted_bool.base[1], Some(FieldValueView::Boolean(true)));
    }
}

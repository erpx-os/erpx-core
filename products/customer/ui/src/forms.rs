use std::fmt;
use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::Transport;
use erpx_client::wire::{error_fields, escape, valid_command_key};
use serde_json::{Value, json};

const CSS: &str = include_str!("customer.css");
const MAX_SAFE_VERSION: i64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PublicFormError {
    Invalid(String),
    NotFound(String),
    Conflict(String),
    RateLimited(String),
    Unavailable(String),
}

impl PublicFormError {
    pub fn retryable(&self) -> bool {
        matches!(self, PublicFormError::Unavailable(_))
    }

    pub fn message(&self) -> &str {
        match self {
            PublicFormError::Invalid(message)
            | PublicFormError::NotFound(message)
            | PublicFormError::Conflict(message)
            | PublicFormError::RateLimited(message)
            | PublicFormError::Unavailable(message) => message,
        }
    }
}

impl fmt::Display for PublicFormError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message())
    }
}

impl std::error::Error for PublicFormError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicFormConfig {
    pub base_url: String,
    pub holding_slug: String,
    pub form_id: String,
    pub origin: Option<String>,
    pub source: Option<String>,
    pub campaign_id: Option<String>,
}

impl PublicFormConfig {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        form_id: impl Into<String>,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            holding_slug: holding_slug.into(),
            form_id: form_id.into(),
            origin: None,
            source: None,
            campaign_id: None,
        }
    }

    pub fn with_origin(mut self, origin: impl Into<String>) -> Self {
        self.origin = Some(origin.into());
        self
    }

    pub fn with_source(mut self, source: impl Into<String>) -> Self {
        self.source = Some(source.into());
        self
    }

    pub fn with_campaign_id(mut self, campaign_id: impl Into<String>) -> Self {
        self.campaign_id = Some(campaign_id.into());
        self
    }

    fn base(&self) -> String {
        self.base_url.trim_end_matches('/').to_owned()
    }

    fn checked(&self, for_submit: bool) -> Result<(), PublicFormError> {
        if !valid_slug(&self.holding_slug) {
            return Err(PublicFormError::Invalid("Use a valid holding link.".into()));
        }
        if !valid_id(&self.form_id) {
            return Err(PublicFormError::Invalid(
                "Use a bounded public form id.".into(),
            ));
        }
        let base = self.base();
        if !base.is_empty() && !valid_origin(&base) {
            return Err(PublicFormError::Invalid(
                "Form service address is invalid.".into(),
            ));
        }
        if for_submit {
            match self.origin.as_deref() {
                Some(origin) if valid_origin(origin) => {}
                _ => {
                    return Err(PublicFormError::Invalid(
                        "Form origin is unavailable. Reload the page, then try again.".into(),
                    ));
                }
            }
        }
        Ok(())
    }

    fn host_header(&self) -> Option<String> {
        if let Some(origin) = self.origin.as_deref() {
            if let Some(authority) = authority_of(origin) {
                return Some(authority.to_owned());
            }
        }
        authority_of(&self.base()).map(|authority| authority.to_owned())
    }
}

pub fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
}

pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn valid_ref_id(value: &str) -> bool {
    !value.is_empty() && utf16_len(value) <= 180 && valid_id(value)
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn authority_of(origin: &str) -> Option<&str> {
    let authority = origin.strip_prefix("https://")?;
    let authority = authority.split('/').next()?;
    (!authority.is_empty()).then_some(authority)
}

fn valid_origin(origin: &str) -> bool {
    let Some(authority) = authority_of(origin) else {
        return false;
    };
    if origin.contains(['?', '#', '@'])
        || origin
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
        || authority.len() > 253
        || authority.starts_with(['-', '.', ':', ']'])
        || (!authority.starts_with('[') && authority.ends_with(['-', '.', ':', ']']))
        || (authority.starts_with('[') && !authority.ends_with(']') && !authority.contains("]:"))
    {
        return false;
    }
    authority.bytes().all(|byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b':' | b'[' | b']')
    })
}

fn bounded_text(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.len() < min || trimmed.len() > max || trimmed.chars().any(char::is_control) {
        return None;
    }
    Some(trimmed.to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicPresentation {
    pub id: String,
    pub name: String,
    pub version: i64,
    pub headline: Option<String>,
    pub summary: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicReceipt {
    pub id: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicFormSubmission {
    pub contact_name: String,
    pub contact_detail: String,
    pub brief: String,
    pub consent: bool,
    pub source: String,
    pub campaign_id: Option<String>,
}

impl PublicFormSubmission {
    pub fn normalized(&self) -> Result<Self, PublicFormError> {
        let invalid = |message: &str| PublicFormError::Invalid(message.to_owned());
        if !self.consent {
            return Err(invalid("Agree to be contacted about this request."));
        }
        let campaign_id = match &self.campaign_id {
            None => None,
            Some(value) if !value.is_empty() && value.len() <= 200 => {
                if value.chars().any(char::is_control) {
                    return Err(invalid("Campaign ID is unavailable."));
                }
                Some(value.clone())
            }
            Some(_) => return Err(invalid("Campaign ID is unavailable.")),
        };
        Ok(Self {
            contact_name: bounded_text(&self.contact_name, 2, 160)
                .ok_or_else(|| invalid("Name must be between 2 and 160 characters."))?,
            contact_detail: bounded_text(&self.contact_detail, 3, 2000)
                .ok_or_else(|| invalid("Contact detail must be between 3 and 2000 characters."))?,
            brief: bounded_text(&self.brief, 3, 3000)
                .ok_or_else(|| invalid("Brief must be between 3 and 3000 characters."))?,
            consent: true,
            source: bounded_text(&self.source, 2, 120)
                .ok_or_else(|| invalid("Source must be between 2 and 120 characters."))?,
            campaign_id,
        })
    }
}

pub trait PublicFormPort: Send + Sync {
    fn load(&self, config: &PublicFormConfig) -> Result<PublicPresentation, PublicFormError>;
    fn submit(
        &self,
        config: &PublicFormConfig,
        form_version: i64,
        submission: &PublicFormSubmission,
        key: &str,
    ) -> Result<PublicReceipt, PublicFormError>;
}

pub struct HttpPublicFormPort<T: Transport> {
    transport: T,
}

impl<T: Transport> HttpPublicFormPort<T> {
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    fn url(&self, config: &PublicFormConfig) -> String {
        format!(
            "{}/api/public/marketing/{}/{}",
            config.base(),
            escape(&config.holding_slug),
            escape(&config.form_id)
        )
    }

    fn headers(&self, config: &PublicFormConfig) -> Vec<(String, String)> {
        let mut headers = vec![
            ("accept".to_owned(), "application/json".to_owned()),
            ("cache-control".to_owned(), "no-cache".to_owned()),
        ];
        if let Some(host) = config.host_header() {
            headers.push(("host".to_owned(), host));
        }
        headers
    }
}

fn unavailable(message: &str) -> PublicFormError {
    PublicFormError::Unavailable(message.to_owned())
}

fn map_status(status: u16, body: &str) -> PublicFormError {
    let (_, message) = error_fields(body);
    let text = message.unwrap_or_else(|| format!("http {status}"));
    match status {
        404 => PublicFormError::NotFound(text),
        409 => PublicFormError::Conflict(text),
        429 => PublicFormError::RateLimited(text),
        400 | 422 => PublicFormError::Invalid(text),
        401 | 403 => unavailable("Form service rejected this request."),
        _ => unavailable(&text),
    }
}

fn data_of(body: &str) -> Result<Value, PublicFormError> {
    let root: Value =
        serde_json::from_str(body).map_err(|_| unavailable("invalid form response"))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| unavailable("invalid form response"))
}

fn opt_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if text.len() <= 1_048_576 => Some(text.clone()),
        _ => None,
    }
}

fn presentation_headline(presentation: &Value, key: &str) -> Option<String> {
    let content = presentation.get("content")?;
    if content.is_null() {
        return None;
    }
    let content = content.as_object()?;
    let id = content
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let version = content.get("version").and_then(Value::as_i64);
    if !valid_ref_id(id) || !version.is_some_and(|value| (1..=MAX_SAFE_VERSION).contains(&value)) {
        return None;
    }
    match content.get(key) {
        Some(Value::String(text)) => Some(text.clone()),
        _ => None,
    }
}

fn parse_presentation(body: &str, want_id: &str) -> Result<PublicPresentation, PublicFormError> {
    let data = data_of(body)?;
    let bad = || unavailable("invalid form response");
    let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
    if id != want_id || !valid_id(id) {
        return Err(bad());
    }
    let name = data.get("name").and_then(Value::as_str).unwrap_or_default();
    if !(1..=512).contains(&utf16_len(name)) {
        return Err(bad());
    }
    let version = data
        .get("version")
        .and_then(Value::as_i64)
        .filter(|value| (1..=MAX_SAFE_VERSION).contains(value))
        .ok_or_else(bad)?;
    if data.get("consentRequired").and_then(Value::as_bool) != Some(true) {
        return Err(PublicFormError::NotFound("Form not found.".into()));
    }
    let preview = match data.get("preview") {
        Some(value @ Value::Object(_)) => value.clone(),
        _ => return Err(bad()),
    };
    let presentation = match data.get("presentation") {
        Some(value @ Value::Object(_)) => value.clone(),
        _ => return Err(bad()),
    };
    if presentation.get("ready").and_then(Value::as_bool) != Some(true) {
        return Err(PublicFormError::NotFound(
            "The approved form presentation is currently unavailable.".into(),
        ));
    }
    let blockers = presentation
        .get("blockers")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    if !blockers.is_empty() {
        return Err(PublicFormError::NotFound(
            "The approved form presentation is currently unavailable.".into(),
        ));
    }
    let headline = presentation_headline(&presentation, "headline")
        .or_else(|| preview.get("headline").and_then(opt_text));
    let summary = presentation_headline(&presentation, "summary")
        .or_else(|| preview.get("summary").and_then(opt_text));
    Ok(PublicPresentation {
        id: id.to_owned(),
        name: name.to_owned(),
        version,
        headline,
        summary,
    })
}

fn parse_receipt(body: &str) -> Result<PublicReceipt, PublicFormError> {
    let data = data_of(body)?;
    let bad = || unavailable("invalid form acknowledgement");
    let object = data.as_object().ok_or_else(bad)?;
    if object.len() != 2 {
        return Err(bad());
    }
    let id = object.get("id").and_then(Value::as_str).unwrap_or_default();
    let status = object
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !valid_id(id) || status != "pending" {
        return Err(bad());
    }
    Ok(PublicReceipt {
        id: id.to_owned(),
        status: status.to_owned(),
    })
}

impl<T: Transport + Send + Sync> PublicFormPort for HttpPublicFormPort<T> {
    fn load(&self, config: &PublicFormConfig) -> Result<PublicPresentation, PublicFormError> {
        config.checked(false)?;
        let reply = self
            .transport
            .get(&self.url(config), &self.headers(config))
            .map_err(|_| unavailable("Form service is unavailable."))?;
        if !(200..300).contains(&reply.status) {
            return Err(map_status(reply.status, &reply.body));
        }
        parse_presentation(&reply.body, &config.form_id)
    }

    fn submit(
        &self,
        config: &PublicFormConfig,
        form_version: i64,
        submission: &PublicFormSubmission,
        key: &str,
    ) -> Result<PublicReceipt, PublicFormError> {
        config.checked(true)?;
        if !valid_command_key(key) {
            return Err(PublicFormError::Invalid(
                "Use a valid Idempotency-Key for this action.".into(),
            ));
        }
        if !(1..=MAX_SAFE_VERSION).contains(&form_version) {
            return Err(PublicFormError::Invalid(
                "Reload the approved form before submitting your request.".into(),
            ));
        }
        let submission = submission.normalized()?;
        let mut body = json!({
            "formVersion": form_version,
            "contactName": submission.contact_name,
            "contactDetail": submission.contact_detail,
            "brief": submission.brief,
            "consentAccepted": true,
            "source": submission.source,
        });
        if let Some(campaign_id) = &submission.campaign_id {
            body["campaignId"] = json!(campaign_id);
        }
        let mut headers = self.headers(config);
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        if let Some(origin) = &config.origin {
            headers.push(("origin".to_owned(), origin.clone()));
        }
        let reply = self
            .transport
            .post(&self.url(config), &headers, &body.to_string())
            .map_err(|_| unavailable("Form service is unavailable."))?;
        if !(200..300).contains(&reply.status) {
            return Err(map_status(reply.status, &reply.body));
        }
        parse_receipt(&reply.body)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicFormAttempt {
    pub config: PublicFormConfig,
    pub form_version: i64,
    pub submission: PublicFormSubmission,
    pub key: String,
    pub edits: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PublicFormView {
    Ready,
    Sending,
    Uncertain(PublicFormError),
    Failed(PublicFormError),
    Recorded(PublicReceipt, bool),
}

pub fn form_view_for(
    attempt: Option<&PublicFormAttempt>,
    result: Option<&Result<Option<PublicReceipt>, PublicFormError>>,
    edits: u64,
) -> PublicFormView {
    let Some(attempt) = attempt else {
        return PublicFormView::Ready;
    };
    match result {
        None | Some(Ok(None)) => PublicFormView::Sending,
        Some(Ok(Some(receipt))) => {
            PublicFormView::Recorded(receipt.clone(), edits == attempt.edits)
        }
        Some(Err(error)) if error.retryable() => PublicFormView::Uncertain(error.clone()),
        Some(Err(error)) => PublicFormView::Failed(error.clone()),
    }
}

pub fn mint_form_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!("pubform-{nonce}");
    valid_command_key(&key).then_some(key)
}

fn entropy_error() -> PublicFormError {
    unavailable("Secure request key is unavailable. Reload the page, then try again.")
}

fn error_text(error: &PublicFormError) -> String {
    error.message().to_owned()
}

#[allow(non_snake_case)]
pub fn PublicCustomerForm(port: Arc<dyn PublicFormPort>, config: PublicFormConfig) -> Element {
    let scope = use_signal(|| (port.clone(), config.clone()));
    let mut attempt = use_signal(|| None::<PublicFormAttempt>);
    let mut local_error = use_signal(|| None::<PublicFormError>);
    let contact_name = use_signal(String::new);
    let contact_detail = use_signal(String::new);
    let brief = use_signal(String::new);
    let consent = use_signal(|| false);
    let edits = use_signal(|| 0u64);
    let current_scope = { scope.read().clone() };
    if !Arc::ptr_eq(&current_scope.0, &port) || current_scope.1 != config {
        let mut next_scope = scope;
        next_scope.set((port.clone(), config.clone()));
        let mut next_attempt = attempt;
        next_attempt.set(None);
        let mut next_error = local_error;
        next_error.set(None);
        let mut next_name = contact_name;
        next_name.set(String::new());
        let mut next_detail = contact_detail;
        next_detail.set(String::new());
        let mut next_brief = brief;
        next_brief.set(String::new());
        let mut next_consent = consent;
        next_consent.set(false);
        let mut next_edits = edits;
        next_edits.set(0);
    }
    let loaded = use_resource(move || async move {
        let (p, c) = scope.read().clone();
        let outcome = p.load(&c);
        (p, c, outcome)
    });
    let submit = use_resource(move || async move {
        let (p, c) = scope.read().clone();
        match attempt.read().clone() {
            Some(want) if want.config == c => {
                let key = want.key.clone();
                let outcome = p
                    .submit(&want.config, want.form_version, &want.submission, &want.key)
                    .map(Some);
                (p, c, key, outcome)
            }
            _ => (p, c, String::new(), Ok(None)),
        }
    });
    let reload = Callback::new(move |_: ()| {
        attempt.set(None);
        local_error.set(None);
        let mut r = loaded;
        r.restart();
    });
    let got = loaded.read();
    let stale_load = matches!((*got).as_ref(), Some((seen_port, seen_config, _)) if !Arc::ptr_eq(seen_port, &port) || *seen_config != config);
    if stale_load {
        let loading = "Loading form…".to_owned();
        return rsx! {
            div { class: "cus-root",
                style { "{CSS}" }
                section { class: "cus-card", aria_label: "Public form",
                    p { class: "cus-muted", role: "status", "{loading}" }
                }
            }
        };
    }
    match (*got).as_ref() {
        None => {
            let loading = "Loading form…".to_owned();
            rsx! {
                div { class: "cus-root",
                    style { "{CSS}" }
                    section { class: "cus-card", aria_label: "Public form",
                        p { class: "cus-muted", role: "status", "{loading}" }
                    }
                }
            }
        }
        Some((_, _, Err(error))) => {
            let text = error_text(error);
            let can_retry = error.retryable();
            rsx! {
                div { class: "cus-root",
                    style { "{CSS}" }
                    section { class: "cus-card", aria_label: "Public form",
                        div { class: "cus-load-error", role: "alert",
                            p { class: "cus-error", "{text}" }
                            if can_retry {
                                div { class: "cus-ack-actions",
                                    button {
                                        class: "cus-btn cus-btn-ghost",
                                        type: "button",
                                        onclick: move |_| reload.call(()),
                                        "Try again"
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        Some((_, _, Ok(presentation))) => {
            let presentation = presentation.clone();
            let got_submit = submit.read();
            let attempt_now = attempt.read().clone();
            let edits_now = *edits.read();
            let fresh_submit = match ((*got_submit).as_ref(), attempt_now.as_ref()) {
                (Some((seen_port, seen_config, seen_key, outcome)), Some(want))
                    if Arc::ptr_eq(seen_port, &port)
                        && *seen_config == config
                        && *seen_key == want.key =>
                {
                    Some(outcome)
                }
                _ => None,
            };
            let view_now = form_view_for(attempt_now.as_ref(), fresh_submit, edits_now);
            let retry_port = port.clone();
            let retry_config = config.clone();
            let retry_attempt = Callback::new(move |_: ()| {
                let (seen_port, seen_config) = scope.read().clone();
                if !Arc::ptr_eq(&seen_port, &retry_port) || seen_config != retry_config {
                    return;
                }
                if attempt.read().is_some() {
                    let mut s = submit;
                    s.restart();
                }
            });
            let form_config = config.clone();
            let version_now = presentation.version;
            let view_for_submit = view_now.clone();
            let submit_port = port.clone();
            let on_submit = Callback::new(move |_: ()| {
                if matches!(view_for_submit, PublicFormView::Sending) {
                    return;
                }
                let (seen_port, seen_config) = scope.read().clone();
                if !Arc::ptr_eq(&seen_port, &submit_port) || seen_config != form_config {
                    return;
                }
                let draft = PublicFormSubmission {
                    contact_name: contact_name.read().clone(),
                    contact_detail: contact_detail.read().clone(),
                    brief: brief.read().clone(),
                    consent: *consent.read(),
                    source: form_config
                        .source
                        .clone()
                        .unwrap_or_else(|| "Direct web form".to_owned()),
                    campaign_id: form_config
                        .campaign_id
                        .clone()
                        .filter(|value| !value.is_empty()),
                };
                let normalized = match draft.normalized() {
                    Ok(value) => value,
                    Err(error) => {
                        local_error.set(Some(error));
                        return;
                    }
                };
                if let Some(current) = attempt.read().clone() {
                    if current.submission == normalized
                        && current.config.holding_slug == form_config.holding_slug
                        && current.config.form_id == form_config.form_id
                        && current.form_version == version_now
                    {
                        local_error.set(None);
                        let mut s = submit;
                        s.restart();
                        return;
                    }
                    if matches!(view_for_submit, PublicFormView::Uncertain(_)) {
                        local_error.set(Some(PublicFormError::Invalid(
                            "Retry the submitted request first. Your newer details are still here."
                                .into(),
                        )));
                        return;
                    }
                }
                match mint_form_key() {
                    Some(key) => {
                        local_error.set(None);
                        attempt.set(Some(PublicFormAttempt {
                            config: form_config.clone(),
                            form_version: version_now,
                            submission: normalized,
                            key,
                            edits: *edits.read(),
                        }));
                        let mut s = submit;
                        s.restart();
                    }
                    None => local_error.set(Some(entropy_error())),
                }
            });
            let name_now = contact_name.read().clone();
            let detail_now = contact_detail.read().clone();
            let brief_now = brief.read().clone();
            form_element(
                &presentation,
                &view_now,
                local_error.read().as_ref(),
                &name_now,
                &detail_now,
                &brief_now,
                *consent.read(),
                on_submit,
                retry_attempt,
                reload,
                contact_name,
                contact_detail,
                brief,
                consent,
                edits,
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn form_element(
    presentation: &PublicPresentation,
    view: &PublicFormView,
    local: Option<&PublicFormError>,
    name_now: &str,
    detail_now: &str,
    brief_now: &str,
    consent_now: bool,
    on_submit: Callback<()>,
    on_retry: Callback<()>,
    on_reload: Callback<()>,
    mut name_sig: Signal<String>,
    mut detail_sig: Signal<String>,
    mut brief_sig: Signal<String>,
    mut consent_sig: Signal<bool>,
    mut edits_sig: Signal<u64>,
) -> Element {
    if let PublicFormView::Recorded(receipt, true) = view {
        return rsx! {
            div { class: "cus-root",
                style { "{CSS}" }
                section { class: "cus-card", aria_label: "Public form", role: "status",
                    h2 { class: "cus-h2", "Thank you" }
                    p { class: "cus-muted", "Your message is awaiting review." }
                    p { class: "cus-note", "Reference {receipt.id} ({receipt.status})." }
                }
            }
        };
    }
    let submitting = matches!(view, PublicFormView::Sending);
    let intro = presentation
        .headline
        .clone()
        .or_else(|| presentation.summary.clone())
        .unwrap_or_else(|| "Contact our team.".to_owned());
    let summary = presentation
        .headline
        .as_ref()
        .and_then(|_| presentation.summary.clone());
    let button_label = if submitting {
        "Submitting…"
    } else {
        "Send request"
    };
    let name_text = name_now.to_owned();
    let detail_text = detail_now.to_owned();
    let brief_text = brief_now.to_owned();
    rsx! {
        div { class: "cus-root",
            style { "{CSS}" }
            section { class: "cus-card", aria_label: "Public form",
                h1 { class: "cus-title", "{presentation.name}" }
                p { class: "cus-muted", "{intro}" }
                if let Some(text) = summary {
                    p { class: "cus-muted", "{text}" }
                }
                div { class: "cus-ack",
                    label { class: "cus-support-label", r#for: "cus-pub-name", "Name" }
                    input {
                        id: "cus-pub-name",
                        class: "cus-input",
                        r#type: "text",
                        minlength: "2",
                        maxlength: "160",
                        value: "{name_text}",
                        oninput: move |event| {
                            name_sig.set(event.value());
                            let n = *edits_sig.read();
                            edits_sig.set(n + 1);
                        },
                    }
                    label { class: "cus-support-label", r#for: "cus-pub-detail", "How can we contact you?" }
                    textarea {
                        id: "cus-pub-detail",
                        class: "cus-input",
                        rows: "3",
                        minlength: "3",
                        maxlength: "2000",
                        value: "{detail_text}",
                        oninput: move |event| {
                            detail_sig.set(event.value());
                            let n = *edits_sig.read();
                            edits_sig.set(n + 1);
                        },
                    }
                    label { class: "cus-support-label", r#for: "cus-pub-brief", "How can we help?" }
                    textarea {
                        id: "cus-pub-brief",
                        class: "cus-input",
                        rows: "3",
                        minlength: "3",
                        maxlength: "3000",
                        value: "{brief_text}",
                        oninput: move |event| {
                            brief_sig.set(event.value());
                            let n = *edits_sig.read();
                            edits_sig.set(n + 1);
                        },
                    }
                    label { class: "cus-evidence",
                        input {
                            r#type: "checkbox",
                            checked: consent_now,
                            onclick: move |_| {
                                let now = *consent_sig.read();
                                consent_sig.set(!now);
                                let n = *edits_sig.read();
                                edits_sig.set(n + 1);
                            },
                        }
                        span { "I agree to be contacted about this request." }
                    }
                    div { class: "cus-ack-actions",
                        button {
                            class: "cus-btn",
                            r#type: "button",
                            disabled: submitting,
                            onclick: move |_| on_submit.call(()),
                            "{button_label}"
                        }
                        if matches!(view, PublicFormView::Uncertain(_)) {
                            button {
                                class: "cus-btn cus-btn-ghost",
                                r#type: "button",
                                disabled: submitting,
                                onclick: move |_| on_retry.call(()),
                                "Retry submitted request"
                            }
                        }
                    }
                    match view {
                        PublicFormView::Uncertain(error) => rsx! {
                            div { class: "cus-load-error", role: "alert",
                                p { class: "cus-error", "{error_text(error)}" }
                                p { class: "cus-note", "The result is uncertain. Retry sends the exact submitted request." }
                            }
                        },
                        PublicFormView::Failed(error) => rsx! {
                            div { class: "cus-load-error", role: "alert",
                                p { class: "cus-error", "{error_text(error)}" }
                                div { class: "cus-ack-actions",
                                    button {
                                        class: "cus-btn cus-btn-ghost",
                                        r#type: "button",
                                        onclick: move |_| on_reload.call(()),
                                        "Reload form"
                                    }
                                }
                            }
                        },
                        PublicFormView::Recorded(_, false) => rsx! {
                            p { class: "cus-note", role: "status", "Your submitted request is awaiting review. Your newer details are still here." }
                        },
                        _ => rsx! { span {} },
                    }
                    if let Some(error) = local {
                        p { class: "cus-error", role: "alert", "{error_text(error)}" }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_client::TransportResponse;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Script {
        replies: Mutex<VecDeque<(u16, String)>>,
        calls: Mutex<Vec<(String, String, Vec<(String, String)>, String)>>,
    }

    impl Script {
        fn push(&self, status: u16, body: &str) {
            self.replies
                .lock()
                .unwrap()
                .push_back((status, body.to_owned()));
        }
        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.calls.lock().unwrap().clone()
        }
        fn next(
            &self,
            method: &str,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls.lock().unwrap().push((
                method.to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            self.replies
                .lock()
                .unwrap()
                .pop_front()
                .map(|(status, body)| TransportResponse { status, body })
                .ok_or_else(|| "no scripted reply".to_owned())
        }
    }

    impl Transport for Script {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.next("GET", url, headers, "")
        }
        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.next("POST", url, headers, body)
        }
        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.next("PATCH", url, headers, body)
        }
    }

    fn config() -> PublicFormConfig {
        PublicFormConfig::new("https://acme.example.test", "acme", "form-1")
            .with_origin("https://acme.example.test")
    }

    fn submission() -> PublicFormSubmission {
        PublicFormSubmission {
            contact_name: "  Ada Lovelace  ".into(),
            contact_detail: "ada@example.test".into(),
            brief: "Please help with delivery".into(),
            consent: true,
            source: "Direct web form".into(),
            campaign_id: Some("camp-1".into()),
        }
    }

    fn ready_body() -> String {
        json!({"data":{"id":"form-1","name":"Contact","version":2,"preview":{"headline":"Preview hi","summary":"Preview sum"},"presentation":{"ready":true,"blockers":[],"content":{"id":"content-1","version":3,"headline":"Approved hi","summary":"Approved sum"},"media":null},"consentRequired":true}}).to_string()
    }

    fn header_names(call: &(String, String, Vec<(String, String)>, String)) -> Vec<String> {
        call.2.iter().map(|(name, _)| name.to_lowercase()).collect()
    }

    #[test]
    fn load_parses_ready_presentation_without_credentials() {
        let script = Script::default();
        script.push(200, &ready_body());
        let port = HttpPublicFormPort::new(script);
        let loaded = port.load(&config()).unwrap();
        assert_eq!(loaded.version, 2);
        assert_eq!(loaded.headline.as_deref(), Some("Approved hi"));
        assert_eq!(loaded.summary.as_deref(), Some("Approved sum"));
        let calls = port.transport.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.ends_with("/api/public/marketing/acme/form-1"));
        let names = header_names(&calls[0]);
        for forbidden in [
            "authorization",
            "cookie",
            "x-erpx-context-company",
            "x-erpx-context-assignment",
            "x-erpx-public-ip",
            "cf-connecting-ip",
            "x-forwarded-for",
        ] {
            assert!(!names.iter().any(|name| name == forbidden), "{forbidden}");
        }
        assert!(names.iter().any(|name| name == "host"));
    }

    #[test]
    fn load_rejects_unconsented_and_not_ready_forms() {
        let script = Script::default();
        script.push(
            200,
            &ready_body().replace("\"consentRequired\":true", "\"consentRequired\":false"),
        );
        let port = HttpPublicFormPort::new(script);
        assert!(matches!(
            port.load(&config()),
            Err(PublicFormError::NotFound(_))
        ));
        let script = Script::default();
        script.push(
            200,
            &ready_body().replace("\"ready\":true", "\"ready\":false"),
        );
        let port = HttpPublicFormPort::new(script);
        assert!(matches!(
            port.load(&config()),
            Err(PublicFormError::NotFound(_))
        ));
    }

    #[test]
    fn load_rejects_wrong_form_id_and_bad_slug_without_call() {
        let script = Script::default();
        script.push(200, &ready_body().replace("form-1", "form-2"));
        let port = HttpPublicFormPort::new(script);
        assert!(matches!(
            port.load(&config()),
            Err(PublicFormError::Unavailable(_))
        ));
        let bad = PublicFormConfig::new("", "Acme", "form-1");
        assert!(matches!(port.load(&bad), Err(PublicFormError::Invalid(_))));
        assert_eq!(port.transport.calls().len(), 1);
    }

    #[test]
    fn submit_sends_exact_versioned_body_and_public_headers() {
        let script = Script::default();
        script.push(201, r#"{"data":{"id":"cand-1","status":"pending"}}"#);
        let port = HttpPublicFormPort::new(script);
        let receipt = port
            .submit(
                &config(),
                2,
                &submission(),
                "pubform-0123456789abcdef0123456789abcdef",
            )
            .unwrap();
        assert_eq!(receipt.id, "cand-1");
        let calls = port.transport.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.ends_with("/api/public/marketing/acme/form-1"));
        let body: Value = serde_json::from_str(&calls[0].3).unwrap();
        let object = body.as_object().unwrap();
        assert_eq!(object.len(), 7);
        assert!(body.get("versioned").is_none());
        assert_eq!(body["formVersion"], 2);
        assert_eq!(body["contactName"], "Ada Lovelace");
        assert_eq!(body["consentAccepted"], true);
        assert_eq!(body["campaignId"], "camp-1");
        let names = header_names(&calls[0]);
        for required in ["content-type", "idempotency-key", "origin"] {
            assert!(names.iter().any(|name| name == required), "{required}");
        }
        for forbidden in [
            "authorization",
            "cookie",
            "x-erpx-context-company",
            "x-erpx-public-ip",
            "cf-connecting-ip",
            "x-forwarded-for",
        ] {
            assert!(!names.iter().any(|name| name == forbidden), "{forbidden}");
        }
    }

    #[test]
    fn submit_version_zero_is_rejected_without_call() {
        let script = Script::default();
        script.push(201, r#"{"data":{"id":"cand-2","status":"pending"}}"#);
        let port = HttpPublicFormPort::new(script);
        let mut draft = submission();
        draft.campaign_id = None;
        assert!(matches!(
            port.submit(
                &config(),
                0,
                &draft,
                "pubform-0123456789abcdef0123456789abcdef",
            ),
            Err(PublicFormError::Invalid(_))
        ));
        assert!(port.transport.calls().is_empty());
    }

    #[test]
    fn submit_works_without_client_supplied_ip_and_never_sends_one() {
        let script = Script::default();
        script.push(201, r#"{"data":{"id":"cand-3","status":"pending"}}"#);
        let port = HttpPublicFormPort::new(script);
        let key = "pubform-0123456789abcdef0123456789abcdef";
        assert_eq!(
            port.submit(&config(), 2, &submission(), key).unwrap().id,
            "cand-3"
        );
        let calls = port.transport.calls();
        assert_eq!(calls.len(), 1);
        for call in &calls {
            assert!(call.1.ends_with("/api/public/marketing/acme/form-1"));
            let names = header_names(call);
            for forbidden in ["x-erpx-public-ip", "cf-connecting-ip", "x-forwarded-for"] {
                assert!(!names.iter().any(|name| name == forbidden), "{forbidden}");
            }
        }
    }

    #[test]
    fn submit_fails_closed_without_origin_or_valid_fields() {
        let script = Script::default();
        let port = HttpPublicFormPort::new(script);
        let no_origin = PublicFormConfig::new("https://acme.example.test", "acme", "form-1");
        assert!(matches!(
            port.submit(
                &no_origin,
                2,
                &submission(),
                "pubform-0123456789abcdef0123456789abcdef"
            ),
            Err(PublicFormError::Invalid(_))
        ));
        let mut short = submission();
        short.contact_name = "A".into();
        assert!(matches!(
            port.submit(
                &config(),
                2,
                &short,
                "pubform-0123456789abcdef0123456789abcdef"
            ),
            Err(PublicFormError::Invalid(_))
        ));
        let mut no_consent = submission();
        no_consent.consent = false;
        assert!(matches!(
            port.submit(
                &config(),
                2,
                &no_consent,
                "pubform-0123456789abcdef0123456789abcdef"
            ),
            Err(PublicFormError::Invalid(_))
        ));
        assert!(matches!(
            port.submit(&config(), 2, &submission(), "bad key"),
            Err(PublicFormError::Invalid(_))
        ));
        assert_eq!(port.transport.calls().len(), 0);
    }

    #[test]
    fn submit_rejects_incomplete_receipt_and_maps_conflict() {
        let script = Script::default();
        script.push(201, r#"{"data":{"id":"cand-1","status":"ok"}}"#);
        let port = HttpPublicFormPort::new(script);
        assert!(matches!(
            port.submit(
                &config(),
                2,
                &submission(),
                "pubform-0123456789abcdef0123456789abcdef"
            ),
            Err(PublicFormError::Unavailable(_))
        ));
        let script = Script::default();
        script.push(
            409,
            r#"{"error":{"code":"FORM_CHANGED","message":"Reload before submitting."}}"#,
        );
        let port = HttpPublicFormPort::new(script);
        match port.submit(
            &config(),
            2,
            &submission(),
            "pubform-0123456789abcdef0123456789abcdef",
        ) {
            Err(PublicFormError::Conflict(message)) => {
                assert_eq!(message, "Reload before submitting.")
            }
            other => panic!("expected conflict, got {other:?}"),
        }
    }

    #[test]
    fn view_keeps_uncertain_attempt_and_releases_edited_recorded_form() {
        let attempt = PublicFormAttempt {
            config: config(),
            form_version: 2,
            submission: submission().normalized().unwrap(),
            key: "pubform-0123456789abcdef0123456789abcdef".into(),
            edits: 3,
        };
        let uncertain = Err(PublicFormError::Unavailable("down".into()));
        assert!(matches!(
            form_view_for(Some(&attempt), Some(&uncertain), 3),
            PublicFormView::Uncertain(_)
        ));
        let failed = Err(PublicFormError::Conflict("changed".into()));
        assert!(matches!(
            form_view_for(Some(&attempt), Some(&failed), 3),
            PublicFormView::Failed(_)
        ));
        let recorded = Ok(Some(PublicReceipt {
            id: "cand-1".into(),
            status: "pending".into(),
        }));
        assert!(matches!(
            form_view_for(Some(&attempt), Some(&recorded), 3),
            PublicFormView::Recorded(_, true)
        ));
        assert!(matches!(
            form_view_for(Some(&attempt), Some(&recorded), 4),
            PublicFormView::Recorded(_, false)
        ));
        assert!(matches!(
            form_view_for(None, None, 0),
            PublicFormView::Ready
        ));
    }
}

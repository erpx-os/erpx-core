use std::fmt;

use erpx_client::Transport;
use erpx_client::wire::{data_envelope, error_fields, escape, json_value, valid_command_key};
use serde_json::{Value, json};

const MAX_SAFE: i64 = 9_007_199_254_740_991;
const MAX_TEXT: usize = 1_048_576;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormError {
    Invalid(String),
    NotFound(String),
    Denied(String),
    Conflict(String),
    RateLimited(String),
    Campaign(String),
    NoBranch(String),
    Gone(String),
    NotReady(String),
    PresentationInvalid(String),
    Unavailable(String),
}

impl FormError {
    pub fn retryable(&self) -> bool {
        matches!(self, FormError::Unavailable(_))
    }

    pub fn load_retryable(&self) -> bool {
        matches!(
            self,
            FormError::Unavailable(_)
                | FormError::Conflict(_)
                | FormError::RateLimited(_)
                | FormError::NotReady(_)
                | FormError::PresentationInvalid(_)
        )
    }

    pub fn message(&self) -> &str {
        match self {
            FormError::Invalid(message)
            | FormError::NotFound(message)
            | FormError::Denied(message)
            | FormError::Conflict(message)
            | FormError::RateLimited(message)
            | FormError::Campaign(message)
            | FormError::NoBranch(message)
            | FormError::Gone(message)
            | FormError::NotReady(message)
            | FormError::PresentationInvalid(message)
            | FormError::Unavailable(message) => message,
        }
    }
}

impl fmt::Display for FormError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message())
    }
}

impl std::error::Error for FormError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub base_url: String,
    pub holding_slug: String,
    pub form_id: String,
    pub origin: Option<String>,
    pub source: Option<String>,
    pub campaign_id: Option<String>,
}

impl Config {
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

    pub fn with_tracking(mut self, utm_source: Option<&str>, campaign_id: Option<&str>) -> Self {
        self.source = utm_source.and_then(usable_source);
        self.campaign_id = campaign_id.and_then(usable_campaign);
        self
    }

    fn base(&self) -> String {
        self.base_url.trim_end_matches('/').to_owned()
    }

    fn checked(&self, for_submit: bool) -> Result<(), FormError> {
        if !valid_slug(&self.holding_slug) {
            return Err(FormError::Invalid("Use a valid holding link.".into()));
        }
        if !valid_id(&self.form_id) {
            return Err(FormError::Invalid("Use a bounded public form id.".into()));
        }
        let base = self.base();
        if !base.is_empty() && !valid_origin(&base) {
            return Err(FormError::Invalid(
                "Form service address is invalid.".into(),
            ));
        }
        let origin_authority = self
            .origin
            .as_deref()
            .filter(|origin| valid_origin(origin))
            .and_then(authority_of);
        let scoped = match origin_authority {
            Some(authority) => {
                if !base.is_empty()
                    && authority_of(&base).is_none_or(|base_authority| {
                        !base_authority.eq_ignore_ascii_case(authority)
                    })
                {
                    return Err(FormError::Invalid(
                        "Form holding link does not match.".into(),
                    ));
                }
                slug_admits(authority, &self.holding_slug)
            }
            None => authority_of(&base)
                .is_none_or(|authority| slug_admits(authority, &self.holding_slug)),
        };
        if !scoped {
            return Err(FormError::Invalid(
                "Form holding link does not match.".into(),
            ));
        }
        if for_submit {
            match self.origin.as_deref() {
                Some(origin) if valid_origin(origin) => {}
                _ => {
                    return Err(FormError::Invalid(
                        "Form origin is unavailable. Reload the page, then try again.".into(),
                    ));
                }
            }
        }
        Ok(())
    }

    fn host_header(&self) -> Option<String> {
        if let Some(origin) = self.origin.as_deref()
            && valid_origin(origin)
        {
            return exact_authority(origin);
        }
        exact_authority(&self.base())
    }
}

fn scalars(value: &str) -> usize {
    value.chars().count()
}

pub fn valid_slug(slug: &str) -> bool {
    erpx_client::slug(slug)
}

pub fn valid_id(value: &str) -> bool {
    value != "." && value != ".."
        && !value.is_empty()
        && scalars(value) <= 200
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn valid_ref(value: &str) -> bool {
    !value.is_empty() && scalars(value) <= 180 && valid_id(value)
}

fn is_loopback_http(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = if let Some(bracket) = authority.strip_prefix('[') {
        bracket.split(']').next().unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or_default()
    };
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

fn authority_of(origin: &str) -> Option<&str> {
    let authority = origin.strip_prefix("https://").or_else(|| {
        origin
            .strip_prefix("http://")
            .filter(|_| is_loopback_http(origin))
    })?;
    let authority = authority.split('/').next()?;
    (!authority.is_empty()).then_some(authority)
}

fn host_only(authority: &str) -> &str {
    if let Some(inner) = authority.strip_prefix('[') {
        inner.split(']').next().unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or_default()
    }
}

fn slug_admits(authority: &str, holding_slug: &str) -> bool {
    match erpx_client::slug_for_host(host_only(authority)) {
        Some("local") | None => true,
        Some(want) => want == holding_slug,
    }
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

fn exact_authority(value: &str) -> Option<String> {
    let port = if value.starts_with("https://") {
        ":443"
    } else if value.starts_with("http://") {
        ":80"
    } else {
        return None;
    };
    let authority = authority_of(value)?.to_ascii_lowercase();
    Some(authority.strip_suffix(port).unwrap_or(&authority).to_owned())
}

fn exact_origin(value: &str) -> Option<String> {
    let scheme = if value.starts_with("https://") {
        "https"
    } else if value.starts_with("http://") {
        "http"
    } else {
        return None;
    };
    Some(format!("{scheme}://{}", exact_authority(value)?))
}

pub fn usable_source(value: &str) -> Option<String> {
    let cut: String = value.chars().take(120).collect();
    bounded_text(&cut, 2, 120)
}

pub fn usable_campaign(value: &str) -> Option<String> {
    (!value.is_empty() && scalars(value) <= 200 && !value.chars().any(char::is_control))
        .then(|| value.to_owned())
}

fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = |byte: u8| -> Option<u8> {
                    match byte {
                        b'0'..=b'9' => Some(byte - b'0'),
                        b'a'..=b'f' => Some(byte - b'a' + 10),
                        b'A'..=b'F' => Some(byte - b'A' + 10),
                        _ => None,
                    }
                };
                match (hex(bytes[index + 1]), hex(bytes[index + 2])) {
                    (Some(high), Some(low)) => {
                        out.push((high << 4) | low);
                        index += 3;
                    }
                    _ => {
                        out.push(b'%');
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn tracking_from_query(query: &str) -> (Option<String>, Option<String>) {
    let query = query.trim_start_matches('?');
    let query = query.split('#').next().unwrap_or_default();
    let single = |name: &str, usable: fn(&str) -> Option<String>| -> Option<String> {
        let mut found: Option<String> = None;
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            if decode(key) == name
                && let Some(value) = usable(&decode(value))
            {
                match &found {
                    None => found = Some(value),
                    Some(seen) if *seen == value => {}
                    Some(_) => return None,
                }
            }
        }
        found
    };
    let source = single("utm_source", usable_source);
    let campaign = single("campaignId", usable_campaign)
        .or_else(|| single("campaign_id", usable_campaign));
    (source, campaign)
}

fn bounded_text(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    if !(min..=max).contains(&scalars(trimmed)) || trimmed.chars().any(char::is_control) {
        return None;
    }
    Some(trimmed.to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Media {
    pub id: String,
    pub alt_text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Presentation {
    pub id: String,
    pub name: String,
    pub version: i64,
    pub headline: Option<String>,
    pub summary: Option<String>,
    pub media: Option<Media>,
    pub approved_text: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub id: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Submission {
    pub contact_name: String,
    pub contact_detail: String,
    pub brief: String,
    pub consent: bool,
    pub source: String,
    pub campaign_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    Detail,
    Brief,
    Consent,
    Source,
    Campaign,
}

impl Submission {
    fn check(&self) -> Result<(), (Field, FormError)> {
        let invalid = |field: Field, message: &str| (field, FormError::Invalid(message.to_owned()));
        if !self.consent {
            return Err(invalid(
                Field::Consent,
                "Agree to be contacted about this request.",
            ));
        }
        match &self.campaign_id {
            None => {}
            Some(value)
                if !value.is_empty()
                    && scalars(value) <= 200
                    && !value.chars().any(char::is_control) => {}
            Some(_) => return Err(invalid(Field::Campaign, "Campaign ID is unavailable.")),
        }
        if bounded_text(&self.contact_name, 2, 160).is_none() {
            return Err(invalid(
                Field::Name,
                "Name must be between 2 and 160 characters.",
            ));
        }
        if bounded_text(&self.contact_detail, 3, 2000).is_none() {
            return Err(invalid(
                Field::Detail,
                "Contact detail must be between 3 and 2000 characters.",
            ));
        }
        if bounded_text(&self.brief, 3, 3000).is_none() {
            return Err(invalid(
                Field::Brief,
                "Brief must be between 3 and 3000 characters.",
            ));
        }
        if bounded_text(&self.source, 2, 120).is_none() {
            return Err(invalid(
                Field::Source,
                "Source must be between 2 and 120 characters.",
            ));
        }
        Ok(())
    }

    pub fn invalid_field(&self) -> Option<Field> {
        self.check().err().map(|(field, _)| field)
    }

    pub fn normalized(&self) -> Result<Self, FormError> {
        self.check().map_err(|(_, error)| error)?;
        Ok(Self {
            contact_name: bounded_text(&self.contact_name, 2, 160).unwrap_or_default(),
            contact_detail: bounded_text(&self.contact_detail, 3, 2000).unwrap_or_default(),
            brief: bounded_text(&self.brief, 3, 3000).unwrap_or_default(),
            consent: true,
            source: bounded_text(&self.source, 2, 120).unwrap_or_default(),
            campaign_id: self.campaign_id.clone(),
        })
    }
}

pub trait FormPort: Send + Sync {
    fn load(&self, config: &Config) -> Result<Presentation, FormError>;
    fn submit(
        &self,
        config: &Config,
        form_version: i64,
        submission: &Submission,
        key: &str,
    ) -> Result<Receipt, FormError>;
}

pub struct HttpFormPort<T: Transport> {
    transport: T,
    context_user: Option<String>,
}

impl<T: Transport> HttpFormPort<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            context_user: None,
        }
    }

    pub fn with_context_user(mut self, user_id: impl Into<String>) -> Self {
        let user_id = user_id.into();
        self.context_user =
            (!user_id.is_empty()
                && user_id.len() <= 256
                && user_id.chars().all(|ch| ('!'..='~').contains(&ch)))
            .then_some(user_id);
        self
    }

    fn url(&self, config: &Config) -> String {
        format!(
            "{}/api/public/marketing/{}/{}",
            config.base(),
            escape(&config.holding_slug),
            escape(&config.form_id)
        )
    }

    fn headers(&self, config: &Config) -> Vec<(String, String)> {
        let mut headers = vec![
            ("accept".to_owned(), "application/json".to_owned()),
            ("cache-control".to_owned(), "no-cache".to_owned()),
        ];
        if let Some(host) = config.host_header() {
            headers.push(("host".to_owned(), host));
        }
        erpx_client::legal_wire::scoped_headers(
            &headers,
            None,
            self.context_user.as_deref(),
        )
    }
}

fn unavailable(message: &str) -> FormError {
    FormError::Unavailable(message.to_owned())
}

fn map_status(status: u16, body: &str) -> FormError {
    let (code, message) = error_fields(body);
    let text = message.unwrap_or_else(|| format!("http {status}"));
    if status == 422 && code.as_deref() == Some("CAMPAIGN_UNKNOWN") {
        return FormError::Campaign(text);
    }
    if status == 422 && code.as_deref() == Some("FORM_VERSION_REQUIRED") {
        return FormError::Conflict(text);
    }
    if status == 409 && code.as_deref() == Some("FORM_BRANCH_REQUIRED") {
        return FormError::NoBranch(text);
    }
    if status == 409 && code.as_deref() == Some("FORM_CHANGED") {
        return FormError::Conflict(text);
    }
    if status == 409 && code.as_deref() == Some("IDEMPOTENCY_CONFLICT") {
        return unavailable(&text);
    }
    if status == 404 && code.as_deref() == Some("FORM_NOT_READY") {
        return FormError::NotReady(text);
    }
    if status == 404 && code.as_deref() == Some("FORM_NOT_FOUND") {
        return FormError::Gone(text);
    }
    if status == 422 && code.as_deref() == Some("MARKETING_PRESENTATION_INVALID") {
        return FormError::PresentationInvalid(text);
    }
    match status {
        404 => FormError::NotFound(text),
        401 | 403 => FormError::Denied(text),
        409 => FormError::Conflict(text),
        429 => FormError::RateLimited(text),
        400 | 413 | 415 | 422 => FormError::Invalid(text),
        _ => unavailable(&text),
    }
}

fn data_of(body: &str) -> Result<Value, FormError> {
    data_envelope(body).map_err(|_| unavailable("invalid form response"))
}

fn opt_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if scalars(text) <= MAX_TEXT => Some(text.clone()),
        _ => None,
    }
}

fn approved_text(presentation: &Value, key: &str) -> Option<String> {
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
    if !valid_ref(id) || !version.is_some_and(|value| (1..=MAX_SAFE).contains(&value)) {
        return None;
    }
    match content.get(key) {
        Some(Value::String(text)) if !text.is_empty() && scalars(text) <= MAX_TEXT => {
            Some(text.clone())
        }
        _ => None,
    }
}

fn media_of(presentation: &Value) -> Option<Media> {
    let media = presentation.get("media")?;
    if media.is_null() {
        return None;
    }
    let media = media.as_object()?;
    let id = media.get("id").and_then(Value::as_str).unwrap_or_default();
    let alt = media
        .get("altText")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !valid_ref(id) || !(1..=500).contains(&scalars(alt)) {
        return None;
    }
    Some(Media {
        id: id.to_owned(),
        alt_text: alt.to_owned(),
    })
}

fn parse_presentation(body: &str, want_id: &str) -> Result<Presentation, FormError> {
    let data = data_of(body)?;
    let bad = || unavailable("invalid form response");
    let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
    if id != want_id || !valid_id(id) {
        return Err(bad());
    }
    let name = data.get("name").and_then(Value::as_str).unwrap_or_default();
    if !(1..=512).contains(&scalars(name)) {
        return Err(bad());
    }
    let version = data
        .get("version")
        .and_then(Value::as_i64)
        .filter(|value| (0..=MAX_SAFE).contains(value))
        .ok_or_else(bad)?;
    if data.get("consentRequired").and_then(Value::as_bool) != Some(true) {
        return Err(FormError::NotFound("Form not found.".into()));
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
        return Err(FormError::NotFound(
            "The approved form presentation is currently unavailable.".into(),
        ));
    }
    let blockers = presentation
        .get("blockers")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    if !blockers.is_empty() {
        return Err(FormError::NotFound(
            "The approved form presentation is currently unavailable.".into(),
        ));
    }
    let approved_headline = approved_text(&presentation, "headline");
    let approved_summary = approved_text(&presentation, "summary");
    let has_approved = approved_headline.is_some() || approved_summary.is_some();
    let (headline, summary) = if has_approved {
        (approved_headline, approved_summary)
    } else {
        (
            preview.get("headline").and_then(opt_text),
            preview.get("summary").and_then(opt_text),
        )
    };
    Ok(Presentation {
        id: id.to_owned(),
        name: name.to_owned(),
        version,
        headline,
        summary,
        media: media_of(&presentation),
        approved_text: has_approved,
    })
}

fn parse_receipt(body: &str) -> Result<Receipt, FormError> {
    let root: Value =
        json_value(body).map_err(|_| unavailable("invalid form response"))?;
    let root = root
        .as_object()
        .ok_or_else(|| unavailable("invalid form response"))?;
    if root.len() != 1 {
        return Err(unavailable("invalid form response"));
    }
    let data = root
        .get("data")
        .ok_or_else(|| unavailable("invalid form response"))?;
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
    Ok(Receipt {
        id: id.to_owned(),
        status: status.to_owned(),
    })
}

impl<T: Transport + Send + Sync> FormPort for HttpFormPort<T> {
    fn load(&self, config: &Config) -> Result<Presentation, FormError> {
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
        config: &Config,
        form_version: i64,
        submission: &Submission,
        key: &str,
    ) -> Result<Receipt, FormError> {
        config.checked(true)?;
        if !valid_command_key(key) {
            return Err(FormError::Invalid(
                "Use a valid Idempotency-Key for this action.".into(),
            ));
        }
        if !(0..=MAX_SAFE).contains(&form_version) {
            return Err(FormError::Invalid(
                "Reload the approved form before submitting your request.".into(),
            ));
        }
        let submission = submission.normalized()?;
        let mut body = json!({
            "contactName": submission.contact_name,
            "contactDetail": submission.contact_detail,
            "brief": submission.brief,
            "consentAccepted": true,
            "source": submission.source,
        });
        if form_version >= 1 {
            body["formVersion"] = json!(form_version);
        }
        if let Some(campaign_id) = &submission.campaign_id {
            body["campaignId"] = json!(campaign_id);
        }
        let mut headers = self.headers(config);
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        if let Some(origin) = config.origin.as_deref()
            && let Some(origin) = exact_origin(origin)
        {
            headers.push(("origin".to_owned(), origin));
        }
        let reply = self
            .transport
            .post(&self.url(config), &headers, &body.to_string())
            .map_err(|_| unavailable("Form service is unavailable."))?;
        if !(200..300).contains(&reply.status) {
            return Err(match map_status(reply.status, &reply.body) {
                FormError::NotFound(message) => unavailable(&message),
                error => error,
            });
        }
        if reply.status != 201 {
            return Err(unavailable("invalid form acknowledgement"));
        }
        parse_receipt(&reply.body)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use erpx_client::{Transport, TransportResponse};
    use serde_json::json;

    use super::{
        Config, FormError, FormPort, HttpFormPort, Submission, map_status, parse_presentation,
        parse_receipt, tracking_from_query, valid_origin,
    };

    fn presentation_body(content: serde_json::Value) -> String {
        json!({
            "data": {
                "id": "form-1",
                "name": "Contact",
                "version": 2,
                "preview": {"headline": "Preview hi", "summary": "Preview sum"},
                "presentation": {
                    "ready": true,
                    "blockers": [],
                    "content": content,
                    "media": null,
                },
                "consentRequired": true,
            }
        })
        .to_string()
    }

    #[test]
    fn approved_headline_only_never_mixes_the_preview_summary() {
        let loaded = parse_presentation(
            &presentation_body(json!({"id":"content-1","version":3,"headline":"Approved hi"})),
            "form-1",
        )
        .unwrap();
        assert_eq!(loaded.headline.as_deref(), Some("Approved hi"));
        assert_eq!(loaded.summary, None);
        assert!(loaded.approved_text);
    }

    #[test]
    fn approved_summary_only_never_mixes_the_preview_headline() {
        let loaded = parse_presentation(
            &presentation_body(json!({"id":"content-1","version":3,"summary":"Approved sum"})),
            "form-1",
        )
        .unwrap();
        assert_eq!(loaded.headline, None);
        assert_eq!(loaded.summary.as_deref(), Some("Approved sum"));
        assert!(loaded.approved_text);
    }

    #[test]
    fn approved_pair_wins_and_absent_approved_pair_falls_back_to_preview() {
        let loaded = parse_presentation(
            &presentation_body(
                json!({"id":"content-1","version":3,"headline":"Approved hi","summary":"Approved sum"}),
            ),
            "form-1",
        )
        .unwrap();
        assert_eq!(loaded.headline.as_deref(), Some("Approved hi"));
        assert_eq!(loaded.summary.as_deref(), Some("Approved sum"));

        for content in [
            serde_json::Value::Null,
            json!({"id":"content-1","version":3,"headline":null,"summary":null}),
            json!({"id":"bad id","version":3,"headline":"Approved hi","summary":"Approved sum"}),
            json!({"id":"content-1","version":0,"headline":"Approved hi","summary":"Approved sum"}),
        ] {
            let loaded = parse_presentation(&presentation_body(content), "form-1").unwrap();
            assert_eq!(loaded.headline.as_deref(), Some("Preview hi"));
            assert_eq!(loaded.summary.as_deref(), Some("Preview sum"));
            assert!(!loaded.approved_text);
        }
    }

    #[test]
    fn empty_approved_text_falls_back_without_mixing_the_preview() {
        let loaded = parse_presentation(
            &presentation_body(json!({"id":"content-1","version":3,"headline":"","summary":""})),
            "form-1",
        )
        .unwrap();
        assert_eq!(loaded.headline.as_deref(), Some("Preview hi"));
        assert_eq!(loaded.summary.as_deref(), Some("Preview sum"));
        assert!(!loaded.approved_text);

        let loaded = parse_presentation(
            &presentation_body(json!({"id":"content-1","version":3,"headline":"","summary":"Approved sum"})),
            "form-1",
        )
        .unwrap();
        assert_eq!(loaded.headline, None);
        assert_eq!(loaded.summary.as_deref(), Some("Approved sum"));
        assert!(loaded.approved_text);
    }

    #[test]
    fn tracking_reads_the_legacy_campaign_link() {
        let (source, campaign) = tracking_from_query("utm_source=spring&campaignId=camp-1");
        assert_eq!(source.as_deref(), Some("spring"));
        assert_eq!(campaign.as_deref(), Some("camp-1"));
        let (source, campaign) = tracking_from_query("?utm_source=spring&campaignId=camp-1#top");
        assert_eq!(source.as_deref(), Some("spring"));
        assert_eq!(campaign.as_deref(), Some("camp-1"));
    }

    #[test]
    fn tracking_prefers_camel_campaign_over_snake() {
        let (_, campaign) = tracking_from_query("campaign_id=snake&campaignId=camel");
        assert_eq!(campaign.as_deref(), Some("camel"));
        let (_, campaign) = tracking_from_query("campaign_id=snake");
        assert_eq!(campaign.as_deref(), Some("snake"));
        let (_, campaign) = tracking_from_query("campaignId=&campaign_id=snake");
        assert_eq!(campaign.as_deref(), Some("snake"));
    }

    #[test]
    fn tracking_decodes_query_escapes() {
        let (source, _) = tracking_from_query("utm_source=spring+sale%20events");
        assert_eq!(source.as_deref(), Some("spring sale events"));
        let (source, _) = tracking_from_query("utm_source=caf%C3%A9");
        assert_eq!(source.as_deref(), Some("café"));
        let (source, _) = tracking_from_query("utm_source=100%zz");
        assert_eq!(source.as_deref(), Some("100%zz"));
        let (source, _) = tracking_from_query("utm_source=tail%2");
        assert_eq!(source.as_deref(), Some("tail%2"));
    }

    #[test]
    fn tracking_drops_empty_control_and_unbounded_values() {
        assert_eq!(tracking_from_query("utm_source=&campaignId="), (None, None));
        assert_eq!(tracking_from_query("utm_source=a%00b"), (None, None));
        assert_eq!(tracking_from_query(""), (None, None));
        let wide = "x".repeat(201);
        let (_, campaign) = tracking_from_query(&format!("campaignId={wide}"));
        assert_eq!(campaign, None);
        let (source, _) = tracking_from_query(&format!("utm_source={}", "é".repeat(121)));
        assert_eq!(source.unwrap().chars().count(), 120);
    }

    #[test]
    fn tracking_rejects_conflicting_duplicate_values() {
        let (source, campaign) =
            tracking_from_query("utm_source=spring&utm_source=autumn&campaignId=camp-1");
        assert_eq!(source, None);
        assert_eq!(campaign.as_deref(), Some("camp-1"));
        let (_, campaign) = tracking_from_query("campaignId=camp-1&campaignId=camp-2");
        assert_eq!(campaign, None);
        let (_, campaign) = tracking_from_query("campaign_id=camp-1&campaign_id=camp-2");
        assert_eq!(campaign, None);
        let (source, campaign) = tracking_from_query(
            "campaignId=camp-1&campaignId=camp-1&utm_source=spring+sale&utm_source=spring%20sale",
        );
        assert_eq!(source.as_deref(), Some("spring sale"));
        assert_eq!(campaign.as_deref(), Some("camp-1"));
    }

    #[test]
    fn tracking_decodes_keys_so_encoded_duplicates_conflict() {
        let (_, campaign) = tracking_from_query("campaign%49d=camp-1");
        assert_eq!(campaign.as_deref(), Some("camp-1"));
        let (_, campaign) = tracking_from_query("campaignId=camp-1&campaign%49d=camp-2");
        assert_eq!(campaign, None);
        let (_, campaign) =
            tracking_from_query("campaignId=camp-1&campaign%49d=camp-2&campaign_id=snake");
        assert_eq!(campaign.as_deref(), Some("snake"));
    }

    #[test]
    fn campaign_unknown_maps_to_campaign_error() {
        let body = r#"{"error":{"code":"CAMPAIGN_UNKNOWN","message":"Campaign ID is unavailable."}}"#;
        let error = map_status(422, body);
        assert!(matches!(error, FormError::Campaign(_)), "{error:?}");
        assert_eq!(error.message(), "Campaign ID is unavailable.");
        assert!(!error.retryable());
        assert!(!error.load_retryable());
    }

    #[test]
    fn version_required_maps_to_conflict_while_generic_422_stays_invalid() {
        let body = r#"{"error":{"code":"FORM_VERSION_REQUIRED","message":"Reload the approved form before submitting your request."}}"#;
        let error = map_status(422, body);
        assert!(matches!(error, FormError::Conflict(_)), "{error:?}");
        assert!(!error.retryable());
        let generic = map_status(
            422,
            r#"{"error":{"code":"MARKETING_PUBLIC_SUBMISSION_INVALID","message":"Use one bounded public form submission."}}"#,
        );
        assert!(matches!(generic, FormError::Invalid(_)), "{generic:?}");
    }

    #[test]
    fn branch_required_maps_to_no_branch_while_other_conflicts_stay_conflict() {
        let body =
            r#"{"error":{"code":"FORM_BRANCH_REQUIRED","message":"The form has no active receiving branch."}}"#;
        let error = map_status(409, body);
        assert!(matches!(error, FormError::NoBranch(_)), "{error:?}");
        assert_eq!(error.message(), "The form has no active receiving branch.");
        assert!(!error.retryable());
        assert!(!error.load_retryable());
        let body = r#"{"error":{"code":"FORM_CHANGED","message":"The approved form changed. Reload before submitting."}}"#;
        let error = map_status(409, body);
        assert!(matches!(error, FormError::Conflict(_)), "{error:?}");
        assert_eq!(
            error.message(),
            "The approved form changed. Reload before submitting."
        );
        assert!(!error.retryable());
        assert!(error.load_retryable());
        let wrong_status = map_status(422, body);
        assert!(matches!(wrong_status, FormError::Invalid(_)), "{wrong_status:?}");
        assert!(!wrong_status.retryable());
    }

    #[test]
    fn idempotency_conflict_maps_to_retryable_unavailable() {
        let body =
            r#"{"error":{"code":"IDEMPOTENCY_CONFLICT","message":"This submission key belongs to a different form."}}"#;
        let error = map_status(409, body);
        assert!(matches!(error, FormError::Unavailable(_)), "{error:?}");
        assert!(error.retryable());
        assert_eq!(
            error.message(),
            "This submission key belongs to a different form."
        );
        let wrong_status = map_status(422, body);
        assert!(matches!(wrong_status, FormError::Invalid(_)), "{wrong_status:?}");
        assert!(!wrong_status.retryable());
    }

    #[test]
    fn not_ready_maps_distinctly_while_generic_not_found_stays_not_found() {
        let body = r#"{"error":{"code":"FORM_NOT_READY","message":"The approved form presentation is currently unavailable."}}"#;
        let error = map_status(404, body);
        assert!(matches!(error, FormError::NotReady(_)), "{error:?}");
        assert_eq!(
            error.message(),
            "The approved form presentation is currently unavailable."
        );
        assert!(!error.retryable());
        assert!(error.load_retryable());
        {
            let code = "NOT_FOUND";
            let body = format!(r#"{{"error":{{"code":"{code}","message":"Not found."}}}}"#);
            let error = map_status(404, &body);
            assert!(matches!(error, FormError::NotFound(_)), "{code}: {error:?}");
            assert!(!error.load_retryable());
        }
        let wrong_status = map_status(
            422,
            r#"{"error":{"code":"FORM_NOT_READY","message":"The approved form presentation is currently unavailable."}}"#,
        );
        assert!(matches!(wrong_status, FormError::Invalid(_)), "{wrong_status:?}");
    }

    #[test]
    fn form_not_found_maps_to_gone_while_generic_not_found_stays_not_found() {
        let body = r#"{"error":{"code":"FORM_NOT_FOUND","message":"Form not found."}}"#;
        let error = map_status(404, body);
        assert!(matches!(error, FormError::Gone(_)), "{error:?}");
        assert_eq!(error.message(), "Form not found.");
        assert!(!error.retryable());
        assert!(!error.load_retryable());
        let generic = map_status(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        );
        assert!(matches!(generic, FormError::NotFound(_)), "{generic:?}");
        assert!(!generic.load_retryable());
        let wrong_status = map_status(422, body);
        assert!(matches!(wrong_status, FormError::Invalid(_)), "{wrong_status:?}");
    }

    struct Stub {
        reply: (u16, String),
        calls: Arc<Mutex<usize>>,
    }

    impl Transport for Stub {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            *self.calls.lock().unwrap() += 1;
            Ok(TransportResponse {
                status: self.reply.0,
                body: self.reply.1.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            *self.calls.lock().unwrap() += 1;
            Ok(TransportResponse {
                status: self.reply.0,
                body: self.reply.1.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            *self.calls.lock().unwrap() += 1;
            Ok(TransportResponse {
                status: self.reply.0,
                body: self.reply.1.clone(),
            })
        }
    }

    #[test]
    fn submit_definitive_form_errors_stay_typed_for_fresh_submit() {
        for (status, body, kind, message) in [
            (
                404,
                r#"{"error":{"code":"FORM_NOT_FOUND","message":"Form not found."}}"#,
                "gone",
                "Form not found.",
            ),
            (
                404,
                r#"{"error":{"code":"FORM_NOT_READY","message":"The approved form presentation is currently unavailable."}}"#,
                "not_ready",
                "The approved form presentation is currently unavailable.",
            ),
            (
                422,
                r#"{"error":{"code":"MARKETING_PRESENTATION_INVALID","message":"Review the saved form presentation."}}"#,
                "presentation_invalid",
                "Review the saved form presentation.",
            ),
        ] {
            let calls = Arc::new(Mutex::new(0usize));
            let stub = Stub {
                reply: (status, body.to_owned()),
                calls: calls.clone(),
            };
            let port = HttpFormPort::new(stub);
            let config = Config::new("https://acme.example.test", "acme", "form-1")
                .with_origin("https://acme.example.test");
            let error = port
                .submit(
                    &config,
                    2,
                    &Submission {
                        contact_name: "Ada Lovelace".into(),
                        contact_detail: "ada@example.invalid".into(),
                        brief: "Please help with delivery".into(),
                        consent: true,
                        source: "Direct web form".into(),
                        campaign_id: None,
                    },
                    "pubform-0123456789abcdef0123456789abcdef",
                )
                .unwrap_err();
            let typed = match kind {
                "gone" => matches!(error, FormError::Gone(_)),
                "not_ready" => matches!(error, FormError::NotReady(_)),
                _ => matches!(error, FormError::PresentationInvalid(_)),
            };
            assert!(typed, "{body}: {error:?}");
            assert!(!error.retryable(), "{body}");
            assert_eq!(error.message(), message, "{body}");
            assert_eq!(*calls.lock().unwrap(), 1, "{body}");
        }
    }

    #[test]
    fn submit_idempotency_conflict_stays_replay_only_without_acknowledgement() {
        let calls = Arc::new(Mutex::new(0usize));
        let stub = Stub {
            reply: (
                409,
                r#"{"error":{"code":"IDEMPOTENCY_CONFLICT","message":"This submission key belongs to a different form."}}"#.to_owned(),
            ),
            calls: calls.clone(),
        };
        let port = HttpFormPort::new(stub);
        let config = Config::new("https://acme.example.test", "acme", "form-1")
            .with_origin("https://acme.example.test");
        let error = port
            .submit(
                &config,
                2,
                &Submission {
                    contact_name: "Ada Lovelace".into(),
                    contact_detail: "ada@example.invalid".into(),
                    brief: "Please help with delivery".into(),
                    consent: true,
                    source: "Direct web form".into(),
                    campaign_id: None,
                },
                "pubform-0123456789abcdef0123456789abcdef",
            )
            .unwrap_err();
        assert!(matches!(error, FormError::Unavailable(_)), "{error:?}");
        assert!(error.retryable());
        assert_eq!(
            error.message(),
            "This submission key belongs to a different form."
        );
        assert_eq!(*calls.lock().unwrap(), 1);
    }

    #[test]
    fn submit_form_changed_is_definitive_without_retry() {
        let calls = Arc::new(Mutex::new(0usize));
        let stub = Stub {
            reply: (
                409,
                r#"{"error":{"code":"FORM_CHANGED","message":"The approved form changed. Reload before submitting."}}"#.to_owned(),
            ),
            calls: calls.clone(),
        };
        let port = HttpFormPort::new(stub);
        let config = Config::new("https://acme.example.test", "acme", "form-1")
            .with_origin("https://acme.example.test");
        let error = port
            .submit(
                &config,
                2,
                &Submission {
                    contact_name: "Ada Lovelace".into(),
                    contact_detail: "ada@example.invalid".into(),
                    brief: "Please help with delivery".into(),
                    consent: true,
                    source: "Direct web form".into(),
                    campaign_id: None,
                },
                "pubform-0123456789abcdef0123456789abcdef",
            )
            .unwrap_err();
        assert!(matches!(error, FormError::Conflict(_)), "{error:?}");
        assert!(!error.retryable());
        assert_eq!(
            error.message(),
            "The approved form changed. Reload before submitting."
        );
        assert_eq!(*calls.lock().unwrap(), 1);
    }

    struct Plan {
        replies: Arc<Mutex<VecDeque<Result<TransportResponse, String>>>>,
        bodies: Arc<Mutex<Vec<String>>>,
        keys: Arc<Mutex<Vec<String>>>,
    }

    impl Transport for Plan {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Err("unused".to_owned())
        }

        fn post(
            &self,
            _url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.bodies.lock().unwrap().push(body.to_owned());
            self.keys.lock().unwrap().push(
                headers
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                    .map(|(_, value)| value.clone())
                    .unwrap_or_default(),
            );
            self.replies
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| Err("no reply planned".to_owned()))
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unused".to_owned())
        }
    }

    fn receipt_reply(body: &str) -> Result<TransportResponse, String> {
        Ok(TransportResponse {
            status: 201,
            body: body.to_owned(),
        })
    }

    type PlanPort = (
        HttpFormPort<Plan>,
        Arc<Mutex<Vec<String>>>,
        Arc<Mutex<Vec<String>>>,
    );

    fn plan_port(replies: Vec<Result<TransportResponse, String>>) -> PlanPort {
        let bodies = Arc::new(Mutex::new(Vec::new()));
        let keys = Arc::new(Mutex::new(Vec::new()));
        let port = HttpFormPort::new(Plan {
            replies: Arc::new(Mutex::new(replies.into_iter().collect())),
            bodies: bodies.clone(),
            keys: keys.clone(),
        });
        (port, bodies, keys)
    }

    fn recovery_submission() -> Submission {
        Submission {
            contact_name: "Ada Lovelace".into(),
            contact_detail: "ada@example.invalid".into(),
            brief: "Please help with delivery".into(),
            consent: true,
            source: "Direct web form".into(),
            campaign_id: None,
        }
    }

    #[test]
    fn lost_response_stays_uncertain_then_exact_replay_recovers_receipt() {
        let (port, bodies, keys) = plan_port(vec![
            Err("lost response".to_owned()),
            receipt_reply(r#"{"data":{"id":"lead-1","status":"pending"}}"#),
        ]);
        let config = Config::new("https://acme.example.test", "acme", "form-1")
            .with_origin("https://acme.example.test");
        let submission = recovery_submission();
        let key = "pubform-0123456789abcdef0123456789abcdef";
        let error = port.submit(&config, 2, &submission, key).unwrap_err();
        assert!(matches!(error, FormError::Unavailable(_)), "{error:?}");
        assert!(error.retryable());
        assert_eq!(error.message(), "Form service is unavailable.");
        assert_eq!(bodies.lock().unwrap().len(), 1);
        let receipt = port.submit(&config, 2, &submission, key).unwrap();
        assert_eq!(receipt.id, "lead-1");
        assert_eq!(receipt.status, "pending");
        let bodies = bodies.lock().unwrap();
        assert_eq!(bodies.len(), 2);
        assert_eq!(bodies[0], bodies[1]);
        assert!(bodies[0].contains("\"formVersion\":2"), "{}", bodies[0]);
        let keys = keys.lock().unwrap();
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0], key);
        assert_eq!(keys[1], key);
    }

    #[test]
    fn malformed_acknowledgement_recovers_by_exact_receipt_replay() {
        let (port, bodies, _keys) = plan_port(vec![
            receipt_reply(r#"{"data":{"id":"lead-1","status":"pending","extra":1}}"#),
            receipt_reply(r#"{"data":{"id":"lead-1","status":"pending"}}"#),
        ]);
        let config = Config::new("https://acme.example.test", "acme", "form-1")
            .with_origin("https://acme.example.test");
        let submission = recovery_submission();
        let key = "pubform-0123456789abcdef0123456789abcdef";
        let error = port.submit(&config, 2, &submission, key).unwrap_err();
        assert!(matches!(error, FormError::Unavailable(_)), "{error:?}");
        assert!(error.retryable());
        assert_eq!(error.message(), "invalid form acknowledgement");
        assert_eq!(bodies.lock().unwrap().len(), 1);
        let receipt = port.submit(&config, 2, &submission, key).unwrap();
        assert_eq!(receipt.id, "lead-1");
        assert_eq!(receipt.status, "pending");
        let bodies = bodies.lock().unwrap();
        assert_eq!(bodies.len(), 2);
        assert_eq!(bodies[0], bodies[1]);
    }

    #[test]
    fn pre_receipt_submit_errors_return_typed_after_lost_acknowledgement() {
        for (status, body, kind, message) in [
            (
                404,
                r#"{"error":{"code":"FORM_NOT_FOUND","message":"Form not found."}}"#,
                "gone",
                "Form not found.",
            ),
            (
                404,
                r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
                "unavailable",
                "Not found.",
            ),
            (
                404,
                r#"{"error":{"code":"FORM_NOT_READY","message":"The approved form presentation is currently unavailable."}}"#,
                "not_ready",
                "The approved form presentation is currently unavailable.",
            ),
            (
                422,
                r#"{"error":{"code":"MARKETING_PRESENTATION_INVALID","message":"Review the saved form presentation."}}"#,
                "presentation_invalid",
                "Review the saved form presentation.",
            ),
        ] {
            let (port, bodies, keys) = plan_port(vec![
                Err("lost response".to_owned()),
                Ok(TransportResponse {
                    status,
                    body: body.to_owned(),
                }),
            ]);
            let config = Config::new("https://acme.example.test", "acme", "form-1")
                .with_origin("https://acme.example.test");
            let submission = recovery_submission();
            let key = "pubform-0123456789abcdef0123456789abcdef";
            let first = port.submit(&config, 2, &submission, key).unwrap_err();
            assert!(matches!(first, FormError::Unavailable(_)), "{first:?}");
            assert!(first.retryable(), "{body}");
            let replay = port.submit(&config, 2, &submission, key).unwrap_err();
            let typed = match kind {
                "gone" => matches!(replay, FormError::Gone(_)),
                "not_ready" => matches!(replay, FormError::NotReady(_)),
                "presentation_invalid" => matches!(replay, FormError::PresentationInvalid(_)),
                _ => matches!(replay, FormError::Unavailable(_)),
            };
            assert!(typed, "{body}: {replay:?}");
            assert_eq!(replay.retryable(), kind == "unavailable", "{body}");
            assert_eq!(replay.message(), message, "{body}");
            let bodies = bodies.lock().unwrap();
            assert_eq!(bodies.len(), 2, "{body}");
            assert_eq!(bodies[0], bodies[1], "{body}");
            let keys = keys.lock().unwrap();
            assert_eq!(keys.len(), 2, "{body}");
            assert_eq!(keys[0], key, "{body}");
            assert_eq!(keys[1], key, "{body}");
        }
    }

    #[test]
    fn submit_rejects_cross_holding_scope_before_transport() {
        let calls = Arc::new(Mutex::new(0usize));
        let stub = Stub {
            reply: (
                201,
                r#"{"data":{"id":"lead-1","status":"pending"}}"#.to_owned(),
            ),
            calls: calls.clone(),
        };
        let port = HttpFormPort::new(stub);
        let key = "pubform-0123456789abcdef0123456789abcdef";
        for config in [
            Config::new("https://acme.example.test", "acme", "form-1")
                .with_origin("https://north.example.test"),
            Config::new("", "acme", "form-1").with_origin("https://northstar.jesadakorn.com"),
        ] {
            let error = port
                .submit(&config, 2, &recovery_submission(), key)
                .unwrap_err();
            assert!(matches!(error, FormError::Invalid(_)), "{error:?}");
            assert_eq!(error.message(), "Form holding link does not match.");
        }
        let load_error = port
            .load(&Config::new("https://acme.jesadakorn.com", "northstar", "form-1"))
            .unwrap_err();
        assert!(
            matches!(load_error, FormError::Invalid(_)),
            "{load_error:?}"
        );
        assert_eq!(load_error.message(), "Form holding link does not match.");
        for origin in [
            "https://acme.jesadakorn.com\r\nx-erpx-context-record: stale-record",
            "http://acme.jesadakorn.com",
        ] {
            let error = port
                .load(
                    &Config::new("https://acme.jesadakorn.com", "northstar", "form-1")
                        .with_origin(origin),
                )
                .unwrap_err();
            assert!(matches!(error, FormError::Invalid(_)), "{origin:?}: {error:?}");
            assert_eq!(
                error.message(),
                "Form holding link does not match.",
                "{origin:?}"
            );
        }
        assert_eq!(*calls.lock().unwrap(), 0);
    }

    #[test]
    fn registered_holding_scope_submits_with_campaign_tracking() {
        let (port, bodies, _keys) = plan_port(vec![receipt_reply(
            r#"{"data":{"id":"lead-1","status":"pending"}}"#,
        )]);
        let config = Config::new("https://acme.jesadakorn.com", "acme", "form-1")
            .with_origin("https://acme.jesadakorn.com");
        let mut submission = recovery_submission();
        submission.campaign_id = Some("camp-1".into());
        let receipt = port
            .submit(
                &config,
                2,
                &submission,
                "pubform-0123456789abcdef0123456789abcdef",
            )
            .unwrap();
        assert_eq!(receipt.id, "lead-1");
        let bodies = bodies.lock().unwrap();
        assert_eq!(bodies.len(), 1);
        assert!(
            bodies[0].contains("\"campaignId\":\"camp-1\""),
            "{}",
            bodies[0]
        );
    }

    #[test]
    fn receipt_rejects_envelope_siblings_of_the_exact_acknowledgement() {
        for body in [
            r#"{"data":{"id":"lead-1","status":"pending"},"extra":1}"#,
            r#"{"data":{"id":"lead-1","status":"pending"},"error":{"code":"X","message":"y"}}"#,
        ] {
            let error = parse_receipt(body).unwrap_err();
            assert!(
                matches!(error, FormError::Unavailable(_)),
                "{body}: {error:?}"
            );
            assert!(error.retryable(), "{body}");
            assert_eq!(error.message(), "invalid form response", "{body}");
        }
    }

    #[test]
    fn non_created_acknowledgement_recovers_by_exact_receipt_replay() {
        let (port, bodies, _keys) = plan_port(vec![
            Ok(TransportResponse {
                status: 200,
                body: r#"{"data":{"id":"lead-1","status":"pending"}}"#.to_owned(),
            }),
            receipt_reply(r#"{"data":{"id":"lead-1","status":"pending"}}"#),
        ]);
        let config = Config::new("https://acme.example.test", "acme", "form-1")
            .with_origin("https://acme.example.test");
        let submission = recovery_submission();
        let key = "pubform-0123456789abcdef0123456789abcdef";
        let error = port.submit(&config, 2, &submission, key).unwrap_err();
        assert!(matches!(error, FormError::Unavailable(_)), "{error:?}");
        assert!(error.retryable());
        assert_eq!(error.message(), "invalid form acknowledgement");
        let receipt = port.submit(&config, 2, &submission, key).unwrap();
        assert_eq!(receipt.id, "lead-1");
        let bodies = bodies.lock().unwrap();
        assert_eq!(bodies.len(), 2);
        assert_eq!(bodies[0], bodies[1]);
    }

    fn presentation_body_full(
        content: serde_json::Value,
        media: serde_json::Value,
        ready: bool,
        blockers: serde_json::Value,
        consent: serde_json::Value,
    ) -> String {
        json!({
            "data": {
                "id": "form-1",
                "name": "Contact",
                "version": 2,
                "preview": {"headline": "Preview hi", "summary": "Preview sum"},
                "presentation": {
                    "ready": ready,
                    "blockers": blockers,
                    "content": content,
                    "media": media,
                },
                "consentRequired": consent,
            }
        })
        .to_string()
    }

    #[test]
    fn consent_gate_is_generic_not_found_without_a_load_retry() {
        for consent in [json!(false), serde_json::Value::Null] {
            let body = presentation_body_full(
                serde_json::Value::Null,
                serde_json::Value::Null,
                true,
                json!([]),
                consent,
            );
            let error = parse_presentation(&body, "form-1").unwrap_err();
            assert!(matches!(error, FormError::NotFound(_)), "{error:?}");
            assert_eq!(error.message(), "Form not found.");
            assert!(!error.retryable());
            assert!(!error.load_retryable());
        }
    }

    #[test]
    fn not_ready_presentation_is_generic_not_found_without_a_load_retry() {
        for (ready, blockers) in [
            (false, json!([])),
            (true, json!(["reviewed_content_unavailable"])),
            (false, json!(["approved_creative_unavailable"])),
        ] {
            let body = presentation_body_full(
                serde_json::Value::Null,
                serde_json::Value::Null,
                ready,
                blockers,
                json!(true),
            );
            let error = parse_presentation(&body, "form-1").unwrap_err();
            assert!(matches!(error, FormError::NotFound(_)), "{error:?}");
            assert_eq!(
                error.message(),
                "The approved form presentation is currently unavailable."
            );
            assert!(!error.retryable());
            assert!(!error.load_retryable());
        }
    }

    #[test]
    fn approved_media_is_independent_of_approved_text() {
        let media = json!({"id": "pub-1", "altText": "Team at work"});
        let loaded = parse_presentation(
            &presentation_body_full(serde_json::Value::Null, media.clone(), true, json!([]), json!(true)),
            "form-1",
        )
        .unwrap();
        assert_eq!(loaded.media.as_ref().map(|item| item.id.as_str()), Some("pub-1"));
        assert_eq!(
            loaded.media.as_ref().map(|item| item.alt_text.as_str()),
            Some("Team at work")
        );
        assert!(!loaded.approved_text);
        assert_eq!(loaded.headline.as_deref(), Some("Preview hi"));

        let loaded = parse_presentation(
            &presentation_body_full(
                json!({"id": "content-1", "version": 3, "headline": "Approved hi"}),
                media,
                true,
                json!([]),
                json!(true),
            ),
            "form-1",
        )
        .unwrap();
        assert!(loaded.media.is_some());
        assert!(loaded.approved_text);
        assert_eq!(loaded.headline.as_deref(), Some("Approved hi"));
    }

    #[test]
    fn malformed_media_is_omitted_while_the_form_still_loads() {
        let cases = [
            json!({"id": "bad id", "altText": "Team at work"}),
            json!({"id": "", "altText": "Team at work"}),
            json!({"id": "pub-1", "altText": ""}),
            json!({"id": "pub-1", "altText": 7}),
            json!({"id": "pub-1"}),
            json!("pub-1"),
            json!(["pub-1"]),
        ];
        for media in cases {
            let loaded = parse_presentation(
                &presentation_body_full(
                    json!({"id": "content-1", "version": 3, "headline": "Approved hi"}),
                    media.clone(),
                    true,
                    json!([]),
                    json!(true),
                ),
                "form-1",
            )
            .unwrap();
            assert_eq!(loaded.media, None, "{media}");
            assert_eq!(loaded.headline.as_deref(), Some("Approved hi"), "{media}");
        }
        let wide_id = format!("p{}", "x".repeat(179));
        let loaded = parse_presentation(
            &presentation_body_full(
                serde_json::Value::Null,
                json!({"id": wide_id, "altText": "é".repeat(500)}),
                true,
                json!([]),
                json!(true),
            ),
            "form-1",
        )
        .unwrap();
        assert!(loaded.media.is_some());
        let loaded = parse_presentation(
            &presentation_body_full(
                serde_json::Value::Null,
                json!({"id": "pub-1", "altText": "é".repeat(501)}),
                true,
                json!([]),
                json!(true),
            ),
            "form-1",
        )
        .unwrap();
        assert_eq!(loaded.media, None);
    }

    #[test]
    fn oversized_approved_text_falls_back_to_the_preview_pair() {
        let loaded = parse_presentation(
            &presentation_body_full(
                json!({"id": "content-1", "version": 3, "headline": "x".repeat(1_048_577)}),
                serde_json::Value::Null,
                true,
                json!([]),
                json!(true),
            ),
            "form-1",
        )
        .unwrap();
        assert_eq!(loaded.headline.as_deref(), Some("Preview hi"));
        assert_eq!(loaded.summary.as_deref(), Some("Preview sum"));
        assert!(!loaded.approved_text);
    }

    #[test]
    fn receipt_requires_the_exact_pending_acknowledgement() {
        let receipt = parse_receipt(r#"{"data":{"id":"lead-1","status":"pending"}}"#).unwrap();
        assert_eq!(receipt.id, "lead-1");
        assert_eq!(receipt.status, "pending");
        for (body, message) in [
            (
                r#"{"data":{"id":"lead-1","status":"processing"}}"#,
                "invalid form acknowledgement",
            ),
            (
                r#"{"data":{"id":"lead-1","status":"pending","extra":1}}"#,
                "invalid form acknowledgement",
            ),
            (
                r#"{"data":{"id":"lead-1"}}"#,
                "invalid form acknowledgement",
            ),
            (
                r#"{"data":{"status":"pending"}}"#,
                "invalid form acknowledgement",
            ),
            (
                r#"{"data":{"id":"bad id","status":"pending"}}"#,
                "invalid form acknowledgement",
            ),
            (
                r#"{"data":{"id":"","status":"pending"}}"#,
                "invalid form acknowledgement",
            ),
            (
                r#"{"data":["lead-1","pending"]}"#,
                "invalid form acknowledgement",
            ),
            (
                r#"{"other":{"id":"lead-1","status":"pending"}}"#,
                "invalid form response",
            ),
            ("not json", "invalid form response"),
        ] {
            let error = parse_receipt(body).unwrap_err();
            assert!(
                matches!(error, FormError::Unavailable(_)),
                "{body}: {error:?}"
            );
            assert!(error.retryable(), "{body}");
            assert_eq!(error.message(), message, "{body}");
        }
    }

    #[test]
    fn receipt_rejects_duplicate_keys_instead_of_collapsing_to_a_false_success() {
        for body in [
            r#"{"data":{"id":"wrong-1","id":"lead-1","status":"pending"}}"#,
            r#"{"data":{"id":"lead-1","status":"processing","status":"pending"}}"#,
            r#"{"data":{"id":"lead-1","status":"pending"},"data":{"id":"lead-1","status":"pending"}}"#,
            r#"{"data":{"id":"lead-1","status":"pending"},"\u0064ata":{"id":"lead-1","status":"pending"}}"#,
            r#"{"data":{"id":"lead-1","status":"pending"}} {"data":{"id":"lead-1","status":"pending"}}"#,
        ] {
            let error = parse_receipt(body).unwrap_err();
            assert!(
                matches!(error, FormError::Unavailable(_)),
                "{body}: {error:?}"
            );
            assert!(error.retryable(), "{body}");
            assert_eq!(error.message(), "invalid form response", "{body}");
        }
    }

    #[test]
    fn presentation_invalid_maps_distinctly_while_generic_422_stays_invalid() {
        let body = r#"{"error":{"code":"MARKETING_PRESENTATION_INVALID","message":"Review the saved form presentation."}}"#;
        let error = map_status(422, body);
        assert!(
            matches!(error, FormError::PresentationInvalid(_)),
            "{error:?}"
        );
        assert_eq!(error.message(), "Review the saved form presentation.");
        assert!(!error.retryable());
        assert!(error.load_retryable());
        let generic = map_status(
            422,
            r#"{"error":{"code":"MARKETING_PUBLIC_SUBMISSION_INVALID","message":"Use one bounded public form submission."}}"#,
        );
        assert!(matches!(generic, FormError::Invalid(_)), "{generic:?}");
        assert!(!generic.load_retryable());
        let wrong_status = map_status(404, body);
        assert!(
            matches!(wrong_status, FormError::NotFound(_)),
            "{wrong_status:?}"
        );
    }

    #[test]
    fn http_loopback_base_reaches_transport_and_remote_http_rejected() {
        assert!(valid_origin("http://127.0.0.1:3100"));
        assert!(valid_origin("http://127.0.0.1:3197"));
        assert!(valid_origin("http://localhost:3100"));
        assert!(valid_origin("http://[::1]:3100"));
        assert!(valid_origin("https://acme.example.test"));
        assert!(!valid_origin("http://acme.example.test"));
        assert!(!valid_origin("http://127.0.0.1.evil.test"));
        assert!(!valid_origin("http://user@127.0.0.1:3100"));
        let calls = Arc::new(Mutex::new(0usize));
        let stub = Stub {
            reply: (
                200,
                presentation_body(json!({"id":"content-1","version":3,"headline":"Approved hi"})),
            ),
            calls: calls.clone(),
        };
        let port = HttpFormPort::new(stub);
        let loopback = Config::new("http://127.0.0.1:3197", "acme", "form-1");
        let loaded = port.load(&loopback).unwrap();
        assert_eq!(loaded.id, "form-1");
        assert_eq!(*calls.lock().unwrap(), 1);
        let remote = Config::new("http://acme.example.test", "acme", "form-1");
        let error = port.load(&remote).unwrap_err();
        assert!(matches!(error, FormError::Invalid(_)), "{error:?}");
        assert_eq!(*calls.lock().unwrap(), 1);
    }

    #[test]
    fn invalid_context_user_replacement_clears_stale_actor() {
        let config = Config::new("https://acme.example.test", "acme", "form-1");
        let user = |port: &HttpFormPort<Stub>| {
            port.headers(&config)
                .into_iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                .map(|(_, value)| value)
                .collect::<Vec<_>>()
        };
        let stub = || Stub {
            reply: (200, String::new()),
            calls: Arc::new(Mutex::new(0)),
        };
        for replacement in ["", "bad\nuser", "éser", " ", "bad user", " user-1", "user-1 "] {
            let port = HttpFormPort::new(stub())
                .with_context_user("stale-user")
                .with_context_user(replacement);
            assert_eq!(user(&port), Vec::<String>::new(), "{replacement:?}");
        }
        let overlong = "x".repeat(257);
        let port = HttpFormPort::new(stub())
            .with_context_user("stale-user")
            .with_context_user(overlong.as_str());
        assert_eq!(user(&port), Vec::<String>::new());
        let port = HttpFormPort::new(stub())
            .with_context_user("stale-user")
            .with_context_user("u-1");
        assert_eq!(user(&port), vec!["u-1".to_owned()]);
    }

    type SentHeaders = Vec<Vec<(String, String)>>;

    struct Capture {
        sent: Arc<Mutex<SentHeaders>>,
        get_body: String,
        post_body: String,
    }

    impl Transport for Capture {
        fn get(
            &self,
            _url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.sent.lock().unwrap().push(headers.to_vec());
            Ok(TransportResponse {
                status: 200,
                body: self.get_body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            self.sent.lock().unwrap().push(headers.to_vec());
            Ok(TransportResponse {
                status: 201,
                body: self.post_body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            self.sent.lock().unwrap().push(headers.to_vec());
            Ok(TransportResponse {
                status: 200,
                body: self.post_body.clone(),
            })
        }
    }

    fn header_values(sent: &[(String, String)], name: &str) -> Vec<String> {
        sent.iter()
            .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
            .collect()
    }

    #[test]
    fn load_and_submit_never_send_stale_record_and_keep_fresh_user_once() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let capture = Capture {
            sent: sent.clone(),
            get_body: presentation_body(
                json!({"id":"content-1","version":3,"headline":"Approved hi"}),
            ),
            post_body: r#"{"data":{"id":"lead-1","status":"pending"}}"#.to_owned(),
        };
        let port = HttpFormPort::new(capture).with_context_user("u-1");
        let config = Config::new("https://acme.example.test", "acme", "form-1")
            .with_origin("https://acme.example.test");
        port.load(&config).unwrap();
        port.submit(
            &config,
            2,
            &Submission {
                contact_name: "Ada Lovelace".into(),
                contact_detail: "ada@example.invalid".into(),
                brief: "Please help with delivery".into(),
                consent: true,
                source: "Direct web form".into(),
                campaign_id: None,
            },
            "pubform-0123456789abcdef0123456789abcdef",
        )
        .unwrap();
        let calls = sent.lock().unwrap();
        assert_eq!(calls.len(), 2);
        for headers in calls.iter() {
            assert_eq!(
                header_values(headers, "x-erpx-context-record"),
                Vec::<String>::new()
            );
            assert_eq!(
                header_values(headers, "x-erpx-context-user"),
                vec!["u-1".to_owned()]
            );
        }
        assert_eq!(
            header_values(&calls[1], "content-type"),
            vec!["application/json".to_owned()]
        );
        assert_eq!(header_values(&calls[1], "idempotency-key").len(), 1);
        assert_eq!(
            header_values(&calls[1], "origin"),
            vec!["https://acme.example.test".to_owned()]
        );
    }

    #[test]
    fn load_ignores_crlf_origin_host_injection_and_uses_base_authority() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let capture = Capture {
            sent: sent.clone(),
            get_body: presentation_body(
                json!({"id":"content-1","version":3,"headline":"Approved hi"}),
            ),
            post_body: String::new(),
        };
        let port = HttpFormPort::new(capture);
        let config = Config::new("https://acme.example.test", "acme", "form-1")
            .with_origin("https://acme.example.test\r\nx-erpx-context-record: stale-record");
        port.load(&config).unwrap();
        let calls = sent.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            header_values(&calls[0], "host"),
            vec!["acme.example.test".to_owned()]
        );
        assert_eq!(
            header_values(&calls[0], "x-erpx-context-record"),
            Vec::<String>::new()
        );
        assert!(calls[0]
            .iter()
            .all(|(_, value)| !value.contains("stale-record")));
    }

    #[test]
    fn load_and_submit_send_exact_registered_host_and_origin() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let capture = Capture {
            sent: sent.clone(),
            get_body: presentation_body(
                json!({"id":"content-1","version":3,"headline":"Approved hi"}),
            ),
            post_body: r#"{"data":{"id":"lead-1","status":"pending"}}"#.to_owned(),
        };
        let port = HttpFormPort::new(capture);
        let config = Config::new("https://acme.jesadakorn.com:443", "acme", "form-1")
            .with_origin("https://ACME.JESADAKORN.COM:443");
        port.load(&config).unwrap();
        port.submit(&config, 2, &recovery_submission(), "pubform-0123456789abcdef0123456789abcdef")
            .unwrap();
        let calls = sent.lock().unwrap();
        assert_eq!(calls.len(), 2);
        for headers in calls.iter() {
            assert_eq!(
                header_values(headers, "host"),
                vec!["acme.jesadakorn.com".to_owned()]
            );
        }
        assert_eq!(
            header_values(&calls[1], "origin"),
            vec!["https://acme.jesadakorn.com".to_owned()]
        );
    }

    #[test]
    fn explicit_8443_registered_host_requires_exact_holding() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let capture = Capture {
            sent: sent.clone(),
            get_body: presentation_body(
                json!({"id":"content-1","version":3,"headline":"Approved hi"}),
            ),
            post_body: String::new(),
        };
        let port = HttpFormPort::new(capture);
        for config in [
            Config::new("https://acme.jesadakorn.com:8443", "acme", "form-1"),
            Config::new("", "acme", "form-1").with_origin("https://acme.jesadakorn.com:8443"),
            Config::new("http://127.0.0.1:3100", "acme", "form-1"),
        ] {
            port.load(&config).unwrap();
        }
        assert_eq!(sent.lock().unwrap().len(), 3);
        for config in [
            Config::new("https://acme.jesadakorn.com:8443", "northstar", "form-1"),
            Config::new("", "northstar", "form-1")
                .with_origin("https://acme.jesadakorn.com:8443"),
            Config::new("https://northstar.jesadakorn.com:8443", "acme", "form-1"),
        ] {
            let error = port.load(&config).unwrap_err();
            assert!(matches!(error, FormError::Invalid(_)), "{error:?}");
        }
        assert_eq!(sent.lock().unwrap().len(), 3);
    }
}

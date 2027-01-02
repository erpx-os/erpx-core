use std::fmt;

use crate::wire::{error_fields, escape, inbox_data};
use crate::{
    ApiMatch, Context, Counts, HEADER_NAMES, InboxPort, Item, Preference, Section, SessionPort,
    WorkContext, negotiate_server_api,
};

pub fn attachment_intent_matches(company: &str, user: &str, key: &str, intent: &str, link: &str) -> bool {
    use sha2::{Digest, Sha256};
    if company.is_empty() || user.is_empty() || !crate::wire::valid_command_key(key) {
        return false;
    }
    let mut hash = Sha256::new();
    hash.update(company.as_bytes());
    hash.update([0]);
    hash.update(user.as_bytes());
    hash.update([0]);
    hash.update(key.as_bytes());
    let suffix = hex::encode(&hash.finalize()[..16]);
    intent == format!("attachment-upload-{suffix}") && link == format!("attachment-link-{suffix}")
}

pub const FIELD_SERVICE_UPLOAD_MAX_BYTES: usize = 10 * 1024 * 1024;

pub const FIELD_SERVICE_UPLOAD_MEDIA: [&str; 6] = [
    "application/pdf",
    "image/jpeg",
    "image/png",
    "image/webp",
    "image/heic",
    "image/heif",
];

pub fn field_service_upload_intent_ok(intent: &str) -> bool {
    intent
        .strip_prefix("attachment-upload-")
        .is_some_and(|suffix| {
            suffix.len() == 32
                && suffix
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        })
}

pub fn field_service_upload_media_ok(media: &str) -> bool {
    FIELD_SERVICE_UPLOAD_MEDIA.contains(&media)
}

pub fn field_service_upload_path(slug: &str, intent: &str) -> Option<String> {
    (crate::slug(slug) && field_service_upload_intent_ok(intent))
        .then(|| format!("/api/v1/holdings/{slug}/field-service/uploads/{intent}/content"))
}

pub fn field_service_upload_url(base: &str, slug: &str, intent: &str) -> Option<String> {
    let base = base.trim_end_matches('/');
    if origin_of(base).as_deref() != Some(base) {
        return None;
    }
    Some(format!(
        "{base}{}",
        field_service_upload_path(slug, intent)?
    ))
}

pub fn field_service_upload_grant_ok(base: &str, slug: &str, intent: &str, grant: &str) -> bool {
    let Some(path) = field_service_upload_path(slug, intent) else {
        return false;
    };
    if grant == path {
        return true;
    }
    let base = base.trim_end_matches('/');
    origin_of(base).as_deref() == Some(base) && grant == format!("{base}{path}")
}

pub fn field_service_upload_origin_ok(slug: &str, origin: &str) -> bool {
    crate::slug(slug)
        && origin_of(origin).as_deref() == Some(origin)
        && origin
            .strip_prefix("https://")
            .and_then(crate::slug_for_host)
            .is_some_and(|known| known == slug)
}

#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn visit_actor_ok(actor: &str) -> bool {
    !actor.is_empty()
        && actor.len() <= 256
        && actor.bytes().all(|byte| (0x20..=0x7e).contains(&byte))
}

pub(crate) fn visit_scoped_headers(
    headers: &[(String, String)],
) -> Option<Vec<(String, String)>> {
    let mut out: Vec<(String, String)> = Vec::new();
    for (name, value) in headers {
        let name = name.to_ascii_lowercase();
        let allowed = HEADER_NAMES.contains(&name.as_str())
            || name == "x-erpx-context-user"
            || name == "x-erpx-requested-company";
        if !allowed {
            continue;
        }
        let token = name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
        if !token
            || value.is_empty()
            || value.len() > 8192
            || !value.bytes().all(|byte| (0x20..=0x7e).contains(&byte))
            || out.iter().any(|(seen, _)| seen == &name)
        {
            return None;
        }
        out.push((name, value.clone()));
    }
    Some(out)
}

pub fn field_service_upload_headers(
    headers: &[(String, String)],
    media: &str,
) -> Option<Vec<(String, String)>> {
    if !field_service_upload_media_ok(media) {
        return None;
    }
    let mut out = visit_scoped_headers(headers)?;
    out.push(("content-type".to_owned(), media.to_owned()));
    Some(out)
}

pub struct TransportResponse {
    pub status: u16,
    pub body: String,
}

pub trait Transport {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String>;
    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String>;
    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String>;
}

#[cfg(target_arch = "wasm32")]
pub struct Browser;

#[cfg(target_arch = "wasm32")]
impl Transport for Browser {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.send("GET", url, headers, None)
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.send("POST", url, headers, Some(body))
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.send("PATCH", url, headers, Some(body))
    }
}

#[cfg(any(target_arch = "wasm32", test))]
pub enum VisitRequest<'a> {
    List {
        job: &'a str,
        purpose: &'a str,
    },
    Create,
    Reserve(&'a str),
    Bind(&'a str),
    Withdraw(&'a str),
    Upload {
        intent: &'a str,
        grant: &'a str,
        media: &'a str,
        bytes: &'a [u8],
    },
}

#[cfg(any(target_arch = "wasm32", test))]
impl VisitRequest<'_> {
    fn path(&self, slug: &str, origin: &str) -> Option<String> {
        if !field_service_upload_origin_ok(slug, origin) || slug == "local" {
            return None;
        }
        let root = format!("/api/v1/holdings/{slug}");
        let service = format!("{root}/field-service");
        let segment = |id: &str| {
            !id.is_empty()
                && id.len() <= 256
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        };
        match self {
            Self::List { job, purpose } if !job.is_empty() && !purpose.is_empty() => Some(format!(
                "{service}/attachment-sets?targetType=field_service_visit&targetId={}&purposeKey={}&componentKind=record",
                escape(job),
                escape(purpose)
            )),
            Self::Create => Some(format!("{service}/attachment-sets")),
            Self::Reserve(set) if segment(set) => {
                Some(format!("{service}/attachment-sets/{set}/files"))
            }
            Self::Bind(set) if segment(set) => Some(format!("{root}/attachment-sets/{set}/bind")),
            Self::Withdraw(link) if segment(link) => {
                Some(format!("{root}/attachment-links/{link}/withdraw"))
            }
            Self::Upload {
                intent,
                grant,
                media,
                bytes,
            } if field_service_upload_grant_ok(origin, slug, intent, grant)
                && field_service_upload_media_ok(media)
                && (1..=FIELD_SERVICE_UPLOAD_MAX_BYTES).contains(&bytes.len()) =>
            {
                field_service_upload_path(slug, intent)
            }
            _ => None,
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn visit_init() -> web_sys::RequestInit {
    let options = web_sys::RequestInit::new();
    options.set_mode(web_sys::RequestMode::SameOrigin);
    options.set_credentials(web_sys::RequestCredentials::SameOrigin);
    options.set_redirect(web_sys::RequestRedirect::Error);
    options.set_cache(web_sys::RequestCache::NoStore);
    options.set_referrer("");
    options
}

#[cfg(target_arch = "wasm32")]
impl Browser {
    pub fn field_service_origin_matches(slug: &str, base: &str) -> bool {
        web_sys::window().is_some_and(|window| {
            let origin = window.origin();
            (base.is_empty() || base == origin)
                && slug != "local"
                && field_service_upload_origin_ok(slug, &origin)
        })
    }

    pub async fn visit_request(
        &self,
        slug: &str,
        base: &str,
        context: &Context,
        actor: &str,
        request: VisitRequest<'_>,
        command: Option<(&str, &str)>,
    ) -> Result<TransportResponse, String> {
        use web_sys::wasm_bindgen::JsCast;
        let invalid = || "Invalid visit file request.".to_owned();
        if !Self::field_service_origin_matches(slug, base) || !visit_actor_ok(actor) {
            return Err(invalid());
        }
        let window = web_sys::window().ok_or_else(invalid)?;
        let origin = window.origin();
        let path = request.path(slug, &origin).ok_or_else(invalid)?;
        let url = format!("{origin}{path}");
        let mut raw = context.headers();
        raw.push(("x-erpx-context-user".into(), actor.to_owned()));
        let options = visit_init();
        let fields = match (request, command) {
            (VisitRequest::List { .. }, None) => {
                options.set_method("GET");
                visit_scoped_headers(&raw).ok_or_else(invalid)?
            }
            (VisitRequest::Upload { media, bytes, .. }, None) => {
                let fields = field_service_upload_headers(&raw, media).ok_or_else(invalid)?;
                options.set_method("PUT");
                let array = web_sys::js_sys::Uint8Array::new_with_length(bytes.len() as u32);
                array.copy_from(bytes);
                options.set_body_opt_u8_array(Some(&array));
                fields
            }
            (
                VisitRequest::Create
                | VisitRequest::Reserve(_)
                | VisitRequest::Bind(_)
                | VisitRequest::Withdraw(_),
                Some((key, body)),
            ) if crate::wire::valid_command_key(key)
                && !body.is_empty()
                && body.len() <= 65536 =>
            {
                let mut fields = visit_scoped_headers(&raw).ok_or_else(invalid)?;
                fields.push(("content-type".into(), "application/json".into()));
                fields.push(("idempotency-key".into(), key.to_owned()));
                options.set_method("POST");
                options.set_body_opt_str(Some(body));
                fields
            }
            _ => return Err(invalid()),
        };
        let headers = web_sys::Headers::new().map_err(|_| invalid())?;
        for (name, value) in fields {
            headers.set(&name, &value).map_err(|_| invalid())?;
        }
        options.set_headers_headers(&headers);
        let reply = window
            .fetch_with_str_and_init(&url, &options)
            .await
            .map_err(|_| invalid())?
            .dyn_into::<web_sys::Response>()
            .map_err(|_| invalid())?;
        if reply.redirected() || reply.url() != url || window.origin() != origin {
            return Err(invalid());
        }
        Ok(TransportResponse {
            status: reply.status(),
            body: reply
                .text()
                .map_err(|_| invalid())?
                .await
                .map_err(|_| invalid())?
                .as_string()
                .ok_or_else(invalid)?,
        })
    }

    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&str>,
    ) -> Result<TransportResponse, String> {
        let xhr = web_sys::XmlHttpRequest::new().map_err(text)?;
        xhr.open_with_async(method, url, false).map_err(text)?;
        xhr.set_with_credentials(true);
        for (name, value) in headers {
            if !name.eq_ignore_ascii_case("cookie") {
                xhr.set_request_header(name, value).map_err(text)?;
            }
        }
        match body {
            Some(body) => xhr.send_with_opt_str(Some(body)),
            None => xhr.send(),
        }
        .map_err(text)?;
        Ok(TransportResponse {
            status: xhr.status().map_err(text)?,
            body: xhr.response_text().map_err(text)?.unwrap_or_default(),
        })
    }
}

#[cfg(target_arch = "wasm32")]
fn text(error: web_sys::wasm_bindgen::JsValue) -> String {
    error
        .as_string()
        .unwrap_or_else(|| "browser request failed: network unavailable".to_owned())
}

#[derive(Clone, Debug, PartialEq)]
pub enum HttpError {
    Transport(String),
    Status {
        status: u16,
        code: String,
        message: String,
    },
    SessionExpired {
        status: u16,
        code: String,
        message: String,
    },
    Malformed(String),
    Invalid(String),
    Blocked(String),
}

impl HttpError {
    pub fn is_session_expired(&self) -> bool {
        matches!(self, HttpError::SessionExpired { .. })
    }

    pub fn is_company_required(&self) -> bool {
        matches!(
            self,
            HttpError::Status { status: 409, code, .. }
                if matches!(code.as_str(), "COMPANY_REQUIRED" | "COMPANY_CONTEXT_REQUIRED")
        )
    }

    pub fn is_context_conflict(&self) -> bool {
        self.is_company_required()
            || matches!(
                self,
                HttpError::Status { status: 409, code, .. } if code == "WORK_CONTEXT_CHANGED"
            )
    }
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HttpError::Transport(message) => write!(f, "transport: {message}"),
            HttpError::Status {
                status,
                code,
                message,
            }
            | HttpError::SessionExpired {
                status,
                code,
                message,
            } => write!(f, "http {status} {code}: {message}"),
            HttpError::Malformed(message) => write!(f, "malformed response: {message}"),
            HttpError::Invalid(message) => write!(f, "invalid request: {message}"),
            HttpError::Blocked(message) => write!(f, "writes blocked: {message}"),
        }
    }
}

impl std::error::Error for HttpError {}

pub const CLIENT_MIN_API_VERSION: i64 = 1;
pub const CLIENT_MAX_API_VERSION: i64 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientProbe {
    pub compatible: bool,
    pub writes_allowed: bool,
    pub reason: String,
}

impl ClientProbe {
    fn blocked(reason: String) -> Self {
        Self {
            compatible: false,
            writes_allowed: false,
            reason,
        }
    }

    fn unverified(detail: &str) -> Self {
        Self::blocked(format!("version unverified: {detail}"))
    }

    pub fn allows_writes(&self) -> bool {
        self.compatible && self.writes_allowed
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProbeOutcome {
    Allowed,
    Denied,
    Unavailable,
}

#[derive(Clone)]
struct Pending {
    wire_id: String,
    key: String,
    stamp: Option<(String, String)>,
}

const REQUESTED_COMPANY_HEADER: &str = "x-erpx-requested-company";

fn valid_company_selector(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && !value.starts_with(' ')
        && !value.ends_with(' ')
        && value.bytes().all(|byte| (0x20..=0x7e).contains(&byte))
}

fn parse_port(digits: &str) -> Option<u16> {
    if digits.is_empty() || digits.len() > 5 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn origin_of(value: &str) -> Option<String> {
    if value.is_empty()
        || value
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace() || ch == '\\')
    {
        return None;
    }
    let (scheme, rest) = value.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    if rest.contains('@') || rest.contains('?') || rest.contains('#') {
        return None;
    }
    let lower = rest.split('/').next()?.to_ascii_lowercase();
    let (host, port) = if let Some(stripped) = lower.strip_prefix('[') {
        let end = stripped.find(']')?;
        let tail = &stripped[end + 1..];
        let port = if tail.is_empty() {
            None
        } else {
            Some(parse_port(tail.strip_prefix(':')?)?)
        };
        (format!("[{}]", &stripped[..end]), port)
    } else {
        match lower.rsplit_once(':') {
            Some((host, digits)) => (host.to_owned(), Some(parse_port(digits)?)),
            None => (lower.clone(), None),
        }
    };
    if host.is_empty() {
        return None;
    }
    let default_port = if scheme == "http" { 80 } else { 443 };
    Some(match port {
        Some(port) if port != default_port => format!("{scheme}://{host}:{port}"),
        _ => format!("{scheme}://{host}"),
    })
}

fn loopback_origin(origin: &str) -> bool {
    let authority = origin.split("://").nth(1).unwrap_or_default();
    let host = if let Some(rest) = authority.strip_prefix('[') {
        rest.split(']').next().unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or_default()
    };
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

fn with_requested_company(headers: &mut Vec<(String, String)>, selector: Option<String>) {
    let Some(selector) = selector.filter(|value| valid_company_selector(value)) else {
        return;
    };
    if headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case(REQUESTED_COMPANY_HEADER))
    {
        return;
    }
    headers.push((REQUESTED_COMPANY_HEADER.to_owned(), selector));
}

pub struct HttpInbox<T: Transport> {
    base: String,
    slug: String,
    origin: Option<String>,
    origin_blocked: bool,
    headers: Vec<(String, String)>,
    requested_company: Option<String>,
    context: Option<Context>,
    work_context: Option<WorkContext>,
    work_error: Option<String>,
    preference: Option<Preference>,
    transport: T,
    items: Vec<Item>,
    wire_ids: Vec<String>,
    wire_raws: Vec<serde_json::Value>,
    next_cursor: Option<String>,
    has_more: bool,
    loaded_once: bool,
    pending: Vec<Pending>,
    last_checked: Option<i64>,
    expired: bool,
    conflict: bool,
    items_stamp: Option<(String, String)>,
    probe: Option<ClientProbe>,
    probe_outcome: Option<ProbeOutcome>,
}

impl<T: Transport> HttpInbox<T> {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Self {
        Self {
            base: base_url.into().trim_end_matches('/').to_owned(),
            slug: holding_slug.into(),
            origin: None,
            origin_blocked: false,
            headers,
            requested_company: None,
            context: None,
            work_context: None,
            work_error: None,
            preference: None,
            transport,
            items: Vec::new(),
            wire_ids: Vec::new(),
            wire_raws: Vec::new(),
            next_cursor: None,
            has_more: false,
            loaded_once: false,
            pending: Vec::new(),
            last_checked: None,
            expired: false,
            conflict: false,
            items_stamp: None,
            probe: None,
            probe_outcome: None,
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    pub fn with_requested_company(mut self, selector: Option<String>) -> Self {
        self.requested_company = selector.filter(|value| valid_company_selector(value));
        self
    }

    pub fn with_origin(mut self, origin: impl Into<String>) -> Self {
        let origin = origin.into();
        let parsed = origin_of(&origin);
        self.origin_blocked = !origin.is_empty() && parsed.is_none();
        self.origin = parsed;
        self
    }

    pub fn set_context(&mut self, context: Option<Context>) {
        let next = context
            .as_ref()
            .map(|held| (held.company().to_owned(), held.assignment().to_owned()));
        if next != self.held_stamp() {
            self.clear_loaded();
            self.preference = None;
            self.work_context = None;
            self.work_error = None;
        }
        self.context = context;
    }

    pub fn context(&self) -> Option<&Context> {
        self.context.as_ref()
    }

    pub fn work_context(&self) -> Option<&WorkContext> {
        self.work_context.as_ref()
    }

    pub fn work_error(&self) -> Option<&str> {
        self.work_error.as_deref()
    }

    fn fail(&mut self, error: HttpError) -> HttpError {
        self.note(&error);
        if error.is_context_conflict() {
            self.poison();
        }
        self.work_error = Some(error.to_string());
        error
    }

    fn fail_keep(&mut self, error: HttpError) -> HttpError {
        self.note(&error);
        self.work_error = Some(error.to_string());
        error
    }

    fn role_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/field-service/work-roles{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn hold_work_context(&mut self, body: &str) -> Result<WorkContext, HttpError> {
        let (work, context) = match parse_work_context(body) {
            Ok(parsed) => parsed,
            Err(error) => return Err(self.fail(error)),
        };
        let work = work.with_trusted_last_checked(self.last_checked);
        let stamp = context
            .as_ref()
            .map(|held| (held.company().to_owned(), held.assignment().to_owned()));
        let before = self.held_stamp();
        let switched = match (
            self.work_context
                .as_ref()
                .and_then(WorkContext::user_id)
                .map(str::to_owned),
            work.user_id().map(str::to_owned),
        ) {
            (Some(held), Some(fetched)) => held != fetched,
            _ => false,
        };
        let replay = switched && stamp.is_some() && stamp == before;
        let moved = replay
            || (self.loaded_once
                && ((work.valid() && stamp != self.items_stamp) || !work.valid()));
        if replay {
            self.pending.clear();
        }
        self.work_error = None;
        self.work_context = Some(work.clone());
        if work.valid() {
            match context {
                Some(context) => self.context = Some(context),
                None => self.context = None,
            }
        } else {
            self.context = None;
        }
        if work.valid() {
            self.expired = false;
        }
        if moved || before != self.held_stamp() {
            self.preference = None;
        }
        if moved {
            self.clear_loaded();
        }
        self.conflict = false;
        Ok(work)
    }

    pub fn fetch_work_context(&mut self) -> Result<WorkContext, HttpError> {
        if self.slug.is_empty() {
            return Err(HttpError::Invalid("holding slug is required".into()));
        }
        let response = match self
            .transport
            .get(&self.role_url("/context"), &self.context_send_headers())
        {
            Ok(response) => response,
            Err(message) => return Err(self.fail_keep(HttpError::Transport(message))),
        };
        match ensure_ok(&response) {
            Ok(()) => self.hold_work_context(&response.body),
            Err(HttpError::Status { status: 404, .. }) => {
                let fallback = match self
                    .transport
                    .get(&self.role_url("/current"), &self.context_send_headers())
                {
                    Ok(response) => response,
                    Err(message) => return Err(self.fail_keep(HttpError::Transport(message))),
                };
                match ensure_ok(&fallback) {
                    Ok(()) => self.hold_work_context(&fallback.body),
                    Err(error) => Err(self.fail(error)),
                }
            }
            Err(error) => Err(self.fail(error)),
        }
    }

    pub fn bootstrap(&mut self) -> Result<Option<WorkContext>, HttpError> {
        if self.work_context.as_ref().is_some_and(|work| {
            work.valid() && !self.expired && !self.lease_expired()
        }) {
            return Ok(self.work_context.clone());
        }
        if !self.run_probe().allows_writes() {
            return Ok(None);
        }
        Ok(Some(self.fetch_work_context()?))
    }

    fn preference_url(&self) -> String {
        format!(
            "{}/api/v1/holdings/{}/workspace-preference",
            self.base,
            escape(&self.slug)
        )
    }

    pub fn preference(&self) -> Option<&Preference> {
        self.preference.as_ref()
    }

    pub fn fetch_preference(&mut self) -> Result<Option<Preference>, HttpError> {
        if self.conflict {
            return Err(Self::blocked());
        }
        if self.expired {
            return Err(HttpError::Blocked(
                "session expired: reload before reading or writing".into(),
            ));
        }
        match self.fetch_preference_once() {
            Err(error) if error.is_context_conflict() => {
                self.recover(&error)?;
                self.fetch_preference_once()
            }
            result => result,
        }
    }

    fn fetch_preference_once(&mut self) -> Result<Option<Preference>, HttpError> {
        if self.slug.is_empty() {
            return Err(HttpError::Invalid("holding slug is required".into()));
        }
        let response = self
            .transport
            .get(&self.preference_url(), &self.send_headers(&[]))
            .map_err(HttpError::Transport)?;
        match ensure_ok(&response) {
            Ok(()) => {
                let parsed = parse_preference(&response.body)?;
                self.preference = Some(parsed.clone());
                Ok(Some(parsed))
            }
            Err(HttpError::Status { status: 404, .. }) => {
                self.preference = None;
                Ok(None)
            }
            Err(error) => {
                self.note(&error);
                if error.is_context_conflict() {
                    self.poison();
                }
                Err(error)
            }
        }
    }

    pub fn save_preference(
        &mut self,
        section_id: Option<&str>,
        expected_revision: u64,
    ) -> Result<Preference, HttpError> {
        self.preference_write_gate()?;
        let probe = self.run_probe();
        if !probe.allows_writes() {
            return Err(HttpError::Blocked(probe.reason));
        }
        if self.slug.is_empty() {
            return Err(HttpError::Invalid("holding slug is required".into()));
        }
        let section = section_id.map(quoted).unwrap_or_else(|| "null".to_owned());
        let body = format!("{{\"sectionId\":{section},\"expectedRevision\":{expected_revision}}}");
        let mut extra = vec![("content-type".to_owned(), "application/json".to_owned())];
        extra.extend(self.origin_header());
        let response = self
            .transport
            .post(&self.preference_url(), &self.send_headers(&extra), &body)
            .map_err(HttpError::Transport)?;
        match ensure_ok(&response) {
            Ok(()) => {
                let parsed = parse_preference(&response.body)?;
                self.preference = Some(parsed.clone());
                self.expired = false;
                Ok(parsed)
            }
            Err(error @ HttpError::Status { status: 409, .. }) => {
                if error.is_context_conflict() {
                    self.poison();
                } else {
                    let _ = self.fetch_preference();
                }
                Err(error)
            }
            Err(error) => {
                self.note(&error);
                if error.is_context_conflict() {
                    self.poison();
                }
                Err(error)
            }
        }
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    pub fn next_cursor(&self) -> Option<&str> {
        self.next_cursor.as_deref()
    }

    pub fn has_more(&self) -> bool {
        self.has_more
    }

    pub fn wire_id(&self, id: u64) -> Option<&str> {
        self.items
            .iter()
            .position(|item| item.id == id)
            .map(|index| self.wire_ids[index].as_str())
    }

    pub fn last_checked(&self) -> Option<i64> {
        self.last_checked
    }

    pub fn session_expired(&self) -> bool {
        self.expired || self.lease_expired()
    }

    pub fn context_conflict(&self) -> bool {
        self.conflict
    }

    pub fn probe(&self) -> Option<&ClientProbe> {
        match self.probe_outcome {
            Some(ProbeOutcome::Unavailable) => None,
            _ => self.probe.as_ref(),
        }
    }

    pub fn writes_allowed(&self) -> bool {
        !self.lease_expired()
            && self.probe.as_ref().is_some_and(ClientProbe::allows_writes)
    }

    fn origin_gate(&self) -> Result<(), HttpError> {
        if self.origin_blocked {
            return Err(HttpError::Blocked("invalid configured origin".into()));
        }
        if let Some(configured) = &self.origin {
            if let Some(base_origin) = origin_of(&self.base) {
                if configured != &base_origin && !loopback_origin(&base_origin) {
                    return Err(HttpError::Blocked(
                        "configured origin does not match server origin".into(),
                    ));
                }
            }
        }
        Ok(())
    }

    fn lease_expired(&self) -> bool {
        crate::lease_expired_at(
            self.work_context
                .as_ref()
                .and_then(WorkContext::expires_at),
            crate::now_ms(),
            self.last_checked,
        )
    }

    fn preference_write_gate(&self) -> Result<(), HttpError> {
        self.origin_gate()?;
        if self.conflict {
            return Err(Self::blocked());
        }
        if self.expired {
            return Err(HttpError::Blocked(
                "session expired: reload before writing".into(),
            ));
        }
        if let Some(work) = &self.work_context {
            if !work.valid() {
                return Err(HttpError::Blocked(
                    "work context is not valid: reload before writing".into(),
                ));
            }
            if self.lease_expired() {
                return Err(HttpError::Blocked(
                    "work context expired: reload before writing".into(),
                ));
            }
        }
        Ok(())
    }

    fn write_auth_gate(&self) -> Result<(), HttpError> {
        self.preference_write_gate()?;
        if self.held_stamp().is_none() {
            return Err(HttpError::Blocked(
                "work context stamp is missing: reload before writing".into(),
            ));
        }
        Ok(())
    }

    fn gate(&self) -> Result<(), HttpError> {
        self.write_auth_gate()?;
        match (&self.probe, self.probe_outcome) {
            (Some(probe), _) if probe.allows_writes() => Ok(()),
            (Some(_), Some(ProbeOutcome::Unavailable)) => Ok(()),
            (Some(probe), _) => Err(HttpError::Blocked(probe.reason.clone())),
            (None, _) => Err(HttpError::Blocked(
                "version unverified: no probe has completed".into(),
            )),
        }
    }

    fn store_probe(&mut self, probe: ClientProbe, outcome: ProbeOutcome) {
        self.probe_outcome = Some(outcome);
        self.probe = Some(probe);
    }

    fn run_probe(&mut self) -> ClientProbe {
        let url = format!("{}/api/health", self.base);
        let (probe, outcome) = match self.transport.get(&url, &self.send_headers(&[])) {
            Ok(response) => {
                if expired_response(&response) {
                    self.expired = true;
                }
                evaluate_probe_typed(&response)
            }
            Err(message) => (
                ClientProbe::blocked(format!("server unavailable: {message}")),
                ProbeOutcome::Unavailable,
            ),
        };
        self.store_probe(probe.clone(), outcome);
        probe
    }

    fn probe_fresh(&mut self) -> (ClientProbe, ProbeOutcome) {
        let url = format!("{}/api/health", self.base);
        match self.transport.get(&url, &self.send_headers(&[])) {
            Ok(response) if expired_response(&response) => {
                self.expired = true;
                (
                    ClientProbe::blocked("session expired: reload before writing".to_owned()),
                    ProbeOutcome::Denied,
                )
            }
            Ok(response) if response.status == 200 || response.status == 503 => {
                evaluate_probe_typed(&response)
            }
            Ok(response) if response.status == 401 || response.status == 403 => (
                ClientProbe::blocked(format!("server unavailable: http {}", response.status)),
                ProbeOutcome::Denied,
            ),
            Ok(response) => (
                ClientProbe::blocked(format!("server unavailable: http {}", response.status)),
                ProbeOutcome::Unavailable,
            ),
            Err(message) => (
                ClientProbe::blocked(format!("server unavailable: {message}")),
                ProbeOutcome::Unavailable,
            ),
        }
    }

    fn fresh_gate(&mut self) -> Result<(), HttpError> {
        self.gate()?;
        let (probe, outcome) = self.probe_fresh();
        if outcome == ProbeOutcome::Unavailable {
            return Err(HttpError::Blocked(probe.reason));
        }
        let allowed = probe.allows_writes();
        let reason = probe.reason.clone();
        self.store_probe(probe, outcome);
        if allowed {
            Ok(())
        } else {
            Err(HttpError::Blocked(reason))
        }
    }

    pub fn pending_completions(&self) -> Vec<u64> {
        self.pending
            .iter()
            .filter_map(|entry| self.local_id(&entry.wire_id))
            .collect()
    }

    pub fn is_pending(&self, id: u64) -> bool {
        self.pending_completions().contains(&id)
    }

    pub fn pending_wire_ids(&self) -> Vec<String> {
        self.pending
            .iter()
            .map(|entry| entry.wire_id.clone())
            .collect()
    }

    pub fn discard_stale_pending(&mut self) -> Vec<String> {
        let held = self.held_stamp();
        let mut discarded = Vec::new();
        let mut kept = Vec::new();
        for entry in self.pending.drain(..) {
            if entry.stamp == held {
                kept.push(entry);
            } else {
                discarded.push(entry.wire_id);
            }
        }
        self.pending = kept;
        discarded
    }

    fn local_id(&self, wire_id: &str) -> Option<u64> {
        self.wire_ids
            .iter()
            .position(|candidate| candidate == wire_id)
            .map(|index| self.items[index].id)
    }

    fn enqueue(&mut self, wire_id: &str) {
        if self.pending.iter().any(|entry| entry.wire_id == wire_id) {
            return;
        }
        self.pending.push(Pending {
            wire_id: wire_id.to_owned(),
            key: format!("erpx-client-{wire_id}"),
            stamp: self.held_stamp(),
        });
    }

    fn note(&mut self, error: &HttpError) {
        if error.is_session_expired() {
            self.expired = true;
        }
    }

    fn held_stamp(&self) -> Option<(String, String)> {
        self.context.as_ref().map(|context| {
            (
                context.company().to_owned(),
                context.assignment().to_owned(),
            )
        })
    }

    fn clear_loaded(&mut self) {
        self.items = Vec::new();
        self.wire_ids = Vec::new();
        self.wire_raws = Vec::new();
        self.next_cursor = None;
        self.has_more = false;
        self.loaded_once = false;
        self.items_stamp = None;
    }

    fn poison(&mut self) {
        self.context = None;
        self.work_context = None;
        self.preference = None;
        self.clear_loaded();
        self.conflict = true;
    }

    fn blocked() -> HttpError {
        HttpError::Blocked(
            "work context changed (WORK_CONTEXT_CHANGED): reload before reading or writing".into(),
        )
    }

    fn recover(&mut self, stale: &HttpError) -> Result<WorkContext, HttpError> {
        if stale.is_company_required() {
            self.poison();
            self.work_error = Some(stale.to_string());
            return Err(stale.clone());
        }
        self.poison();
        match self.bootstrap() {
            Ok(Some(work)) if work.valid() => Ok(work),
            Ok(_) => {
                self.poison();
                self.work_error = Some(stale.to_string());
                Err(stale.clone())
            }
            Err(_) => {
                self.conflict = true;
                self.work_error = Some(stale.to_string());
                Err(stale.clone())
            }
        }
    }

    fn fetch_fresh(&mut self, cursor: Option<&str>) -> Result<WirePage, HttpError> {
        match self.fetch(cursor) {
            Ok(page) => Ok(page),
            Err(error) if error.is_context_conflict() => {
                self.recover(&error)?;
                match self.fetch(None) {
                    Ok(page) => Ok(page),
                    Err(retry_error) => {
                        self.note(&retry_error);
                        if retry_error.is_context_conflict() {
                            self.poison();
                        }
                        Err(retry_error)
                    }
                }
            }
            Err(error) => {
                self.note(&error);
                Err(error)
            }
        }
    }

    fn post_state(&mut self, wire_id: &str, key: &str) -> Result<(), HttpError> {
        self.gate()?;
        let mut extra = vec![
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        extra.extend(self.origin_header());
        let url = self.url(&format!("/notifications/{}/state", escape(wire_id)));
        let response = self
            .transport
            .post(&url, &self.send_headers(&extra), "{\"read\":true}")
            .map_err(HttpError::Transport)?;
        if let Err(error) = ensure_ok(&response) {
            self.note(&error);
            return Err(error);
        }
        let root = parse_json(&response.body)?;
        let receipt = root
            .get("data")
            .ok_or_else(|| HttpError::Malformed("missing data envelope".into()))?;
        match receipt.get("id").and_then(Json::as_str) {
            Some(receipt_id) if receipt_id == wire_id => {}
            Some(receipt_id) => {
                return Err(HttpError::Malformed(format!(
                    "state receipt id {receipt_id} does not match {wire_id}"
                )));
            }
            None => {
                return Err(HttpError::Malformed("invalid state receipt id".into()));
            }
        }
        if !matches!(
            receipt.get("readAt"),
            Some(Json::Num(value)) if value.is_finite() && value.fract() == 0.0
        ) {
            return Err(HttpError::Malformed("invalid readAt in state receipt".into()));
        }
        let archived_ok = match receipt.get("archivedAt") {
            Some(Json::Null) => true,
            Some(Json::Num(value)) => value.is_finite() && value.fract() == 0.0,
            _ => false,
        };
        if !archived_ok {
            return Err(HttpError::Malformed("invalid archivedAt in state receipt".into()));
        }
        self.expired = false;
        Ok(())
    }

    fn mark_done(&mut self, wire_id: &str) {
        if let Some(index) = self
            .wire_ids
            .iter()
            .position(|candidate| candidate == wire_id)
        {
            self.items[index].done = true;
        }
    }

    pub fn flush_pending(&mut self) -> Result<(), HttpError> {
        if self.pending.is_empty() {
            return Ok(());
        }
        if self.pending[0].stamp != self.held_stamp() {
            return Err(HttpError::Blocked(
                "pending write belongs to a changed work context".into(),
            ));
        }
        self.fresh_gate()?;
        self.flush_loop()
    }

    fn flush_loop(&mut self) -> Result<(), HttpError> {
        while let Some(entry) = self.pending.first().cloned() {
            if entry.stamp != self.held_stamp() {
                return Err(HttpError::Blocked(
                    "pending write belongs to a changed work context".into(),
                ));
            }
            if let Err(error) = self.post_state(&entry.wire_id, &entry.key) {
                if error.is_context_conflict() {
                    self.poison();
                }
                return Err(error);
            }
            self.pending.remove(0);
            self.mark_done(&entry.wire_id);
        }
        Ok(())
    }

    pub fn retry_pending(&mut self, id: u64) -> Result<(), HttpError> {
        let index = self
            .items
            .iter()
            .position(|item| item.id == id)
            .ok_or_else(|| HttpError::Invalid(format!("inbox item {id} was not found")))?;
        let wire_id = self.wire_ids[index].clone();
        let Some(position) = self
            .pending
            .iter()
            .position(|entry| entry.wire_id == wire_id)
        else {
            return Err(HttpError::Invalid(format!(
                "inbox item {id} is not pending"
            )));
        };
        let key = self.pending[position].key.clone();
        if self.pending[position].stamp != self.held_stamp() {
            return Err(HttpError::Blocked(
                "pending write belongs to a changed work context".into(),
            ));
        }
        self.fresh_gate()?;
        if let Err(error) = self.post_state(&wire_id, &key) {
            if error.is_context_conflict() {
                self.poison();
            }
            return Err(error);
        }
        self.pending.remove(position);
        self.items[index].done = true;
        Ok(())
    }

    pub fn counts(&self) -> Counts {
        let done = self.items.iter().filter(|item| item.done).count();
        Counts {
            loaded: self.items.len(),
            open: self.items.len() - done,
            done,
            total_known: if self.loaded_once && !self.has_more {
                Some(self.items.len())
            } else {
                None
            },
        }
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/inbox{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn send_origin(&self) -> Option<String> {
        if self.origin_blocked {
            return None;
        }
        self.origin.clone().or_else(|| origin_of(&self.base))
    }

    fn origin_header(&self) -> Vec<(String, String)> {
        self.send_origin()
            .map(|origin| vec![("origin".to_owned(), origin)])
            .unwrap_or_default()
    }

    fn send_headers(&self, extra: &[(String, String)]) -> Vec<(String, String)> {
        self.merged(extra, true)
    }

    fn context_send_headers(&self) -> Vec<(String, String)> {
        self.merged(&[], false)
    }

    fn merged(&self, extra: &[(String, String)], stamp: bool) -> Vec<(String, String)> {
        let mut headers = self.headers.clone();
        headers.retain(|(name, _)| {
            !HEADER_NAMES
                .iter()
                .any(|seen| seen.eq_ignore_ascii_case(name))
                && !name.eq_ignore_ascii_case(REQUESTED_COMPANY_HEADER)
                && !name.eq_ignore_ascii_case("origin")
        });
        if let Some(context) = &self.context {
            if stamp {
                headers.extend(context.headers());
            }
        } else {
            with_requested_company(&mut headers, self.requested_company.clone());
        }
        headers.extend(extra.iter().cloned());
        headers
    }

    fn fetch(&self, cursor: Option<&str>) -> Result<WirePage, HttpError> {
        if self.slug.is_empty() {
            return Err(HttpError::Invalid("holding slug is required".into()));
        }
        let suffix = match cursor {
            Some(cursor) => format!(
                "/notifications?limit=100&view=all&cursor={}",
                escape(cursor)
            ),
            None => "/notifications?limit=100&view=all".to_owned(),
        };
        let url = self.url(&suffix);
        let response = self
            .transport
            .get(&url, &self.send_headers(&[]))
            .map_err(HttpError::Transport)?;
        ensure_ok(&response)?;
        let (company, branch) = match &self.context {
            Some(context) => (Some(context.company()), context.branch()),
            None => (None, None),
        };
        parse_page(&response.body, company, branch)
    }

    fn append(&mut self, page: WirePage) -> Result<usize, HttpError> {
        for wire in &page.items {
            let contradictory = self
                .wire_ids
                .iter()
                .position(|id| id == &wire.id)
                .is_some_and(|index| self.wire_raws[index] != wire.raw);
            if contradictory {
                return Err(HttpError::Malformed(
                    "inbox contradictory duplicate item id".into(),
                ));
            }
        }
        let mut added = 0;
        for wire in page.items {
            if self.wire_ids.iter().any(|id| id == &wire.id) {
                continue;
            }
            self.items.push(Item {
                id: self.items.len() as u64 + 1,
                title: wire.message.clone(),
                context: format!("{} · {}", wire.category, wire.source_type),
                done: wire.read_at.is_some() || wire.archived_at.is_some(),
                href: wire.href.clone(),
                source_id: wire.source_id.clone(),
                created_at: wire.created_at,
            });
            self.wire_ids.push(wire.id.clone());
            self.wire_raws.push(wire.raw);
            added += 1;
        }
        self.next_cursor = page.next_cursor;
        self.has_more = page.has_more;
        self.loaded_once = true;
        self.items_stamp = self.held_stamp();
        Ok(added)
    }

    pub fn refresh(&mut self) -> Result<(), HttpError> {
        if self.conflict {
            return Err(Self::blocked());
        }
        if self.expired {
            return Err(HttpError::Blocked(
                "session expired: reload before reading or writing".into(),
            ));
        }
        let probe = self.run_probe();
        if !probe.allows_writes() {
            return Err(HttpError::Blocked(probe.reason));
        }
        if let Err(error) = self.flush_loop() {
            if error.is_context_conflict() {
                self.poison();
            }
            return Err(error);
        }
        let page = self.fetch_fresh(None)?;
        self.expired = false;
        self.items = Vec::new();
        self.wire_ids = Vec::new();
        self.wire_raws = Vec::new();
        self.append(page)?;
        self.last_checked = crate::trusted_max(self.last_checked, crate::now_ms());
        Ok(())
    }

    pub fn load_more(&mut self) -> Result<usize, HttpError> {
        if self.conflict {
            return Err(Self::blocked());
        }
        let needs_flush = !self.pending.is_empty();
        let needs_fetch = self.loaded_once && self.has_more;
        if !needs_flush && !needs_fetch {
            if let Some(probe) = &self.probe
                && !probe.compatible
            {
                return Err(HttpError::Blocked(probe.reason.clone()));
            }
            return Ok(0);
        }
        if self.expired {
            return Err(HttpError::Blocked(
                "session expired: reload before reading or writing".into(),
            ));
        }
        let probe = self.run_probe();
        if !probe.allows_writes() {
            return Err(HttpError::Blocked(probe.reason));
        }
        if let Err(error) = self.flush_loop() {
            if error.is_context_conflict() {
                self.poison();
            }
            return Err(error);
        }
        if !needs_fetch {
            return Ok(0);
        }
        if self.items_stamp != self.held_stamp() {
            self.clear_loaded();
            let page = self.fetch_fresh(None)?;
            self.expired = false;
            return Ok(self.append(page)?);
        }
        let cursor = match self.next_cursor.as_deref() {
            Some(cursor) if !cursor.is_empty() => cursor.to_owned(),
            _ => return Err(HttpError::Invalid("next cursor is missing".into())),
        };
        let page = self.fetch_fresh(Some(&cursor))?;
        let added = self.append(page)?;
        self.expired = false;
        Ok(added)
    }
}

impl<T: Transport> InboxPort for HttpInbox<T> {
    fn items(&self) -> &[Item] {
        &self.items
    }

    fn has_more(&self) -> bool {
        self.has_more
    }

    fn load_more(&mut self) -> Result<usize, String> {
        HttpInbox::load_more(self).map_err(|error| error.to_string())
    }

    fn wire_id(&self, id: u64) -> Option<&str> {
        HttpInbox::wire_id(self, id)
    }

    fn counts(&self) -> Counts {
        HttpInbox::counts(self)
    }

    fn refresh(&mut self) -> Result<(), String> {
        HttpInbox::refresh(self).map_err(|error| error.to_string())
    }

    fn flush_pending(&mut self) -> Result<(), String> {
        HttpInbox::flush_pending(self).map_err(|error| error.to_string())
    }

    fn retry_pending(&mut self, id: u64) -> Result<(), String> {
        HttpInbox::retry_pending(self, id).map_err(|error| match error {
            HttpError::Invalid(message) => message,
            error => error.to_string(),
        })
    }

    fn pending_completions(&self) -> Vec<u64> {
        HttpInbox::pending_completions(self)
    }

    fn last_checked(&self) -> Option<i64> {
        HttpInbox::last_checked(self)
    }

    fn session_expired(&self) -> bool {
        HttpInbox::session_expired(self)
    }

    fn probe(&self) -> Option<&ClientProbe> {
        HttpInbox::probe(self)
    }

    fn probe_required(&self) -> bool {
        self.probe_outcome != Some(ProbeOutcome::Unavailable)
    }

    fn work_context(&self) -> Option<&WorkContext> {
        HttpInbox::work_context(self)
    }

    fn context(&self) -> Option<&Context> {
        HttpInbox::context(self)
    }

    fn work_error(&self) -> Option<&str> {
        HttpInbox::work_error(self)
    }

    fn context_conflict(&self) -> bool {
        HttpInbox::context_conflict(self)
    }

    fn fetch_work_context(&mut self) -> Result<Option<WorkContext>, String> {
        HttpInbox::fetch_work_context(self)
            .map(Some)
            .map_err(|error| error.to_string())
    }

    fn preference(&self) -> Option<&Preference> {
        HttpInbox::preference(self)
    }

    fn fetch_preference(&mut self) -> Result<Option<Preference>, String> {
        HttpInbox::fetch_preference(self).map_err(|error| error.to_string())
    }

    fn save_preference(
        &mut self,
        section_id: Option<&str>,
        expected_revision: u64,
    ) -> Result<Preference, String> {
        HttpInbox::save_preference(self, section_id, expected_revision)
            .map_err(|error| error.to_string())
    }

    fn complete(&mut self, id: u64) -> Result<(), String> {
        let index = self
            .items
            .iter()
            .position(|item| item.id == id)
            .ok_or_else(|| format!("inbox item {id} was not found"))?;
        if self.items[index].done {
            return Err(format!("inbox item {id} is already completed"));
        }
        let wire_id = self.wire_ids[index].clone();
        if self.pending.iter().any(|entry| entry.wire_id == wire_id) {
            return Err(format!("inbox item {id} completion is already pending"));
        }
        if self.held_stamp().is_none() {
            return Err(
                HttpError::Blocked(
                    "work context stamp is missing: reload before writing".into(),
                )
                .to_string(),
            );
        }
        if self.items_stamp != self.held_stamp() {
            return Err(
                HttpError::Blocked("inbox rows belong to a changed work context".into())
                    .to_string(),
            );
        }
        if let Err(error) = self.gate() {
            return Err(error.to_string());
        }
        let (probe, outcome) = self.probe_fresh();
        if outcome == ProbeOutcome::Unavailable {
            self.enqueue(&wire_id);
            return Err(HttpError::Blocked(probe.reason).to_string());
        }
        let allowed = probe.allows_writes();
        let reason = probe.reason.clone();
        self.store_probe(probe, outcome);
        if !allowed {
            return Err(HttpError::Blocked(reason).to_string());
        }
        let key = format!("erpx-client-{wire_id}");
        match self.post_state(&wire_id, &key) {
            Ok(()) => {
                self.items[index].done = true;
                Ok(())
            }
            Err(error) => {
                self.enqueue(&wire_id);
                if error.is_context_conflict() {
                    self.poison();
                }
                Err(error.to_string())
            }
        }
    }
}

pub struct HttpSession<T: Transport> {
    account_origin: Option<String>,
    headers: Vec<(String, String)>,
    transport: T,
    revoked: bool,
}

impl<T: Transport> HttpSession<T> {
    pub fn new(
        account_origin: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Self {
        let raw = account_origin.into();
        Self {
            account_origin: origin_of(raw.trim_end_matches('/')),
            headers,
            transport,
            revoked: false,
        }
    }

    pub fn account_origin(&self) -> Option<&str> {
        self.account_origin.as_deref()
    }

    pub fn signed_out(&self) -> bool {
        self.revoked
    }

    fn url(&self) -> String {
        match &self.account_origin {
            Some(origin) => format!("{origin}/api/auth/sign-out"),
            None => "/api/auth/sign-out".to_owned(),
        }
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut headers = self.headers.clone();
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("content-type")
                && !name.eq_ignore_ascii_case("origin")
                && !name.eq_ignore_ascii_case("idempotency-key")
        });
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        if let Some(origin) = &self.account_origin {
            headers.push(("origin".to_owned(), origin.clone()));
        }
        if let Some(key) = crate::new_intent_nonce() {
            headers.push(("idempotency-key".to_owned(), key));
        }
        headers
    }

    pub fn sign_out(&mut self) -> Result<(), HttpError> {
        if self.revoked {
            return Ok(());
        }
        let response = self
            .transport
            .post(&self.url(), &self.send_headers(), "{}")
            .map_err(HttpError::Transport)?;
        match ensure_ok(&response) {
            Ok(()) => {
                let root = parse_json(&response.body)?;
                let accepted = root.get("status").and_then(Json::as_bool) == Some(true)
                    || root
                        .get("data")
                        .and_then(|data| data.get("status"))
                        .and_then(Json::as_bool)
                        == Some(true);
                if !accepted {
                    return Err(HttpError::Malformed(
                        "malformed sign-out in Account response".into(),
                    ));
                }
                self.revoked = true;
                Ok(())
            }
            Err(error @ HttpError::SessionExpired { .. }) => {
                self.revoked = true;
                Err(error)
            }
            Err(error) => Err(error),
        }
    }
}

impl<T: Transport> SessionPort for HttpSession<T> {
    fn sign_out(&mut self) -> Result<(), HttpError> {
        HttpSession::sign_out(self)
    }

    fn signed_out(&self) -> bool {
        HttpSession::signed_out(self)
    }
}

fn ensure_ok(response: &TransportResponse) -> Result<(), HttpError> {
    if (200..300).contains(&response.status) {
        return Ok(());
    }
    let (code, message) = parse_error(&response.body);
    if response.status == 401 || code == "SESSION_EXPIRED" || code == "SESSION_REVOKED" {
        return Err(HttpError::SessionExpired {
            status: response.status,
            code,
            message,
        });
    }
    Err(HttpError::Status {
        status: response.status,
        code,
        message,
    })
}

fn int_field(client: &Json, key: &str) -> Option<i64> {
    match client.get(key) {
        Some(Json::Num(value))
            if value.is_finite()
                && value.fract() == 0.0
                && *value >= 0.0
                && *value <= 9_007_199_254_740_991.0 =>
        {
            Some(*value as i64)
        }
        _ => None,
    }
}

fn evaluate_probe(response: &TransportResponse) -> ClientProbe {
    let degraded = response.status == 503;
    if response.status != 200 && !degraded {
        return ClientProbe::blocked(format!("server unavailable: http {}", response.status));
    }
    let root = match parse_json(&response.body) {
        Ok(root) => root,
        Err(_) => return ClientProbe::unverified("malformed health response"),
    };
    let Some(client) = root.get("client") else {
        return ClientProbe::unverified("missing client object");
    };
    let fields = [
        ("apiMin", int_field(client, "apiMin")),
        ("apiMax", int_field(client, "apiMax")),
        ("schemaVersion", int_field(client, "schemaVersion")),
        ("schemaMin", int_field(client, "schemaMin")),
        ("schemaMax", int_field(client, "schemaMax")),
    ];
    let mut values = [0i64; 5];
    for (index, (key, value)) in fields.iter().enumerate() {
        match value {
            Some(value) => values[index] = *value,
            None => {
                return ClientProbe::unverified(&format!("missing or invalid {key}"));
            }
        }
    }
    let [api_min, api_max, schema_version, schema_min, schema_max] = values;
    if api_min > api_max {
        return ClientProbe::unverified("server api range is inverted");
    }
    if schema_min > schema_max {
        return ClientProbe::unverified("server schema range is inverted");
    }
    let writes_allowed = match client.get("writesAllowed").and_then(Json::as_bool) {
        Some(value) => value,
        None => return ClientProbe::unverified("missing or invalid writesAllowed"),
    };
    let negotiated = negotiate_server_api(api_min, api_max);
    if matches!(negotiated, ApiMatch::Incompatible) {
        return ClientProbe::blocked(format!(
            "client api {CLIENT_MIN_API_VERSION}..{CLIENT_MAX_API_VERSION} does not overlap server api {api_min}..{api_max}"
        ));
    }
    if schema_version < schema_min || schema_version > schema_max {
        return ClientProbe::blocked(format!(
            "server schema {schema_version} outside supported range {schema_min}..{schema_max}"
        ));
    }
    if let ApiMatch::Previous(version) = negotiated {
        return ClientProbe {
            compatible: true,
            writes_allowed: false,
            reason: format!(
                "server api downgrade: negotiated {version} inside server {api_min}..{api_max}, writes disabled"
            ),
        };
    }
    if !writes_allowed {
        return ClientProbe {
            compatible: true,
            writes_allowed: false,
            reason: "server reports writes are not allowed".into(),
        };
    }
    ClientProbe {
        compatible: true,
        writes_allowed: true,
        reason: if degraded {
            "server degraded".into()
        } else {
            String::new()
        },
    }
}

fn expired_response(response: &TransportResponse) -> bool {
    let (code, _) = parse_error(&response.body);
    response.status == 401 || code == "SESSION_EXPIRED" || code == "SESSION_REVOKED"
}

fn evaluate_probe_typed(response: &TransportResponse) -> (ClientProbe, ProbeOutcome) {
    if expired_response(response) {
        return (
            ClientProbe::blocked("session expired: reload before writing".to_owned()),
            ProbeOutcome::Denied,
        );
    }
    let probe = evaluate_probe(response);
    let outcome = if response.status == 401 || response.status == 403 {
        ProbeOutcome::Denied
    } else if response.status != 200 && response.status != 503 {
        ProbeOutcome::Unavailable
    } else if probe.allows_writes() {
        ProbeOutcome::Allowed
    } else {
        ProbeOutcome::Denied
    };
    (probe, outcome)
}

fn parse_error(body: &str) -> (String, String) {
    match error_fields(body) {
        (Some(code), Some(message)) => (code, message),
        (wire_code, wire_message) => {
            let local = parse_json(body).ok().and_then(|root| {
                root.get("error").map(|error| {
                    (
                        error.get("code").and_then(Json::as_str).map(str::to_owned),
                        error
                            .get("message")
                            .and_then(Json::as_str)
                            .map(str::to_owned),
                    )
                })
            });
            let has_error = local.is_some();
            let (local_code, local_message) = local.unwrap_or((None, None));
            let code = wire_code.or(local_code);
            let message = wire_message.or(local_message);
            if !has_error && code.is_none() && message.is_none() {
                return (
                    "HTTP_ERROR".to_owned(),
                    format!("request failed with status body: {body}"),
                );
            }
            (
                code.unwrap_or_else(|| "HTTP_ERROR".to_owned()),
                message.unwrap_or_else(|| "request failed".to_owned()),
            )
        }
    }
}

struct WireItem {
    id: String,
    category: String,
    message: String,
    source_type: String,
    read_at: Option<i64>,
    archived_at: Option<i64>,
    href: Option<String>,
    source_id: Option<String>,
    created_at: Option<i64>,
    raw: serde_json::Value,
}

struct WirePage {
    items: Vec<WireItem>,
    next_cursor: Option<String>,
    has_more: bool,
}

fn str_list(value: &Json) -> Vec<String> {
    value
        .as_arr()
        .map(|values| {
            values
                .iter()
                .filter_map(Json::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn parse_work_context(body: &str) -> Result<(WorkContext, Option<Context>), HttpError> {
    let root = parse_json(body)?;
    let data = root
        .get("data")
        .ok_or_else(|| HttpError::Malformed("missing data envelope".into()))?;
    let valid = data
        .get("valid")
        .and_then(Json::as_bool)
        .ok_or_else(|| HttpError::Malformed("missing valid flag".into()))?;
    let selection = data.get("selection");
    let assignment_id = selection
        .and_then(|value| value.get("assignmentId"))
        .and_then(Json::as_str)
        .map(str::to_owned);
    let selected = data
        .get("options")
        .and_then(Json::as_arr)
        .and_then(|options| {
            assignment_id.as_deref().and_then(|id| {
                options
                    .iter()
                    .find(|option| option.get("id").and_then(Json::as_str) == Some(id))
            })
        });
    if valid
        && assignment_id.is_some()
        && selected.is_none()
        && data
            .get("options")
            .and_then(Json::as_arr)
            .is_some_and(|options| !options.is_empty())
    {
        return Err(HttpError::Malformed(
            "selection assignment is not among options".into(),
        ));
    }
    let presentation = data.get("context");
    let permissions = presentation
        .and_then(|value| value.get("iam"))
        .and_then(|value| value.get("permissions"))
        .map(str_list)
        .unwrap_or_default();
    let modules = presentation
        .and_then(|value| value.get("modules"))
        .map(str_list)
        .or_else(|| {
            selected
                .and_then(|option| option.get("modules"))
                .map(str_list)
        })
        .unwrap_or_default();
    let role = selected
        .and_then(|option| option.get("role"))
        .and_then(Json::as_str)
        .map(str::to_owned);
    let branch_slug = selected
        .and_then(|option| option.get("branchSlug"))
        .and_then(Json::as_str)
        .map(str::to_owned)
        .or_else(|| {
            data.get("branchSlug")
                .and_then(Json::as_str)
                .map(str::to_owned)
        });
    let department_slug = selected
        .and_then(|option| option.get("departmentSlug"))
        .and_then(Json::as_str)
        .map(str::to_owned)
        .or_else(|| {
            data.get("departmentSlug")
                .and_then(Json::as_str)
                .map(str::to_owned)
        });
    let expires_at = presentation
        .and_then(|value| value.get("expiresAt"))
        .and_then(Json::as_i64)
        .or_else(|| {
            selection
                .and_then(|value| value.get("expiresAt"))
                .and_then(Json::as_i64)
        })
        .or_else(|| data.get("expiresAt").and_then(Json::as_i64));
    let revision = selection
        .and_then(|value| value.get("revision"))
        .and_then(Json::as_i64);
    let version = selection
        .and_then(|value| value.get("assignmentVersion"))
        .and_then(Json::as_i64);
    let company = data
        .get("companyId")
        .and_then(Json::as_str)
        .map(str::to_owned);
    let company_id = company.clone().filter(|value| !value.is_empty());
    let company_slug = data
        .get("companySlug")
        .and_then(Json::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let company_name = data
        .get("companyName")
        .and_then(Json::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let context = match (company, assignment_id, revision, version) {
        (Some(company), Some(assignment), Some(revision), Some(version))
            if revision >= 0 && version > 0 =>
        {
            Context::new(
                company,
                assignment,
                revision as u64,
                version as u64,
                branch_slug.clone(),
                department_slug.clone(),
            )
        }
        _ => None,
    };
    let sections = parse_sections(
        presentation
            .and_then(|value| value.get("sections"))
            .or_else(|| data.get("sections")),
    );
    let user_id = data
        .get("userId")
        .and_then(Json::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let work = WorkContext::new(
        valid,
        permissions,
        modules,
        role,
        branch_slug,
        department_slug,
        expires_at,
    )
    .with_user_id(user_id)
    .with_company(company_id, company_slug, company_name)
    .with_sections(sections);
    Ok((work, context))
}

fn parse_sections(value: Option<&Json>) -> Vec<Section> {
    let Some(entries) = value.and_then(Json::as_arr) else {
        return Vec::new();
    };
    let mut sections = Vec::new();
    for entry in entries {
        if let Some(id) = entry.as_str() {
            if !id.is_empty() {
                sections.push(Section::new(id, id, None));
            }
            continue;
        }
        let Some(id) = entry.get("id").and_then(Json::as_str) else {
            continue;
        };
        if id.is_empty() {
            continue;
        }
        let label = entry
            .get("label")
            .and_then(Json::as_str)
            .filter(|label| !label.is_empty())
            .unwrap_or(id)
            .to_owned();
        let permission = entry
            .get("permission")
            .and_then(Json::as_str)
            .filter(|permission| !permission.is_empty())
            .map(str::to_owned);
        sections.push(Section::new(id.to_owned(), label, permission));
    }
    sections
}

fn parse_preference(body: &str) -> Result<Preference, HttpError> {
    let root = parse_json(body)?;
    let data = root
        .get("data")
        .ok_or_else(|| HttpError::Malformed("missing data envelope".into()))?;
    let revision = data
        .get("revision")
        .and_then(Json::as_i64)
        .filter(|revision| *revision >= 0)
        .ok_or_else(|| HttpError::Malformed("missing revision".into()))?;
    let section_id = match data.get("sectionId") {
        Some(Json::Str(value)) if !value.is_empty() => Some(value.clone()),
        Some(Json::Null) | None => None,
        _ => return Err(HttpError::Malformed("invalid sectionId".to_owned())),
    };
    Ok(Preference::new(section_id, revision as u64))
}

fn quoted(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn int_value(value: &serde_json::Value) -> Option<i64> {
    value.as_i64().or_else(|| {
        value
            .as_f64()
            .filter(|number| number.is_finite() && number.fract() == 0.0)
            .map(|number| number as i64)
    })
}

fn parse_page(
    body: &str,
    company: Option<&str>,
    branch: Option<&str>,
) -> Result<WirePage, HttpError> {
    let data = inbox_data(body, company, branch).map_err(HttpError::Malformed)?;
    let raw_items = data
        .get("items")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| HttpError::Malformed("missing items array".into()))?;
    let mut items = Vec::new();
    for raw in raw_items {
        let id = raw
            .get("id")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| HttpError::Malformed("item missing id".into()))?
            .to_owned();
        let message = raw
            .get("message")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| HttpError::Malformed("item missing message".into()))?
            .to_owned();
        items.push(WireItem {
            id,
            category: raw
                .get("category")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            message,
            source_type: raw
                .get("sourceType")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            read_at: raw.get("readAt").and_then(int_value),
            archived_at: raw.get("archivedAt").and_then(int_value),
            href: raw
                .get("href")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
            source_id: raw
                .get("sourceId")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
            created_at: raw.get("createdAt").and_then(int_value),
            raw: raw.clone(),
        });
    }
    Ok(WirePage {
        items,
        next_cursor: data
            .get("nextCursor")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        has_more: data
            .get("hasMore")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
    })
}

enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(pairs) => pairs.iter().find(|(name, _)| name == key).map(|(_, v)| v),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(value) => Some(value),
            _ => None,
        }
    }

    fn as_arr(&self) -> Option<&Vec<Json>> {
        match self {
            Json::Arr(values) => Some(values),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(value) => Some(*value),
            _ => None,
        }
    }

    fn as_i64(&self) -> Option<i64> {
        match self {
            Json::Num(value) if value.is_finite() => Some(*value as i64),
            _ => None,
        }
    }
}

fn parse_json(body: &str) -> Result<Json, HttpError> {
    let mut parser = Parser {
        chars: body.chars().collect(),
        index: 0,
    };
    let value = parser.value().map_err(HttpError::Malformed)?;
    parser.ws();
    if parser.index != parser.chars.len() {
        return Err(HttpError::Malformed("trailing characters".into()));
    }
    Ok(value)
}

struct Parser {
    chars: Vec<char>,
    index: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.index).copied()
    }

    fn next(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.index += 1;
        Some(ch)
    }

    fn ws(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t' | '\n' | '\r')) {
            self.index += 1;
        }
    }

    fn expect(&mut self, want: char) -> Result<(), String> {
        match self.next() {
            Some(ch) if ch == want => Ok(()),
            other => Err(format!("expected {want:?}, found {other:?}")),
        }
    }

    fn value(&mut self) -> Result<Json, String> {
        self.ws();
        match self.peek() {
            Some('{') => {
                self.index += 1;
                let mut pairs = Vec::new();
                self.ws();
                if self.peek() == Some('}') {
                    self.index += 1;
                    return Ok(Json::Obj(pairs));
                }
                loop {
                    self.ws();
                    let Json::Str(key) = self.value()? else {
                        return Err("object key must be a string".into());
                    };
                    if pairs.iter().any(|(seen, _)| seen == &key) {
                        return Err("duplicate key".into());
                    }
                    self.ws();
                    self.expect(':')?;
                    let value = self.value()?;
                    pairs.push((key, value));
                    self.ws();
                    match self.next() {
                        Some(',') => continue,
                        Some('}') => break,
                        other => return Err(format!("expected , or }}, found {other:?}")),
                    }
                }
                Ok(Json::Obj(pairs))
            }
            Some('[') => {
                self.index += 1;
                let mut values = Vec::new();
                self.ws();
                if self.peek() == Some(']') {
                    self.index += 1;
                    return Ok(Json::Arr(values));
                }
                loop {
                    values.push(self.value()?);
                    self.ws();
                    match self.next() {
                        Some(',') => continue,
                        Some(']') => break,
                        other => return Err(format!("expected , or ], found {other:?}")),
                    }
                }
                Ok(Json::Arr(values))
            }
            Some('"') => Ok(Json::Str(self.string()?)),
            Some('t') => self.literal("true", Json::Bool(true)),
            Some('f') => self.literal("false", Json::Bool(false)),
            Some('n') => self.literal("null", Json::Null),
            Some(ch) if ch == '-' || ch.is_ascii_digit() => self.number(),
            other => Err(format!("unexpected {other:?}")),
        }
    }

    fn literal(&mut self, word: &str, value: Json) -> Result<Json, String> {
        for want in word.chars() {
            if self.next() != Some(want) {
                return Err(format!("invalid literal, expected {word}"));
            }
        }
        Ok(value)
    }

    fn number(&mut self) -> Result<Json, String> {
        let start = self.index;
        while matches!(self.peek(), Some(ch) if ch.is_ascii_digit() || matches!(ch, '-' | '+' | '.' | 'e' | 'E'))
        {
            self.index += 1;
        }
        let text: String = self.chars[start..self.index].iter().collect();
        text.parse::<f64>()
            .map(Json::Num)
            .map_err(|_| format!("invalid number {text}"))
    }

    fn string(&mut self) -> Result<String, String> {
        self.expect('"')?;
        let mut out = String::new();
        loop {
            match self.next() {
                None => return Err("unterminated string".into()),
                Some('"') => break,
                Some('\\') => out.push(self.escape()?),
                Some(ch) => out.push(ch),
            }
        }
        Ok(out)
    }

    fn escape(&mut self) -> Result<char, String> {
        match self.next() {
            Some('"') => Ok('"'),
            Some('\\') => Ok('\\'),
            Some('/') => Ok('/'),
            Some('b') => Ok('\u{0008}'),
            Some('f') => Ok('\u{000c}'),
            Some('n') => Ok('\n'),
            Some('r') => Ok('\r'),
            Some('t') => Ok('\t'),
            Some('u') => self.unicode(),
            other => Err(format!("invalid escape {other:?}")),
        }
    }

    fn hex4(&mut self) -> Result<u32, String> {
        let mut value = 0u32;
        for _ in 0..4 {
            let ch = self.next().ok_or("unterminated unicode escape")?;
            value = value * 16 + ch.to_digit(16).ok_or("invalid unicode escape")?;
        }
        Ok(value)
    }

    fn unicode(&mut self) -> Result<char, String> {
        let first = self.hex4()?;
        if (0xd800..0xdc00).contains(&first) {
            if self.next() == Some('\\') && self.peek() == Some('u') {
                self.index += 1;
                let second = self.hex4()?;
                if (0xdc00..0xe000).contains(&second) {
                    let combined = 0x10000 + ((first - 0xd800) << 10) + (second - 0xdc00);
                    return char::from_u32(combined)
                        .ok_or_else(|| "invalid unicode escape".to_owned());
                }
                return Err("invalid surrogate pair".into());
            }
            return Err("unpaired surrogate".into());
        }
        char::from_u32(first).ok_or_else(|| "invalid unicode escape".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ClientProbe, Context, Counts, HttpError, HttpInbox, HttpSession, Item, ProbeOutcome,
        Transport, TransportResponse, WorkContext, ensure_ok, evaluate_probe, origin_of,
        parse_error, parse_work_context, with_requested_company,
    };
    use super::{
        FIELD_SERVICE_UPLOAD_MAX_BYTES, field_service_upload_grant_ok,
        field_service_upload_headers, field_service_upload_intent_ok,
        field_service_upload_media_ok, field_service_upload_origin_ok,
        field_service_upload_path, field_service_upload_url, visit_actor_ok,
        visit_scoped_headers,
    };
    use crate::{Inbox, InboxPort, MemoryInbox};
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    type Call = (String, Vec<(String, String)>, String);
    type Calls = Rc<RefCell<Vec<Call>>>;
    type Seen = (String, Vec<(String, String)>);
    type Seens = Rc<RefCell<Vec<Seen>>>;

    const VISIT_INTENT: &str = "attachment-upload-ec913115cdfe13ea8a639011104ce575";
    const VISIT_LINK: &str = "attachment-link-ec913115cdfe13ea8a639011104ce575";

    fn upload_header(name: &str, value: &str) -> (String, String) {
        (name.to_owned(), value.to_owned())
    }

    #[test]
    fn visit_routes_keep_field_custody_and_refuse_invalid_grants() {
        use super::VisitRequest;
        let origin = "https://acme.jesadakorn.com";
        let path = |op: VisitRequest<'_>| op.path("acme", origin);
        let grant = field_service_upload_path("acme", VISIT_INTENT).unwrap();
        let body = b"image";
        assert_eq!(
            path(VisitRequest::Upload { intent: VISIT_INTENT, grant: &grant, media: "image/jpeg", bytes: body }),
            Some(grant.clone())
        );
        assert!(path(VisitRequest::Upload { intent: VISIT_INTENT, grant: &grant, media: "image/jpeg", bytes: b"" }).is_none());
        assert!(path(VisitRequest::Upload { intent: VISIT_INTENT, grant: "/files", media: "image/jpeg", bytes: body }).is_none());
        assert_eq!(path(VisitRequest::Create).as_deref(), Some("/api/v1/holdings/acme/field-service/attachment-sets"));
        assert_eq!(path(VisitRequest::Reserve("s-1")).as_deref(), Some("/api/v1/holdings/acme/field-service/attachment-sets/s-1/files"));
        assert_eq!(path(VisitRequest::Bind("s-1")).as_deref(), Some("/api/v1/holdings/acme/attachment-sets/s-1/bind"));
        assert_eq!(path(VisitRequest::Withdraw("l-1")).as_deref(), Some("/api/v1/holdings/acme/attachment-links/l-1/withdraw"));
        assert!(path(VisitRequest::Reserve("%2f")).is_none());
        assert!(path(VisitRequest::Bind("../s-1")).is_none());
        assert!(path(VisitRequest::Withdraw("l?key=x")).is_none());
        assert!(VisitRequest::Create.path("northstar", origin).is_none());
        assert!(path(VisitRequest::List { job: "j&targetId=x", purpose: "site_photo" }).unwrap().contains("j%26targetId%3Dx"));
    }

    #[test]
    fn field_service_intent_shape_is_exact() {
        assert!(field_service_upload_intent_ok(VISIT_INTENT));
        assert!(!field_service_upload_intent_ok(
            "attachment-upload-ec913115cdfe13ea8a639011104ce57"
        ));
        assert!(!field_service_upload_intent_ok(
            "attachment-upload-ec913115cdfe13ea8a639011104ce5755"
        ));
        assert!(!field_service_upload_intent_ok(
            "attachment-upload-EC913115CDFE13EA8A639011104CE575"
        ));
        assert!(!field_service_upload_intent_ok(
            "attachment-upload-ec913115cdfe13ea8a639011104ce57g"
        ));
        assert!(!field_service_upload_intent_ok(
            "ec913115cdfe13ea8a639011104ce575"
        ));
        assert!(!field_service_upload_intent_ok("attachment-upload-"));
        assert!(!field_service_upload_intent_ok(""));
        assert!(!field_service_upload_intent_ok("up-1"));
    }

    #[test]
    fn field_service_path_and_url_require_exact_grant_parts() {
        let path = field_service_upload_path("acme", VISIT_INTENT).expect("valid grant");
        assert_eq!(
            path,
            format!("/api/v1/holdings/acme/field-service/uploads/{VISIT_INTENT}/content")
        );
        assert_eq!(field_service_upload_path("Acme", VISIT_INTENT), None);
        assert_eq!(field_service_upload_path("acme/x", VISIT_INTENT), None);
        assert_eq!(field_service_upload_path("", VISIT_INTENT), None);
        assert_eq!(field_service_upload_path("acme", "up-1"), None);
        let base = "https://acme.jesadakorn.com";
        assert_eq!(
            field_service_upload_url(base, "acme", VISIT_INTENT),
            Some(format!("{base}{path}"))
        );
        assert_eq!(
            field_service_upload_url("https://acme.jesadakorn.com/", "acme", VISIT_INTENT),
            Some(format!("{base}{path}"))
        );
        assert_eq!(
            field_service_upload_url("https://acme.jesadakorn.com:443", "acme", VISIT_INTENT),
            None
        );
        assert_eq!(field_service_upload_url("", "acme", VISIT_INTENT), None);
        assert_eq!(
            field_service_upload_url("https://acme.jesadakorn.com?x=1", "acme", VISIT_INTENT),
            None
        );
    }

    #[test]
    fn field_service_grant_accepts_only_exact_relative_or_same_base() {
        let base = "https://acme.jesadakorn.com";
        let path = field_service_upload_path("acme", VISIT_INTENT).expect("valid grant");
        assert!(field_service_upload_grant_ok(
            base,
            "acme",
            VISIT_INTENT,
            &path
        ));
        assert!(field_service_upload_grant_ok(
            base,
            "acme",
            VISIT_INTENT,
            &format!("{base}{path}")
        ));
        assert!(field_service_upload_grant_ok(
            "https://acme.jesadakorn.com/",
            "acme",
            VISIT_INTENT,
            &format!("{base}{path}")
        ));
        assert!(!field_service_upload_grant_ok(
            base,
            "acme",
            VISIT_INTENT,
            &format!("https://evil.example{path}")
        ));
        assert!(!field_service_upload_grant_ok(
            base,
            "acme",
            VISIT_INTENT,
            &format!("{base}{path}?next=other")
        ));
        assert!(!field_service_upload_grant_ok(
            base,
            "acme",
            VISIT_INTENT,
            &format!("{path}/")
        ));
        assert!(!field_service_upload_grant_ok(
            base,
            "acme",
            VISIT_INTENT,
            &path.replace(
                VISIT_INTENT,
                "attachment-upload-ec913115cdfe13ea8a639011104ce576"
            )
        ));
        assert!(!field_service_upload_grant_ok(
            base,
            "northstar",
            VISIT_INTENT,
            &path
        ));
        assert!(!field_service_upload_grant_ok(
            base,
            "acme",
            VISIT_INTENT,
            ""
        ));
    }

    #[test]
    fn field_service_origin_requires_https_holding_for_slug() {
        assert!(field_service_upload_origin_ok(
            "acme",
            "https://acme.jesadakorn.com"
        ));
        assert!(!field_service_upload_origin_ok(
            "northstar",
            "https://acme.jesadakorn.com"
        ));
        assert!(!field_service_upload_origin_ok(
            "acme",
            "http://acme.jesadakorn.com"
        ));
        assert!(!field_service_upload_origin_ok(
            "acme",
            "https://acme.jesadakorn.com:443"
        ));
        assert!(!field_service_upload_origin_ok(
            "acme",
            "https://acme.jesadakorn.com.evil.example"
        ));
        assert!(!field_service_upload_origin_ok(
            "Acme",
            "https://acme.jesadakorn.com"
        ));
    }

    #[test]
    fn field_service_media_allowlist_is_exact() {
        for media in [
            "application/pdf",
            "image/jpeg",
            "image/png",
            "image/webp",
            "image/heic",
            "image/heif",
        ] {
            assert!(field_service_upload_media_ok(media), "{media}");
        }
        assert!(!field_service_upload_media_ok("IMAGE/JPEG"));
        assert!(!field_service_upload_media_ok("image/jpeg; charset=utf-8"));
        assert!(!field_service_upload_media_ok("image/gif"));
        assert!(!field_service_upload_media_ok(""));
        assert!(!field_service_upload_media_ok(" image/jpeg"));
    }

    #[test]
    fn field_service_headers_forward_only_context_and_set_content_type() {
        let headers = vec![
            upload_header("X-Erpx-Context-Company", "co1"),
            upload_header("x-erpx-workspace-branch", "bkk"),
            upload_header("x-erpx-requested-company", "beacon-co"),
            upload_header("cookie", "session=secret"),
            upload_header("authorization", "Bearer secret"),
            upload_header("content-length", "3"),
            upload_header("content-type", "text/plain"),
            upload_header("idempotency-key", "stale"),
            upload_header("host", "evil.example"),
            upload_header("x-erpx-context-untrusted", "ignored"),
        ];
        assert_eq!(
            field_service_upload_headers(&headers, "image/jpeg"),
            Some(vec![
                upload_header("x-erpx-context-company", "co1"),
                upload_header("x-erpx-workspace-branch", "bkk"),
                upload_header("x-erpx-requested-company", "beacon-co"),
                upload_header("content-type", "image/jpeg"),
            ])
        );
        let duplicate = vec![
            upload_header("x-erpx-context-company", "co1"),
            upload_header("X-Erpx-Context-Company", "co2"),
        ];
        assert_eq!(field_service_upload_headers(&duplicate, "image/jpeg"), None);
        let control = vec![upload_header("x-erpx-context-company", "co\n1")];
        assert_eq!(field_service_upload_headers(&control, "image/jpeg"), None);
        let empty = vec![upload_header("x-erpx-context-company", "")];
        assert_eq!(field_service_upload_headers(&empty, "image/jpeg"), None);
        assert_eq!(field_service_upload_headers(&headers, "text/plain"), None);
    }

    #[test]
    fn field_service_intent_matches_deterministic_contract() {
        assert!(super::attachment_intent_matches(
            "co-1",
            "user-1",
            "command-key-1",
            VISIT_INTENT,
            VISIT_LINK,
        ));
        assert!(!super::attachment_intent_matches(
            "co-1",
            "user-2",
            "command-key-1",
            VISIT_INTENT,
            VISIT_LINK,
        ));
        assert!(!super::attachment_intent_matches(
            "co-1",
            "user-1",
            "command-key-2",
            VISIT_INTENT,
            VISIT_LINK,
        ));
    }

    #[test]
    fn field_service_max_bytes_matches_service_limit() {
        assert_eq!(FIELD_SERVICE_UPLOAD_MAX_BYTES, 10 * 1024 * 1024);
    }

    #[test]
    fn visit_scoped_headers_forward_only_typed_context() {
        let headers = vec![
            upload_header("x-erpx-context-company", "co1"),
            upload_header("x-erpx-workspace-branch", "bkk"),
            upload_header("x-erpx-context-user", "user-1"),
            upload_header("x-erpx-requested-company", "beacon-co"),
            upload_header("cookie", "session=secret"),
            upload_header("authorization", "Bearer secret"),
            upload_header("host", "evil.example"),
            upload_header("x-erpx-context-role", "admin"),
            upload_header("x-erpx-context-roles", "admin"),
            upload_header("x-erpx-context-untrusted", "ignored"),
            upload_header("content-type", "text/plain"),
            upload_header("idempotency-key", "stale"),
        ];
        assert_eq!(
            visit_scoped_headers(&headers),
            Some(vec![
                upload_header("x-erpx-context-company", "co1"),
                upload_header("x-erpx-workspace-branch", "bkk"),
                upload_header("x-erpx-context-user", "user-1"),
                upload_header("x-erpx-requested-company", "beacon-co"),
            ])
        );
        let duplicate = vec![
            upload_header("x-erpx-context-company", "co1"),
            upload_header("X-Erpx-Context-Company", "co2"),
        ];
        assert_eq!(visit_scoped_headers(&duplicate), None);
        let control = vec![upload_header("x-erpx-context-company", "co\n1")];
        assert_eq!(visit_scoped_headers(&control), None);
        let empty = vec![upload_header("x-erpx-context-company", "")];
        assert_eq!(visit_scoped_headers(&empty), None);
        assert!(visit_actor_ok("user-1"));
        assert!(!visit_actor_ok(""));
        assert!(!visit_actor_ok("user\n1"));
        assert!(!visit_actor_ok(&"u".repeat(257)));
    }

    struct Stub;

    impl Transport for Stub {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: String::new(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: String::new(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: String::new(),
            })
        }
    }

    fn work(body: &str) -> WorkContext {
        parse_work_context(body).unwrap().0
    }

    #[test]
    fn company_id_slug_and_name_parse() {
        let (work, context) = parse_work_context(
            r#"{"data":{"valid":true,"companyId":"co-acme","companySlug":"acme","companyName":"Acme Corporation","options":[{"id":"as-7","role":"payroll_approver","companyId":"co-acme","branchSlug":"bangkok","modules":[]}],"selection":{"assignmentId":"as-7","assignmentVersion":3,"revision":42}}}"#,
        )
        .unwrap();

        assert_eq!(work.company_id(), Some("co-acme"));
        assert_eq!(work.company_slug(), Some("acme"));
        assert_eq!(work.company_name(), Some("Acme Corporation"));
        assert_eq!(
            context.as_ref().map(|context| context.company()),
            Some("co-acme")
        );
    }

    #[test]
    fn user_id_parses_from_context_payload() {
        let present = work(r#"{"data":{"valid":true,"userId":"us-1"}}"#);
        assert_eq!(present.user_id(), Some("us-1"));
        let absent = work(r#"{"data":{"valid":true}}"#);
        assert_eq!(absent.user_id(), None);
        let empty = work(r#"{"data":{"valid":true,"userId":""}}"#);
        assert_eq!(empty.user_id(), None);
        let typed = work(r#"{"data":{"valid":true,"userId":7}}"#);
        assert_eq!(typed.user_id(), None);
    }

    #[test]
    fn company_absent_parses_none() {
        let work = work(r#"{"data":{"valid":true}}"#);

        assert_eq!(work.company_id(), None);
        assert_eq!(work.company_slug(), None);
        assert_eq!(work.company_name(), None);
    }

    #[test]
    fn company_invalid_parses_none() {
        let typed =
            work(r#"{"data":{"valid":true,"companyId":7,"companySlug":null,"companyName":true}}"#);
        let empty =
            work(r#"{"data":{"valid":true,"companyId":"","companySlug":"","companyName":""}}"#);

        assert_eq!(typed.company_id(), None);
        assert_eq!(typed.company_slug(), None);
        assert_eq!(typed.company_name(), None);
        assert_eq!(empty.company_id(), None);
        assert_eq!(empty.company_slug(), None);
        assert_eq!(empty.company_name(), None);
    }

    #[test]
    fn held_company_reads_through_the_port() {
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), Stub);

        assert_eq!(inbox.company_id(), None);
        assert_eq!(inbox.company_slug(), None);
        assert_eq!(inbox.company_name(), None);

        inbox.work_context = Some(work(
            r#"{"data":{"valid":true,"companyId":"co-acme","companySlug":"acme","companyName":"Acme Corporation"}}"#,
        ));

        assert_eq!(inbox.company_id(), Some("co-acme"));
        assert_eq!(inbox.company_slug(), Some("acme"));
        assert_eq!(inbox.company_name(), Some("Acme Corporation"));

        inbox.work_context = Some(work(
            r#"{"data":{"valid":false,"companyId":"co-acme","companySlug":"acme","companyName":"Acme Corporation"}}"#,
        ));

        assert_eq!(inbox.company_id(), Some("co-acme"));
        assert_eq!(inbox.company_slug(), Some("acme"));
        assert_eq!(inbox.company_name(), Some("Acme Corporation"));
    }

    struct Seq {
        queue: RefCell<VecDeque<TransportResponse>>,
        calls: Rc<RefCell<Vec<String>>>,
        posts: Rc<RefCell<usize>>,
    }

    impl Seq {
        fn new(bodies: Vec<TransportResponse>) -> (Self, Rc<RefCell<Vec<String>>>) {
            let calls = Rc::new(RefCell::new(Vec::new()));
            (
                Self {
                    queue: RefCell::new(bodies.into()),
                    calls: calls.clone(),
                    posts: Rc::new(RefCell::new(0)),
                },
                calls,
            )
        }
    }

    impl Transport for Seq {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.calls.borrow_mut().push(url.to_owned());
            Ok(self
                .queue
                .borrow_mut()
                .pop_front()
                .expect("scripted response"))
        }

        fn post(
            &self,
            url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls.borrow_mut().push(url.to_owned());
            *self.posts.borrow_mut() += 1;
            Ok(self
                .queue
                .borrow_mut()
                .pop_front()
                .expect("scripted response"))
        }

        fn patch(
            &self,
            url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls.borrow_mut().push(url.to_owned());
            Ok(self
                .queue
                .borrow_mut()
                .pop_front()
                .expect("scripted response"))
        }
    }

    fn ok(body: &str) -> TransportResponse {
        TransportResponse {
            status: 200,
            body: body.to_owned(),
        }
    }

    struct Rec {
        reply: Rc<RefCell<VecDeque<Result<TransportResponse, String>>>>,
        calls: Calls,
    }

    impl Rec {
        fn new(reply: Result<TransportResponse, String>) -> Self {
            Self {
                reply: Rc::new(RefCell::new(VecDeque::from([reply]))),
                calls: Rc::new(RefCell::new(Vec::new())),
            }
        }

        fn many(replies: Vec<Result<TransportResponse, String>>) -> Self {
            Self {
                reply: Rc::new(RefCell::new(replies.into())),
                calls: Rc::new(RefCell::new(Vec::new())),
            }
        }

        fn record(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls
                .borrow_mut()
                .push((url.to_owned(), headers.to_vec(), body.to_owned()));
            self.reply
                .borrow_mut()
                .pop_front()
                .expect("scripted response")
        }
    }

    impl Transport for Rec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.record(url, headers, "")
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.record(url, headers, body)
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.record(url, headers, body)
        }
    }

    fn sent<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn sign_out_posts_exact_route_body_and_headers() {
        let rec = Rec::new(Ok(ok(r#"{"status":true}"#)));
        let calls = rec.calls.clone();
        let mut session =
            HttpSession::new("https://account.example.test", Vec::new(), rec);

        assert_eq!(session.sign_out(), Ok(()));
        assert!(session.signed_out());
        let calls = calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "https://account.example.test/api/auth/sign-out");
        assert_eq!(calls[0].2, "{}");
        assert_eq!(sent(&calls[0].1, "content-type"), Some("application/json"));
        assert_eq!(sent(&calls[0].1, "origin"), Some("https://account.example.test"));
        let key = sent(&calls[0].1, "idempotency-key").expect("key");
        assert_eq!(key.len(), 32);
        assert!(key.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }

    #[test]
    fn sign_out_without_account_origin_posts_relative_and_repeats_locally() {
        let rec = Rec::new(Ok(ok(r#"{"status":true}"#)));
        let calls = rec.calls.clone();
        let mut session = HttpSession::new("", Vec::new(), rec);

        assert_eq!(session.account_origin(), None);
        assert_eq!(session.sign_out(), Ok(()));
        assert_eq!(session.sign_out(), Ok(()));
        let calls = calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "/api/auth/sign-out");
        assert_eq!(sent(&calls[0].1, "origin"), None);
    }

    #[test]
    fn sign_out_invalid_account_origin_falls_back_to_relative() {
        let session = HttpSession::new("not an origin", Vec::new(), Rec::new(Ok(ok("{}"))));

        assert_eq!(session.account_origin(), None);
    }

    #[test]
    fn sign_out_malformed_success_keeps_session_live() {
        let rec = Rec::new(Ok(ok(r#"{"status":false}"#)));
        let mut session = HttpSession::new("https://account.example.test", Vec::new(), rec);

        assert_eq!(
            session.sign_out(),
            Err(HttpError::Malformed(
                "malformed sign-out in Account response".into()
            ))
        );
        assert!(!session.signed_out());
    }

    #[test]
    fn sign_out_401_revokes_but_surfaces_session_expired() {
        let rec = Rec::new(Ok(TransportResponse {
            status: 401,
            body: r#"{"error":{"code":"SESSION_REVOKED","message":"revoked"}}"#.to_owned(),
        }));
        let mut session = HttpSession::new("https://account.example.test", Vec::new(), rec);

        let error = session.sign_out().expect_err("401");
        assert!(error.is_session_expired());
        assert!(session.signed_out());
    }

    #[test]
    fn sign_out_transport_failure_keeps_session_live() {
        let rec = Rec::new(Err("connection refused".to_owned()));
        let mut session = HttpSession::new("https://account.example.test", Vec::new(), rec);

        assert_eq!(
            session.sign_out(),
            Err(HttpError::Transport("connection refused".to_owned()))
        );
        assert!(!session.signed_out());
    }

    const HEALTH: &str = r#"{"client":{"apiMin":1,"apiMax":1,"schemaVersion":1,"schemaMin":1,"schemaMax":1,"writesAllowed":true}}"#;
    const HEALTH_V2: &str = r#"{"status":"ok","client":{"apiMin":2,"apiMax":2,"schemaVersion":2,"schemaMin":2,"schemaMax":2,"writesAllowed":true},"attachments":{}}"#;
    const CTX_A: &str = r#"{"data":{"valid":true,"companyId":"co-a","companySlug":"a","companyName":"A Co","options":[{"id":"as-a","role":"employee","branchSlug":"hq","departmentSlug":"ops","modules":[]}],"selection":{"assignmentId":"as-a","revision":7,"assignmentVersion":3},"context":{"iam":{"permissions":["alpha.read"]},"modules":[],"sections":[],"expiresAt":1893456000000}}}"#;
    const CTX_B: &str = r#"{"data":{"valid":true,"companyId":"co-b","companySlug":"b","companyName":"B Co","options":[{"id":"as-b","role":"reviewer","branchSlug":"north","departmentSlug":"ops","modules":[]}],"selection":{"assignmentId":"as-b","revision":11,"assignmentVersion":2},"context":{"iam":{"permissions":["bravo.read"]},"modules":[],"sections":[],"expiresAt":1893456000000}}}"#;
    const PAGE_A: &str = r#"{"data":{"items":[{"id":"n-a","category":"work","message":"A row","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"t","sourceId":"n-a"}],"nextCursor":null,"hasMore":false}}"#;
    const PAGE_B: &str = r#"{"data":{"items":[{"id":"n-b","category":"work","message":"B row","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"t","sourceId":"n-b"}],"nextCursor":null,"hasMore":false}}"#;

    #[test]
    fn context_conflict_poisons_header_and_rows_and_blocks_writes() {
        let conflict = TransportResponse {
            status: 409,
            body: r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"changed"}}"#.to_owned(),
        };
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A),
            ok(HEALTH),
            conflict,
            TransportResponse {
                status: 500,
                body: String::new(),
            },
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert_eq!(inbox.items().len(), 1);
        assert_eq!(inbox.company_id(), Some("co-a"));

        let error = inbox.refresh().unwrap_err();
        assert!(
            error.to_string().contains("WORK_CONTEXT_CHANGED"),
            "{error}"
        );
        assert!(inbox.context_conflict());
        assert!(inbox.items().is_empty());
        assert!(inbox.work_context().is_none());
        assert!(inbox.context().is_none());
        assert_eq!(calls.borrow().len(), 7);

        assert!(inbox.complete(1).is_err());
        assert!(inbox.save_preference(Some("x"), 1).is_err());
        assert!(inbox.fetch_preference().is_err());
        assert_eq!(calls.borrow().len(), 7);

        inbox
            .transport
            .queue
            .borrow_mut()
            .extend([ok(CTX_A), ok(HEALTH), ok(PAGE_A)]);
        inbox.fetch_work_context().unwrap();
        inbox.refresh().unwrap();
        assert!(!inbox.context_conflict());
        assert_eq!(inbox.items().len(), 1);
        assert_eq!(inbox.company_id(), Some("co-a"));
    }

    #[test]
    fn stamp_change_clears_loaded_rows_before_the_new_header_pairs() {
        let (seq, _calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A),
            ok(CTX_B),
            ok(HEALTH),
            ok(PAGE_B),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert_eq!(inbox.items()[0].title, "A row");

        inbox.fetch_work_context().unwrap();
        assert_eq!(inbox.company_id(), Some("co-b"));
        assert!(inbox.items().is_empty());

        inbox.refresh().unwrap();
        assert_eq!(inbox.items()[0].title, "B row");
    }

    #[test]
    fn set_context_switch_clears_rows_and_held_work_before_any_send() {
        let (seq, calls) = Seq::new(vec![ok(HEALTH), ok(CTX_A), ok(HEALTH), ok(PAGE_A)]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert_eq!(inbox.company_id(), Some("co-a"));
        assert_eq!(inbox.items().len(), 1);

        inbox.set_context(crate::Context::new("co-b", "as-b", 11, 2, None, None));
        assert!(inbox.items().is_empty());
        assert!(inbox.work_context().is_none());
        assert_eq!(inbox.company_id(), None);
        let sent = calls.borrow().len();
        assert!(inbox.complete(1).is_err());
        assert_eq!(calls.borrow().len(), sent);

        inbox
            .transport
            .queue
            .borrow_mut()
            .extend([ok(HEALTH), ok(PAGE_B)]);
        inbox.refresh().unwrap();
        assert_eq!(inbox.items()[0].title, "B row");
    }

    #[test]
    fn set_context_same_stamp_retains_loaded_rows() {
        let (seq, _calls) = Seq::new(vec![ok(HEALTH), ok(CTX_A), ok(HEALTH), ok(PAGE_A)]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();

        inbox.set_context(crate::Context::new("co-a", "as-a", 99, 3, None, None));
        assert_eq!(inbox.items().len(), 1);
        assert_eq!(inbox.company_id(), Some("co-a"));
    }

    #[test]
    fn set_context_none_clears_rows_stamped_under_the_old_context() {
        let (seq, _calls) = Seq::new(vec![ok(HEALTH), ok(CTX_A), ok(HEALTH), ok(PAGE_A)]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert_eq!(inbox.items().len(), 1);

        inbox.set_context(None);
        assert!(inbox.items().is_empty());
        assert!(inbox.work_context().is_none());
    }

    #[test]
    fn complete_never_posts_rows_stamped_for_another_context() {
        let (seq, calls) = Seq::new(vec![ok(HEALTH), ok(CTX_A), ok(HEALTH), ok(PAGE_A)]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert_eq!(inbox.items().len(), 1);

        inbox.context = crate::Context::new("co-b", "as-b", 11, 2, None, None);
        let sent = calls.borrow().len();
        let error = inbox.complete(1).unwrap_err();
        assert!(error.contains("changed work context"), "{error}");
        assert_eq!(calls.borrow().len(), sent);
        assert!(!inbox.items()[0].done);
    }

    #[test]
    fn valid_work_for_another_company_without_a_stamp_drops_held_headers() {
        let (seq, _calls) = Seq::new(vec![ok(HEALTH), ok(PAGE_A)]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq)
            .with_context(crate::Context::new("co-a", "as-a", 7, 3, None, None).unwrap());
        inbox.refresh().unwrap();
        assert_eq!(inbox.items().len(), 1);
        assert!(inbox.context().is_some());

        inbox.transport.queue.borrow_mut().push_back(ok(
            r#"{"data":{"valid":true,"companyId":"co-b","companySlug":"b","options":[{"id":"as-b","role":"reviewer","modules":[]}]}}"#,
        ));
        let work = inbox.fetch_work_context().unwrap();
        assert!(work.valid());
        assert_eq!(work.company_id(), Some("co-b"));
        assert!(inbox.context().is_none());
        assert!(inbox.items().is_empty());
    }

    #[test]
    fn trait_context_mirrors_the_held_stamp_through_set_context() {
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), Stub);
        assert_eq!(InboxPort::context(&inbox), None);
        let held = Context::new("co-a", "as-a", 7, 3, None, None).unwrap();
        inbox = inbox.with_context(held.clone());
        assert_eq!(InboxPort::context(&inbox), Some(&held));
        assert_eq!(InboxPort::context(&inbox), inbox.context());
        let revised = Context::new("co-a", "as-a", 8, 3, None, None).unwrap();
        inbox.set_context(Some(revised.clone()));
        assert_eq!(InboxPort::context(&inbox), Some(&revised));
        inbox.set_context(None);
        assert_eq!(InboxPort::context(&inbox), None);
        assert_eq!(inbox.context(), None);
    }

    #[test]
    fn read_retry_succeeds_under_fresh_context_without_replaying_writes() {
        let conflict = || TransportResponse {
            status: 409,
            body: r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"changed"}}"#.to_owned(),
        };
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A),
            ok(HEALTH),
            conflict(),
            ok(HEALTH),
            ok(CTX_B),
            ok(PAGE_B),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert_eq!(inbox.items()[0].title, "A row");

        inbox.refresh().unwrap();

        assert!(!inbox.context_conflict());
        assert_eq!(inbox.company_id(), Some("co-b"));
        assert_eq!(inbox.items().len(), 1);
        assert_eq!(inbox.items()[0].title, "B row");
        assert_eq!(calls.borrow().len(), 9);
        assert!(!calls.borrow().iter().any(|url| url.contains("/state")));
    }

    #[test]
    fn write_conflict_never_replays_and_pending_is_preserved() {
        let conflict = || TransportResponse {
            status: 409,
            body: r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"changed"}}"#.to_owned(),
        };
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A),
            ok(HEALTH),
            TransportResponse {
                status: 500,
                body: r#"{"error":{"code":"SERVER_ERROR","message":"boom"}}"#.to_owned(),
            },
            ok(HEALTH),
            conflict(),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();

        assert!(inbox.complete(1).is_err());
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(inbox.pending[0].key, "erpx-client-n-a");

        let error = inbox.refresh().unwrap_err();
        assert!(
            error.to_string().contains("WORK_CONTEXT_CHANGED"),
            "{error}"
        );
        assert!(inbox.context_conflict());
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(inbox.pending[0].wire_id, "n-a");
        assert_eq!(inbox.pending[0].key, "erpx-client-n-a");
        assert_eq!(calls.borrow().len(), 8);

        inbox.transport.queue.borrow_mut().extend([ok(CTX_B)]);
        inbox.fetch_work_context().unwrap();
        assert_eq!(inbox.company_id(), Some("co-b"));

        let error = inbox.flush_pending().unwrap_err();
        assert!(
            error.to_string().contains("changed work context"),
            "{error}"
        );
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(calls.borrow().len(), 9);
    }

    #[test]
    fn preference_read_retries_once_after_fresh_bootstrap() {
        let conflict = || TransportResponse {
            status: 409,
            body: r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"changed"}}"#.to_owned(),
        };
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            conflict(),
            ok(HEALTH),
            ok(CTX_B),
            ok(r#"{"data":{"sectionId":"inbox","revision":3}}"#),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();

        let preference = inbox.fetch_preference().unwrap().unwrap();

        assert_eq!(preference.section_id(), Some("inbox"));
        assert_eq!(preference.revision(), 3);
        assert_eq!(inbox.company_id(), Some("co-b"));
        assert_eq!(calls.borrow().len(), 6);
        assert!(!calls.borrow().iter().any(|url| url.contains("/state")));
    }

    #[test]
    fn company_required_skips_redundant_bootstrap_retry_and_poisons() {
        for code in ["COMPANY_REQUIRED", "COMPANY_CONTEXT_REQUIRED"] {
            let typed = HttpError::Status {
                status: 409,
                code: code.to_owned(),
                message: "choose".into(),
            };
            assert!(typed.is_company_required(), "{code}");
            assert!(typed.is_context_conflict(), "{code}");
            let changed = HttpError::Status {
                status: 409,
                code: "WORK_CONTEXT_CHANGED".into(),
                message: "changed".into(),
            };
            assert!(!changed.is_company_required());
            assert!(changed.is_context_conflict());
            let other = HttpError::Status {
                status: 409,
                code: "REVISION_CONFLICT".into(),
                message: "stale".into(),
            };
            assert!(!other.is_company_required());
            assert!(!other.is_context_conflict());

            let required = TransportResponse {
                status: 409,
                body: format!(
                    "{{\"error\":{{\"code\":\"{code}\",\"message\":\"choose a company\"}}}}"
                ),
            };
            let (seq, calls) = Seq::new(vec![ok(HEALTH), ok(CTX_A), required]);
            let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
            inbox.bootstrap().unwrap().unwrap();
            assert_eq!(inbox.company_id(), Some("co-a"));

            let error = inbox.fetch_preference().unwrap_err();

            assert!(error.is_company_required(), "{code}: {error}");
            assert!(error.is_context_conflict(), "{code}: {error}");
            assert!(error.to_string().contains(code), "{error}");
            assert_eq!(calls.borrow().len(), 3, "{code}");
            assert!(inbox.context_conflict(), "{code}");
            assert_eq!(inbox.context(), None, "{code}");
            assert_eq!(inbox.work_context(), None, "{code}");
            assert_eq!(inbox.company_id(), None, "{code}");
            assert!(inbox.save_preference(Some("inbox"), 1).is_err(), "{code}");
            assert_eq!(calls.borrow().len(), 3, "{code}");
        }
    }

    #[test]
    fn load_more_discards_stale_cursor_and_retries_first_page() {
        let conflict = || TransportResponse {
            status: 409,
            body: r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"changed"}}"#.to_owned(),
        };
        const PAGE_A_MORE: &str = r#"{"data":{"items":[{"id":"n-a","category":"work","message":"A row","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"t","sourceId":"n-a"}],"nextCursor":"c1","hasMore":true}}"#;
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A_MORE),
            ok(HEALTH),
            conflict(),
            ok(HEALTH),
            ok(CTX_B),
            ok(PAGE_B),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert!(inbox.has_more());

        assert_eq!(inbox.load_more().unwrap(), 1);

        assert_eq!(inbox.company_id(), Some("co-b"));
        assert_eq!(inbox.items().len(), 1);
        assert_eq!(inbox.items()[0].title, "B row");
        assert_eq!(calls.borrow().len(), 9);
        assert!(calls.borrow()[8].ends_with("/notifications?limit=100&view=all"));
    }

    #[test]
    fn load_more_after_window_switch_discards_stale_cursor_and_fetches_first_page() {
        const PAGE_A_MORE: &str = r#"{"data":{"items":[{"id":"n-a","category":"work","message":"A row","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"t","sourceId":"n-a"}],"nextCursor":"c1","hasMore":true}}"#;
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A_MORE),
            ok(HEALTH),
            ok(PAGE_B),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert!(inbox.has_more());

        inbox.context = crate::Context::new("co-b", "as-b", 11, 2, None, None);
        assert_eq!(inbox.load_more().unwrap(), 1);

        assert_eq!(inbox.items().len(), 1);
        assert_eq!(inbox.items()[0].title, "B row");
        assert_eq!(inbox.held_stamp(), Some(("co-b".to_owned(), "as-b".to_owned())));
        assert!(!calls.borrow().iter().any(|url| url.contains("cursor=c1")));
        assert!(calls.borrow()[5].ends_with("/notifications?limit=100&view=all"));
    }

    #[test]
    fn refresh_rejects_scope_mismatch_and_contradictory_page_without_mutation() {
        let bad_company = r#"{"data":{"companyId":"co-b","items":[{"id":"n-a","category":"work","message":"A row","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"t","sourceId":"n-a"}],"nextCursor":null,"hasMore":false}}"#;
        let bad_branch = r#"{"data":{"items":[{"id":"n-a","category":"work","message":"A row","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"t","sourceId":"n-a","branchSlug":"north"}],"nextCursor":null,"hasMore":false}}"#;
        let contradictory = r#"{"data":{"items":[{"id":"n-a","category":"work","message":"A row","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"t","sourceId":"n-a"},{"id":"n-a","category":"work","message":"Other","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"t","sourceId":"n-a"}],"nextCursor":null,"hasMore":false}}"#;
        let (seq, _calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A),
            ok(HEALTH),
            ok(bad_company),
            ok(HEALTH),
            ok(bad_branch),
            ok(HEALTH),
            ok(contradictory),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert_eq!(inbox.items().len(), 1);

        for want in [
            "inbox company mismatch",
            "inbox branch mismatch",
            "inbox contradictory duplicate item id",
        ] {
            let error = inbox.refresh().unwrap_err();
            assert!(error.to_string().contains(want), "{error}");
            assert_eq!(inbox.items().len(), 1);
            assert_eq!(inbox.items()[0].title, "A row");
            assert_eq!(inbox.wire_id(1), Some("n-a"));
        }
    }

    #[test]
    fn load_more_rejects_contradictory_duplicate_across_pages_without_mutation() {
        const PAGE_A_MORE: &str = r#"{"data":{"items":[{"id":"n-a","category":"work","message":"A row","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"t","sourceId":"n-a"}],"nextCursor":"c1","hasMore":true}}"#;
        let contradictory = r#"{"data":{"items":[{"id":"n-c","category":"work","message":"C row","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"t","sourceId":"n-c"},{"id":"n-a","category":"work","message":"Other","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"t","sourceId":"n-a"}],"nextCursor":"c2","hasMore":false}}"#;
        let (seq, _calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A_MORE),
            ok(HEALTH),
            ok(contradictory),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert!(inbox.has_more());

        let error = inbox.load_more().unwrap_err();
        assert!(
            error.to_string().contains("inbox contradictory duplicate item id"),
            "{error}"
        );
        assert_eq!(inbox.items().len(), 1);
        assert_eq!(inbox.items()[0].title, "A row");
        assert_eq!(inbox.next_cursor(), Some("c1"));
        assert!(inbox.has_more());
    }

    #[test]
    fn load_more_preserves_exact_duplicate_across_pages() {
        const PAGE_A_MORE: &str = r#"{"data":{"items":[{"id":"n-a","category":"work","message":"A row","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"t","sourceId":"n-a"}],"nextCursor":"c1","hasMore":true}}"#;
        let exact = r#"{"data":{"items":[{"id":"n-a","category":"work","message":"A row","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"t","sourceId":"n-a"},{"id":"n-b","category":"work","message":"B row","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"t","sourceId":"n-b"}],"nextCursor":null,"hasMore":false}}"#;
        let (seq, _calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A_MORE),
            ok(HEALTH),
            ok(exact),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();

        assert_eq!(inbox.load_more().unwrap(), 1);
        assert_eq!(inbox.items().len(), 2);
        assert_eq!(inbox.items()[0].title, "A row");
        assert_eq!(inbox.items()[1].title, "B row");
        assert!(!inbox.has_more());
    }

    fn health(api_min: i64, api_max: i64, writes: bool) -> TransportResponse {
        ok(&format!(
            r#"{{"client":{{"apiMin":{api_min},"apiMax":{api_max},"schemaVersion":1,"schemaMin":1,"schemaMax":1,"writesAllowed":{writes}}}}}"#
        ))
    }

    #[test]
    fn probe_negotiation_allows_overlap_and_blocks_incompatible() {
        let current = evaluate_probe(&health(1, 1, true));
        assert!(current.compatible);
        assert!(current.allows_writes());

        let widened = evaluate_probe(&health(0, 1, true));
        assert!(widened.compatible);
        assert!(widened.allows_writes());

        let silent = evaluate_probe(&health(1, 1, false));
        assert!(silent.compatible);
        assert!(!silent.allows_writes());

        let future = evaluate_probe(&health(2, 3, true));
        assert!(!future.compatible);
        assert!(!future.allows_writes());
        assert!(
            future.reason.contains("does not overlap"),
            "{}",
            future.reason
        );

        let retired = evaluate_probe(&health(0, 0, true));
        assert!(!retired.compatible);
        assert!(!retired.allows_writes());
    }

    #[test]
    fn blocked_probe_prevents_preference_write_without_post() {
        let (seq, calls) = Seq::new(vec![health(1, 1, false)]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());

        let error = inbox.save_preference(Some("inbox"), 1).unwrap_err();

        assert!(
            error.to_string().contains("writes are not allowed"),
            "{error}"
        );
        assert_eq!(calls.borrow().len(), 1);
        assert!(calls.borrow()[0].ends_with("/api/health"));
        assert_eq!(*inbox.transport.posts.borrow(), 0);
    }

    #[test]
    fn pending_write_never_replays_when_probe_blocks_writes() {
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A),
            ok(HEALTH),
            TransportResponse {
                status: 500,
                body: r#"{"error":{"code":"SERVER_ERROR","message":"boom"}}"#.to_owned(),
            },
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert!(inbox.complete(1).is_err());
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(calls.borrow().len(), 6);

        inbox.store_probe(
            ClientProbe {
                compatible: true,
                writes_allowed: false,
                reason: "server api downgrade: negotiated 0, writes disabled".into(),
            },
            ProbeOutcome::Denied,
        );

        let error = inbox.flush_pending().unwrap_err();
        assert!(error.to_string().contains("downgrade"), "{error}");
        let retry = inbox.retry_pending(1).unwrap_err();
        assert!(retry.to_string().contains("downgrade"), "{retry}");
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(inbox.pending[0].wire_id, "n-a");
        assert_eq!(calls.borrow().len(), 6);
    }

    #[test]
    fn unprobed_preference_write_probes_first_and_posts() {
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(r#"{"data":{"sectionId":"inbox","revision":2}}"#),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());

        let saved = inbox.save_preference(Some("inbox"), 1).unwrap();

        assert_eq!(saved.section_id(), Some("inbox"));
        assert!(inbox.probe().is_some_and(|probe| probe.allows_writes()));
        assert_eq!(calls.borrow().len(), 2);
        assert!(calls.borrow()[0].ends_with("/api/health"));
        assert!(calls.borrow()[1].ends_with("/workspace-preference"));
    }

    #[test]
    fn unprobed_preference_write_denies_unknown_contract_without_post() {
        for (body, reason) in [
            (health(2, 3, true).body, "does not overlap"),
            ("not json".to_owned(), "version unverified"),
        ] {
            let (seq, calls) = Seq::new(vec![TransportResponse { status: 200, body }]);
            let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq)
                .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());

            let error = inbox.save_preference(Some("inbox"), 1).unwrap_err();

            assert!(error.to_string().contains(reason), "{error}");
            assert_eq!(calls.borrow().len(), 1);
            assert!(calls.borrow()[0].ends_with("/api/health"));
            assert!(!inbox.probe().is_some_and(|probe| probe.allows_writes()));
        }
    }

    #[test]
    fn load_more_denies_fetch_under_incompatible_probe() {
        let (seq, calls) = Seq::new(vec![]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.store_probe(
            ClientProbe {
                compatible: false,
                writes_allowed: false,
                reason: "client api 1..1 does not overlap server api 2..3".into(),
            },
            ProbeOutcome::Denied,
        );

        let error = inbox.load_more().unwrap_err();

        assert!(error.to_string().contains("does not overlap"), "{error}");
        assert!(calls.borrow().is_empty());
    }

    #[test]
    fn second_version_server_refuses_writes_with_zero_posts() {
        let (seq, calls) = Seq::new(vec![ok(HEALTH_V2)]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        let error = inbox.refresh().unwrap_err();
        assert!(matches!(&error, HttpError::Blocked(_)), "{error}");
        assert!(
            error
                .to_string()
                .contains("client api 1..1 does not overlap server api 2..2"),
            "{error}"
        );
        assert_eq!(*inbox.transport.posts.borrow(), 0);
        assert_eq!(calls.borrow().len(), 1);
        assert!(calls.borrow()[0].ends_with("/api/health"));

        let (seq, calls) = Seq::new(vec![ok(HEALTH_V2)]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());
        let error = inbox.save_preference(Some("inbox"), 1).unwrap_err();
        assert!(
            error.to_string().contains("does not overlap server api 2..2"),
            "{error}"
        );
        assert_eq!(*inbox.transport.posts.borrow(), 0);
        assert_eq!(calls.borrow().len(), 1);
        assert!(calls.borrow()[0].ends_with("/api/health"));

        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A),
            ok(HEALTH_V2),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        let error = inbox.refresh().unwrap_err();
        assert!(
            error.to_string().contains("does not overlap server api 2..2"),
            "{error}"
        );
        let error = inbox.complete(1).unwrap_err();
        assert!(
            error.to_string().contains("does not overlap server api 2..2"),
            "{error}"
        );
        assert_eq!(*inbox.transport.posts.borrow(), 0);
        assert_eq!(calls.borrow().len(), 5);
        assert!(!inbox.items()[0].done);
        assert!(inbox.pending_completions().is_empty());

        let schema = evaluate_probe(&ok(
            r#"{"client":{"apiMin":1,"apiMax":1,"schemaVersion":9,"schemaMin":1,"schemaMax":1,"writesAllowed":true}}"#,
        ));
        assert!(!schema.compatible);
        assert!(!schema.allows_writes());
        assert!(
            schema.reason.contains("outside supported range"),
            "{}",
            schema.reason
        );
    }

    #[test]
    fn selection_assignment_absent_from_options_is_malformed() {
        let error = parse_work_context(
            r#"{"data":{"valid":true,"companyId":"co-a","options":[{"id":"as-a","modules":[]}],"selection":{"assignmentId":"as-x","revision":1,"assignmentVersion":1}}}"#,
        )
        .unwrap_err();
        assert!(error.to_string().contains("not among options"), "{error}");
    }

    #[test]
    fn parse_error_preserves_wire_extraction_and_http_fallbacks() {
        assert_eq!(
            parse_error(r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"changed"}}"#),
            ("WORK_CONTEXT_CHANGED".to_owned(), "changed".to_owned())
        );
        assert_eq!(
            parse_error(
                r#"{"error":{"code":"SERVER_ERROR","message":"\u0e20\u0e32\u0e29\u0e32\u0e44\u0e17\u0e22"}}"#
            ),
            (
                "SERVER_ERROR".to_owned(),
                "\u{0e20}\u{0e32}\u{0e29}\u{0e32}\u{0e44}\u{0e17}\u{0e22}".to_owned()
            )
        );
        assert_eq!(
            parse_error("not json"),
            (
                "HTTP_ERROR".to_owned(),
                "request failed with status body: not json".to_owned()
            )
        );
        assert_eq!(
            parse_error("{}"),
            (
                "HTTP_ERROR".to_owned(),
                "request failed with status body: {}".to_owned()
            )
        );
        assert_eq!(
            parse_error(r#"{"error":{}}"#),
            ("HTTP_ERROR".to_owned(), "request failed".to_owned())
        );
        assert_eq!(
            parse_error(r#"{"error":{"code":123,"message":"m"}}"#),
            ("HTTP_ERROR".to_owned(), "m".to_owned())
        );
        assert_eq!(
            parse_error(r#"{"error":{"code":"ONLY_CODE"}}"#),
            ("ONLY_CODE".to_owned(), "request failed".to_owned())
        );
        assert_eq!(
            parse_error("{\"error\":{\"code\":\"WORK_CONTEXT_CHANGED\",\"message\":\"a\tb\"}}"),
            ("WORK_CONTEXT_CHANGED".to_owned(), "a\tb".to_owned())
        );
        assert_eq!(
            parse_error(
                r#"{"error":{"code":"FIRST","code":"WORK_CONTEXT_CHANGED","message":"m"}}"#
            ),
            (
                "HTTP_ERROR".to_owned(),
                "request failed with status body: {\"error\":{\"code\":\"FIRST\",\"code\":\"WORK_CONTEXT_CHANGED\",\"message\":\"m\"}}"
                    .to_owned()
            )
        );
        assert_eq!(
            parse_error(
                r#"{"error":{"code":"FIRST","\u0063ode":"WORK_CONTEXT_CHANGED","message":"m"}}"#
            ),
            (
                "HTTP_ERROR".to_owned(),
                "request failed with status body: {\"error\":{\"code\":\"FIRST\",\"\\u0063ode\":\"WORK_CONTEXT_CHANGED\",\"message\":\"m\"}}"
                    .to_owned()
            )
        );
    }

    #[test]
    fn ensure_ok_keeps_session_and_conflict_classification_from_wire_code() {
        let expired = TransportResponse {
            status: 401,
            body: "not json".to_owned(),
        };
        let error = ensure_ok(&expired).unwrap_err();
        assert!(matches!(
            error,
            HttpError::SessionExpired { status: 401, .. }
        ));
        assert_eq!(
            error.to_string(),
            "http 401 HTTP_ERROR: request failed with status body: not json"
        );
        let coded = TransportResponse {
            status: 403,
            body: r#"{"error":{"code":"SESSION_EXPIRED"}}"#.to_owned(),
        };
        assert!(matches!(
            ensure_ok(&coded),
            Err(HttpError::SessionExpired { .. })
        ));
        let revoked = TransportResponse {
            status: 403,
            body: r#"{"error":{"code":"SESSION_REVOKED"}}"#.to_owned(),
        };
        assert!(matches!(
            ensure_ok(&revoked),
            Err(HttpError::SessionExpired { .. })
        ));
        let conflict = TransportResponse {
            status: 409,
            body: r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"changed"}}"#.to_owned(),
        };
        assert!(ensure_ok(&conflict).unwrap_err().is_context_conflict());
        for code in ["COMPANY_REQUIRED", "COMPANY_CONTEXT_REQUIRED"] {
            let body = [
                "{\"error\":{\"code\":\"",
                code,
                "\",\"message\":\"changed\"}}",
            ]
            .concat();
            let response = TransportResponse { status: 409, body };
            assert!(
                ensure_ok(&response).unwrap_err().is_context_conflict(),
                "{code}"
            );
        }
        let revision = TransportResponse {
            status: 409,
            body: r#"{"error":{"code":"REVISION_CONFLICT","message":"stale revision"}}"#.to_owned(),
        };
        let error = ensure_ok(&revision).unwrap_err();
        assert!(!error.is_context_conflict());
        assert!(!error.is_session_expired());
        let expired409 = TransportResponse {
            status: 409,
            body: r#"{"error":{"code":"SESSION_EXPIRED","message":"expired"}}"#.to_owned(),
        };
        let error = ensure_ok(&expired409).unwrap_err();
        assert!(matches!(
            error,
            HttpError::SessionExpired { status: 409, .. }
        ));
        assert!(!error.is_context_conflict());
        let auth_conflict = TransportResponse {
            status: 401,
            body: r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"changed"}}"#.to_owned(),
        };
        let error = ensure_ok(&auth_conflict).unwrap_err();
        assert!(error.is_session_expired());
        assert!(!error.is_context_conflict());
        let tabbed = TransportResponse {
            status: 409,
            body: "{\"error\":{\"code\":\"WORK_CONTEXT_CHANGED\",\"message\":\"a\tb\"}}".to_owned(),
        };
        assert!(ensure_ok(&tabbed).unwrap_err().is_context_conflict());
    }

    #[test]
    fn holding_and_cursor_segments_cannot_inject_path_or_query() {
        let page = r#"{"data":{"items":[],"nextCursor":"c/d?e&f%+ \u0e01","hasMore":true}}"#;
        let (seq, calls) = Seq::new(vec![ok(HEALTH), ok(page), ok(HEALTH), ok(PAGE_B)]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "a/b?x=1#y%+", Vec::new(), seq);
        inbox.refresh().unwrap();
        assert_eq!(inbox.load_more().unwrap(), 1);
        assert_eq!(
            calls.borrow()[1],
            "https://acme.example.test/api/v1/holdings/a%2Fb%3Fx%3D1%23y%25%2B/inbox/notifications?limit=100&view=all"
        );
        assert_eq!(
            calls.borrow()[3],
            "https://acme.example.test/api/v1/holdings/a%2Fb%3Fx%3D1%23y%25%2B/inbox/notifications?limit=100&view=all&cursor=c%2Fd%3Fe%26f%25%2B%20%E0%B8%81"
        );
    }

    #[test]
    fn fetch_view_all_loads_read_rows_across_cursor_pages() {
        const OPEN_READ: &str = r#"{"data":{"items":[{"id":"n-open","category":"work","message":"Open row","createdAt":2,"readAt":null,"archivedAt":null,"sourceType":"t","sourceId":"n-open"},{"id":"n-read","category":"work","message":"Read row","createdAt":1,"readAt":1710000100,"archivedAt":null,"sourceType":"t","sourceId":"n-read"}],"nextCursor":"c-read","hasMore":true}}"#;
        const READ_MORE: &str = r#"{"data":{"items":[{"id":"n-read-2","category":"work","message":"Read later","createdAt":3,"readAt":1710000200,"archivedAt":null,"sourceType":"t","sourceId":"n-read-2"}],"nextCursor":null,"hasMore":false}}"#;
        let (seq, calls) = Seq::new(vec![ok(HEALTH), ok(OPEN_READ), ok(HEALTH), ok(READ_MORE)]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.refresh().unwrap();
        assert_eq!(inbox.items().len(), 2);
        assert!(!inbox.items()[0].done);
        assert!(inbox.items()[1].done);
        assert_eq!(
            inbox.counts(),
            Counts {
                loaded: 2,
                open: 1,
                done: 1,
                total_known: None,
            }
        );
        assert!(inbox.has_more());
        assert_eq!(
            calls.borrow()[1],
            "https://acme.example.test/api/v1/holdings/acme/inbox/notifications?limit=100&view=all"
        );
        assert_eq!(inbox.load_more().unwrap(), 1);
        assert_eq!(inbox.items().len(), 3);
        assert!(!inbox.items()[0].done);
        assert!(inbox.items()[1].done);
        assert!(inbox.items()[2].done);
        assert_eq!(
            inbox.counts(),
            Counts {
                loaded: 3,
                open: 1,
                done: 2,
                total_known: Some(3),
            }
        );
        assert!(!inbox.has_more());
        assert_eq!(
            calls.borrow()[3],
            "https://acme.example.test/api/v1/holdings/acme/inbox/notifications?limit=100&view=all&cursor=c-read"
        );
    }

    #[test]
    fn notification_id_segment_cannot_inject_path_or_query() {
        let page = r#"{"data":{"items":[{"id":"n/a?b%+","category":"work","message":"Row","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"t","sourceId":"x"}],"nextCursor":null,"hasMore":false}}"#;
        let receipt = r#"{"data":{"id":"n/a?b%+","readAt":1710000200,"archivedAt":null}}"#;
        let (seq, calls) = Seq::new(vec![ok(HEALTH), ok(page), ok(HEALTH), ok(receipt)]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());
        inbox.refresh().unwrap();
        inbox.complete(1).unwrap();
        assert_eq!(
            calls.borrow()[3],
            "https://acme.example.test/api/v1/holdings/acme/inbox/notifications/n%2Fa%3Fb%25%2B/state"
        );
    }

    #[test]
    fn rejected_and_malformed_receipts_never_mark_done() {
        let cases: Vec<TransportResponse> = vec![
            TransportResponse {
                status: 403,
                body: r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#.to_owned(),
            },
            ok(r#"{"data":{"readAt":1710000200,"archivedAt":null}}"#),
            ok(r#"{"data":{"id":7,"readAt":1710000200,"archivedAt":null}}"#),
            ok(r#"{"data":{"id":"n-a","archivedAt":null}}"#),
            ok(r#"{"data":{"id":"n-a","readAt":null,"archivedAt":null}}"#),
            ok(r#"{"data":{"id":"n-a","readAt":1710000200.5,"archivedAt":null}}"#),
            ok(r#"{"data":{"id":"n-a","readAt":"soon","archivedAt":null}}"#),
            ok(r#"{"data":{"id":"n-a","readAt":1710000200}}"#),
            ok(r#"{"data":{"id":"n-a","readAt":1710000200,"archivedAt":"soon"}}"#),
            ok(r#"{"data":"n-a"}"#),
        ];
        for case in cases {
            let (seq, _calls) = Seq::new(vec![ok(HEALTH), ok(PAGE_A), ok(HEALTH), case]);
            let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq)
                .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());
            inbox.refresh().unwrap();

            assert!(inbox.complete(1).is_err());
            assert!(!inbox.items()[0].done);
            assert_eq!(inbox.pending_completions(), vec![1]);

            inbox.transport.queue.borrow_mut().extend([
                ok(HEALTH),
                ok(r#"{"data":{"id":"n-a","readAt":1710000200,"archivedAt":null}}"#),
            ]);
            assert_eq!(inbox.retry_pending(1), Ok(()));
            assert!(inbox.items()[0].done);
            assert!(inbox.pending_completions().is_empty());
        }
    }

    struct Spy {
        queue: RefCell<VecDeque<TransportResponse>>,
        seen: Seens,
    }

    impl Spy {
        fn new(
            bodies: Vec<TransportResponse>,
        ) -> (Self, Seens) {
            let seen = Rc::new(RefCell::new(Vec::new()));
            (
                Self {
                    queue: RefCell::new(bodies.into()),
                    seen: seen.clone(),
                },
                seen,
            )
        }

        fn take(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.seen
                .borrow_mut()
                .push((url.to_owned(), headers.to_owned()));
            Ok(self
                .queue
                .borrow_mut()
                .pop_front()
                .expect("scripted response"))
        }
    }

    impl Transport for Spy {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.take(url, headers)
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            self.take(url, headers)
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            self.take(url, headers)
        }
    }

    fn header_values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
        headers
            .iter()
            .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
            .collect()
    }

    #[test]
    fn requested_company_helper_is_single_and_validated() {
        let mut headers = vec![("content-type".to_owned(), "application/json".to_owned())];
        with_requested_company(&mut headers, Some("beacon-co".to_owned()));
        assert_eq!(headers.len(), 2);
        assert_eq!(
            headers[1],
            ("x-erpx-requested-company".to_owned(), "beacon-co".to_owned())
        );
        with_requested_company(&mut headers, Some("acme-co".to_owned()));
        assert_eq!(headers.len(), 2);
        with_requested_company(&mut headers, Some("bad\nco".to_owned()));
        assert_eq!(headers.len(), 2);
        let mut empty: Vec<(String, String)> = Vec::new();
        with_requested_company(&mut empty, None);
        assert!(empty.is_empty());
    }

    #[test]
    fn selector_is_sent_on_context_fetch_before_context_is_held() {
        let (spy, seen) = Spy::new(vec![ok(CTX_A)]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy)
            .with_requested_company(Some("beacon-co".to_owned()));
        inbox.fetch_work_context().unwrap();
        let seen = seen.borrow();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].0.ends_with("/field-service/work-roles/context"));
        assert_eq!(
            header_values(&seen[0].1, "x-erpx-requested-company"),
            vec!["beacon-co"]
        );
        assert!(header_values(&seen[0].1, "x-erpx-context-company").is_empty());
    }

    #[test]
    fn no_selector_means_no_requested_company_header() {
        let (spy, seen) = Spy::new(vec![ok(CTX_A)]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy);
        inbox.fetch_work_context().unwrap();
        let seen = seen.borrow();
        assert_eq!(
            header_values(&seen[0].1, "x-erpx-requested-company"),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn held_context_suppresses_stale_selector() {
        let (spy, seen) = Spy::new(vec![ok(CTX_A)]);
        let context = Context::new("co-a", "as-a", 7, 3, None, None).unwrap();
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy)
            .with_requested_company(Some("stale-co".to_owned()))
            .with_context(context);
        inbox.fetch_work_context().unwrap();
        let seen = seen.borrow();
        assert_eq!(
            header_values(&seen[0].1, "x-erpx-requested-company"),
            Vec::<&str>::new()
        );
        assert_eq!(
            header_values(&seen[0].1, "x-erpx-context-company"),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn invalid_selector_is_never_sent() {
        for selector in ["bad\nco", " acme-co", "acme-co ", "", "café"] {
            let (spy, seen) = Spy::new(vec![ok(CTX_A)]);
            let mut inbox =
                HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy)
                    .with_requested_company(Some(selector.to_owned()));
            inbox.fetch_work_context().unwrap();
            let seen = seen.borrow();
            assert!(
                header_values(&seen[0].1, "x-erpx-requested-company").is_empty(),
                "{selector:?}"
            );
        }
        let long = "a".repeat(201);
        let (spy, seen) = Spy::new(vec![ok(CTX_A)]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy)
            .with_requested_company(Some(long));
        inbox.fetch_work_context().unwrap();
        let seen = seen.borrow();
        assert!(header_values(&seen[0].1, "x-erpx-requested-company").is_empty());
    }

    #[test]
    fn caller_supplied_requested_company_is_replaced_by_the_derived_one() {
        let (spy, seen) = Spy::new(vec![ok(CTX_A)]);
        let headers = vec![(
            "X-ERPX-Requested-Company".to_owned(),
            "caller-co".to_owned(),
        )];
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", headers, spy)
            .with_requested_company(Some("beacon-co".to_owned()));
        inbox.fetch_work_context().unwrap();
        let seen = seen.borrow();
        assert_eq!(
            header_values(&seen[0].1, "x-erpx-requested-company"),
            vec!["beacon-co"]
        );
    }

    #[test]
    fn origin_derivation_drops_default_ports_and_rejects_invalid() {
        assert_eq!(
            origin_of("https://acme.example.test:443/api"),
            Some("https://acme.example.test".to_owned())
        );
        assert_eq!(
            origin_of("http://127.0.0.1:54993"),
            Some("http://127.0.0.1:54993".to_owned())
        );
        assert_eq!(
            origin_of("HTTPS://ACME.EXAMPLE.TEST/"),
            Some("https://acme.example.test".to_owned())
        );
        for invalid in [
            "",
            "acme.example.test",
            "ftp://acme.example.test",
            "https://",
            "https://acme.example.test:xx",
            "https://user@acme.example.test",
        ] {
            assert_eq!(origin_of(invalid), None, "{invalid:?}");
        }
    }

    #[test]
    fn preference_save_posts_origin_derived_from_base() {
        let (spy, seen) = Spy::new(vec![
            ok(HEALTH),
            ok(r#"{"data":{"sectionId":"finance","revision":2}}"#),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());
        inbox.save_preference(Some("finance"), 1).unwrap();
        let seen = seen.borrow();
        assert_eq!(seen.len(), 2);
        assert!(seen[1].0.ends_with("/workspace-preference"));
        assert_eq!(
            header_values(&seen[1].1, "origin"),
            vec!["https://acme.example.test"]
        );
        assert_eq!(
            header_values(&seen[1].1, "content-type"),
            vec!["application/json"]
        );
        assert!(header_values(&seen[0].1, "origin").is_empty());
    }

    #[test]
    fn preference_save_uses_configured_origin_over_loopback_base() {
        let (spy, seen) = Spy::new(vec![
            ok(HEALTH),
            ok(r#"{"data":{"sectionId":"finance","revision":2}}"#),
        ]);
        let mut inbox = HttpInbox::new("http://127.0.0.1:54993", "local", Vec::new(), spy)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap())
            .with_origin("https://LOCAL.erpx.local/");
        inbox.save_preference(Some("finance"), 1).unwrap();
        let seen = seen.borrow();
        assert_eq!(
            header_values(&seen[1].1, "origin"),
            vec!["https://local.erpx.local"]
        );
    }

    #[test]
    fn invalid_configured_origin_rejects_preference_save_without_http_requests() {
        let (spy, seen) = Spy::new(Vec::new());
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy)
            .with_origin("not a url");
        assert_eq!(
            inbox.save_preference(Some("finance"), 1).unwrap_err(),
            HttpError::Blocked("invalid configured origin".into())
        );
        assert!(seen.borrow().is_empty());
    }

    #[test]
    fn invalid_configured_origin_rejects_post_state_without_http_requests() {
        let (spy, seen) = Spy::new(Vec::new());
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy)
            .with_origin("https://user@acme.example.test");
        assert_eq!(
            inbox.post_state("n-1", "erpx-client-n-1").unwrap_err(),
            HttpError::Blocked("invalid configured origin".into())
        );
        assert!(seen.borrow().is_empty());
    }

    #[test]
    fn invalid_configured_origin_rejects_completion_without_http_requests() {
        let page = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"Row","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"t","sourceId":"x"}],"nextCursor":null,"hasMore":false}}"#;
        let (spy, seen) = Spy::new(vec![ok(HEALTH), ok(page)]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap())
            .with_origin("https://user@acme.example.test");
        inbox.refresh().unwrap();
        let calls = seen.borrow().len();
        assert_eq!(
            inbox.complete(1).unwrap_err(),
            "writes blocked: invalid configured origin"
        );
        assert_eq!(seen.borrow().len(), calls);
        assert!(!inbox.items[0].done);
        assert!(inbox.pending_completions().is_empty());
    }

    #[test]
    fn invalid_configured_origin_rejects_flush_pending_without_http_requests() {
        let (spy, seen) = Spy::new(Vec::new());
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy)
            .with_origin("not a url");
        inbox.enqueue("n-1");
        assert_eq!(
            inbox.flush_pending().unwrap_err(),
            HttpError::Blocked("invalid configured origin".into())
        );
        assert!(seen.borrow().is_empty());
        assert_eq!(inbox.pending.len(), 1);
    }

    #[test]
    fn changed_origin_on_remote_base_rejects_writes_without_http_requests() {
        for changed in ["https://north.example.test", "http://acme.example.test"] {
            let (spy, seen) = Spy::new(Vec::new());
            let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy)
                .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap())
                .with_origin(changed);
            assert_eq!(
                inbox.save_preference(Some("finance"), 1).unwrap_err(),
                HttpError::Blocked("configured origin does not match server origin".into()),
                "{changed:?}"
            );
            assert_eq!(
                inbox.post_state("n-1", "erpx-client-n-1").unwrap_err(),
                HttpError::Blocked("configured origin does not match server origin".into()),
                "{changed:?}"
            );
            assert!(seen.borrow().is_empty(), "{changed:?}");
        }
    }

    #[test]
    fn matching_configured_origin_on_remote_base_posts() {
        let (spy, seen) = Spy::new(vec![
            ok(HEALTH),
            ok(r#"{"data":{"sectionId":"finance","revision":2}}"#),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap())
            .with_origin("https://ACME.example.test:443/");
        inbox.save_preference(Some("finance"), 1).unwrap();
        let seen = seen.borrow();
        assert_eq!(seen.len(), 2);
        assert_eq!(
            header_values(&seen[1].1, "origin"),
            vec!["https://acme.example.test"]
        );
    }

    #[test]
    fn relative_base_with_configured_origin_posts() {
        let (spy, seen) = Spy::new(vec![
            ok(HEALTH),
            ok(r#"{"data":{"sectionId":"finance","revision":2}}"#),
        ]);
        let mut inbox = HttpInbox::new("", "local", Vec::new(), spy)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap())
            .with_origin("https://local.erpx.local/");
        inbox.save_preference(Some("finance"), 1).unwrap();
        let seen = seen.borrow();
        assert_eq!(seen.len(), 2);
        assert!(seen[1].0.starts_with("/api/v1/holdings/local/workspace-preference"));
        assert_eq!(
            header_values(&seen[1].1, "origin"),
            vec!["https://local.erpx.local"]
        );
    }

    #[test]
    fn empty_configured_origin_falls_back_to_the_base_origin() {
        let (spy, seen) = Spy::new(vec![
            ok(HEALTH),
            ok(r#"{"data":{"sectionId":"finance","revision":2}}"#),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap())
            .with_origin("");
        inbox.save_preference(Some("finance"), 1).unwrap();
        let seen = seen.borrow();
        assert_eq!(seen.len(), 2);
        assert_eq!(
            header_values(&seen[1].1, "origin"),
            vec!["https://acme.example.test"]
        );
    }

    #[test]
    fn explicit_lan_anchor_origin_is_sent_over_loopback_base() {
        let (spy, seen) = Spy::new(vec![
            ok(HEALTH),
            ok(r#"{"data":{"sectionId":"finance","revision":2}}"#),
        ]);
        let mut inbox = HttpInbox::new("http://127.0.0.1:54993", "local", Vec::new(), spy)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap())
            .with_origin("https://192.168.1.20:8443/");
        inbox.save_preference(Some("finance"), 1).unwrap();
        let seen = seen.borrow();
        assert_eq!(
            header_values(&seen[1].1, "origin"),
            vec!["https://192.168.1.20:8443"]
        );
    }

    #[test]
    fn lan_base_origin_is_derived_without_an_explicit_origin() {
        let (spy, seen) = Spy::new(vec![
            ok(HEALTH),
            ok(r#"{"data":{"sectionId":"finance","revision":2}}"#),
        ]);
        let mut inbox = HttpInbox::new("https://192.168.1.20:8443", "local", Vec::new(), spy)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());
        inbox.save_preference(Some("finance"), 1).unwrap();
        let seen = seen.borrow();
        assert_eq!(
            header_values(&seen[1].1, "origin"),
            vec!["https://192.168.1.20:8443"]
        );
    }

    #[test]
    fn completion_posts_origin_derived_from_base() {
        let page = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"Row","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"t","sourceId":"x"}],"nextCursor":null,"hasMore":false}}"#;
        let receipt = r#"{"data":{"id":"n-1","readAt":1710000200,"archivedAt":null}}"#;
        let (spy, seen) = Spy::new(vec![ok(HEALTH), ok(page), ok(HEALTH), ok(receipt)]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());
        inbox.refresh().unwrap();
        inbox.complete(1).unwrap();
        let seen = seen.borrow();
        assert_eq!(seen.len(), 4);
        assert!(seen[3].0.ends_with("/inbox/notifications/n-1/state"));
        assert_eq!(
            header_values(&seen[3].1, "origin"),
            vec!["https://acme.example.test"]
        );
        assert!(header_values(&seen[1].1, "origin").is_empty());
    }

    #[test]
    fn context_read_sends_no_origin() {
        let (spy, seen) = Spy::new(vec![ok(CTX_A)]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy)
            .with_origin("https://local.erpx.local");
        inbox.fetch_work_context().unwrap();
        let seen = seen.borrow();
        assert!(header_values(&seen[0].1, "origin").is_empty());
    }

    #[test]
    fn caller_supplied_origin_is_replaced_by_the_derived_one() {
        let (spy, seen) = Spy::new(vec![
            ok(HEALTH),
            ok(r#"{"data":{"sectionId":"finance","revision":2}}"#),
        ]);
        let headers = vec![("Origin".to_owned(), "https://evil.example".to_owned())];
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", headers, spy)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());
        inbox.save_preference(Some("finance"), 1).unwrap();
        let seen = seen.borrow();
        assert_eq!(
            header_values(&seen[1].1, "origin"),
            vec!["https://acme.example.test"]
        );
    }

    fn assert_shared_contract<P: InboxPort>(inbox: &mut Inbox<P>) {
        assert_eq!(inbox.refresh(), Ok(()));
        assert_eq!(inbox.items().len(), 2);
        assert_eq!(
            inbox.counts(),
            Counts {
                loaded: 2,
                open: 2,
                done: 0,
                total_known: Some(2),
            }
        );
        assert!(!inbox.has_more());
        assert_eq!(inbox.load_more(), Ok(0));
        assert!(inbox.pending_completions().is_empty());
        assert_eq!(inbox.flush_pending(), Ok(()));
        assert!(!inbox.session_expired());
        assert!(!inbox.context_conflict());
        assert_eq!(inbox.work_error(), None);
        assert_eq!(inbox.preference(), None);
        assert_eq!(inbox.fetch_preference(), Ok(None));
        assert_eq!(inbox.preference(), None);
        assert!(inbox.writes_allowed());
        assert_eq!(inbox.wire_id(99), None);
        assert_eq!(
            inbox.complete(99),
            Err("inbox item 99 was not found".to_string())
        );
        assert_eq!(
            inbox.retry_pending(99),
            Err("inbox item 99 was not found".to_string())
        );
        assert_eq!(
            inbox.retry_pending(1),
            Err("inbox item 1 is not pending".to_string())
        );
        assert_eq!(inbox.complete(1), Ok(()));
        assert!(inbox.items()[0].done);
        assert_eq!(
            inbox.counts(),
            Counts {
                loaded: 2,
                open: 1,
                done: 1,
                total_known: Some(2),
            }
        );
        assert_eq!(
            inbox.complete(1),
            Err("inbox item 1 is already completed".to_string())
        );
    }

    #[test]
    fn memory_adapter_satisfies_the_shared_contract() {
        let mut inbox = Inbox::new(MemoryInbox::new(vec![
            Item {
                id: 1,
                title: "One".to_owned(),
                context: "work".to_owned(),
                done: false,
                href: None,
                source_id: None,
                created_at: None,
            },
            Item {
                id: 2,
                title: "Two".to_owned(),
                context: "work".to_owned(),
                done: false,
                href: None,
                source_id: None,
                created_at: None,
            },
        ]));

        assert_shared_contract(&mut inbox);

        assert_eq!(inbox.wire_id(1), None);
        assert_eq!(inbox.fetch_work_context(), Ok(None));
        assert_eq!(
            inbox.save_preference(Some("inbox"), 0),
            Err("workspace preference is not available".to_string())
        );
    }

    #[test]
    fn http_adapter_satisfies_the_shared_contract() {
        const PAGE: &str = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"One","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-2","category":"work","message":"Two","readAt":null,"archivedAt":null,"sourceType":"work"}],"nextCursor":null,"hasMore":false}}"#;
        let (seq, _calls) = Seq::new(vec![
            ok(HEALTH),
            ok(PAGE),
            TransportResponse {
                status: 404,
                body: r#"{"error":{"code":"NOT_FOUND","message":"none"}}"#.to_owned(),
            },
            ok(HEALTH),
            ok(r#"{"data":{"id":"n-1","readAt":1710000200,"archivedAt":null}}"#),
            ok(HEALTH),
            ok(r#"{"data":{"sectionId":"inbox","revision":5}}"#),
            ok(CTX_A),
        ]);
        let mut inbox = Inbox::new(
            HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq)
                .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap()),
        );

        assert_shared_contract(&mut inbox);

        assert_eq!(inbox.wire_id(1), Some("n-1"));
        assert_eq!(inbox.wire_id(2), Some("n-2"));
        let saved = inbox.save_preference(Some("inbox"), 4).unwrap();
        assert_eq!(saved.section_id(), Some("inbox"));
        assert_eq!(saved.revision(), 5);
        let work = inbox.fetch_work_context().unwrap().unwrap();
        assert!(work.valid());
        assert_eq!(work.company_id(), Some("co-a"));
    }

    #[test]
    fn http_retry_keeps_invalid_display_and_probe_gate() {
        let (seq, calls) = Seq::new(vec![]);
        let mut direct = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        let error = direct.retry_pending(99).unwrap_err();
        assert_eq!(
            error.to_string(),
            "invalid request: inbox item 99 was not found"
        );
        assert_eq!(
            error,
            HttpError::Invalid("inbox item 99 was not found".to_owned())
        );
        assert!(calls.borrow().is_empty());

        let (seq, calls) = Seq::new(vec![]);
        let mut inbox = Inbox::new(HttpInbox::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            seq,
        ));
        let blocked = Err("writes blocked: version unverified: no probe has completed".to_owned());
        assert!(!inbox.writes_allowed());
        assert_eq!(inbox.retry_pending(99), blocked);
        assert_eq!(inbox.complete(99), blocked);
        assert!(calls.borrow().is_empty());
    }

    fn seen_at(seen: &[(String, Vec<(String, String)>)], part: &str) -> usize {
        seen.iter()
            .position(|(url, _)| url.contains(part))
            .expect("seen call")
    }

    #[test]
    fn two_clients_stamp_their_own_context_and_never_cross_deliver() {
        let (spy_a, seen_a) = Spy::new(vec![
            ok(HEALTH),
            ok(PAGE_A),
            ok(HEALTH),
            ok(r#"{"data":{"id":"n-a","readAt":1710000200,"archivedAt":null}}"#),
        ]);
        let (spy_b, seen_b) = Spy::new(vec![
            ok(HEALTH),
            ok(PAGE_B),
            ok(HEALTH),
            ok(r#"{"data":{"id":"n-b","readAt":1710000200,"archivedAt":null}}"#),
        ]);
        let mut a = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy_a)
            .with_context(Context::new("co-a", "as-a", 7, 3, Some("hq".to_owned()), None).unwrap());
        let mut b = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy_b)
            .with_context(
                Context::new("co-b", "as-b", 11, 2, Some("north".to_owned()), None).unwrap(),
            );

        a.refresh().unwrap();
        b.refresh().unwrap();
        assert_eq!(a.items()[0].title, "A row");
        assert_eq!(b.items()[0].title, "B row");

        let first_a = seen_a.borrow();
        let first_b = seen_b.borrow();
        let probe_a = seen_at(&first_a, "/api/health");
        assert_eq!(
            header_values(&first_a[probe_a].1, "x-erpx-context-company"),
            vec!["co-a"]
        );
        let fetch_a = seen_at(&first_a, "/notifications?limit=100&view=all");
        assert_eq!(
            header_values(&first_a[fetch_a].1, "x-erpx-context-company"),
            vec!["co-a"]
        );
        assert_eq!(
            header_values(&first_a[fetch_a].1, "x-erpx-context-assignment"),
            vec!["as-a"]
        );
        assert_eq!(
            header_values(&first_a[fetch_a].1, "x-erpx-context-revision"),
            vec!["7"]
        );
        assert_eq!(
            header_values(&first_a[fetch_a].1, "x-erpx-context-assignment-version"),
            vec!["3"]
        );
        assert_eq!(
            header_values(&first_a[fetch_a].1, "x-erpx-workspace-branch"),
            vec!["hq"]
        );
        assert!(header_values(&first_a[fetch_a].1, "x-erpx-requested-company").is_empty());
        let fetch_b = seen_at(&first_b, "/notifications?limit=100&view=all");
        assert_eq!(
            header_values(&first_b[fetch_b].1, "x-erpx-context-company"),
            vec!["co-b"]
        );
        assert_eq!(
            header_values(&first_b[fetch_b].1, "x-erpx-context-assignment"),
            vec!["as-b"]
        );
        assert_eq!(
            header_values(&first_b[fetch_b].1, "x-erpx-context-revision"),
            vec!["11"]
        );
        assert_eq!(
            header_values(&first_b[fetch_b].1, "x-erpx-context-assignment-version"),
            vec!["2"]
        );
        assert_eq!(
            header_values(&first_b[fetch_b].1, "x-erpx-workspace-branch"),
            vec!["north"]
        );
        assert!(header_values(&first_b[fetch_b].1, "x-erpx-requested-company").is_empty());
        let sent_b = first_b.len();
        drop(first_a);
        drop(first_b);

        a.complete(1).unwrap();
        assert!(a.items()[0].done);
        assert!(!b.items()[0].done);
        assert_eq!(seen_b.borrow().len(), sent_b);
        let second_a = seen_a.borrow();
        let post_a = seen_at(&second_a, "/notifications/n-a/state");
        assert_eq!(
            header_values(&second_a[post_a].1, "x-erpx-context-company"),
            vec!["co-a"]
        );
        drop(second_a);

        b.complete(1).unwrap();
        assert!(b.items()[0].done);
        assert_eq!(a.items().len(), 1);
        assert_eq!(b.items().len(), 1);
    }

    #[test]
    fn switching_one_client_denies_its_stale_pending_without_touching_the_other() {
        let (spy_a, seen_a) = Spy::new(vec![
            ok(HEALTH),
            ok(PAGE_A),
            ok(HEALTH),
            TransportResponse {
                status: 500,
                body: r#"{"error":{"code":"SERVER_ERROR","message":"boom"}}"#.to_owned(),
            },
            ok(HEALTH),
            ok(r#"{"data":{"id":"n-a","readAt":1710000200,"archivedAt":null}}"#),
        ]);
        let (spy_b, seen_b) = Spy::new(vec![ok(HEALTH), ok(PAGE_B)]);
        let mut a = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy_a)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());
        let mut b = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy_b)
            .with_context(Context::new("co-b", "as-b", 11, 2, None, None).unwrap());
        a.refresh().unwrap();
        b.refresh().unwrap();

        assert!(a.complete(1).is_err());
        assert_eq!(a.pending.len(), 1);
        assert_eq!(
            a.pending[0].stamp,
            Some(("co-a".to_owned(), "as-a".to_owned()))
        );

        a.set_context(Context::new("co-b", "as-b", 11, 2, None, None));
        assert!(a.items().is_empty());
        let sent_a = seen_a.borrow().len();
        let error = a.flush_pending().unwrap_err();
        assert!(
            error.to_string().contains("changed work context"),
            "{error}"
        );
        assert_eq!(seen_a.borrow().len(), sent_a);
        assert_eq!(a.pending.len(), 1);

        assert_eq!(b.items().len(), 1);
        assert_eq!(b.items()[0].title, "B row");
        assert_eq!(b.context().map(|held| held.company()), Some("co-b"));
        b.flush_pending().unwrap();
        assert_eq!(seen_b.borrow().len(), 2);

        a.set_context(Context::new("co-a", "as-a", 7, 3, None, None));
        a.flush_pending().unwrap();
        assert!(a.pending.is_empty());
        let seen_a = seen_a.borrow();
        assert_eq!(
            seen_a
                .iter()
                .filter(|(url, _)| url.contains("/state"))
                .count(),
            2
        );
        let replay = seen_a.len() - 1;
        assert!(seen_a[replay].0.contains("/notifications/n-a/state"));
        assert_eq!(
            header_values(&seen_a[replay].1, "x-erpx-context-company"),
            vec!["co-a"]
        );
    }

    #[test]
    fn forged_caller_context_headers_never_reach_the_wire() {
        let forged = || {
            vec![
                ("x-erpx-context-company".to_owned(), "evil-co".to_owned()),
                ("X-ERPX-Context-Assignment".to_owned(), "evil-as".to_owned()),
                ("x-erpx-requested-company".to_owned(), "evil-req".to_owned()),
            ]
        };
        let (spy, seen) = Spy::new(vec![ok(HEALTH), ok(PAGE_A)]);
        let mut held = HttpInbox::new("https://acme.example.test", "acme", forged(), spy)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());
        held.refresh().unwrap();
        let seen = seen.borrow();
        let fetch = seen_at(&seen, "/notifications?limit=100&view=all");
        assert_eq!(
            header_values(&seen[fetch].1, "x-erpx-context-company"),
            vec!["co-a"]
        );
        assert_eq!(
            header_values(&seen[fetch].1, "x-erpx-context-assignment"),
            vec!["as-a"]
        );
        assert!(header_values(&seen[fetch].1, "x-erpx-requested-company").is_empty());
        drop(seen);

        let (spy, seen) = Spy::new(vec![ok(HEALTH), ok(PAGE_A)]);
        let mut bare = HttpInbox::new("https://acme.example.test", "acme", forged(), spy)
            .with_requested_company(Some("beacon-co".to_owned()));
        bare.refresh().unwrap();
        let seen = seen.borrow();
        let fetch = seen_at(&seen, "/notifications?limit=100&view=all");
        assert!(header_values(&seen[fetch].1, "x-erpx-context-company").is_empty());
        assert!(header_values(&seen[fetch].1, "x-erpx-context-assignment").is_empty());
        assert_eq!(
            header_values(&seen[fetch].1, "x-erpx-requested-company"),
            vec!["beacon-co"]
        );
    }

    #[test]
    fn work_switch_clears_preference_fetched_under_the_old_context() {
        let (spy, _seen) = Spy::new(vec![
            ok(HEALTH),
            ok(PAGE_A),
            ok(r#"{"data":{"sectionId":"inbox","revision":3}}"#),
            ok(CTX_B),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());
        inbox.refresh().unwrap();
        let preference = inbox.fetch_preference().unwrap().unwrap();
        assert_eq!(preference.revision(), 3);
        assert!(inbox.preference().is_some());

        inbox.fetch_work_context().unwrap();

        assert_eq!(inbox.company_id(), Some("co-b"));
        assert!(inbox.items().is_empty());
        assert!(inbox.preference().is_none());
    }

    #[test]
    fn complete_conflict_poisons_rows_and_preserves_the_stamped_pending() {
        let conflict = TransportResponse {
            status: 409,
            body: r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"changed"}}"#.to_owned(),
        };
        let (spy, seen) = Spy::new(vec![ok(HEALTH), ok(PAGE_A), ok(HEALTH), conflict]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());
        inbox.refresh().unwrap();

        let error = inbox.complete(1).unwrap_err();
        assert!(error.contains("WORK_CONTEXT_CHANGED"), "{error}");
        assert!(inbox.context_conflict());
        assert!(inbox.context().is_none());
        assert!(inbox.work_context().is_none());
        assert!(inbox.items().is_empty());
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(inbox.pending[0].key, "erpx-client-n-a");
        assert_eq!(
            inbox.pending[0].stamp,
            Some(("co-a".to_owned(), "as-a".to_owned()))
        );
        assert_eq!(seen.borrow().len(), 4);

        let error = inbox.flush_pending().unwrap_err();
        assert!(
            error.to_string().contains("changed work context"),
            "{error}"
        );
        assert_eq!(seen.borrow().len(), 4);
        assert_eq!(inbox.pending.len(), 1);
    }

    #[test]
    fn flush_conflict_poisons_without_replaying_the_pending_write() {
        let conflict = TransportResponse {
            status: 409,
            body: r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"changed"}}"#.to_owned(),
        };
        let (spy, seen) = Spy::new(vec![
            ok(HEALTH),
            ok(PAGE_A),
            ok(HEALTH),
            TransportResponse {
                status: 500,
                body: r#"{"error":{"code":"SERVER_ERROR","message":"boom"}}"#.to_owned(),
            },
            ok(HEALTH),
            conflict,
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());
        inbox.refresh().unwrap();
        assert!(inbox.complete(1).is_err());
        assert_eq!(inbox.pending.len(), 1);

        let error = inbox.flush_pending().unwrap_err();
        assert!(
            error.to_string().contains("WORK_CONTEXT_CHANGED"),
            "{error}"
        );
        assert!(inbox.context_conflict());
        assert!(inbox.items().is_empty());
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(
            inbox.pending[0].stamp,
            Some(("co-a".to_owned(), "as-a".to_owned()))
        );
        assert_eq!(seen.borrow().len(), 6);

        let error = inbox.flush_pending().unwrap_err();
        assert!(
            error.to_string().contains("changed work context"),
            "{error}"
        );
        assert_eq!(seen.borrow().len(), 6);
    }

    #[test]
    fn wrapper_reports_inner_context_conflict() {
        let conflict = TransportResponse {
            status: 409,
            body: r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"changed"}}"#.to_owned(),
        };
        let (seq, calls) = Seq::new(vec![ok(HEALTH), ok(PAGE_A), ok(HEALTH), conflict]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());
        inbox.refresh().unwrap();
        assert!(!InboxPort::context_conflict(&inbox));
        assert!(inbox.complete(1).is_err());
        assert!(InboxPort::context_conflict(&inbox));
        assert_eq!(calls.borrow().len(), 4);

        let mut wrapped = Inbox::new(inbox);
        assert!(wrapped.context_conflict());
        assert!(!wrapped.writes_allowed());
        assert_eq!(
            wrapped.complete(1),
            Err(
                "writes blocked: work context changed (WORK_CONTEXT_CHANGED): reload before reading or writing"
                    .to_string()
            )
        );
        assert_eq!(
            wrapped.refresh(),
            Err(
                "writes blocked: work context changed (WORK_CONTEXT_CHANGED): reload before reading or writing"
                    .to_string()
            )
        );
        assert_eq!(calls.borrow().len(), 4);
    }

    #[test]
    fn fetch_work_context_conflict_poisons_held_context() {
        let conflict = TransportResponse {
            status: 409,
            body: r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"changed"}}"#.to_owned(),
        };
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A),
            conflict,
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert_eq!(inbox.company_id(), Some("co-a"));
        assert_eq!(inbox.items().len(), 1);

        let error = inbox.fetch_work_context().unwrap_err();
        assert!(
            error.to_string().contains("WORK_CONTEXT_CHANGED"),
            "{error}"
        );
        assert!(inbox.context_conflict());
        assert_eq!(inbox.context(), None);
        assert_eq!(inbox.work_context(), None);
        assert!(inbox.items().is_empty());

        inbox.transport.queue.borrow_mut().push_back(ok(CTX_B));
        inbox.fetch_work_context().unwrap();
        assert!(!inbox.context_conflict());
        assert_eq!(inbox.company_id(), Some("co-b"));
        assert_eq!(calls.borrow().len(), 6);
    }

    #[test]
    fn fetch_work_context_current_fallback_conflict_poisons_held_context() {
        let missing = TransportResponse {
            status: 404,
            body: r#"{"error":{"code":"NOT_FOUND","message":"none"}}"#.to_owned(),
        };
        let conflict = TransportResponse {
            status: 409,
            body: r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"changed"}}"#.to_owned(),
        };
        let (seq, calls) = Seq::new(vec![missing, conflict]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());

        let error = inbox.fetch_work_context().unwrap_err();

        assert!(
            error.to_string().contains("WORK_CONTEXT_CHANGED"),
            "{error}"
        );
        assert!(inbox.context_conflict());
        assert_eq!(inbox.context(), None);
        assert_eq!(calls.borrow().len(), 2);
    }

    #[test]
    fn discard_stale_pending_returns_wire_ids_and_unblocks_refresh() {
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(PAGE_A),
            ok(HEALTH),
            TransportResponse {
                status: 500,
                body: r#"{"error":{"code":"SERVER_ERROR","message":"boom"}}"#.to_owned(),
            },
            ok(HEALTH),
            ok(PAGE_B),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());
        inbox.refresh().unwrap();
        assert!(inbox.complete(1).is_err());
        assert_eq!(inbox.pending_wire_ids(), vec!["n-a".to_owned()]);

        inbox.set_context(Context::new("co-b", "as-b", 11, 2, None, None));
        assert!(inbox.items().is_empty());
        assert!(inbox.pending_completions().is_empty());
        assert_eq!(inbox.pending_wire_ids(), vec!["n-a".to_owned()]);
        let sent = calls.borrow().len();
        assert!(inbox.flush_pending().is_err());
        assert_eq!(calls.borrow().len(), sent);

        assert_eq!(inbox.discard_stale_pending(), vec!["n-a".to_owned()]);
        assert!(inbox.pending_wire_ids().is_empty());
        assert_eq!(calls.borrow().len(), sent);

        inbox.refresh().unwrap();
        assert_eq!(inbox.items()[0].title, "B row");
        assert_eq!(calls.borrow().len(), sent + 2);
    }

    #[test]
    fn discard_stale_pending_keeps_matching_pending() {
        let (seq, _calls) = Seq::new(vec![
            ok(HEALTH),
            ok(PAGE_A),
            ok(HEALTH),
            TransportResponse {
                status: 500,
                body: r#"{"error":{"code":"SERVER_ERROR","message":"boom"}}"#.to_owned(),
            },
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());
        inbox.refresh().unwrap();
        assert!(inbox.complete(1).is_err());

        assert!(inbox.discard_stale_pending().is_empty());
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(inbox.pending_wire_ids(), vec!["n-a".to_owned()]);
    }

    #[test]
    fn load_more_denies_work_when_writes_are_not_allowed() {
        const PAGE_A_MORE: &str = r#"{"data":{"items":[{"id":"n-a","category":"work","message":"A row","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"t","sourceId":"n-a"}],"nextCursor":"c1","hasMore":true}}"#;
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A_MORE),
            health(1, 1, false),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert!(inbox.has_more());

        let error = inbox.load_more().unwrap_err();

        assert!(
            error.to_string().contains("writes are not allowed"),
            "{error}"
        );
        assert_eq!(*inbox.transport.posts.borrow(), 0);
        assert_eq!(inbox.items().len(), 1);
        assert!(inbox.has_more());
        assert_eq!(calls.borrow().len(), 5);
    }

    #[test]
    fn save_preference_reprobes_and_denies_after_server_upgrade() {
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(r#"{"data":{"sectionId":"inbox","revision":2}}"#),
            ok(HEALTH_V2),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());
        inbox.save_preference(Some("inbox"), 1).unwrap();

        let error = inbox.save_preference(Some("inbox"), 2).unwrap_err();

        assert!(
            error
                .to_string()
                .contains("does not overlap server api 2..2"),
            "{error}"
        );
        assert_eq!(*inbox.transport.posts.borrow(), 1);
        assert_eq!(calls.borrow().len(), 3);
        assert!(calls.borrow()[2].ends_with("/api/health"));
    }

    #[test]
    fn complete_fresh_deny_blocks_the_post_without_queueing() {
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A),
            health(1, 1, false),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert!(inbox.writes_allowed());

        let error = inbox.complete(1).unwrap_err();

        assert!(
            error.to_string().contains("writes are not allowed"),
            "{error}"
        );
        assert_eq!(*inbox.transport.posts.borrow(), 0);
        assert!(inbox.pending.is_empty());
        assert!(!inbox.items()[0].done);
        assert!(!inbox.writes_allowed());
        assert_eq!(calls.borrow().len(), 5);
        assert!(calls.borrow()[4].ends_with("/api/health"));
    }

    #[test]
    fn flush_and_retry_fresh_deny_keep_the_queue_without_posting() {
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A),
            ok(HEALTH),
            TransportResponse {
                status: 500,
                body: r#"{"error":{"code":"SERVER_ERROR","message":"boom"}}"#.to_owned(),
            },
            health(1, 1, false),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert!(inbox.complete(1).is_err());
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(*inbox.transport.posts.borrow(), 1);
        assert_eq!(calls.borrow().len(), 6);

        let error = inbox.flush_pending().unwrap_err();

        assert!(
            error.to_string().contains("writes are not allowed"),
            "{error}"
        );
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(*inbox.transport.posts.borrow(), 1);
        assert_eq!(calls.borrow().len(), 7);

        let retry = inbox.retry_pending(1).unwrap_err();

        assert!(
            retry.to_string().contains("writes are not allowed"),
            "{retry}"
        );
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(*inbox.transport.posts.borrow(), 1);
        assert_eq!(calls.borrow().len(), 7);
    }

    #[test]
    fn offline_probe_captures_intent_without_transmitting_then_replays() {
        let rec = Rec::many(vec![
            Ok(ok(HEALTH)),
            Ok(ok(CTX_A)),
            Ok(ok(HEALTH)),
            Ok(ok(PAGE_A)),
            Err("connection refused".to_owned()),
            Err("connection refused".to_owned()),
            Ok(ok(HEALTH)),
            Ok(ok(r#"{"data":{"id":"n-a","readAt":1710000200,"archivedAt":null}}"#)),
        ]);
        let calls = rec.calls.clone();
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), rec);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();

        assert_eq!(
            inbox.complete(1),
            Err("writes blocked: server unavailable: connection refused".to_string())
        );
        assert_eq!(inbox.pending.len(), 1);
        assert!(!inbox.items()[0].done);
        assert!(inbox.writes_allowed());
        assert_eq!(calls.borrow().len(), 5);

        let error = inbox.flush_pending().unwrap_err();
        assert!(
            error.to_string().contains("server unavailable: connection refused"),
            "{error}"
        );
        assert_eq!(inbox.pending.len(), 1);
        assert!(!inbox.items()[0].done);
        assert_eq!(calls.borrow().len(), 6);

        assert_eq!(inbox.flush_pending(), Ok(()));
        assert!(inbox.pending.is_empty());
        assert!(inbox.items()[0].done);

        let calls = calls.borrow();
        assert_eq!(calls.len(), 8);
        assert!(calls[4].0.ends_with("/api/health"));
        assert!(calls[5].0.ends_with("/api/health"));
        assert!(calls[6].0.ends_with("/api/health"));
        assert!(calls[7].0.ends_with("/inbox/notifications/n-a/state"));
    }

    #[test]
    fn stamp_less_writes_fail_closed_while_stamp_less_reads_still_load() {
        let (seq, calls) = Seq::new(vec![ok(HEALTH), ok(PAGE_A)]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.refresh().unwrap();
        assert_eq!(inbox.items().len(), 1);

        let error = inbox.complete(1).unwrap_err();
        assert!(error.contains("stamp is missing"), "{error}");
        inbox.enqueue("n-a");
        let error = inbox.flush_pending().unwrap_err();
        assert!(error.to_string().contains("stamp is missing"), "{error}");
        assert_eq!(calls.borrow().len(), 2);
        assert_eq!(*inbox.transport.posts.borrow(), 0);
        assert!(!inbox.items()[0].done);
        assert_eq!(inbox.pending.len(), 1);
    }

    #[test]
    fn personal_preference_save_without_stamp_posts_null_choice_and_preserves_pending() {
        let (spy, seen) = Spy::new(vec![
            ok(HEALTH),
            ok(r#"{"data":{"sectionId":null,"revision":2}}"#),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), spy)
            .with_requested_company(Some("beacon-co".to_owned()));
        inbox.enqueue("n-1");

        let saved = inbox.save_preference(None, 1).unwrap();

        assert_eq!(saved.section_id(), None);
        assert_eq!(saved.revision(), 2);
        assert_eq!(inbox.preference().map(|held| held.revision()), Some(2));
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(inbox.pending[0].wire_id, "n-1");
        assert!(inbox.context().is_none());
        let seen = seen.borrow();
        assert_eq!(seen.len(), 2);
        assert!(seen[0].0.ends_with("/api/health"));
        assert!(seen[1].0.ends_with("/workspace-preference"));
        assert_eq!(
            header_values(&seen[1].1, "origin"),
            vec!["https://acme.example.test"]
        );
        assert_eq!(
            header_values(&seen[1].1, "x-erpx-requested-company"),
            vec!["beacon-co"]
        );
        for name in [
            "x-erpx-context-company",
            "x-erpx-context-revision",
            "x-erpx-context-assignment",
            "x-erpx-context-assignment-version",
        ] {
            assert!(header_values(&seen[1].1, name).is_empty(), "{name}");
        }
    }

    #[test]
    fn personal_preference_save_without_stamp_posts_section_choice_without_context_headers() {
        let rec = Rec::many(vec![
            Ok(ok(HEALTH)),
            Ok(ok(r#"{"data":{"sectionId":"finance","revision":2}}"#)),
        ]);
        let calls = rec.calls.clone();
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), rec);

        let saved = inbox.save_preference(Some("finance"), 1).unwrap();

        assert_eq!(saved.section_id(), Some("finance"));
        assert_eq!(saved.revision(), 2);
        let calls = calls.borrow();
        assert_eq!(calls.len(), 2);
        assert!(calls[1].0.ends_with("/workspace-preference"));
        assert_eq!(
            calls[1].2,
            r#"{"sectionId":"finance","expectedRevision":1}"#
        );
        assert!(sent(&calls[1].1, "x-erpx-context-company").is_none());
        assert!(sent(&calls[1].1, "x-erpx-context-revision").is_none());
        assert!(sent(&calls[1].1, "x-erpx-context-assignment").is_none());
        assert!(sent(&calls[1].1, "x-erpx-context-assignment-version").is_none());
        assert_eq!(
            sent(&calls[1].1, "origin"),
            Some("https://acme.example.test")
        );
    }

    #[test]
    fn personal_preference_save_without_stamp_requires_valid_unexpired_work() {
        let (seq, calls) = Seq::new(vec![]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.work_context = Some(work(r#"{"data":{"valid":false}}"#));

        let error = inbox.save_preference(None, 1).unwrap_err();

        assert!(error.to_string().contains("not valid"), "{error}");
        assert!(calls.borrow().is_empty());
        assert_eq!(*inbox.transport.posts.borrow(), 0);

        let (seq, calls) = Seq::new(vec![]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.work_context = Some(work(
            r#"{"data":{"valid":true,"context":{"expiresAt":1}}}"#,
        ));

        let error = inbox.save_preference(None, 1).unwrap_err();

        assert!(error.to_string().contains("work context expired"), "{error}");
        assert!(calls.borrow().is_empty());
        assert_eq!(*inbox.transport.posts.borrow(), 0);
    }

    #[test]
    fn personal_preference_save_without_stamp_denied_by_fresh_probe_without_post() {
        let (seq, calls) = Seq::new(vec![health(1, 1, false)]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);

        let error = inbox.save_preference(None, 1).unwrap_err();

        assert!(
            error.to_string().contains("writes are not allowed"),
            "{error}"
        );
        assert_eq!(calls.borrow().len(), 1);
        assert!(calls.borrow()[0].ends_with("/api/health"));
        assert_eq!(*inbox.transport.posts.borrow(), 0);
        assert!(inbox.preference().is_none());
    }

    #[test]
    fn personal_preference_save_without_stamp_blocked_by_expired_session_without_http() {
        let (seq, calls) = Seq::new(vec![]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.expired = true;

        let error = inbox.save_preference(None, 1).unwrap_err();

        assert!(error.to_string().contains("session expired"), "{error}");
        assert!(calls.borrow().is_empty());
        assert_eq!(*inbox.transport.posts.borrow(), 0);
    }

    #[test]
    fn gate_uses_typed_probe_outcome_not_reason_prefix() {
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), Stub)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());

        inbox.store_probe(
            ClientProbe::blocked("offline".to_owned()),
            ProbeOutcome::Unavailable,
        );
        assert_eq!(inbox.gate(), Ok(()));

        inbox.store_probe(
            ClientProbe::blocked("server unavailable: connection refused".to_owned()),
            ProbeOutcome::Denied,
        );
        let error = inbox.gate().unwrap_err();
        assert!(error.to_string().contains("server unavailable"), "{error}");

        inbox.store_probe(
            ClientProbe {
                compatible: true,
                writes_allowed: true,
                reason: String::new(),
            },
            ProbeOutcome::Allowed,
        );
        assert_eq!(inbox.gate(), Ok(()));
    }

    #[test]
    fn forbidden_health_probe_is_denied_and_transient_health_stays_unavailable() {
        let forbidden = TransportResponse {
            status: 403,
            body: String::new(),
        };
        let (seq, calls) = Seq::new(vec![forbidden]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());
        assert!(inbox.bootstrap().unwrap().is_none());
        assert!(
            inbox
                .probe()
                .is_some_and(|probe| probe.reason.ends_with("http 403"))
        );
        assert!(!inbox.session_expired());
        let error = inbox.gate().unwrap_err();
        assert!(error.to_string().contains("http 403"), "{error}");
        assert_eq!(calls.borrow().len(), 1);

        let boom = TransportResponse {
            status: 500,
            body: String::new(),
        };
        let (seq, calls) = Seq::new(vec![boom]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());
        assert!(inbox.bootstrap().unwrap().is_none());
        assert_eq!(inbox.probe(), None);
        assert_eq!(inbox.gate(), Ok(()));
        assert_eq!(calls.borrow().len(), 1);
    }

    #[test]
    fn forbidden_fresh_health_blocks_complete_without_queueing() {
        let forbidden = TransportResponse {
            status: 403,
            body: String::new(),
        };
        let (seq, calls) = Seq::new(vec![ok(HEALTH), ok(CTX_A), ok(HEALTH), ok(PAGE_A), forbidden]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        let error = inbox.complete(1).unwrap_err();
        assert!(error.contains("server unavailable: http 403"), "{error}");
        assert!(inbox.pending.is_empty());
        assert!(!inbox.items()[0].done);
        assert!(!inbox.session_expired());
        assert!(!inbox.writes_allowed());
        assert_eq!(*inbox.transport.posts.borrow(), 0);
        assert_eq!(calls.borrow().len(), 5);
    }

    #[test]
    fn forbidden_fresh_health_blocks_flush_and_retry_without_posting() {
        let forbidden = TransportResponse {
            status: 403,
            body: String::new(),
        };
        let boom = TransportResponse {
            status: 500,
            body: r#"{"error":{"code":"SERVER_ERROR","message":"boom"}}"#.to_owned(),
        };
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A),
            ok(HEALTH),
            boom,
            forbidden,
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert!(inbox.complete(1).is_err());
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(*inbox.transport.posts.borrow(), 1);
        assert_eq!(calls.borrow().len(), 6);

        let error = inbox.flush_pending().unwrap_err();
        assert!(error.to_string().contains("http 403"), "{error}");
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(*inbox.transport.posts.borrow(), 1);
        assert_eq!(calls.borrow().len(), 7);
        assert!(!inbox.session_expired());
        assert!(!inbox.writes_allowed());

        let retry = inbox.retry_pending(1).unwrap_err();
        assert!(retry.to_string().contains("http 403"), "{retry}");
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(*inbox.transport.posts.borrow(), 1);
        assert_eq!(calls.borrow().len(), 7);
    }

    #[test]
    fn forbidden_health_blocks_refresh_load_more_and_preference_without_posting() {
        let forbidden = TransportResponse {
            status: 403,
            body: String::new(),
        };
        let forbidden_again = TransportResponse {
            status: 403,
            body: String::new(),
        };
        let boom = TransportResponse {
            status: 500,
            body: r#"{"error":{"code":"SERVER_ERROR","message":"boom"}}"#.to_owned(),
        };
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A),
            ok(HEALTH),
            boom,
            forbidden,
            forbidden_again,
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert!(inbox.complete(1).is_err());
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(*inbox.transport.posts.borrow(), 1);
        assert_eq!(calls.borrow().len(), 6);

        let error = inbox.refresh().unwrap_err();
        assert!(error.to_string().contains("http 403"), "{error}");
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(*inbox.transport.posts.borrow(), 1);
        assert_eq!(calls.borrow().len(), 7);
        assert!(!inbox.session_expired());
        assert!(
            inbox
                .probe()
                .is_some_and(|probe| probe.reason.ends_with("http 403"))
        );

        let error = inbox.load_more().unwrap_err();
        assert!(error.to_string().contains("http 403"), "{error}");
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(*inbox.transport.posts.borrow(), 1);
        assert_eq!(calls.borrow().len(), 8);

        let (seq, calls) = Seq::new(vec![TransportResponse {
            status: 403,
            body: String::new(),
        }]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());
        let error = inbox.save_preference(Some("inbox"), 1).unwrap_err();
        assert!(error.to_string().contains("http 403"), "{error}");
        assert_eq!(*inbox.transport.posts.borrow(), 0);
        assert_eq!(calls.borrow().len(), 1);
        assert!(!inbox.session_expired());
        assert!(!inbox.writes_allowed());
        assert!(
            inbox
                .probe()
                .is_some_and(|probe| probe.reason.ends_with("http 403"))
        );
    }

    #[test]
    fn expired_session_blocks_transmission_and_preference_without_posting() {
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A),
            ok(HEALTH),
            TransportResponse {
                status: 401,
                body: r#"{"error":{"code":"SESSION_EXPIRED","message":"expired"}}"#.to_owned(),
            },
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert!(inbox.complete(1).is_err());
        assert!(inbox.session_expired());
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(calls.borrow().len(), 6);

        let error = inbox.flush_pending().unwrap_err();
        assert!(error.to_string().contains("session expired"), "{error}");
        let error = inbox.save_preference(Some("inbox"), 1).unwrap_err();
        assert!(error.to_string().contains("session expired"), "{error}");
        assert_eq!(calls.borrow().len(), 6);
        assert_eq!(*inbox.transport.posts.borrow(), 1);
        assert_eq!(inbox.pending.len(), 1);
    }

    #[test]
    fn expired_session_refresh_load_more_and_preference_send_no_follow_up() {
        for denied in [
            TransportResponse {
                status: 401,
                body: r#"{"error":{"code":"SESSION_EXPIRED","message":"expired"}}"#.to_owned(),
            },
            TransportResponse {
                status: 403,
                body: r#"{"error":{"code":"SESSION_EXPIRED","message":"expired"}}"#.to_owned(),
            },
        ] {
            let (seq, calls) = Seq::new(vec![
                ok(HEALTH),
                ok(CTX_A),
                ok(HEALTH),
                ok(PAGE_A),
                ok(HEALTH),
                denied,
            ]);
            let mut inbox = HttpInbox::new(
                "https://acme.example.test",
                "acme",
                vec![("authorization".to_owned(), "Bearer stale".to_owned())],
                seq,
            );
            inbox.bootstrap().unwrap().unwrap();
            inbox.refresh().unwrap();
            assert!(inbox.complete(1).is_err());
            assert!(inbox.session_expired());
            assert_eq!(calls.borrow().len(), 6);

            let error = inbox.refresh().unwrap_err();
            assert!(error.to_string().contains("session expired"), "{error}");
            let error = inbox.load_more().unwrap_err();
            assert!(error.to_string().contains("session expired"), "{error}");
            let error = inbox.fetch_preference().unwrap_err();
            assert!(error.to_string().contains("session expired"), "{error}");
            assert_eq!(calls.borrow().len(), 6);
            assert_eq!(*inbox.transport.posts.borrow(), 1);
        }
    }

    #[test]
    fn invalid_or_timed_out_work_context_blocks_completion_without_posting() {
        let (seq, calls) = Seq::new(vec![ok(HEALTH), ok(CTX_A), ok(HEALTH), ok(PAGE_A)]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert_eq!(calls.borrow().len(), 4);

        inbox.work_context = Some(work(r#"{"data":{"valid":false}}"#));
        let error = inbox.complete(1).unwrap_err();
        assert!(error.contains("not valid"), "{error}");

        inbox.work_context = Some(work(
            r#"{"data":{"valid":true,"context":{"expiresAt":1}}}"#,
        ));
        let error = inbox.complete(1).unwrap_err();
        assert!(error.contains("work context expired"), "{error}");
        assert_eq!(calls.borrow().len(), 4);
        assert_eq!(*inbox.transport.posts.borrow(), 0);
        assert!(inbox.pending.is_empty());
        assert!(!inbox.items()[0].done);
    }

    #[test]
    fn direct_lease_rollback_blocks_writes_without_network() {
        let Some(now) = crate::now_ms() else { return };
        let (seq, calls) = Seq::new(vec![ok(HEALTH), ok(CTX_A), ok(HEALTH), ok(PAGE_A)]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert_eq!(calls.borrow().len(), 4);

        let expires = now + 60_000;
        inbox.work_context = Some(WorkContext::new(
            true,
            Vec::new(),
            Vec::new(),
            None,
            None,
            None,
            Some(expires),
        ));
        inbox.last_checked = Some(expires - 1);
        assert_eq!(inbox.gate(), Ok(()));
        assert!(!inbox.session_expired());
        assert!(inbox.writes_allowed());

        inbox.last_checked = Some(expires);
        assert!(inbox.session_expired());
        assert!(!inbox.writes_allowed());

        let error = inbox.save_preference(Some("inbox"), 1).unwrap_err();
        assert!(error.to_string().contains("work context expired"), "{error}");

        let error = inbox.complete(1).unwrap_err();
        assert!(error.contains("work context expired"), "{error}");
        assert!(inbox.pending.is_empty());

        let wire_id = inbox.wire_ids[0].clone();
        inbox.enqueue(&wire_id);
        let error = inbox.flush_pending().unwrap_err();
        assert!(error.to_string().contains("work context expired"), "{error}");
        let error = inbox.retry_pending(1).unwrap_err();
        assert!(error.to_string().contains("work context expired"), "{error}");

        assert_eq!(calls.borrow().len(), 4);
        assert_eq!(*inbox.transport.posts.borrow(), 0);
        assert_eq!(inbox.pending.len(), 1);
        assert!(!inbox.items()[0].done);

        inbox.work_context = Some(WorkContext::new(
            true,
            Vec::new(),
            Vec::new(),
            None,
            None,
            None,
            None,
        ));
        inbox.last_checked = None;
        assert_eq!(inbox.gate(), Ok(()));
        assert!(!inbox.session_expired());
    }

    #[test]
    fn direct_lease_expired_at_rollback_unavailable_and_expiry() {
        assert!(crate::lease_expired_at(Some(100), None, None));
        assert!(!crate::lease_expired_at(None, None, None));
        assert!(!crate::lease_expired_at(Some(100), None, Some(99)));
        assert!(crate::lease_expired_at(Some(100), None, Some(100)));
        assert!(crate::lease_expired_at(Some(100), Some(50), Some(150)));
        assert!(crate::lease_expired_at(Some(100), Some(50), Some(100)));
        assert!(!crate::lease_expired_at(Some(100), Some(50), Some(99)));
        assert!(crate::lease_expired_at(Some(100), Some(100), None));

        let Some(now) = crate::now_ms() else { return };
        let expires = now + 60_000;
        let (seq, calls) = Seq::new(vec![]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.work_context = Some(WorkContext::new(
            true,
            Vec::new(),
            Vec::new(),
            None,
            None,
            None,
            Some(expires),
        ));
        inbox.last_checked = Some(expires - 1);
        assert!(!inbox.session_expired());
        inbox.last_checked = Some(expires);
        assert!(inbox.session_expired());
        assert!(!inbox.writes_allowed());
        inbox.last_checked = Some(expires + 60_000);
        assert!(inbox.session_expired());
        assert_eq!(calls.borrow().len(), 0);
    }

    #[test]
    fn held_work_context_carries_trusted_last_checked_after_rollback() {
        let leased_a = r#"{"data":{"valid":true,"companyId":"co-a","companySlug":"a","companyName":"A Co","options":[{"id":"as-a","role":"employee","branchSlug":"hq","departmentSlug":"ops","modules":[]}],"selection":{"assignmentId":"as-a","revision":7,"assignmentVersion":3},"context":{"iam":{"permissions":["alpha.read"]},"modules":[],"sections":[],"expiresAt":100}}}"#;
        let leased_b = r#"{"data":{"valid":true,"companyId":"co-b","companySlug":"b","companyName":"B Co","options":[{"id":"as-b","role":"reviewer","branchSlug":"north","departmentSlug":"ops","modules":[]}],"selection":{"assignmentId":"as-b","revision":11,"assignmentVersion":2},"context":{"iam":{"permissions":["bravo.read"]},"modules":[],"sections":[],"expiresAt":100}}}"#;
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A),
            ok(leased_a),
            ok(leased_b),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert_eq!(inbox.items().len(), 1);
        inbox.last_checked = Some(150);

        let fetched = inbox.fetch_work_context().unwrap();
        assert_eq!(fetched.company_id(), Some("co-a"));
        assert_eq!(fetched.last_checked(), Some(150));
        assert!(fetched.lease_expired(Some(50)));
        assert!(fetched.lease_expired(None));
        assert_eq!(inbox.items().len(), 1);

        let held = inbox.work_context().unwrap().clone();
        assert_eq!(held.company_id(), Some("co-a"));
        assert_eq!(held.last_checked(), Some(150));
        assert!(held.lease_expired(Some(50)));
        assert!(held.lease_expired(None));

        let raw = work(leased_a);
        assert_eq!(raw.last_checked(), None);
        assert!(!raw.lease_expired(Some(50)));

        let fetched_b = inbox.fetch_work_context().unwrap();
        assert_eq!(fetched_b.company_id(), Some("co-b"));
        assert_eq!(fetched_b.last_checked(), Some(150));
        assert!(fetched_b.lease_expired(Some(50)));
        assert!(fetched_b.lease_expired(None));
        let held_b = inbox.work_context().unwrap().clone();
        assert_eq!(held_b.company_id(), Some("co-b"));
        assert_eq!(held_b.last_checked(), Some(150));
        assert_eq!(
            inbox.context().map(|context| context.company()),
            Some("co-b")
        );
        assert!(inbox.items().is_empty());
        assert_eq!(calls.borrow().len(), 6);
    }

    #[test]
    fn flush_and_retry_non_authoritative_health_status_never_post() {
        let boom = || TransportResponse {
            status: 500,
            body: r#"{"error":{"code":"SERVER_ERROR","message":"boom"}}"#.to_owned(),
        };
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A),
            ok(HEALTH),
            boom(),
            TransportResponse {
                status: 500,
                body: String::new(),
            },
            TransportResponse {
                status: 500,
                body: String::new(),
            },
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert!(inbox.complete(1).is_err());
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(*inbox.transport.posts.borrow(), 1);
        assert_eq!(calls.borrow().len(), 6);

        let error = inbox.flush_pending().unwrap_err();
        assert!(
            error.to_string().contains("server unavailable: http 500"),
            "{error}"
        );
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(*inbox.transport.posts.borrow(), 1);
        assert_eq!(calls.borrow().len(), 7);

        let error = inbox.retry_pending(1).unwrap_err();
        assert!(
            error.to_string().contains("server unavailable: http 500"),
            "{error}"
        );
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(*inbox.transport.posts.borrow(), 1);
        assert_eq!(calls.borrow().len(), 8);
    }

    #[test]
    fn reconnect_expired_health_never_replays_and_new_intent_never_queues() {
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A),
            ok(HEALTH),
            TransportResponse {
                status: 500,
                body: r#"{"error":{"code":"SERVER_ERROR","message":"boom"}}"#.to_owned(),
            },
            TransportResponse {
                status: 401,
                body: r#"{"error":{"code":"SESSION_REVOKED","message":"revoked"}}"#.to_owned(),
            },
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert!(inbox.complete(1).is_err());
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(*inbox.transport.posts.borrow(), 1);
        assert_eq!(calls.borrow().len(), 6);

        let error = inbox.flush_pending().unwrap_err();
        assert!(
            error.to_string().contains("session expired"),
            "{error}"
        );
        assert_eq!(inbox.pending.len(), 1);
        assert!(!inbox.items()[0].done);
        assert!(inbox.session_expired());
        assert!(!inbox.writes_allowed());
        assert_eq!(*inbox.transport.posts.borrow(), 1);
        assert_eq!(calls.borrow().len(), 7);

        let error = inbox.retry_pending(1).unwrap_err();
        assert!(
            error.to_string().contains("session expired"),
            "{error}"
        );
        assert_eq!(inbox.pending.len(), 1);
        assert!(!inbox.items()[0].done);
        assert_eq!(*inbox.transport.posts.borrow(), 1);
        assert_eq!(calls.borrow().len(), 7);

        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A),
            TransportResponse {
                status: 403,
                body: r#"{"error":{"code":"SESSION_EXPIRED","message":"expired"}}"#.to_owned(),
            },
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();

        let error = inbox.complete(1).unwrap_err();
        assert!(error.contains("session expired"), "{error}");
        assert!(inbox.pending.is_empty());
        assert!(!inbox.items()[0].done);
        assert!(inbox.session_expired());
        assert!(!inbox.writes_allowed());
        assert_eq!(*inbox.transport.posts.borrow(), 0);
        assert_eq!(calls.borrow().len(), 5);
    }

    #[test]
    fn valid_work_without_parseable_stamp_drops_held_context_and_rows() {
        let (seq, _calls) = Seq::new(vec![ok(HEALTH), ok(PAGE_A)]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq)
            .with_context(Context::new("co-a", "as-a", 7, 3, None, None).unwrap());
        inbox.refresh().unwrap();
        assert!(inbox.context().is_some());
        assert_eq!(inbox.items().len(), 1);

        inbox.transport.queue.borrow_mut().push_back(ok(
            r#"{"data":{"valid":true,"companyId":"co-a","options":[{"id":"as-a","role":"employee","modules":[]}]}}"#,
        ));
        let work = inbox.fetch_work_context().unwrap();
        assert!(work.valid());
        assert!(inbox.context().is_none());
        assert!(inbox.items().is_empty());
    }

    #[test]
    fn invalid_work_fetch_keeps_the_expired_session_denied() {
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A),
            ok(HEALTH),
            TransportResponse {
                status: 401,
                body: r#"{"error":{"code":"SESSION_EXPIRED","message":"expired"}}"#.to_owned(),
            },
            ok(r#"{"data":{"valid":false}}"#),
            ok(CTX_A),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert!(inbox.complete(1).is_err());
        assert!(inbox.session_expired());
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(calls.borrow().len(), 6);

        let work = inbox.fetch_work_context().unwrap();
        assert!(!work.valid());
        assert!(inbox.session_expired());
        assert!(inbox.flush_pending().is_err());
        assert_eq!(calls.borrow().len(), 7);
        assert_eq!(*inbox.transport.posts.borrow(), 1);

        let work = inbox.fetch_work_context().unwrap();
        assert!(work.valid());
        assert!(!inbox.session_expired());
        assert_eq!(calls.borrow().len(), 8);
    }

    #[test]
    fn bootstrap_after_session_expiry_reprobes_instead_of_returning_cached_work() {
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_A),
            ok(HEALTH),
            ok(PAGE_A),
            ok(HEALTH),
            TransportResponse {
                status: 401,
                body: r#"{"error":{"code":"SESSION_EXPIRED","message":"expired"}}"#.to_owned(),
            },
            ok(HEALTH),
            ok(CTX_A),
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert!(inbox.complete(1).is_err());
        assert!(inbox.session_expired());
        assert!(inbox.work_context().is_some_and(WorkContext::valid));
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(calls.borrow().len(), 6);

        let work = inbox.bootstrap().unwrap().unwrap();
        assert!(work.valid());
        assert_eq!(calls.borrow().len(), 8);
        assert!(!inbox.session_expired());
        assert_eq!(inbox.pending.len(), 1);
    }

    #[test]
    fn principal_switch_same_stamp_drops_rows_and_pending_without_replay() {
        const CTX_U1: &str = r#"{"data":{"valid":true,"companyId":"co-a","companySlug":"a","companyName":"A Co","userId":"us-1","options":[{"id":"as-a","role":"employee","branchSlug":"hq","departmentSlug":"ops","modules":[]}],"selection":{"assignmentId":"as-a","revision":7,"assignmentVersion":3},"context":{"iam":{"permissions":["alpha.read"]},"modules":[],"sections":[],"expiresAt":1893456000000}}}"#;
        const CTX_U2: &str = r#"{"data":{"valid":true,"companyId":"co-a","companySlug":"a","companyName":"A Co","userId":"us-2","options":[{"id":"as-a","role":"employee","branchSlug":"hq","departmentSlug":"ops","modules":[]}],"selection":{"assignmentId":"as-a","revision":7,"assignmentVersion":3},"context":{"iam":{"permissions":["alpha.read"]},"modules":[],"sections":[],"expiresAt":1893456000000}}}"#;
        let (seq, calls) = Seq::new(vec![
            ok(HEALTH),
            ok(CTX_U1),
            ok(HEALTH),
            ok(PAGE_A),
            ok(HEALTH),
            TransportResponse {
                status: 500,
                body: r#"{"error":{"code":"SERVER_ERROR","message":"boom"}}"#.to_owned(),
            },
        ]);
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), seq);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();
        assert!(inbox.complete(1).is_err());
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(calls.borrow().len(), 6);

        inbox
            .transport
            .queue
            .borrow_mut()
            .push_back(ok(CTX_U2));
        let work = inbox.fetch_work_context().unwrap();
        assert!(work.valid());
        assert_eq!(work.user_id(), Some("us-2"));
        assert!(inbox.items().is_empty());
        assert!(inbox.pending.is_empty());
        assert_eq!(calls.borrow().len(), 7);

        assert_eq!(inbox.flush_pending(), Ok(()));
        assert_eq!(calls.borrow().len(), 7);
        assert_eq!(*inbox.transport.posts.borrow(), 1);
    }

    #[test]
    fn offline_probe_failure_after_failed_refresh_still_captures_then_replays() {
        let rec = Rec::many(vec![
            Ok(ok(HEALTH)),
            Ok(ok(CTX_A)),
            Ok(ok(HEALTH)),
            Ok(ok(PAGE_A)),
            Err("connection refused".to_owned()),
            Err("connection refused".to_owned()),
            Ok(ok(HEALTH)),
            Ok(ok(r#"{"data":{"id":"n-a","readAt":1710000200,"archivedAt":null}}"#)),
        ]);
        let calls = rec.calls.clone();
        let mut inbox = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), rec);
        inbox.bootstrap().unwrap().unwrap();
        inbox.refresh().unwrap();

        let error = inbox.refresh().unwrap_err();
        assert!(
            error.to_string().contains("server unavailable: connection refused"),
            "{error}"
        );
        assert!(!inbox.writes_allowed());
        assert!(inbox.pending.is_empty());

        assert_eq!(
            inbox.complete(1),
            Err("writes blocked: server unavailable: connection refused".to_string())
        );
        assert_eq!(inbox.pending.len(), 1);
        assert!(!inbox.items()[0].done);
        assert_eq!(calls.borrow().len(), 6);

        assert_eq!(inbox.flush_pending(), Ok(()));
        assert!(inbox.pending.is_empty());
        assert!(inbox.items()[0].done);
        let calls = calls.borrow();
        assert_eq!(calls.len(), 8);
        assert!(calls[4].0.ends_with("/api/health"));
        assert!(calls[5].0.ends_with("/api/health"));
        assert!(calls[6].0.ends_with("/api/health"));
        assert!(calls[7].0.ends_with("/inbox/notifications/n-a/state"));
    }

    #[test]
    fn wrapped_offline_probe_failure_after_failed_refresh_still_captures_then_replays() {
        let rec = Rec::many(vec![
            Ok(ok(HEALTH)),
            Ok(ok(CTX_A)),
            Ok(ok(HEALTH)),
            Ok(ok(PAGE_A)),
            Err("connection refused".to_owned()),
            Err("connection refused".to_owned()),
            Ok(ok(HEALTH)),
            Ok(ok(r#"{"data":{"id":"n-a","readAt":1710000200,"archivedAt":null}}"#)),
        ]);
        let calls = rec.calls.clone();
        let mut http = HttpInbox::new("https://acme.example.test", "acme", Vec::new(), rec);
        http.bootstrap().unwrap().unwrap();
        http.refresh().unwrap();
        let mut inbox = Inbox::new(http);

        let error = inbox.refresh().unwrap_err();
        assert!(
            error.contains("server unavailable: connection refused"),
            "{error}"
        );
        assert_eq!(inbox.probe(), None);
        assert!(inbox.pending_completions().is_empty());

        assert_eq!(
            inbox.complete(1),
            Err("writes blocked: server unavailable: connection refused".to_string())
        );
        assert_eq!(inbox.pending_completions(), vec![1]);
        assert!(!inbox.items()[0].done);
        assert_eq!(calls.borrow().len(), 6);

        assert_eq!(inbox.flush_pending(), Ok(()));
        assert!(inbox.pending_completions().is_empty());
        assert!(inbox.items()[0].done);
        let calls = calls.borrow();
        assert_eq!(calls.len(), 8);
        assert!(calls[7].0.ends_with("/inbox/notifications/n-a/state"));
    }

    #[test]
    fn sign_out_revoked_session_repeats_locally_without_another_call() {
        let rec = Rec::new(Ok(TransportResponse {
            status: 401,
            body: r#"{"error":{"code":"SESSION_REVOKED","message":"revoked"}}"#.to_owned(),
        }));
        let calls = rec.calls.clone();
        let mut session = HttpSession::new("https://account.example.test", Vec::new(), rec);

        let error = session.sign_out().unwrap_err();

        assert!(error.is_session_expired());
        assert!(session.signed_out());
        assert_eq!(session.sign_out(), Ok(()));
        assert_eq!(calls.borrow().len(), 1);
    }
}

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use erpx_client::wire::{
    command_key, data_envelope, error_code, error_message, escape, json_value, public_headers,
    text_of, valid_command_key,
};
use erpx_client::{Transport, TransportResponse};
use serde_json::Value;

const MAX_SAFE: i64 = erpx_client::legal_wire::SAFE_INT;
const PROJECTION_VERSION: &str = "customer-order-v1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fulfillment {
    pub number: String,
    pub created_at: i64,
    pub recorded: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordAction {
    pub action: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedFile {
    pub link_id: String,
    pub label: String,
    pub preview_available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurchaseControls {
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
    pub identity_revision: String,
}

impl PurchaseControls {
    pub fn open(&self) -> bool {
        self.history && self.settle_existing
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordReceipt {
    pub id: String,
    pub binding_id: String,
    pub order_id: String,
    pub action: String,
    pub status: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketAckReceipt {
    pub id: String,
    pub binding_id: String,
    pub response_id: String,
    pub response_version: i64,
    pub status: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportAckReceipt {
    pub id: String,
    pub request_id: String,
    pub binding_id: String,
    pub response_id: String,
    pub response_version: i64,
    pub status: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingRefund {
    pub number: String,
    pub amount_minor: i64,
    pub outstanding_minor: i64,
    pub currency: String,
    pub status: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalRecord {
    pub binding_id: String,
    pub binding_version: i64,
    pub order_id: String,
    pub number: String,
    pub kind: String,
    pub state: String,
    pub due_date: String,
    pub currency: String,
    pub updated_at: i64,
    pub fulfillments: Vec<Fulfillment>,
    pub actions: Vec<RecordAction>,
    pub pending_refunds: Vec<PendingRefund>,
    pub shared_files: Vec<SharedFile>,
    pub purchase: Option<PurchaseControls>,
    pub support_threads: Option<Value>,
}

impl PortalRecord {
    pub fn pin_id(&self) -> String {
        format!("order:{}", self.binding_id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalPage {
    pub items: Vec<PortalRecord>,
}

impl PortalPage {
    pub fn pin_ids(&self) -> Vec<String> {
        self.items.iter().map(PortalRecord::pin_id).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickAccess {
    pub pinned_ids: Option<Vec<String>>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingScope {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadResponse {
    pub id: String,
    pub version: i64,
    pub message: String,
    pub published_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    pub request_id: String,
    pub requested_at: i64,
    pub note: String,
    pub response: Option<ThreadResponse>,
    pub acknowledged_at: Option<i64>,
    pub closed_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketResponse {
    pub id: String,
    pub version: i64,
    pub message: String,
    pub published_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketItem {
    pub id: String,
    pub ticket_id: String,
    pub subject: String,
    pub summary: String,
    pub customer_name: String,
    pub version: i64,
    pub expires_at: i64,
    pub response: Option<TicketResponse>,
    pub acknowledged_at: Option<i64>,
    pub shared_files: Vec<SharedFile>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketProjection {
    pub schema_available: bool,
    pub context_key: String,
    pub items: Vec<TicketItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceLink {
    pub id: String,
    pub filename: String,
    pub media_type: String,
    pub bytes: Option<i64>,
    pub source_state: Option<String>,
    pub link_state: String,
    pub preview_available: bool,
    pub created_at: i64,
    pub expires_at: i64,
    pub bound_at: Option<i64>,
}

impl EvidenceLink {
    pub fn active(&self) -> bool {
        !matches!(self.link_state.as_str(), "withdrawn" | "expired")
    }

    pub fn ready(&self) -> bool {
        self.active() && self.source_state.as_deref() == Some("available")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceSet {
    pub id: String,
    pub component_ref: Option<String>,
    pub state: String,
    pub required_count: i64,
    pub expected_target_version: i64,
    pub links: Vec<EvidenceLink>,
}

impl EvidenceSet {
    pub fn ready_count(&self) -> usize {
        self.links.iter().filter(|link| link.ready()).count()
    }

    pub fn bindable(&self) -> bool {
        let active = self.links.iter().filter(|link| link.active());
        active.clone().all(|link| link.ready())
            && self.required_count >= 0
            && self.ready_count() as i64 >= self.required_count
    }

    pub fn pending(&self) -> bool {
        self.links.iter().any(|link| link.active()) && !self.bindable()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkStatus {
    pub link_id: String,
    pub set_id: String,
    pub source_state: Option<String>,
    pub link_state: String,
    pub scan_attempts: i64,
    pub scan_last_result: Option<String>,
    pub preview_available: bool,
    pub bindable: bool,
    pub expires_at: i64,
    pub bound_at: Option<i64>,
    pub withdrawn_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadFile {
    pub name: String,
    pub media_type: String,
    pub bytes: Arc<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceReservation {
    pub upload_intent_id: String,
    pub attachment_link_id: String,
    pub upload_url: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceUpload {
    pub upload_intent_id: String,
    pub attachment_link_id: String,
    pub source_id: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginDirectory {
    pub id: String,
    pub name: String,
    pub mode: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginContext {
    pub next: Option<String>,
    pub directory: Option<LoginDirectory>,
    pub expired_session: bool,
    pub registration: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductEntry {
    pub title: String,
    pub message: String,
}

pub trait BytesTransport: Send + Sync {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<TransportResponse, String>;
}

pub const UPLOAD_MAX_BYTES: i64 = 10 * 1024 * 1024;

pub const MAX_RESPONSE_BYTES: usize = 1_000_000;

pub fn enrollment_signup_key(token: &str, name: &str, password: &str) -> String {
    command_key(
        "customer-portal-enroll-signup",
        &[token, name.trim(), password],
    )
}

pub fn enrollment_accept_key(token: &str) -> String {
    command_key("customer-portal-enroll-accept", &[token])
}

pub fn upload_media_type(name: &str, content_type: Option<&str>) -> Option<String> {
    const MEDIA: [&str; 11] = [
        "application/pdf",
        "image/jpeg",
        "image/png",
        "image/gif",
        "image/webp",
        "text/plain",
        "application/zip",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "application/msword",
    ];
    if let Some(content_type) = content_type {
        let lowered = content_type.trim().to_lowercase();
        if MEDIA.contains(&lowered.as_str()) {
            return Some(lowered);
        }
    }
    let lowered = name.to_lowercase();
    let media = if lowered.ends_with(".pdf") {
        "application/pdf"
    } else if lowered.ends_with(".jpg") || lowered.ends_with(".jpeg") {
        "image/jpeg"
    } else if lowered.ends_with(".png") {
        "image/png"
    } else if lowered.ends_with(".gif") {
        "image/gif"
    } else if lowered.ends_with(".webp") {
        "image/webp"
    } else if lowered.ends_with(".txt") {
        "text/plain"
    } else if lowered.ends_with(".zip") {
        "application/zip"
    } else if lowered.ends_with(".docx") {
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
    } else if lowered.ends_with(".xlsx") {
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    } else if lowered.ends_with(".pptx") {
        "application/vnd.openxmlformats-officedocument.presentationml.presentation"
    } else if lowered.ends_with(".doc") {
        "application/msword"
    } else {
        return None;
    };
    Some(media.to_owned())
}

pub fn login_connection_id(value: Option<&str>) -> Option<String> {
    let value = value?;
    let shaped = value.chars().count() == 36
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-');
    shaped.then(|| value.to_owned())
}

fn dot_segment(segment: &str) -> bool {
    let bytes = segment.as_bytes();
    let mut decoded: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Some(byte) = std::str::from_utf8(&bytes[index + 1..index + 3])
                .ok()
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
            {
                decoded.push(byte);
                index += 3;
                continue;
            }
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    decoded == b"." || decoded == b".."
}

fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut decoded: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return None;
            }
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok()?;
            decoded.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

fn strip_login_params(value: &str) -> String {
    let fragment_start = value.find('#').unwrap_or(value.len());
    let (before, fragment) = value.split_at(fragment_start);
    let Some(query_start) = before.find('?') else {
        return value.to_owned();
    };
    let (path, query) = before.split_at(query_start);
    let kept: Vec<&str> = query[1..]
        .split('&')
        .filter(|pair| {
            let name = pair.split('=').next().unwrap_or_default();
            let decoded = percent_decode(name).unwrap_or_else(|| name.to_owned());
            !matches!(
                decoded.as_str(),
                "code" | "state" | "token" | "session_token" | "_rsc"
            )
        })
        .collect();
    if kept.is_empty() {
        format!("{path}{fragment}")
    } else {
        format!("{path}?{}{fragment}", kept.join("&"))
    }
}

fn is_js_space(ch: char) -> bool {
    matches!(
        ch,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}'
            | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}'
            | '\u{3000}' | '\u{feff}'
    )
}

pub fn login_return_path(value: Option<&str>) -> Option<String> {
    let value = value?;
    if value.encode_utf16().count() > 2000
        || value.chars().any(|ch| {
            ch == '\\'
                || is_js_space(ch)
                || (ch as u32) <= 0x1f
                || (ch as u32) == 0x7f
        })
    {
        return None;
    }
    let decoded = percent_decode(value)?;
    if decoded.starts_with("//")
        || decoded
            .chars()
            .any(|ch| ch == '\\' || (ch as u32) <= 0x1f || (ch as u32) == 0x7f)
    {
        return None;
    }
    let path_end = value
        .find(|ch| ch == '?' || ch == '#')
        .unwrap_or(value.len());
    let path = &value[..path_end];
    if path.contains('\\') {
        return None;
    }
    let bytes = path.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Some(byte) = std::str::from_utf8(&bytes[index + 1..index + 3])
                .ok()
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
            {
                if byte == 0x2f || byte == 0x5c || byte <= 0x1f || byte == 0x7f {
                    return None;
                }
            }
        }
        index += 1;
    }
    let rest = path
        .strip_prefix("/holdings/")
        .or_else(|| path.strip_prefix("/platform/"))?;
    let mut segments = rest.split('/');
    match segments.next() {
        Some(first) if !first.is_empty() && !dot_segment(first) => {}
        _ => return None,
    }
    if segments.any(dot_segment) {
        return None;
    }
    Some(strip_login_params(value))
}

pub fn login_directory_of(row: &Value) -> Option<LoginDirectory> {
    let id = login_connection_id(req_text(row, "id").as_deref())?;
    if req_text(row, "status").as_deref() != Some("active") {
        return None;
    }
    let name = req_text(row, "name")?;
    if !bounded(&name, 300) {
        return None;
    }
    let config = row.get("config")?;
    let mode = match config {
        Value::Object(_) => req_text(config, "mode")?,
        Value::String(text) => {
            let parsed: Value = serde_json::from_str(text).ok()?;
            req_text(&parsed, "mode")?
        }
        _ => return None,
    };
    if mode != "oidc" && mode != "ldaps" {
        return None;
    }
    Some(LoginDirectory { id, name, mode })
}

pub fn login_context(
    next: Option<&str>,
    reason: Option<&str>,
    connection: Option<&Value>,
    registration: bool,
) -> LoginContext {
    LoginContext {
        next: login_return_path(next),
        directory: connection.and_then(login_directory_of),
        expired_session: reason == Some("sign_in"),
        registration,
    }
}

pub fn product_entry(key: Option<&str>) -> Option<ProductEntry> {
    (key == Some("portal")).then(|| ProductEntry {
        title: "Customer Portal".to_owned(),
        message: "Use the document link shared with you.".to_owned(),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PublicSurfaceHost {
    Booking,
    Portal,
    LegalPortal,
    Forms,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicSurfaceTarget {
    pub host: PublicSurfaceHost,
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PublicLaunchDecision {
    Redirect(String),
    SsoRecovery(String),
    NotFound,
    InvalidDestination,
    MethodNotAllowed,
}

fn surface_id(segment: &str) -> bool {
    !segment.is_empty()
        && segment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn encode_next_target(target: &str) -> String {
    let mut encoded = String::with_capacity(target.len());
    for byte in target.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

pub fn public_surface_target(value: Option<&str>) -> Option<PublicSurfaceTarget> {
    let value = value?;
    if value.encode_utf16().count() > 2000
        || !value.starts_with('/')
        || value.starts_with("//")
        || value.chars().any(|ch| {
            ch == '\\' || is_js_space(ch) || (ch as u32) <= 0x1f || (ch as u32) == 0x7f
        })
    {
        return None;
    }
    let decoded = percent_decode(value)?;
    if decoded.starts_with("//")
        || decoded
            .chars()
            .any(|ch| ch == '\\' || (ch as u32) <= 0x1f || (ch as u32) == 0x7f)
    {
        return None;
    }
    let path_end = value
        .find(|ch| ch == '?' || ch == '#')
        .unwrap_or(value.len());
    let pathname = &value[..path_end];
    let segments: Vec<&str> = pathname[1..].split('/').collect();
    if segments.iter().any(|segment| dot_segment(segment)) {
        return None;
    }
    let host = match segments.as_slice() {
        ["book", id] if surface_id(id) => PublicSurfaceHost::Booking,
        ["book", id, sub] if surface_id(id) && surface_id(sub) => PublicSurfaceHost::Booking,
        ["customer-portal", id] if surface_id(id) => PublicSurfaceHost::Portal,
        ["customer-portal", id, "tickets"] if surface_id(id) => PublicSurfaceHost::Portal,
        ["legal-portal", id] if surface_id(id) && !matches!(*id, "enroll" | "continue") => {
            PublicSurfaceHost::LegalPortal
        }
        ["forms", id, form] if surface_id(id) && surface_id(form) => PublicSurfaceHost::Forms,
        _ => return None,
    };
    Some(PublicSurfaceTarget {
        host,
        target: strip_login_params(value),
    })
}

pub fn public_launch_path(value: Option<&str>) -> Option<String> {
    let target = public_surface_target(value)?;
    if !matches!(target.host, PublicSurfaceHost::Portal | PublicSurfaceHost::LegalPortal) {
        return None;
    }
    Some(format!(
        "/public/launch?next={}",
        encode_next_target(&target.target)
    ))
}

pub fn public_launch(
    host: Option<&str>,
    method: &str,
    at_launch_path: bool,
    next_values: &[&str],
    foreign_key: bool,
    holding_slug: Option<&str>,
    authenticated: bool,
) -> PublicLaunchDecision {
    let host_key = match host {
        Some("portal") => PublicSurfaceHost::Portal,
        Some("legal-portal") => PublicSurfaceHost::LegalPortal,
        _ => return PublicLaunchDecision::NotFound,
    };
    if !at_launch_path {
        return PublicLaunchDecision::NotFound;
    }
    if method != "GET" {
        return PublicLaunchDecision::MethodNotAllowed;
    }
    if foreign_key || next_values.len() != 1 {
        return PublicLaunchDecision::InvalidDestination;
    }
    let Some(target) = public_surface_target(Some(next_values[0])) else {
        return PublicLaunchDecision::InvalidDestination;
    };
    if target.host != host_key {
        return PublicLaunchDecision::InvalidDestination;
    }
    if let Some(slug) = holding_slug {
        let pathname = target
            .target
            .split(|ch| ch == '?' || ch == '#')
            .next()
            .unwrap_or_default();
        let scoped = pathname != "/customer-portal/tickets"
            && pathname.split('/').nth(2) != Some(slug);
        if scoped {
            return PublicLaunchDecision::InvalidDestination;
        }
    }
    if authenticated {
        PublicLaunchDecision::Redirect(target.target)
    } else {
        match public_launch_path(Some(&target.target)) {
            Some(next) => PublicLaunchDecision::SsoRecovery(next),
            None => PublicLaunchDecision::NotFound,
        }
    }
}

pub fn portal_order_deep_link(value: Option<&str>, holding_slug: &str) -> Option<String> {
    let target = public_surface_target(value)?;
    if target.host != PublicSurfaceHost::Portal {
        return None;
    }
    let fragment_start = target
        .target
        .find('#')
        .unwrap_or(target.target.len());
    let path_end = target
        .target
        .find(|ch| ch == '?' || ch == '#')
        .unwrap_or(target.target.len());
    let mut segments = target.target[..path_end].split('/').skip(1);
    if segments.next() != Some("customer-portal")
        || segments.next() != Some(holding_slug)
        || segments.next().is_some()
    {
        return None;
    }
    let query_start = target.target.find('?')?;
    if query_start > fragment_start {
        return None;
    }
    let mut order: Option<String> = None;
    for pair in target.target[query_start + 1..fragment_start].split('&') {
        let name = pair.split('=').next().unwrap_or_default();
        let decoded = percent_decode(name).unwrap_or_else(|| name.to_owned());
        if decoded != "order" {
            continue;
        }
        if order.is_some() {
            return None;
        }
        let raw = pair.split_once('=').map(|(_, value)| value)?;
        let value = percent_decode(raw)?;
        if !valid_id(&value) || value.contains('\\') {
            return None;
        }
        order = Some(value);
    }
    order
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortalError {
    Unauthorized,
    NotFound,
    Conflict(String),
    Unavailable(String),
    Invalid(String),
    VerificationDeliveryFailed(String),
}

impl fmt::Display for PortalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PortalError::Unauthorized => write!(f, "unauthorized"),
            PortalError::NotFound => write!(f, "not found"),
            PortalError::Conflict(message) => write!(f, "conflict: {message}"),
            PortalError::Unavailable(message) => write!(f, "unavailable: {message}"),
            PortalError::Invalid(message) => write!(f, "invalid request: {message}"),
            PortalError::VerificationDeliveryFailed(message) => {
                write!(f, "verification delivery failed: {message}")
            }
        }
    }
}

impl std::error::Error for PortalError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, PortalError>> + Send + 'a>>;

pub trait PortalPort: Send + Sync {
    fn list_records<'a>(&'a self) -> Fut<'a, PortalPage>;
    fn get_record_scope<'a>(&'a self, binding_id: &'a str) -> Fut<'a, Option<BindingScope>>;
    fn list_support_threads<'a>(&'a self, binding_id: &'a str) -> Fut<'a, Option<Vec<Thread>>>;
    fn get_quick_access<'a>(&'a self) -> Fut<'a, QuickAccess>;
    fn list_tickets<'a>(&'a self) -> Fut<'a, TicketProjection>;

    fn get_ticket<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TicketItem>>;

    fn get_login_directory<'a>(
        &'a self,
        _connection_id: &'a str,
    ) -> Fut<'a, Option<LoginDirectory>> {
        Box::pin(async move { Ok(None) })
    }

    fn submit_record_action<'a>(
        &'a self,
        _binding_id: &'a str,
        _expected_version: i64,
        _action: &'a str,
        _note: &'a str,
        _attachment_set_ids: &'a [String],
        _key: &'a str,
    ) -> Fut<'a, RecordReceipt> {
        Box::pin(async move {
            Err(PortalError::Unavailable(
                "Customer document actions are not available in this workspace.".into(),
            ))
        })
    }

    fn acknowledge_ticket<'a>(
        &'a self,
        _binding_id: &'a str,
        _expected_version: i64,
        _response_id: &'a str,
        _response_version: i64,
        _note: &'a str,
        _key: &'a str,
    ) -> Fut<'a, TicketAckReceipt> {
        Box::pin(async move {
            Err(PortalError::Unavailable(
                "Ticket acknowledgements are not available in this workspace.".into(),
            ))
        })
    }

    fn acknowledge_support<'a>(
        &'a self,
        _binding_id: &'a str,
        _expected_version: i64,
        _request_id: &'a str,
        _response_id: &'a str,
        _response_version: i64,
        _note: &'a str,
        _key: &'a str,
    ) -> Fut<'a, SupportAckReceipt> {
        Box::pin(async move {
            Err(PortalError::Unavailable(
                "Support acknowledgements are not available in this workspace.".into(),
            ))
        })
    }

    fn save_quick_access<'a>(
        &'a self,
        _pinned_ids: Option<&'a [String]>,
        _expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, QuickAccess> {
        Box::pin(async move {
            Err(PortalError::Unavailable(
                "Quick access saving is not available in this workspace.".into(),
            ))
        })
    }

    fn enroll_signup<'a>(
        &'a self,
        token: &'a str,
        name: &'a str,
        password: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            let key = enrollment_signup_key(token, name, password);
            self.enroll_signup_with_key(token, name, password, &key)
                .await
        })
    }

    fn enroll_signup_with_key<'a>(
        &'a self,
        _token: &'a str,
        _name: &'a str,
        _password: &'a str,
        _key: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            Err(PortalError::Unavailable(
                "Portal enrollment is not available in this workspace.".into(),
            ))
        })
    }

    fn enroll_accept<'a>(&'a self, token: &'a str) -> Fut<'a, String> {
        Box::pin(async move {
            let key = enrollment_accept_key(token);
            self.enroll_accept_with_key(token, &key).await
        })
    }

    fn enroll_accept_with_key<'a>(&'a self, _token: &'a str, _key: &'a str) -> Fut<'a, String> {
        Box::pin(async move {
            Err(PortalError::Unavailable(
                "Portal enrollment is not available in this workspace.".into(),
            ))
        })
    }

    fn list_evidence_sets<'a>(
        &'a self,
        _binding_id: &'a str,
        _expected_version: i64,
    ) -> Fut<'a, Vec<EvidenceSet>> {
        Box::pin(async move {
            Err(PortalError::Unavailable(
                "Support evidence files are not available in this workspace.".into(),
            ))
        })
    }

    fn get_evidence_status<'a>(&'a self, _link_id: &'a str) -> Fut<'a, LinkStatus> {
        Box::pin(async move {
            Err(PortalError::Unavailable(
                "Support evidence files are not available in this workspace.".into(),
            ))
        })
    }

    fn withdraw_evidence<'a>(
        &'a self,
        _link_id: &'a str,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, LinkStatus> {
        Box::pin(async move {
            Err(PortalError::Unavailable(
                "Support evidence files are not available in this workspace.".into(),
            ))
        })
    }

    fn upload_available(&self) -> bool {
        false
    }

    fn create_evidence_set<'a>(
        &'a self,
        _binding_id: &'a str,
        _expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, EvidenceSet> {
        Box::pin(async move {
            Err(PortalError::Unavailable(
                "Support evidence uploads are not available in this workspace.".into(),
            ))
        })
    }

    fn reserve_evidence_file<'a>(
        &'a self,
        _set_id: &'a str,
        _filename: &'a str,
        _media_type: &'a str,
        _bytes_len: i64,
        _key: &'a str,
    ) -> Fut<'a, EvidenceReservation> {
        Box::pin(async move {
            Err(PortalError::Unavailable(
                "Support evidence uploads are not available in this workspace.".into(),
            ))
        })
    }

    fn upload_evidence_file<'a>(
        &'a self,
        _reservation: &'a EvidenceReservation,
        _media_type: &'a str,
        _bytes: &'a [u8],
    ) -> Fut<'a, EvidenceUpload> {
        Box::pin(async move {
            Err(PortalError::Unavailable(
                "Support evidence uploads are not available in this workspace.".into(),
            ))
        })
    }
}

const CTX_HEADERS: [&str; 18] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
    "x-erpx-context-user",
    "x-erpx-context-holding",
    "x-erpx-context-branch",
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
    "x-erpx-requested-company",
    "x-erpx-context-role",
    "x-erpx-context-roles",
    "x-erpx-context-department",
    "x-erpx-context-permissions",
    "x-erpx-context-record",
];

pub struct HttpPortalPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    transport: T,
    upload_transport: Option<Arc<dyn BytesTransport>>,
}

impl<T: Transport> HttpPortalPort<T> {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Self {
        Self {
            base: base_url.into().trim_end_matches('/').to_owned(),
            slug: holding_slug.into(),
            headers,
            transport,
            upload_transport: None,
        }
    }

    pub fn with_upload_transport(mut self, transport: Arc<dyn BytesTransport>) -> Self {
        self.upload_transport = Some(transport);
        self
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        public_headers(&self.headers, &CTX_HEADERS)
    }

    fn send(&self, url: &str) -> Result<TransportResponse, FetchError> {
        if self.slug.is_empty() {
            return Err(FetchError::Invalid("holding slug is required".into()));
        }
        let reply = bounded_reply(
            self.transport
                .get(url, &self.send_headers())
                .map_err(FetchError::Transport),
        )?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        })
    }

    fn get(&self, url: &str) -> Result<TransportResponse, PortalError> {
        self.send(url).map_err(FetchError::into_error)
    }

    fn get_opt(
        &self,
        url: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, PortalError> {
        match self.send(url) {
            Ok(reply) => Ok(Some(reply)),
            Err(FetchError::Http {
                status: 404,
                code: Some(code),
                ..
            }) if not_found_codes.contains(&code.as_str()) => Ok(None),
            Err(error) => Err(error.into_error()),
        }
    }

    fn post(
        &self,
        url: &str,
        body: &str,
        extra: &[(String, String)],
    ) -> Result<TransportResponse, PortalError> {
        let mut headers = self.send_headers();
        headers.extend(
            extra
                .iter()
                .filter(|(name, _)| {
                    !CTX_HEADERS
                        .iter()
                        .any(|seen| seen.eq_ignore_ascii_case(name))
                })
                .cloned(),
        );
        let reply = bounded_reply(
            self.transport
                .post(url, &headers, body)
                .map_err(FetchError::Transport),
        )
        .map_err(FetchError::into_error)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        }
        .into_error())
    }

    fn put_bytes(
        &self,
        url: &str,
        media_type: &str,
        body: &[u8],
    ) -> Result<TransportResponse, PortalError> {
        let transport = self.upload_transport.as_ref().ok_or_else(|| {
            PortalError::Unavailable(
                "Support evidence uploads are not available in this workspace.".into(),
            )
        })?;
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
        headers.push(("content-type".to_owned(), media_type.to_owned()));
        let reply = bounded_reply(
            transport
                .put_bytes(url, &headers, body)
                .map_err(FetchError::Transport),
        )
        .map_err(FetchError::into_error)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        }
        .into_error())
    }

    fn upload_url_for(&self, reservation: &EvidenceReservation) -> Result<String, PortalError> {
        let malformed = || PortalError::Unavailable("malformed support evidence reply".into());
        let expected = format!(
            "/api/customer-portal/{}/attachments/uploads/{}/content",
            escape(&self.slug),
            escape(&reservation.upload_intent_id)
        );
        if reservation.upload_url == expected {
            return Ok(format!("{}{expected}", self.base));
        }
        if reservation
            .upload_url
            .strip_prefix(self.base.as_str())
            .is_some_and(|path| path == expected)
        {
            return Ok(reservation.upload_url.clone());
        }
        Err(malformed())
    }

    fn enroll_url(&self) -> String {
        format!("{}/api/customer-portal/enroll", self.base)
    }

    fn enroll_post(
        &self,
        body: &str,
        key: &str,
        keep_cookie: bool,
    ) -> Result<TransportResponse, PortalError> {
        let mut headers: Vec<(String, String)> = self
            .send_headers()
            .into_iter()
            .filter(|(name, _)| {
                !(name.eq_ignore_ascii_case("authorization")
                    || name.eq_ignore_ascii_case("idempotency-key")
                    || name.eq_ignore_ascii_case("content-type")
                    || name.eq_ignore_ascii_case("origin")
                    || name.to_ascii_lowercase().starts_with("x-erpx-")
                    || (!keep_cookie && name.eq_ignore_ascii_case("cookie")))
            })
            .collect();
        if let Some(origin) = enroll_origin(&headers, &self.base) {
            headers.push(("origin".to_owned(), origin));
        }
        headers.extend(command_headers(key));
        let reply = bounded_reply(
            self.transport
                .post(&self.enroll_url(), &headers, body)
                .map_err(FetchError::Transport),
        )
        .map_err(FetchError::into_error)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        }
        .into_error())
    }

    fn check_slug(&self) -> Result<(), PortalError> {
        if self.slug.is_empty() {
            return Err(PortalError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }

    fn check_record(&self, id: &str) -> Result<(), PortalError> {
        if !valid_id(id) {
            return Err(PortalError::Invalid("binding id is required".into()));
        }
        if self.slug.is_empty() {
            return Err(PortalError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }

    fn portal_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/customer-portal/{}{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn binding_url(&self, binding_id: &str, suffix: &str) -> String {
        format!(
            "{}/api/v1/portals/{}/customer-access/binding/{}{}",
            self.base,
            escape(&self.slug),
            escape(binding_id),
            suffix
        )
    }

    fn evidence_url(&self, suffix: &str) -> String {
        self.portal_url(&format!("/attachments{suffix}"))
    }

    fn threads_url(&self, binding_id: &str) -> String {
        format!(
            "{}/api/v1/portals/{}/customer-access/support/threads/{}",
            self.base,
            escape(&self.slug),
            escape(binding_id)
        )
    }

    fn support_ack_url(&self, request_id: &str) -> String {
        format!(
            "{}/api/v1/portals/{}/customer-access/support/{}/acknowledge",
            self.base,
            escape(&self.slug),
            escape(request_id)
        )
    }
}

fn bounded_reply(
    reply: Result<TransportResponse, FetchError>,
) -> Result<TransportResponse, FetchError> {
    let reply = reply?;
    if reply.body.len() > MAX_RESPONSE_BYTES {
        return Err(FetchError::Transport("response body too large".into()));
    }
    Ok(reply)
}

enum FetchError {
    Transport(String),
    Http {
        status: u16,
        code: Option<String>,
        message: String,
    },
    Invalid(String),
}

impl FetchError {
    fn into_error(self) -> PortalError {
        match self {
            FetchError::Transport(message) => PortalError::Unavailable(message),
            FetchError::Invalid(message) => PortalError::Invalid(message),
            FetchError::Http {
                status: _,
                code,
                message,
            } if code.as_deref() == Some("VERIFICATION_EMAIL_DELIVERY_FAILED") => {
                PortalError::VerificationDeliveryFailed(message)
            }
            FetchError::Http {
                status, message, ..
            } => match status {
                401 | 403 => PortalError::Unauthorized,
                404 => PortalError::NotFound,
                409 => PortalError::Conflict(message),
                400 | 422 => PortalError::Invalid(message),
                _ => PortalError::Unavailable(message),
            },
        }
    }
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
}

fn bounded(value: &str, max: usize) -> bool {
    !value.is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

fn req_text(row: &Value, key: &str) -> Option<String> {
    text_of(row, key).map(str::to_owned)
}

fn req_int(row: &Value, key: &str) -> Option<i64> {
    row.get(key).and_then(Value::as_i64)
}

fn req_bool(row: &Value, key: &str) -> Option<bool> {
    row.get(key).and_then(Value::as_bool)
}

fn opt_int(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(value) => value.as_i64().map(Some),
        None => None,
    }
}

fn opt_text(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(Value::String(text)) if valid_id(text) => Some(Some(text.clone())),
        _ => None,
    }
}

fn data_of(body: &str) -> Result<Value, PortalError> {
    data_envelope(body).map_err(PortalError::Unavailable)
}

fn fulfillment_of(row: &Value) -> Option<Fulfillment> {
    let number = req_text(row, "number")?;
    if !bounded(&number, 300) {
        return None;
    }
    Some(Fulfillment {
        number,
        created_at: req_int(row, "createdAt").filter(|value| (0..=MAX_SAFE).contains(value))?,
        recorded: req_bool(row, "recorded")?,
    })
}

fn action_of(row: &Value) -> Option<RecordAction> {
    let action = req_text(row, "action")?;
    if !bounded(&action, 64) {
        return None;
    }
    Some(RecordAction {
        action,
        created_at: req_int(row, "createdAt").filter(|value| (0..=MAX_SAFE).contains(value))?,
    })
}

fn refund_of(row: &Value) -> Option<PendingRefund> {
    let refund = PendingRefund {
        number: req_text(row, "number")?,
        amount_minor: req_int(row, "amountMinor").or_else(|| req_int(row, "amount_minor"))?,
        outstanding_minor: req_int(row, "outstandingMinor")
            .or_else(|| req_int(row, "outstanding_minor"))?,
        currency: req_text(row, "currency")?,
        status: req_text(row, "status")?,
        created_at: req_int(row, "createdAt").or_else(|| req_int(row, "created_at"))?,
    };
    (bounded(&refund.number, 300)
        && (1..=MAX_SAFE).contains(&refund.amount_minor)
        && (1..=MAX_SAFE).contains(&refund.outstanding_minor)
        && refund.outstanding_minor <= refund.amount_minor
        && bounded(&refund.currency, 8)
        && matches!(refund.status.as_str(), "pending" | "approved")
        && (0..=MAX_SAFE).contains(&refund.created_at))
        .then_some(refund)
}

fn refunds_of(row: &Value) -> Option<Vec<PendingRefund>> {
    match row.get("pendingRefunds").or_else(|| row.get("pending_refunds")) {
        None | Some(Value::Null) => Some(Vec::new()),
        Some(Value::Array(rows)) if rows.len() <= 100 => {
            let refunds = rows.iter().map(refund_of).collect::<Option<Vec<_>>>()?;
            let mut seen = std::collections::BTreeSet::new();
            refunds
                .iter()
                .all(|refund| seen.insert(refund.number.clone()))
                .then_some(refunds)
        }
        _ => None,
    }
}

fn shared_file_of(row: &Value) -> Option<SharedFile> {
    let link_id = req_text(row, "linkId")?;
    let label = req_text(row, "label")?;
    if !bounded(&link_id, 200) || !bounded(&label, 300) {
        return None;
    }
    let preview_available = req_bool(row, "previewAvailable")?;
    if !preview_available {
        return None;
    }
    Some(SharedFile {
        link_id,
        label,
        preview_available,
    })
}

fn shared_files_of(row: &Value, key: &str) -> Option<Vec<SharedFile>> {
    match row.get(key) {
        None => Some(Vec::new()),
        Some(Value::Array(rows)) if rows.len() <= 20 => rows.iter().map(shared_file_of).collect(),
        _ => None,
    }
}

fn loose_text(row: &Value, key: &str) -> Option<String> {
    let value = req_text(row, key)?;
    if value.chars().count() <= 300 && !value.chars().any(char::is_control) {
        Some(value)
    } else {
        None
    }
}

fn purchase_of(row: &Value) -> Option<Option<PurchaseControls>> {
    match row.get("purchase") {
        None | Some(Value::Null) => Some(None),
        Some(value) => Some(Some(PurchaseControls {
            settle_existing: req_bool(value, "settleExisting")?,
            history: req_bool(value, "history")?,
            revision: loose_text(value, "revision")?,
            identity_revision: loose_text(value, "identityRevision")?,
        })),
    }
}

fn body_text(row: &Value, key: &str, max: usize) -> Option<String> {
    let value = req_text(row, key)?;
    let controls = value
        .chars()
        .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'));
    (!controls && value.chars().count() <= max).then_some(value)
}

fn support_threads_of(row: &Value) -> Option<Option<Value>> {
    match row.get("supportThreads") {
        None | Some(Value::Null) => Some(None),
        Some(value @ Value::Array(rows)) if rows.len() <= 100 => rows
            .iter()
            .all(|thread| thread_of(thread).is_some())
            .then(|| Some(value.clone())),
        _ => None,
    }
}

fn record_of(row: &Value) -> Option<PortalRecord> {
    let binding_id = req_text(row, "binding_id")?;
    let order_id = req_text(row, "order_id")?;
    let number = req_text(row, "number")?;
    let kind = req_text(row, "kind")?;
    let state = req_text(row, "state")?;
    let due_date = req_text(row, "due_date")?;
    let currency = req_text(row, "currency")?;
    if !valid_id(&binding_id)
        || !valid_id(&order_id)
        || !bounded(&number, 300)
        || !bounded(&kind, 64)
        || !bounded(&state, 64)
        || !bounded(&due_date, 32)
        || !bounded(&currency, 8)
    {
        return None;
    }
    let fulfillments = match row.get("fulfillments") {
        Some(Value::Array(rows)) if rows.len() <= 100 => rows
            .iter()
            .map(fulfillment_of)
            .collect::<Option<Vec<_>>>()?,
        _ => return None,
    };
    let actions = match row.get("actions") {
        Some(Value::Array(rows)) if rows.len() <= 100 => {
            rows.iter().map(action_of).collect::<Option<Vec<_>>>()?
        }
        _ => return None,
    };
    Some(PortalRecord {
        binding_id,
        binding_version: req_int(row, "binding_version")
            .filter(|value| (1..=MAX_SAFE).contains(value))?,
        order_id,
        number,
        kind,
        state,
        due_date,
        currency,
        updated_at: req_int(row, "updated_at").filter(|value| (0..=MAX_SAFE).contains(value))?,
        fulfillments,
        actions,
        pending_refunds: refunds_of(row)?,
        shared_files: shared_files_of(row, "sharedFiles")?,
        purchase: purchase_of(row)?,
        support_threads: support_threads_of(row)?,
    })
}

fn record_rows(data: &Value) -> Result<PortalPage, PortalError> {
    let malformed = || PortalError::Unavailable("malformed portal record row".into());
    if req_text(data, "projectionVersion").as_deref() != Some(PROJECTION_VERSION) {
        return Err(malformed());
    }
    let rows = data
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if rows.len() > 201 {
        return Err(malformed());
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let record = record_of(row).ok_or_else(malformed)?;
        if !seen.insert(record.binding_id.clone()) {
            return Err(malformed());
        }
        items.push(record);
    }
    Ok(PortalPage { items })
}

fn quick_access_of(data: &Value) -> Result<QuickAccess, PortalError> {
    let malformed = || PortalError::Unavailable("malformed quick-access reply".into());
    let version = req_int(data, "version")
        .filter(|value| (0..=MAX_SAFE).contains(value))
        .ok_or_else(malformed)?;
    let pinned_ids = match data.get("pinnedIds") {
        Some(Value::Null) => None,
        Some(Value::Array(rows)) if rows.len() <= 6 => {
            let mut seen = std::collections::BTreeSet::new();
            let mut ids = Vec::with_capacity(rows.len());
            for row in rows {
                let id = row.as_str().ok_or_else(malformed)?;
                if id.is_empty()
                    || id.encode_utf16().count() > 200
                    || id.chars().any(char::is_control)
                    || !seen.insert(id.to_owned())
                {
                    return Err(malformed());
                }
                ids.push(id.to_owned());
            }
            Some(ids)
        }
        _ => return Err(malformed()),
    };
    Ok(QuickAccess {
        pinned_ids,
        version,
    })
}

fn scope_of(row: &Value) -> Option<BindingScope> {
    let id = req_text(row, "id")?;
    let company_id = req_text(row, "company_id")?;
    if !valid_id(&id) || !valid_id(&company_id) {
        return None;
    }
    Some(BindingScope {
        id,
        company_id,
        branch_id: opt_text(row, "branch_id")?,
        department_id: opt_text(row, "department_id")?,
        version: req_int(row, "version").filter(|value| (0..=MAX_SAFE).contains(value))?,
    })
}

fn thread_response_of(row: &Value) -> Option<ThreadResponse> {
    let id = req_text(row, "id")?;
    if !valid_id(&id) {
        return None;
    }
    Some(ThreadResponse {
        id,
        version: req_int(row, "version").filter(|value| (0..=MAX_SAFE).contains(value))?,
        message: body_text(row, "message", 4000)?,
        published_at: req_int(row, "publishedAt")
            .filter(|value| (0..=MAX_SAFE).contains(value))?,
    })
}

fn thread_of(row: &Value) -> Option<Thread> {
    let request_id = req_text(row, "requestId")?;
    if !valid_id(&request_id) {
        return None;
    }
    let response = match row.get("response") {
        Some(Value::Null) => None,
        Some(value) => Some(thread_response_of(value)?),
        None => return None,
    };
    let acknowledged_at = match opt_int(row, "acknowledgedAt")? {
        None => None,
        Some(value) if (0..=MAX_SAFE).contains(&value) => Some(value),
        _ => return None,
    };
    let closed_at = match opt_int(row, "closedAt")? {
        None => None,
        Some(value) if (0..=MAX_SAFE).contains(&value) => Some(value),
        _ => return None,
    };
    Some(Thread {
        request_id,
        requested_at: req_int(row, "requestedAt")
            .filter(|value| (0..=MAX_SAFE).contains(value))?,
        note: body_text(row, "note", 4000)?,
        response,
        acknowledged_at,
        closed_at,
    })
}

fn ticket_response_of(row: &Value) -> Option<TicketResponse> {
    let id = req_text(row, "id")?;
    if !valid_id(&id) {
        return None;
    }
    Some(TicketResponse {
        id,
        version: req_int(row, "version").filter(|value| (1..=MAX_SAFE).contains(value))?,
        message: body_text(row, "message", 4000).filter(|value| !value.is_empty())?,
        published_at: req_int(row, "publishedAt")
            .filter(|value| (0..=MAX_SAFE).contains(value))?,
    })
}

fn ticket_of(row: &Value) -> Option<TicketItem> {
    let id = req_text(row, "id")?;
    let ticket_id = req_text(row, "ticketId")?;
    let subject = req_text(row, "subject")?;
    let summary = body_text(row, "summary", 4000).filter(|value| !value.is_empty())?;
    let customer_name = req_text(row, "customerName")?;
    if !valid_id(&id)
        || !valid_id(&ticket_id)
        || !bounded(&subject, 300)
        || !bounded(&customer_name, 300)
    {
        return None;
    }
    let response = match row.get("response") {
        Some(Value::Null) => None,
        Some(value) => Some(ticket_response_of(value)?),
        None => return None,
    };
    let acknowledged_at = match opt_int(row, "acknowledgedAt")? {
        None => None,
        Some(value) if (0..=MAX_SAFE).contains(&value) => Some(value),
        _ => return None,
    };
    Some(TicketItem {
        id,
        ticket_id,
        subject,
        summary,
        customer_name,
        version: req_int(row, "version").filter(|value| (1..=MAX_SAFE).contains(value))?,
        expires_at: req_int(row, "expiresAt")
            .filter(|value| (0..=MAX_SAFE).contains(value))?,
        response,
        acknowledged_at,
        shared_files: shared_files_of(row, "sharedFiles")?,
    })
}

fn ticket_projection_of(data: &Value) -> Result<TicketProjection, PortalError> {
    let malformed = || PortalError::Unavailable("malformed ticket projection row".into());
    let context_key = req_text(data, "contextKey")
        .filter(|value| {
            value.len() == 64
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        })
        .ok_or_else(malformed)?;
    let schema_available = req_bool(data, "schemaAvailable").ok_or_else(malformed)?;
    let rows = data
        .get("items")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 100)
        .ok_or_else(malformed)?;
    let mut seen = std::collections::BTreeSet::new();
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let item = ticket_of(row).ok_or_else(malformed)?;
        if !seen.insert(item.id.clone()) {
            return Err(malformed());
        }
        items.push(item);
    }
    Ok(TicketProjection {
        schema_available,
        context_key,
        items,
    })
}

fn opt_bounded(row: &Value, key: &str, max: usize) -> Option<Option<String>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(Value::String(text)) if bounded(text, max) => Some(Some(text.clone())),
        _ => None,
    }
}

fn safe_opt(row: &Value, key: &str) -> Option<Option<i64>> {
    match opt_int(row, key)? {
        None => Some(None),
        Some(value) if (0..=MAX_SAFE).contains(&value) => Some(Some(value)),
        _ => None,
    }
}

fn evidence_link_of(row: &Value) -> Option<EvidenceLink> {
    let id = req_text(row, "id")?;
    let filename = req_text(row, "filename")?;
    let media_type = req_text(row, "mediaType")?;
    let link_state = req_text(row, "linkState")?;
    if !valid_id(&id)
        || !bounded(&filename, 255)
        || !bounded(&media_type, 100)
        || !bounded(&link_state, 64)
    {
        return None;
    }
    Some(EvidenceLink {
        id,
        filename,
        media_type,
        bytes: safe_opt(row, "bytes")?,
        source_state: opt_bounded(row, "sourceState", 64)?,
        link_state,
        preview_available: req_bool(row, "previewAvailable")?,
        created_at: req_int(row, "createdAt").filter(|value| (0..=MAX_SAFE).contains(value))?,
        expires_at: req_int(row, "expiresAt").filter(|value| (0..=MAX_SAFE).contains(value))?,
        bound_at: safe_opt(row, "boundAt")?,
    })
}

fn evidence_set_of(row: &Value, binding_id: &str) -> Option<EvidenceSet> {
    let id = req_text(row, "id")?;
    let state = req_text(row, "state")?;
    if !valid_id(&id)
        || !bounded(&state, 32)
        || req_text(row, "targetType").as_deref() != Some("customer_access_binding")
        || req_text(row, "targetId").as_deref() != Some(binding_id)
        || req_text(row, "componentKind").as_deref() != Some("action")
        || req_text(row, "purposeKey").as_deref() != Some("customer_support_evidence")
    {
        return None;
    }
    let links = match row.get("links") {
        Some(Value::Array(rows)) if rows.len() <= 100 => {
            rows.iter().map(evidence_link_of).collect::<Option<Vec<_>>>()?
        }
        _ => return None,
    };
    let mut seen = std::collections::BTreeSet::new();
    if links.iter().any(|link| !seen.insert(link.id.clone())) {
        return None;
    }
    Some(EvidenceSet {
        id,
        component_ref: opt_bounded(row, "componentRef", 180)?,
        state,
        required_count: req_int(row, "requiredCount")
            .filter(|value| (0..=MAX_SAFE).contains(value))?,
        expected_target_version: req_int(row, "expectedTargetVersion")
            .filter(|value| (1..=MAX_SAFE).contains(value))?,
        links,
    })
}

fn evidence_sets_of(data: &Value, binding_id: &str) -> Result<Vec<EvidenceSet>, PortalError> {
    let malformed = || PortalError::Unavailable("malformed support evidence reply".into());
    let rows = data.as_array().ok_or_else(malformed)?;
    if rows.len() > 20 {
        return Err(malformed());
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut sets = Vec::with_capacity(rows.len());
    for row in rows {
        let set = evidence_set_of(row, binding_id).ok_or_else(malformed)?;
        if !seen.insert(set.id.clone()) {
            return Err(malformed());
        }
        sets.push(set);
    }
    Ok(sets)
}

fn link_status_of(data: &Value, link_id: &str) -> Result<LinkStatus, PortalError> {
    let malformed = || PortalError::Unavailable("malformed support evidence status".into());
    let scan = data.get("scan").ok_or_else(malformed)?;
    let status = LinkStatus {
        link_id: req_text(data, "linkId").ok_or_else(malformed)?,
        set_id: req_text(data, "setId").filter(|value| valid_id(value)).ok_or_else(malformed)?,
        source_state: opt_bounded(data, "sourceState", 64).ok_or_else(malformed)?,
        link_state: req_text(data, "linkState")
            .filter(|value| bounded(value, 64))
            .ok_or_else(malformed)?,
        scan_attempts: req_int(scan, "attempts").filter(|value| (0..=12).contains(value)).ok_or_else(malformed)?,
        scan_last_result: opt_bounded(scan, "lastResult", 64).ok_or_else(malformed)?,
        preview_available: req_bool(data, "previewAvailable").ok_or_else(malformed)?,
        bindable: req_bool(data, "bindable").ok_or_else(malformed)?,
        expires_at: req_int(data, "expiresAt")
            .filter(|value| (0..=MAX_SAFE).contains(value))
            .ok_or_else(malformed)?,
        bound_at: safe_opt(data, "boundAt").ok_or_else(malformed)?,
        withdrawn_at: safe_opt(data, "withdrawnAt").ok_or_else(malformed)?,
    };
    if status.link_id != link_id {
        return Err(malformed());
    }
    Ok(status)
}

fn evidence_reservation_of(data: &Value) -> Result<EvidenceReservation, PortalError> {
    let malformed = || PortalError::Unavailable("malformed support evidence reply".into());
    let reservation = EvidenceReservation {
        upload_intent_id: req_text(data, "uploadIntentId")
            .filter(|value| valid_id(value))
            .ok_or_else(malformed)?,
        attachment_link_id: req_text(data, "attachmentLinkId")
            .filter(|value| valid_id(value))
            .ok_or_else(malformed)?,
        upload_url: req_text(data, "uploadUrl")
            .filter(|value| !value.is_empty() && value.chars().count() <= 2048)
            .ok_or_else(malformed)?,
        expires_at: req_int(data, "expiresAt")
            .filter(|value| (0..=MAX_SAFE).contains(value))
            .ok_or_else(malformed)?,
    };
    Ok(reservation)
}

fn evidence_upload_of(
    data: &Value,
    reservation: &EvidenceReservation,
) -> Result<EvidenceUpload, PortalError> {
    let malformed = || PortalError::Unavailable("malformed support evidence reply".into());
    let upload = EvidenceUpload {
        upload_intent_id: req_text(data, "uploadIntentId").ok_or_else(malformed)?,
        attachment_link_id: req_text(data, "attachmentLinkId").ok_or_else(malformed)?,
        source_id: req_text(data, "sourceId")
            .filter(|value| valid_id(value))
            .ok_or_else(malformed)?,
        state: req_text(data, "state")
            .filter(|value| bounded(value, 64))
            .ok_or_else(malformed)?,
    };
    if upload.upload_intent_id != reservation.upload_intent_id
        || upload.attachment_link_id != reservation.attachment_link_id
        || !matches!(upload.state.as_str(), "quarantined" | "scanning" | "available")
        || req_text(data, "status").as_deref() != Some("scan_pending")
    {
        return Err(malformed());
    }
    Ok(upload)
}

fn withdraw_reason(reason: &str) -> Result<String, PortalError> {
    let reason = reason.trim();
    if !(3..=1000).contains(&reason.chars().count()) || reason.chars().any(char::is_control) {
        return Err(PortalError::Invalid(
            "Add a withdrawal reason of at least 3 characters.".into(),
        ));
    }
    Ok(reason.to_owned())
}

fn version_ok(value: i64, min: i64) -> bool {
    (min..=MAX_SAFE).contains(&value)
}

fn trimmed_note(note: &str) -> Result<String, PortalError> {
    let note = note.trim();
    if note.encode_utf16().count() > 500 || note.chars().any(char::is_control) {
        return Err(PortalError::Invalid(
            "Record a note of at most 500 characters.".into(),
        ));
    }
    Ok(note.to_owned())
}

fn key_ok(key: &str) -> Result<(), PortalError> {
    if valid_command_key(key) {
        Ok(())
    } else {
        Err(PortalError::Invalid("idempotency key is required".into()))
    }
}

fn command_headers(key: &str) -> Vec<(String, String)> {
    vec![
        ("content-type".to_owned(), "application/json".to_owned()),
        ("idempotency-key".to_owned(), key.to_owned()),
    ]
}

fn record_receipt_of(
    data: &Value,
    binding_id: &str,
    action: &str,
) -> Result<RecordReceipt, PortalError> {
    let malformed = || PortalError::Unavailable("malformed customer action receipt".into());
    let receipt = RecordReceipt {
        id: req_text(data, "id").filter(|value| valid_id(value)).ok_or_else(malformed)?,
        binding_id: req_text(data, "bindingId").ok_or_else(malformed)?,
        order_id: req_text(data, "orderId").filter(|value| valid_id(value)).ok_or_else(malformed)?,
        action: req_text(data, "action").ok_or_else(malformed)?,
        status: req_text(data, "status").filter(|value| bounded(value, 64)).ok_or_else(malformed)?,
        created_at: req_int(data, "createdAt")
            .filter(|value| (0..=MAX_SAFE).contains(value))
            .ok_or_else(malformed)?,
    };
    if receipt.binding_id != binding_id || receipt.action != action || receipt.status != "recorded"
    {
        return Err(malformed());
    }
    Ok(receipt)
}

fn ticket_ack_of(
    data: &Value,
    binding_id: &str,
    response_id: &str,
    response_version: i64,
    key: &str,
) -> Result<TicketAckReceipt, PortalError> {
    let malformed = || PortalError::Unavailable("malformed ticket acknowledgement".into());
    let receipt = TicketAckReceipt {
        id: req_text(data, "id").ok_or_else(malformed)?,
        binding_id: req_text(data, "bindingId").ok_or_else(malformed)?,
        response_id: req_text(data, "responseId").ok_or_else(malformed)?,
        response_version: req_int(data, "responseVersion").ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        created_at: req_int(data, "createdAt")
            .filter(|value| (0..=MAX_SAFE).contains(value))
            .ok_or_else(malformed)?,
    };
    if receipt.id != format!("support-portal-ack-{key}")
        || receipt.binding_id != binding_id
        || receipt.response_id != response_id
        || receipt.response_version != response_version
        || receipt.status != "acknowledged"
    {
        return Err(malformed());
    }
    Ok(receipt)
}

fn support_ack_of(
    data: &Value,
    request_id: &str,
    binding_id: &str,
    response_id: &str,
    response_version: i64,
) -> Result<SupportAckReceipt, PortalError> {
    let malformed = || PortalError::Unavailable("malformed support acknowledgement".into());
    let receipt = SupportAckReceipt {
        id: req_text(data, "id").filter(|value| valid_id(value)).ok_or_else(malformed)?,
        request_id: req_text(data, "requestId").ok_or_else(malformed)?,
        binding_id: req_text(data, "bindingId").ok_or_else(malformed)?,
        response_id: req_text(data, "responseId").ok_or_else(malformed)?,
        response_version: req_int(data, "responseVersion").ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        created_at: req_int(data, "createdAt")
            .filter(|value| (0..=MAX_SAFE).contains(value))
            .ok_or_else(malformed)?,
    };
    if receipt.request_id != request_id
        || receipt.binding_id != binding_id
        || receipt.response_id != response_id
        || receipt.response_version != response_version
        || receipt.status != "acknowledged"
    {
        return Err(malformed());
    }
    Ok(receipt)
}

fn enroll_token(token: &str) -> Result<(), PortalError> {
    if token.is_empty()
        || token.chars().count() > 2048
        || token.chars().any(char::is_control)
    {
        return Err(PortalError::Invalid(
            "Open the complete invitation link from your email.".into(),
        ));
    }
    Ok(())
}

fn exact_keys(row: &Value, want: &[&str]) -> bool {
    let Some(object) = row.as_object() else {
        return false;
    };
    if object.len() != want.len() {
        return false;
    }
    let mut got: Vec<&str> = object.keys().map(String::as_str).collect();
    let mut want_sorted: Vec<&str> = want.to_vec();
    got.sort_unstable();
    want_sorted.sort_unstable();
    got == want_sorted
}

fn enroll_id(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.chars().count() <= max
        && !value.contains(['/', '\\'])
        && !value.chars().any(char::is_control)
}

fn enroll_email(value: &str) -> bool {
    value.chars().count() <= 254
        && value == value.to_lowercase()
        && value.split('@').count() == 2
        && value.split('@').next().is_some_and(|local| !local.is_empty())
        && value.split('@').nth(1).is_some_and(|domain| domain.contains('.'))
        && !value.chars().any(|ch| ch.is_whitespace() || ch.is_control())
}

fn enroll_origin(headers: &[(String, String)], base: &str) -> Option<String> {
    let authority = |value: &str| {
        (!value.is_empty()
            && value.chars().count() <= 1024
            && !value.contains(['@', '?', '#', '/', '\\'])
            && !value.chars().any(|ch| ch.is_whitespace() || ch.is_control()))
        .then(|| format!("https://{value}"))
    };
    if let Some(origin) = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("host"))
        .map(|(_, value)| value.as_str())
        .and_then(authority)
    {
        return Some(origin);
    }
    authority(base.strip_prefix("https://")?.split('/').next()?)
}

fn signup_reply(body: &str) -> Result<(), PortalError> {
    let malformed = || PortalError::Unavailable("malformed enrollment reply".into());
    let root = json_value(body).map_err(|_| malformed())?;
    if !exact_keys(&root, &["token", "user"]) || root.get("token") != Some(&Value::Null) {
        return Err(malformed());
    }
    let user = root.get("user").ok_or_else(malformed)?;
    if !exact_keys(
        user,
        &[
            "createdAt", "email", "emailVerified", "id", "image", "name", "updatedAt",
        ],
    ) {
        return Err(malformed());
    }
    let id = user.get("id").and_then(Value::as_str).ok_or_else(malformed)?;
    if !enroll_id(id, 200) {
        return Err(malformed());
    }
    let name = user.get("name").and_then(Value::as_str).ok_or_else(malformed)?;
    if !bounded(name, 100) {
        return Err(malformed());
    }
    let email = user.get("email").and_then(Value::as_str).ok_or_else(malformed)?;
    if !enroll_email(email) {
        return Err(malformed());
    }
    if user.get("emailVerified").and_then(Value::as_bool).is_none() {
        return Err(malformed());
    }
    match user.get("image") {
        Some(Value::Null) => {}
        Some(Value::String(image)) if bounded(image, 1024) => {}
        _ => return Err(malformed()),
    }
    for key in ["createdAt", "updatedAt"] {
        let stamp = user.get(key).and_then(Value::as_str).ok_or_else(malformed)?;
        if !bounded(stamp, 64) {
            return Err(malformed());
        }
    }
    Ok(())
}

fn accept_reply(data: &Value, base: &str, host: Option<&str>) -> Result<String, PortalError> {
    let malformed = || PortalError::Unavailable("malformed enrollment reply".into());
    if !exact_keys(data, &["accepted", "bindingId", "holdingSlug", "portalUrl"]) {
        return Err(malformed());
    }
    let binding_id = req_text(data, "bindingId").ok_or_else(malformed)?;
    let slug = req_text(data, "holdingSlug").ok_or_else(malformed)?;
    if !enroll_id(&binding_id, 200)
        || !enroll_id(&slug, 100)
        || data.get("accepted").and_then(Value::as_bool) != Some(true)
    {
        return Err(malformed());
    }
    let url = req_text(data, "portalUrl").ok_or_else(malformed)?;
    if url.is_empty()
        || url.chars().count() > 1024
        || url.contains('\\')
        || url.chars().any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(malformed());
    }
    let path = format!("/customer-portal/{}", escape(&slug));
    if url == path {
        return Ok(url);
    }
    let base = base.trim_end_matches('/');
    let authority = base
        .split_once("://")
        .map(|(_, rest)| rest.split('/').next().unwrap_or(""))
        .unwrap_or("");
    let authority_ok = !authority.is_empty()
        && !authority.contains(['@', '?', '#'])
        && !authority
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control());
    let host_ok = host.is_some_and(|host| {
        !host.is_empty()
            && host.chars().count() <= 1024
            && !host.contains(['@', '?', '#', '/', '\\'])
            && !host.chars().any(|ch| ch.is_whitespace() || ch.is_control())
    });
    if url == format!("{base}{path}")
        || (authority_ok && url == format!("https://{authority}{path}"))
        || (host_ok && url == format!("https://{}{path}", host.unwrap_or_default()))
    {
        return Ok(url);
    }
    Err(malformed())
}

impl<T: Transport + Send + Sync> PortalPort for HttpPortalPort<T> {
    fn list_records<'a>(&'a self) -> Fut<'a, PortalPage> {
        Box::pin(async move {
            let reply = self.get(&self.portal_url(""))?;
            let data = data_of(&reply.body)?;
            record_rows(&data)
        })
    }

    fn get_record_scope<'a>(&'a self, binding_id: &'a str) -> Fut<'a, Option<BindingScope>> {
        Box::pin(async move {
            self.check_record(binding_id)?;
            let reply = self.get(&self.binding_url(binding_id, ""))?;
            let data = data_of(&reply.body)?;
            if data.is_null() {
                return Ok(None);
            }
            let scope = scope_of(&data)
                .ok_or_else(|| PortalError::Unavailable("malformed binding scope row".into()))?;
            if scope.id != binding_id {
                return Err(PortalError::Unavailable("binding scope id mismatch".into()));
            }
            Ok(Some(scope))
        })
    }

    fn list_support_threads<'a>(&'a self, binding_id: &'a str) -> Fut<'a, Option<Vec<Thread>>> {
        Box::pin(async move {
            self.check_record(binding_id)?;
            let Some(reply) = self.get_opt(
                &self.threads_url(binding_id),
                &["PORTAL_SUPPORT_REQUEST_NOT_FOUND"],
            )?
            else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let rows = data
                .as_array()
                .ok_or_else(|| PortalError::Unavailable("malformed support thread row".into()))?;
            let mut seen = std::collections::BTreeSet::new();
            let mut threads = Vec::with_capacity(rows.len());
            for row in rows {
                let thread = thread_of(row).ok_or_else(|| {
                    PortalError::Unavailable("malformed support thread row".into())
                })?;
                if !seen.insert(thread.request_id.clone()) {
                    return Err(PortalError::Unavailable(
                        "malformed support thread row".into(),
                    ));
                }
                threads.push(thread);
            }
            Ok(Some(threads))
        })
    }

    fn get_quick_access<'a>(&'a self) -> Fut<'a, QuickAccess> {
        Box::pin(async move {
            let reply = self.get(&self.portal_url("/quick-access"))?;
            let data = data_of(&reply.body)?;
            quick_access_of(&data)
        })
    }

    fn list_tickets<'a>(&'a self) -> Fut<'a, TicketProjection> {
        Box::pin(async move {
            let reply = self.get(&self.portal_url("/tickets"))?;
            let data = data_of(&reply.body)?;
            ticket_projection_of(&data)
        })
    }

    fn get_ticket<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TicketItem>> {
        Box::pin(async move {
            if !valid_id(id) {
                return Err(PortalError::Invalid("ticket id is required".into()));
            }
            let projection = self.list_tickets().await?;
            Ok(projection
                .items
                .into_iter()
                .find(|item| item.id == id))
        })
    }

    fn submit_record_action<'a>(
        &'a self,
        binding_id: &'a str,
        expected_version: i64,
        action: &'a str,
        note: &'a str,
        attachment_set_ids: &'a [String],
        key: &'a str,
    ) -> Fut<'a, RecordReceipt> {
        Box::pin(async move {
            self.check_slug()?;
            self.check_record(binding_id)?;
            if !version_ok(expected_version, 1) {
                return Err(PortalError::Invalid(
                    "Reload the document before continuing.".into(),
                ));
            }
            if action != "acknowledge_delivery"
                && action != "request_support"
                && action != "request_cancellation"
            {
                return Err(PortalError::Invalid("Choose a valid customer action.".into()));
            }
            key_ok(key)?;
            let note = trimmed_note(note)?;
            if action == "request_cancellation" && note.is_empty() {
                return Err(PortalError::Invalid(
                    "Record the reason you are requesting cancellation.".into(),
                ));
            }
            if attachment_set_ids.len() > 20 {
                return Err(PortalError::Invalid("attach at most 20 evidence sets".into()));
            }
            let mut seen = std::collections::BTreeSet::new();
            for id in attachment_set_ids {
                if !bounded(id, 180) || !seen.insert(id.clone()) {
                    return Err(PortalError::Invalid("invalid evidence set".into()));
                }
            }
            let body = serde_json::json!({
                "bindingId": binding_id,
                "expectedBindingVersion": expected_version,
                "action": action,
                "note": note,
                "attachmentSetIds": attachment_set_ids,
            });
            let reply = self.post(&self.portal_url(""), &body.to_string(), &command_headers(key))?;
            record_receipt_of(&data_of(&reply.body)?, binding_id, action)
        })
    }

    fn acknowledge_ticket<'a>(
        &'a self,
        binding_id: &'a str,
        expected_version: i64,
        response_id: &'a str,
        response_version: i64,
        note: &'a str,
        key: &'a str,
    ) -> Fut<'a, TicketAckReceipt> {
        Box::pin(async move {
            self.check_slug()?;
            self.check_record(binding_id)?;
            if !valid_id(response_id) {
                return Err(PortalError::Invalid("Choose a valid response.".into()));
            }
            if !version_ok(expected_version, 1) || !version_ok(response_version, 1) {
                return Err(PortalError::Invalid(
                    "Reload the ticket before acknowledging this response.".into(),
                ));
            }
            key_ok(key)?;
            let note = trimmed_note(note)?;
            let body = serde_json::json!({
                "expectedBindingVersion": expected_version,
                "responseId": response_id,
                "responseVersion": response_version,
                "note": note,
            });
            let url = format!(
                "{}/acknowledgements",
                self.portal_url(&format!("/tickets/{}", escape(binding_id)))
            );
            let reply = self.post(&url, &body.to_string(), &command_headers(key))?;
            ticket_ack_of(&data_of(&reply.body)?, binding_id, response_id, response_version, key)
        })
    }

    fn acknowledge_support<'a>(
        &'a self,
        binding_id: &'a str,
        expected_version: i64,
        request_id: &'a str,
        response_id: &'a str,
        response_version: i64,
        note: &'a str,
        key: &'a str,
    ) -> Fut<'a, SupportAckReceipt> {
        Box::pin(async move {
            self.check_slug()?;
            self.check_record(binding_id)?;
            if !valid_id(request_id) || !valid_id(response_id) {
                return Err(PortalError::Invalid("Choose a valid response.".into()));
            }
            if !version_ok(expected_version, 1) || !version_ok(response_version, 1) {
                return Err(PortalError::Invalid(
                    "Reload the document before acknowledging this response.".into(),
                ));
            }
            key_ok(key)?;
            let note = trimmed_note(note)?;
            let body = serde_json::json!({
                "action": "acknowledge_support",
                "requestId": request_id,
                "bindingId": binding_id,
                "expectedBindingVersion": expected_version,
                "responseId": response_id,
                "responseVersion": response_version,
                "note": note,
            });
            let reply = self.post(
                &self.support_ack_url(request_id),
                &body.to_string(),
                &command_headers(key),
            )?;
            support_ack_of(
                &data_of(&reply.body)?,
                request_id,
                binding_id,
                response_id,
                response_version,
            )
        })
    }

    fn save_quick_access<'a>(
        &'a self,
        pinned_ids: Option<&'a [String]>,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, QuickAccess> {
        Box::pin(async move {
            self.check_slug()?;
            if !version_ok(expected_version, 0) {
                return Err(PortalError::Invalid("Reload quick access before saving.".into()));
            }
            key_ok(key)?;
            if let Some(ids) = pinned_ids {
                if ids.len() > 6 {
                    return Err(PortalError::Invalid("Choose up to six shortcuts.".into()));
                }
                let mut seen = std::collections::BTreeSet::new();
                for id in ids {
                    if id.is_empty()
                        || id.encode_utf16().count() > 200
                        || id.chars().any(char::is_control)
                        || !seen.insert(id.clone())
                    {
                        return Err(PortalError::Invalid("Choose up to six shortcuts.".into()));
                    }
                }
            }
            let body = serde_json::json!({
                "pinnedIds": pinned_ids,
                "expectedVersion": expected_version,
            });
            let reply = self.post(
                &self.portal_url("/quick-access"),
                &body.to_string(),
                &command_headers(key),
            )?;
            let saved = quick_access_of(&data_of(&reply.body)?)?;
            let echoed = match (pinned_ids, saved.pinned_ids.as_deref()) {
                (None, None) => true,
                (Some(want), Some(got)) => want == got,
                _ => false,
            };
            if !echoed || saved.version < expected_version {
                return Err(PortalError::Unavailable(
                    "malformed quick-access reply".into(),
                ));
            }
            Ok(saved)
        })
    }

    fn enroll_signup_with_key<'a>(
        &'a self,
        token: &'a str,
        name: &'a str,
        password: &'a str,
        key: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            enroll_token(token)?;
            key_ok(key)?;
            let name = name.trim();
            if name.is_empty()
                || name.chars().count() > 100
                || name.chars().any(char::is_control)
            {
                return Err(PortalError::Invalid("Enter your name (up to 100 characters).".into()));
            }
            if !(12..=200).contains(&password.chars().count()) {
                return Err(PortalError::Invalid(
                    "Choose a password of 12 to 200 characters.".into(),
                ));
            }
            let body = serde_json::json!({
                "action": "signup",
                "token": token,
                "name": name,
                "password": password,
            });
            let reply = self.enroll_post(&body.to_string(), key, false)?;
            signup_reply(&reply.body)
        })
    }

    fn enroll_accept_with_key<'a>(&'a self, token: &'a str, key: &'a str) -> Fut<'a, String> {
        Box::pin(async move {
            enroll_token(token)?;
            key_ok(key)?;
            let body = serde_json::json!({"action": "accept", "token": token});
            let reply = self.enroll_post(&body.to_string(), key, true)?;
            let host = self
                .headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("host"))
                .map(|(_, value)| value.as_str());
            let root = json_value(&reply.body)
                .map_err(|_| PortalError::Unavailable("malformed enrollment reply".into()))?;
            if !exact_keys(&root, &["data"]) {
                return Err(PortalError::Unavailable("malformed enrollment reply".into()));
            }
            accept_reply(&root["data"], &self.base, host)
        })
    }

    fn list_evidence_sets<'a>(
        &'a self,
        binding_id: &'a str,
        expected_version: i64,
    ) -> Fut<'a, Vec<EvidenceSet>> {
        Box::pin(async move {
            self.check_slug()?;
            self.check_record(binding_id)?;
            if !version_ok(expected_version, 1) {
                return Err(PortalError::Invalid(
                    "Reload the document before viewing its evidence files.".into(),
                ));
            }
            let url = format!(
                "?targetType=customer_access_binding&purposeKey=customer_support_evidence&componentKind=action&targetId={}&expectedTargetVersion={expected_version}",
                escape(binding_id),
            );
            let reply = self.get(&self.evidence_url(&format!("/attachment-sets{url}")))?;
            evidence_sets_of(&data_of(&reply.body)?, binding_id)
        })
    }

    fn get_evidence_status<'a>(&'a self, link_id: &'a str) -> Fut<'a, LinkStatus> {
        Box::pin(async move {
            self.check_slug()?;
            if !valid_id(link_id) {
                return Err(PortalError::Invalid("evidence file is required".into()));
            }
            let reply =
                self.get(&self.evidence_url(&format!("/attachment-links/{}/status", escape(link_id))))?;
            link_status_of(&data_of(&reply.body)?, link_id)
        })
    }

    fn withdraw_evidence<'a>(
        &'a self,
        link_id: &'a str,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, LinkStatus> {
        Box::pin(async move {
            self.check_slug()?;
            if !valid_id(link_id) {
                return Err(PortalError::Invalid("evidence file is required".into()));
            }
            key_ok(key)?;
            let reason = withdraw_reason(reason)?;
            let body = serde_json::json!({"reason": reason});
            let url = self.evidence_url(&format!("/attachment-links/{}/withdraw", escape(link_id)));
            let reply = self.post(&url, &body.to_string(), &command_headers(key))?;
            let status = link_status_of(&data_of(&reply.body)?, link_id)?;
            if status.link_state != "withdrawn" || status.withdrawn_at.is_none() {
                return Err(PortalError::Unavailable(
                    "malformed support evidence status".into(),
                ));
            }
            Ok(status)
        })
    }

    fn upload_available(&self) -> bool {
        self.upload_transport.is_some()
    }

    fn create_evidence_set<'a>(
        &'a self,
        binding_id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, EvidenceSet> {
        Box::pin(async move {
            self.check_slug()?;
            self.check_record(binding_id)?;
            if !version_ok(expected_version, 1) {
                return Err(PortalError::Invalid(
                    "Reload the document before adding evidence files.".into(),
                ));
            }
            key_ok(key)?;
            let body = serde_json::json!({
                "targetType": "customer_access_binding",
                "targetId": binding_id,
                "componentKind": "action",
                "componentRef": "request_support",
                "purposeKey": "customer_support_evidence",
                "expectedTargetVersion": expected_version,
            });
            let reply = self.post(
                &self.evidence_url("/attachment-sets"),
                &body.to_string(),
                &command_headers(key),
            )?;
            let set = evidence_set_of(&data_of(&reply.body)?, binding_id).ok_or_else(|| {
                PortalError::Unavailable("malformed support evidence reply".into())
            })?;
            if set.component_ref.as_deref() != Some("request_support")
                || set.state != "draft"
                || set.expected_target_version != expected_version
            {
                return Err(PortalError::Unavailable(
                    "malformed support evidence reply".into(),
                ));
            }
            Ok(set)
        })
    }

    fn reserve_evidence_file<'a>(
        &'a self,
        set_id: &'a str,
        filename: &'a str,
        media_type: &'a str,
        bytes_len: i64,
        key: &'a str,
    ) -> Fut<'a, EvidenceReservation> {
        Box::pin(async move {
            self.check_slug()?;
            if !bounded(set_id, 180) {
                return Err(PortalError::Invalid("evidence file set is required".into()));
            }
            let filename = filename.trim();
            if filename.is_empty()
                || filename.encode_utf16().count() > 255
                || filename.chars().any(char::is_control)
            {
                return Err(PortalError::Invalid(
                    "Select a file with a name of at most 255 characters.".into(),
                ));
            }
            if !bounded(media_type, 100) {
                return Err(PortalError::Invalid("Choose a supported evidence file.".into()));
            }
            if !(1..=UPLOAD_MAX_BYTES).contains(&bytes_len) {
                return Err(PortalError::Invalid(
                    "Select an evidence file between 1 byte and 10 MB.".into(),
                ));
            }
            key_ok(key)?;
            let body = serde_json::json!({
                "filename": filename,
                "mediaType": media_type,
                "bytes": bytes_len,
                "caption": null,
            });
            let reply = self.post(
                &self.evidence_url(&format!("/attachment-sets/{}/files", escape(set_id))),
                &body.to_string(),
                &command_headers(key),
            )?;
            let reservation = evidence_reservation_of(&data_of(&reply.body)?)?;
            self.upload_url_for(&reservation)?;
            Ok(reservation)
        })
    }

    fn upload_evidence_file<'a>(
        &'a self,
        reservation: &'a EvidenceReservation,
        media_type: &'a str,
        bytes: &'a [u8],
    ) -> Fut<'a, EvidenceUpload> {
        Box::pin(async move {
            self.check_slug()?;
            if !valid_id(&reservation.upload_intent_id)
                || !valid_id(&reservation.attachment_link_id)
            {
                return Err(PortalError::Invalid("evidence file is required".into()));
            }
            if !bounded(media_type, 100) {
                return Err(PortalError::Invalid("Choose a supported evidence file.".into()));
            }
            if bytes.is_empty() || bytes.len() as i64 > UPLOAD_MAX_BYTES {
                return Err(PortalError::Invalid(
                    "Select an evidence file between 1 byte and 10 MB.".into(),
                ));
            }
            let url = self.upload_url_for(reservation)?;
            let reply = self.put_bytes(&url, media_type, bytes)?;
            evidence_upload_of(&data_of(&reply.body)?, reservation)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Spy(Arc<Mutex<Vec<(String, String)>>>);

    impl Transport for Spy {
        fn get(
            &self,
            _url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            *self.0.lock().unwrap() = headers.to_vec();
            Ok(TransportResponse {
                status: 200,
                body: r#"{"data":{"id":"binding-1","company_id":"co1","branch_id":"bkk","department_id":null,"version":3},"context":{}}"#
                    .to_owned(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            unreachable!()
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            unreachable!()
        }
    }

    #[test]
    fn send_strips_stale_window_authority_headers() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let port = HttpPortalPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                ("cookie".to_owned(), "session=keep".to_owned()),
                (
                    "X-ERPX-Context-Company".to_owned(),
                    "stale-co".to_owned(),
                ),
                (
                    "x-erpx-workspace-branch".to_owned(),
                    "stale-bkk".to_owned(),
                ),
                (
                    "x-erpx-workspace-department".to_owned(),
                    "stale-ops".to_owned(),
                ),
                ("x-erpx-context-role".to_owned(), "stale-admin".to_owned()),
                (
                    "x-erpx-requested-company".to_owned(),
                    "stale-req".to_owned(),
                ),
            ],
            Spy(seen.clone()),
        );
        port.send(
            "http://127.0.0.1:4100/api/v1/portals/acme/customer-access/binding/binding-1",
        )
        .ok()
        .expect("send should succeed");
        let seen = seen.lock().unwrap();
        for name in CTX_HEADERS {
            assert!(
                !seen
                    .iter()
                    .any(|(key, _)| key.eq_ignore_ascii_case(name)),
                "{name}"
            );
        }
        assert!(seen
            .iter()
            .any(|(key, value)| key == "host" && value == "acme.jesadakorn.com"));
        assert!(seen
            .iter()
            .any(|(key, value)| key == "cookie" && value == "session=keep"));
        assert!(seen
            .iter()
            .any(|(key, value)| key == "accept" && value == "application/json"));
    }

    struct CaptureSpy(Arc<Mutex<Vec<(String, String)>>>);

    impl Transport for CaptureSpy {
        fn get(
            &self,
            _url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            *self.0.lock().unwrap() = headers.to_vec();
            Ok(TransportResponse {
                status: 200,
                body: r#"{"data":{}}"#.to_owned(),
            })
        }

        fn post(
            &self,
            _url: &str,
            headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            *self.0.lock().unwrap() = headers.to_vec();
            Ok(TransportResponse {
                status: 200,
                body: r#"{"data":{}}"#.to_owned(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            unreachable!()
        }
    }

    struct CaptureBytes(Arc<Mutex<Vec<(String, String)>>>);

    impl BytesTransport for CaptureBytes {
        fn put_bytes(
            &self,
            _url: &str,
            headers: &[(String, String)],
            _body: &[u8],
        ) -> Result<TransportResponse, String> {
            *self.0.lock().unwrap() = headers.to_vec();
            Ok(TransportResponse {
                status: 200,
                body: r#"{"data":{}}"#.to_owned(),
            })
        }
    }

    #[test]
    fn outbound_strips_stale_context_record_on_get_post_put() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let port = HttpPortalPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                (
                    "X-ERPX-CONTEXT-RECORD".to_owned(),
                    "stale-1".to_owned(),
                ),
                (
                    "x-erpx-context-record".to_owned(),
                    "stale-2".to_owned(),
                ),
                (
                    "X-ErPx-CoNtExT-ReCoRd".to_owned(),
                    "stale-3".to_owned(),
                ),
                ("cookie".to_owned(), "session=keep".to_owned()),
            ],
            CaptureSpy(seen.clone()),
        )
        .with_upload_transport(Arc::new(CaptureBytes(seen.clone())));
        let clean = |headers: &[(String, String)]| {
            !headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-record"))
        };
        port.send("http://127.0.0.1:4100/api/customer-portal/acme")
            .ok()
            .expect("send should succeed");
        {
            let got = seen.lock().unwrap();
            assert!(clean(&got));
            assert!(got
                .iter()
                .any(|(key, value)| key == "cookie" && value == "session=keep"));
        }
        let extra = vec![
            (
                "x-erpx-context-record".to_owned(),
                "stale-extra".to_owned(),
            ),
            (
                "X-ERPX-CONTEXT-RECORD".to_owned(),
                "stale-extra-2".to_owned(),
            ),
            (
                "content-type".to_owned(),
                "application/json".to_owned(),
            ),
            ("idempotency-key".to_owned(), "post-key-1".to_owned()),
        ];
        port.post("http://127.0.0.1:4100/api/customer-portal/acme", "{}", &extra)
            .unwrap();
        {
            let got = seen.lock().unwrap();
            assert!(clean(&got));
            assert!(got.iter().any(|(key, value)| {
                key == "content-type" && value == "application/json"
            }));
            assert!(got
                .iter()
                .any(|(key, value)| key == "idempotency-key" && value == "post-key-1"));
        }
        port.put_bytes(
            "http://127.0.0.1:4100/api/customer-portal/acme/attachments/uploads/up-1/content",
            "image/jpeg",
            b"x",
        )
        .unwrap();
        {
            let got = seen.lock().unwrap();
            assert!(clean(&got));
            assert!(got
                .iter()
                .any(|(key, value)| key == "content-type" && value == "image/jpeg"));
        }
    }

    struct ReserveSpy(String);

    impl Transport for ReserveSpy {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            unreachable!()
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 201,
                body: self.0.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            unreachable!()
        }
    }

    fn run<T>(future: impl std::future::Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                std::task::Poll::Ready(value) => return value,
                std::task::Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[test]
    fn reserve_pins_upload_url_to_slug_and_intent() {
        let reply = |url: &str| {
            format!(
                r#"{{"data":{{"uploadIntentId":"up-1","attachmentLinkId":"link-new","uploadUrl":"{url}","expiresAt":999}},"context":{{}}}}"#
            )
        };
        let reserve = |url: &str| {
            let port = HttpPortalPort::new(
                "http://127.0.0.1:4100",
                "acme",
                Vec::new(),
                ReserveSpy(reply(url)),
            );
            run(port.reserve_evidence_file("set-ready", "photo.jpg", "image/jpeg", 10, "reserve-key-001"))
        };
        let ok = reserve("/api/customer-portal/acme/attachments/uploads/up-1/content")
            .expect("scoped upload url");
        assert_eq!(ok.upload_intent_id, "up-1");
        for url in [
            "/api/customer-portal/northstar/attachments/uploads/up-1/content",
            "/api/customer-portal/acme/attachments/uploads/up-2/content",
            "https://evil.example/api/customer-portal/acme/attachments/uploads/up-1/content",
        ] {
            let err = reserve(url).expect_err("foreign upload url");
            assert!(matches!(err, PortalError::Unavailable(_)), "{url} gave {err:?}");
        }
    }

    struct ScopedSpy {
        seen: Arc<Mutex<Vec<(String, String)>>>,
        status: u16,
        body: String,
    }

    impl Transport for ScopedSpy {
        fn get(
            &self,
            _url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            *self.seen.lock().unwrap() = headers.to_vec();
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            *self.seen.lock().unwrap() = headers.to_vec();
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            unreachable!()
        }
    }

    #[test]
    fn old_scope_failed_reply_never_enters_new_port() {
        let old_seen = Arc::new(Mutex::new(Vec::new()));
        let old_port = HttpPortalPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("cookie".to_owned(), "session=old".to_owned()),
                ("x-erpx-context-company".to_owned(), "co-old".to_owned()),
            ],
            ScopedSpy {
                seen: old_seen.clone(),
                status: 409,
                body: r#"{"error":{"code":"CUSTOMER_PORTAL_BINDING_CHANGED","message":"co-old detail"}}"#
                    .to_owned(),
            },
        );
        let failed = run(old_port.submit_record_action(
            "binding-1",
            1,
            "acknowledge_delivery",
            "",
            &[],
            "scope-old-key-001",
        ))
        .expect_err("old scope conflict");
        assert!(matches!(&failed, PortalError::Conflict(message) if message == "co-old detail"));
        let new_seen = Arc::new(Mutex::new(Vec::new()));
        let new_port = HttpPortalPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("cookie".to_owned(), "session=new".to_owned()),
                ("x-erpx-context-company".to_owned(), "co-new".to_owned()),
            ],
            ScopedSpy {
                seen: new_seen.clone(),
                status: 200,
                body: r#"{"data":{"id":"binding-1","company_id":"co-new","branch_id":null,"department_id":null,"version":1},"context":{}}"#
                    .to_owned(),
            },
        );
        let scope = run(new_port.get_record_scope("binding-1"))
            .expect("new scope read")
            .expect("binding scope");
        assert_eq!(scope.company_id, "co-new");
        let clean = |headers: &[(String, String)], cookie: &str| {
            headers
                .iter()
                .any(|(name, value)| name == "cookie" && value == cookie)
                && !headers
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
        };
        assert!(clean(&old_seen.lock().unwrap(), "session=old"));
        assert!(clean(&new_seen.lock().unwrap(), "session=new"));
    }

    #[test]
    fn save_quick_access_rejects_unechoed_reply() {
        let save = |body: &str| {
            let port = HttpPortalPort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![],
                ScopedSpy {
                    seen: Arc::new(Mutex::new(Vec::new())),
                    status: 200,
                    body: body.to_owned(),
                },
            );
            run(port.save_quick_access(
                Some(&["order:binding-1".to_owned()]),
                2,
                "quick-key-0001",
            ))
        };
        let err = save(r#"{"data":{"pinnedIds":["order:other"],"version":3},"context":{}}"#)
            .expect_err("unechoed pins");
        assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");
        let err = save(r#"{"data":{"pinnedIds":["order:binding-1"],"version":1},"context":{}}"#)
            .expect_err("stale version");
        assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");
        let saved = save(r#"{"data":{"pinnedIds":["order:binding-1"],"version":3},"context":{}}"#)
            .expect("echoed save");
        assert_eq!(saved.version, 3);
        assert_eq!(saved.pinned_ids, Some(vec!["order:binding-1".to_owned()]));
    }

    #[test]
    fn enroll_accept_binds_portal_url_and_headers() {
        let headers = || {
            vec![
                ("cookie".to_owned(), "session=keep".to_owned()),
                ("authorization".to_owned(), "Bearer stale".to_owned()),
                ("x-erpx-custom".to_owned(), "stale".to_owned()),
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                ("origin".to_owned(), "https://stale.example".to_owned()),
            ]
        };
        let accept = |body: &str| {
            let seen = Arc::new(Mutex::new(Vec::new()));
            let port = HttpPortalPort::new(
                "http://127.0.0.1:4100",
                "acme",
                headers(),
                ScopedSpy {
                    seen: seen.clone(),
                    status: 200,
                    body: body.to_owned(),
                },
            );
            (
                run(port.enroll_accept_with_key("tok", "accept-key-0001")),
                seen,
            )
        };
        let reply = |url: &str| {
            format!(
                r#"{{"data":{{"bindingId":"binding-1","holdingSlug":"acme","accepted":true,"portalUrl":"{url}"}}}}"#
            )
        };
        let (url, seen) = accept(&reply("/customer-portal/acme"));
        assert_eq!(url.expect("relative portal url"), "/customer-portal/acme");
        let seen = seen.lock().unwrap();
        assert!(seen
            .iter()
            .any(|(name, value)| name == "cookie" && value == "session=keep"));
        assert!(seen
            .iter()
            .any(|(name, value)| name == "host" && value == "acme.jesadakorn.com"));
        assert_eq!(
            seen.iter()
                .filter(|(name, _)| name == "origin")
                .map(|(_, value)| value.as_str())
                .collect::<Vec<_>>(),
            vec!["https://acme.jesadakorn.com"]
        );
        assert!(seen.iter().any(|(name, value)| {
            name == "idempotency-key" && value == "accept-key-0001"
        }));
        assert!(!seen
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("authorization")));
        assert!(!seen
            .iter()
            .any(|(name, _)| name.to_ascii_lowercase().starts_with("x-erpx-")));
        drop(seen);
        for url in [
            "http://127.0.0.1:4100/customer-portal/acme",
            "https://127.0.0.1:4100/customer-portal/acme",
        ] {
            let (accepted, _) = accept(&reply(url));
            assert_eq!(accepted.expect("base portal url"), url);
        }
        for url in [
            "https://evil.example/customer-portal/acme",
            "https://127.0.0.1:4100/customer-portal/other",
            "https://evil.example@127.0.0.1:4100/customer-portal/acme",
        ] {
            let (accepted, _) = accept(&reply(url));
            let err = accepted.expect_err("foreign portal url");
            assert!(matches!(err, PortalError::Unavailable(_)), "{url} gave {err:?}");
        }
        let (accepted, _) = accept(
            r#"{"data":{"bindingId":"a/b","holdingSlug":"acme","accepted":true,"portalUrl":"/customer-portal/acme"}}"#,
        );
        let err = accepted.expect_err("slash binding id");
        assert!(matches!(err, PortalError::Unavailable(_)), "{err:?}");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let port = HttpPortalPort::new(
            "http://127.0.0.1:4100",
            "acme",
            headers(),
            ScopedSpy {
                seen: seen.clone(),
                status: 200,
                body: r#"{"token":null,"user":{"id":"user-1","name":"Ada","email":"ada@example.com","emailVerified":false,"image":null,"createdAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:00Z"}}"#.to_owned(),
            },
        );
        run(port.enroll_signup_with_key("tok", "Ada", "correct-horse-12", "signup-key-0001"))
            .expect("signup");
        let seen = seen.lock().unwrap();
        assert!(!seen
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("cookie")));
        assert!(!seen
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("authorization")));
        assert!(!seen
            .iter()
            .any(|(name, _)| name.to_ascii_lowercase().starts_with("x-erpx-")));
        assert!(seen
            .iter()
            .any(|(name, value)| name == "host" && value == "acme.jesadakorn.com"));
        assert_eq!(
            seen.iter()
                .filter(|(name, _)| name == "origin")
                .map(|(_, value)| value.as_str())
                .collect::<Vec<_>>(),
            vec!["https://acme.jesadakorn.com"]
        );
        drop(seen);
        let signup = |body: &str| {
            let seen = Arc::new(Mutex::new(Vec::new()));
            let port = HttpPortalPort::new(
                "http://127.0.0.1:4100",
                "acme",
                headers(),
                ScopedSpy {
                    seen,
                    status: 200,
                    body: body.to_owned(),
                },
            );
            run(port.enroll_signup_with_key("tok", "Ada", "correct-horse-12", "signup-key-0001"))
        };
        for body in [
            r#"{"token":null,"user":{"id":"user-1"}}"#,
            r#"{"token":null,"user":{"id":"user-1","name":"Ada","email":"ada@example.com","emailVerified":false,"image":null,"createdAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:00Z","extra":1}}"#,
            r#"{"token":null,"user":{"id":"user-1","name":"Ada","email":"ADA@example.com","emailVerified":false,"image":null,"createdAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:00Z"}}"#,
            r#"{"token":null,"user":{"id":"user-1","name":"Ada","email":"ada@localhost","emailVerified":false,"image":null,"createdAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:00Z"}}"#,
            r#"{"token":null,"user":{"id":"a/b","name":"Ada","email":"ada@example.com","emailVerified":false,"image":null,"createdAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:00Z"}}"#,
        ] {
            let err = signup(body).expect_err("malformed signup reply");
            assert!(matches!(err, PortalError::Unavailable(_)), "{body} gave {err:?}");
        }
        for body in [
            r#"{"data":{"bindingId":"binding-1","holdingSlug":"acme","accepted":true}}"#,
            r#"{"data":{"bindingId":"binding-1","holdingSlug":"acme","accepted":true,"portalUrl":"/customer-portal/acme","extra":1}}"#,
            r#"{"data":{"bindingId":"binding-1","holdingSlug":"acme","accepted":true,"portalUrl":"/customer-portal/acme"},"context":{}}"#,
        ] {
            let (accepted, _) = accept(body);
            let err = accepted.expect_err("malformed accept reply");
            assert!(matches!(err, PortalError::Unavailable(_)), "{body} gave {err:?}");
        }
    }

    #[test]
    fn login_return_path_mirrors_portal_next_rule() {
        for accepted in [
            "/holdings/acme/customer-portal/acme",
            "/holdings/acme/front?tab=inbox#top",
            "/platform/admin/home",
            "/holdings/acme?next=%2Fother",
            "/holdings/acme?tag=\u{85}x",
        ] {
            assert_eq!(
                login_return_path(Some(accepted)).as_deref(),
                Some(accepted),
                "{accepted}"
            );
        }
        assert_eq!(
            login_return_path(Some(
                "/holdings/acme?code=abc&state=x&token=t&session_token=s&_rsc=r&tab=inbox"
            ))
            .as_deref(),
            Some("/holdings/acme?tab=inbox")
        );
        assert_eq!(
            login_return_path(Some("/holdings/acme?%63ode=abc&tab=inbox#top")).as_deref(),
            Some("/holdings/acme?tab=inbox#top")
        );
        assert_eq!(
            login_return_path(Some("/holdings/acme?code=abc#top")).as_deref(),
            Some("/holdings/acme#top")
        );
        assert_eq!(login_return_path(None), None);
        for rejected in [
            "//evil.test/holdings/acme",
            "https://evil.test/holdings/acme",
            "/login?next=/holdings/acme",
            "/product-entry",
            "/product-entry?next=/holdings/acme",
            "/my-access",
            "/holdings",
            "/holdings/",
            "/holdings//x",
            "/holdings/acme\\x",
            "/holdings/ac%2fx",
            "/holdings/ac%5Cx",
            "/holdings/%2e%2e/platform",
            "/holdings/../platform/x",
            "/holdings/ac me",
            "/holdings/ac\tme",
            "/holdings/ac\u{a0}me",
            "/holdings/ac\u{feff}me",
            "/holdings/acme?tag=\u{feff}x",
            "/holdings/ac\u{7f}me",
            "/holdings/ac%7fx",
            "/holdings/acme?next=/x\\y",
            "/holdings/acme?x=%5cy",
            "/holdings/acme?x=%7fy",
            "/holdings/acme?x=%zz",
        ] {
            assert_eq!(login_return_path(Some(rejected)), None, "{rejected}");
        }
        let longest = format!("/holdings/{}", "a".repeat(1990));
        assert_eq!(login_return_path(Some(&longest)).as_deref(), Some(longest.as_str()));
        let too_long = format!("/holdings/{}", "a".repeat(1991));
        assert_eq!(login_return_path(Some(&too_long)), None);
    }

    #[test]
    fn login_directory_fails_closed() {
        let id = "01234567-89ab-cdef-0123-456789abcdef";
        let ready = serde_json::json!({
            "id": id,
            "name": "Acme AD",
            "status": "active",
            "config": {"mode": "oidc"},
        });
        assert_eq!(
            login_directory_of(&ready),
            Some(LoginDirectory {
                id: id.to_owned(),
                name: "Acme AD".to_owned(),
                mode: "oidc".to_owned(),
            })
        );
        let stored = serde_json::json!({
            "id": id,
            "name": "Acme AD",
            "status": "active",
            "config": "{\"mode\":\"ldaps\"}",
        });
        assert_eq!(login_directory_of(&stored).map(|row| row.mode), Some("ldaps".to_owned()));
        for row in [
            serde_json::json!({"id": id, "name": "Acme AD", "status": "disabled", "config": {"mode": "oidc"}}),
            serde_json::json!({"id": id, "name": "Acme AD", "status": "active", "config": {"mode": "saml"}}),
            serde_json::json!({"id": "not-a-connection", "name": "Acme AD", "status": "active", "config": {"mode": "oidc"}}),
            serde_json::json!({"id": id, "status": "active", "config": {"mode": "oidc"}}),
            serde_json::json!({"id": id, "name": "Bad\nName", "status": "active", "config": {"mode": "oidc"}}),
            serde_json::json!({"id": id, "name": "Acme AD", "status": "active"}),
        ] {
            assert_eq!(login_directory_of(&row), None, "{row}");
        }
        assert_eq!(
            login_connection_id(Some("01234567-89AB-CDEF-0123-456789ABCDEF")).as_deref(),
            Some("01234567-89AB-CDEF-0123-456789ABCDEF")
        );
        assert_eq!(login_connection_id(Some("0123456789abcdef0123456789abcde")), None);
    }

    #[test]
    fn login_context_resolves_portal_branch() {
        let connection = serde_json::json!({
            "id": "01234567-89ab-cdef-0123-456789abcdef",
            "name": "Acme AD",
            "status": "active",
            "config": {"mode": "oidc"},
        });
        let ready = login_context(
            Some("/holdings/acme/customer-portal/acme"),
            Some("sign_in"),
            Some(&connection),
            true,
        );
        assert_eq!(ready.next.as_deref(), Some("/holdings/acme/customer-portal/acme"));
        assert!(ready.expired_session && ready.registration);
        assert_eq!(ready.directory.map(|row| row.mode), Some("oidc".to_owned()));
        let garbage = serde_json::json!({"id": "x"});
        let omitted = login_context(Some("/login"), Some("expired"), Some(&garbage), false);
        assert_eq!(omitted.next, None);
        assert!(!omitted.expired_session && !omitted.registration);
        assert_eq!(omitted.directory, None);
        let bare = login_context(None, None, None, false);
        assert_eq!(bare.next, None);
        assert_eq!(bare.directory, None);
    }

    #[test]
    fn product_entry_allows_portal_key_only() {
        assert_eq!(
            product_entry(Some("portal")),
            Some(ProductEntry {
                title: "Customer Portal".to_owned(),
                message: "Use the document link shared with you.".to_owned(),
            })
        );
        for key in [
            None,
            Some(""),
            Some("legal-portal"),
            Some("forms"),
            Some("finance"),
            Some("Portal"),
            Some(" portal"),
            Some("portal "),
            Some("portal-dev-erpx.jesadakorn.com"),
            Some("portal:3100"),
        ] {
            assert_eq!(product_entry(key), None, "{key:?}");
        }
    }

    #[test]
    fn public_launch_mirrors_legacy_bridge() {
        for (path, host) in [
            ("/book/h001", PublicSurfaceHost::Booking),
            ("/book/h001/property", PublicSurfaceHost::Booking),
            ("/customer-portal/h001", PublicSurfaceHost::Portal),
            ("/legal-portal/h001", PublicSurfaceHost::LegalPortal),
            ("/forms/h001/form", PublicSurfaceHost::Forms),
        ] {
            assert_eq!(
                public_surface_target(Some(&format!("{path}?tag=one#details"))),
                Some(PublicSurfaceTarget {
                    host,
                    target: format!("{path}?tag=one#details"),
                }),
                "{path}"
            );
        }
        assert_eq!(
            public_surface_target(Some(
                "/customer-portal/h001/tickets?code=secret&token=secret&tag=one#ticket-original"
            ))
            .map(|found| found.target),
            Some("/customer-portal/h001/tickets?tag=one#ticket-original".to_owned())
        );
        assert_eq!(
            public_surface_target(Some("/customer-portal/h001?tag=\u{85}x"))
                .map(|found| found.target),
            Some("/customer-portal/h001?tag=\u{85}x".to_owned())
        );
        for rejected in [
            "/legal-portal/enroll",
            "/legal-portal/continue",
            "/forms/h001",
            "/book/h001/property/other",
            "/customer-portal/h001/other",
            "/x/../legal-portal/h001",
            "/forms/%68olding/form",
            "https://evil.test/book/h001",
            "//evil.test/forms/h001/form",
            "/forms/h001/form?x=%00",
            "/customer-portal/h001/tickets/other",
            "/customer-portal/h001/tickets/../tickets",
            "/customer-portal/%68olding/tickets",
            "/customer-portal/h001/%74ickets",
            "/customer-portal/h001/tickets?tag=%00",
            "/customer-portal/h001?tag=\u{feff}x",
        ] {
            assert_eq!(public_surface_target(Some(rejected)), None, "{rejected}");
        }
        let next = "/customer-portal/h001?order=binding#customer-order-binding";
        assert_eq!(
            public_launch(Some("portal"), "GET", true, &[next], false, None, true),
            PublicLaunchDecision::Redirect(next.to_owned())
        );
        assert_eq!(
            public_launch(Some("portal"), "GET", true, &[next], false, None, false),
            PublicLaunchDecision::SsoRecovery(
                "/public/launch?next=%2Fcustomer-portal%2Fh001%3Forder%3Dbinding%23customer-order-binding"
                    .to_owned()
                )
        );
        assert_eq!(
            public_launch(Some("portal"), "GET", true, &[next], false, None, false),
            PublicLaunchDecision::SsoRecovery(public_launch_path(Some(next)).unwrap())
        );
        assert_eq!(
            public_launch(Some("forms"), "GET", true, &["/forms/h001/form"], false, None, true),
            PublicLaunchDecision::NotFound
        );
        assert_eq!(
            public_launch(Some("portal"), "GET", false, &[next], false, None, true),
            PublicLaunchDecision::NotFound
        );
        assert_eq!(
            public_launch(Some("portal"), "POST", true, &[next], false, None, true),
            PublicLaunchDecision::MethodNotAllowed
        );
        assert_eq!(
            public_launch(Some("portal"), "GET", true, &[next, next], false, None, true),
            PublicLaunchDecision::InvalidDestination
        );
        assert_eq!(
            public_launch(Some("portal"), "GET", true, &[next], true, None, true),
            PublicLaunchDecision::InvalidDestination
        );
        assert_eq!(
            public_launch(Some("portal"), "GET", true, &["/legal-portal/h001"], false, None, true),
            PublicLaunchDecision::InvalidDestination
        );
        assert_eq!(
            public_launch(Some("portal"), "GET", true, &[next], false, Some("other"), true),
            PublicLaunchDecision::InvalidDestination
        );
        assert_eq!(
            public_launch(Some("portal"), "GET", true, &[next], false, Some("h001"), true),
            PublicLaunchDecision::Redirect(next.to_owned())
        );
        assert_eq!(
            public_launch_path(Some("/book/h001")),
            None
        );
        assert_eq!(public_launch_path(Some("https://evil.test/customer-portal/h001")), None);
    }

    #[test]
    fn portal_order_deep_link_requires_exact_portal_slug_and_single_order() {
        for (target, slug, want) in [
            (
                "/customer-portal/acme?order=binding-1",
                "acme",
                Some("binding-1"),
            ),
            (
                "/customer-portal/acme?order=binding-1#customer-order-binding-1",
                "acme",
                Some("binding-1"),
            ),
            (
                "/customer-portal/acme?tag=one&order=binding-1",
                "acme",
                Some("binding-1"),
            ),
            (
                "/customer-portal/acme?token=secret&order=binding-1",
                "acme",
                Some("binding-1"),
            ),
            (
                "/customer-portal/acme?order=binding%2D1",
                "acme",
                Some("binding-1"),
            ),
        ] {
            assert_eq!(
                portal_order_deep_link(Some(target), slug),
                want.map(|value| value.to_owned()),
                "{target}"
            );
        }
        for (target, slug) in [
            ("/customer-portal/northstar?order=binding-1", "acme"),
            ("/customer-portal/acme/tickets?order=binding-1", "acme"),
            ("/customer-portal/acme", "acme"),
            ("/customer-portal/acme?tag=one", "acme"),
            ("/customer-portal/acme?order=", "acme"),
            ("/customer-portal/acme?order", "acme"),
            ("/customer-portal/acme?order=binding-1&order=binding-2", "acme"),
            ("/customer-portal/acme#frag?order=binding-1", "acme"),
            (
                "https://evil.test/customer-portal/acme?order=binding-1",
                "acme",
            ),
            ("//customer-portal/acme?order=binding-1", "acme"),
            ("/customer-portal/acme?order=binding%5C1", "acme"),
            ("/customer-portal/acme?order=binding%001", "acme"),
            ("/legal-portal/acme?order=binding-1", "acme"),
        ] {
            assert_eq!(portal_order_deep_link(Some(target), slug), None, "{target}");
        }
        assert_eq!(portal_order_deep_link(None, "acme"), None);
    }

    #[test]
    fn login_directory_read_omits_without_backend_operation() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let port = HttpPortalPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("cookie".to_owned(), "session=stale".to_owned())],
            ScopedSpy {
                seen: seen.clone(),
                status: 200,
                body: r#"{"data":{"id":"01234567-89ab-cdef-0123-456789abcdef","name":"Acme AD","status":"active","config":{"mode":"oidc"}},"context":{}}"#
                    .to_owned(),
            },
        );
        assert_eq!(
            run(port.get_login_directory("01234567-89ab-cdef-0123-456789abcdef")),
            Ok(None)
        );
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn ticket_projection_pins_context_key_and_response() {
        let key = "a".repeat(64);
        let projection = |key: &str, version: i64, summary: &str, message: &str| {
            serde_json::json!({
                "schemaAvailable": true,
                "contextKey": key,
                "items": [{
                    "id": "tb1",
                    "ticketId": "t1",
                    "subject": "Help",
                    "summary": summary,
                    "customerName": "Ann",
                    "version": 2,
                    "expiresAt": 999,
                    "response": {
                        "id": "resp-1",
                        "version": version,
                        "message": message,
                        "publishedAt": 110
                    },
                    "acknowledgedAt": null,
                    "sharedFiles": []
                }]
            })
        };
        let accepted = ticket_projection_of(&projection(&key, 1, "Need help", "on it"))
            .expect("sha256 context key");
        assert_eq!(accepted.context_key, key);
        assert_eq!(accepted.items.len(), 1);
        for row in [
            projection("ctx1", 1, "Need help", "on it"),
            projection(&"A".repeat(64), 1, "Need help", "on it"),
            projection(&"a".repeat(63), 1, "Need help", "on it"),
            projection(&key, 0, "Need help", "on it"),
            projection(&key, 1, "", "on it"),
            projection(&key, 1, "Need help", ""),
        ] {
            let err = ticket_projection_of(&row).expect_err("malformed ticket projection");
            assert!(matches!(err, PortalError::Unavailable(_)), "{row}");
        }
    }

    #[test]
    fn evidence_upload_rejects_terminal_scan_states() {
        let reservation = EvidenceReservation {
            upload_intent_id: "up-1".to_owned(),
            attachment_link_id: "link-new".to_owned(),
            upload_url: "/api/customer-portal/acme/attachments/uploads/up-1/content".to_owned(),
            expires_at: 999,
        };
        let reply = |state: &str| {
            serde_json::json!({
                "uploadIntentId": "up-1",
                "attachmentLinkId": "link-new",
                "sourceId": "attachment-up-1",
                "state": state,
                "status": "scan_pending"
            })
        };
        for state in ["quarantined", "scanning", "available"] {
            let upload = evidence_upload_of(&reply(state), &reservation)
                .unwrap_or_else(|_| panic!("{state} must upload"));
            assert_eq!(upload.state, state);
        }
        for state in ["malware_rejected", "scan_error", "destroyed", "bogus"] {
            let err = evidence_upload_of(&reply(state), &reservation)
                .expect_err("terminal scan state must not upload");
            assert!(matches!(err, PortalError::Unavailable(_)), "{state} gave {err:?}");
        }
    }
}

use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::wire::{error_code, error_message, escape};
use erpx_client::{Transport, TransportResponse};
use serde_json::Value;

const MAX_SAFE: i64 = 9_007_199_254_740_991;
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
    pub shared_files: Vec<SharedFile>,
    pub purchase: Option<Value>,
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
pub enum PortalError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for PortalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PortalError::Unauthorized => write!(f, "unauthorized"),
            PortalError::NotFound => write!(f, "not found"),
            PortalError::Unavailable(message) => write!(f, "unavailable: {message}"),
            PortalError::Invalid(message) => write!(f, "invalid request: {message}"),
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

    fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<TicketItem>> {
        Box::pin(async move {
            Err(PortalError::Unavailable(
                "Customer ticket detail is not available in this workspace.".into(),
            ))
        })
    }
}

pub struct HttpPortalPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    transport: T,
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
        }
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut out = self.headers.clone();
        if !out
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
        {
            out.push(("accept".to_owned(), "application/json".to_owned()));
        }
        out
    }

    fn send(&self, url: &str) -> Result<TransportResponse, FetchError> {
        if self.slug.is_empty() {
            return Err(FetchError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(url, &self.send_headers())
            .map_err(FetchError::Transport)?;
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

    fn threads_url(&self, binding_id: &str) -> String {
        format!(
            "{}/api/v1/portals/{}/customer-access/support/threads/{}",
            self.base,
            escape(&self.slug),
            escape(binding_id)
        )
    }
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
                status, message, ..
            } => match status {
                401 | 403 => PortalError::Unauthorized,
                404 => PortalError::NotFound,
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
    row.get(key).and_then(Value::as_str).map(str::to_owned)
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
    let root: Value =
        serde_json::from_str(body).map_err(|error| PortalError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| PortalError::Unavailable("missing data envelope".into()))
}

fn fulfillment_of(row: &Value) -> Option<Fulfillment> {
    let number = req_text(row, "number")?;
    if !bounded(&number, 300) {
        return None;
    }
    Some(Fulfillment {
        number,
        created_at: req_int(row, "createdAt").filter(|value| *value >= 0)?,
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
        created_at: req_int(row, "createdAt").filter(|value| *value >= 0)?,
    })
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

fn opaque_of(row: &Value, key: &str) -> Option<Option<Value>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(value) => Some(Some(value.clone())),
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
        binding_version: req_int(row, "binding_version").filter(|value| *value >= 1)?,
        order_id,
        number,
        kind,
        state,
        due_date,
        currency,
        updated_at: req_int(row, "updated_at").filter(|value| (0..=MAX_SAFE).contains(value))?,
        fulfillments,
        actions,
        shared_files: shared_files_of(row, "sharedFiles")?,
        purchase: opaque_of(row, "purchase")?,
        support_threads: opaque_of(row, "supportThreads")?,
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
                if id.is_empty() || id.encode_utf16().count() > 200 || !seen.insert(id.to_owned()) {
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
        version: req_int(row, "version").filter(|value| *value >= 0)?,
    })
}

fn thread_response_of(row: &Value) -> Option<ThreadResponse> {
    let id = req_text(row, "id")?;
    if id.is_empty() {
        return None;
    }
    Some(ThreadResponse {
        id,
        version: req_int(row, "version").filter(|value| *value >= 0)?,
        message: req_text(row, "message")?,
        published_at: req_int(row, "publishedAt").filter(|value| *value >= 0)?,
    })
}

fn thread_of(row: &Value) -> Option<Thread> {
    let request_id = req_text(row, "requestId")?;
    if request_id.is_empty() {
        return None;
    }
    let response = match row.get("response") {
        Some(Value::Null) => None,
        Some(value) => Some(thread_response_of(value)?),
        None => return None,
    };
    let acknowledged_at = match opt_int(row, "acknowledgedAt")? {
        None => None,
        Some(value) if value >= 0 => Some(value),
        _ => return None,
    };
    let closed_at = match opt_int(row, "closedAt")? {
        None => None,
        Some(value) if value >= 0 => Some(value),
        _ => return None,
    };
    Some(Thread {
        request_id,
        requested_at: req_int(row, "requestedAt").filter(|value| *value >= 0)?,
        note: req_text(row, "note")?,
        response,
        acknowledged_at,
        closed_at,
    })
}

fn ticket_response_of(row: &Value) -> Option<TicketResponse> {
    let id = req_text(row, "id")?;
    if id.is_empty() {
        return None;
    }
    Some(TicketResponse {
        id,
        version: req_int(row, "version").filter(|value| *value >= 0)?,
        message: req_text(row, "message")?,
        published_at: req_int(row, "publishedAt").filter(|value| *value >= 0)?,
    })
}

fn ticket_of(row: &Value) -> Option<TicketItem> {
    let id = req_text(row, "id")?;
    let ticket_id = req_text(row, "ticketId")?;
    let subject = req_text(row, "subject")?;
    let summary = req_text(row, "summary")?;
    let customer_name = req_text(row, "customerName")?;
    if !valid_id(&id) || !valid_id(&ticket_id) || subject.is_empty() || customer_name.is_empty() {
        return None;
    }
    let response = match row.get("response") {
        Some(Value::Null) => None,
        Some(value) => Some(ticket_response_of(value)?),
        None => return None,
    };
    let acknowledged_at = match opt_int(row, "acknowledgedAt")? {
        None => None,
        Some(value) if value >= 0 => Some(value),
        _ => return None,
    };
    Some(TicketItem {
        id,
        ticket_id,
        subject,
        summary,
        customer_name,
        version: req_int(row, "version").filter(|value| *value >= 1)?,
        expires_at: req_int(row, "expiresAt").filter(|value| *value >= 0)?,
        response,
        acknowledged_at,
        shared_files: shared_files_of(row, "sharedFiles")?,
    })
}

fn ticket_projection_of(data: &Value) -> Result<TicketProjection, PortalError> {
    let malformed = || PortalError::Unavailable("malformed ticket projection row".into());
    let context_key = req_text(data, "contextKey")
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?;
    let schema_available = req_bool(data, "schemaAvailable").ok_or_else(malformed)?;
    let rows = data
        .get("items")
        .and_then(Value::as_array)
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
            let mut threads = Vec::with_capacity(rows.len());
            for row in rows {
                threads.push(thread_of(row).ok_or_else(|| {
                    PortalError::Unavailable("malformed support thread row".into())
                })?);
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
}

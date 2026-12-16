use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ticket {
    pub id: String,
    pub title: String,
    pub issue: String,
    pub status: String,
    pub due_date: String,
    pub owner_id: String,
    pub owner_name: String,
    pub customer_name: String,
    pub order_number: String,
    pub resolution: String,
    pub source_kind: String,
    pub version: i64,
    pub managed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Incident {
    pub id: String,
    pub title: String,
    pub impact: String,
    pub severity: String,
    pub status: String,
    pub owner_id: String,
    pub due_date: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketPage {
    pub items: Vec<Ticket>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncidentPage {
    pub items: Vec<Incident>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SupportError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for SupportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SupportError::Unauthorized => write!(f, "unauthorized"),
            SupportError::NotFound => write!(f, "not found"),
            SupportError::Unavailable(message) => write!(f, "unavailable: {message}"),
            SupportError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for SupportError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, SupportError>> + Send + 'a>>;

pub trait SupportPort: Send + Sync {
    fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage>;
    fn get_ticket<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Ticket>>;
    fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage>;
    fn get_incident<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Incident>>;
}

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub struct HttpSupportPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpSupportPort<T> {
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
            context: None,
            transport,
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = self
            .headers
            .iter()
            .filter(|(name, _)| {
                !CTX_HEADERS
                    .iter()
                    .any(|seen| seen.eq_ignore_ascii_case(name))
            })
            .cloned()
            .collect();
        if let Some(context) = &self.context {
            out.push((CTX_HEADERS[0].to_owned(), context.company().to_owned()));
            out.push((CTX_HEADERS[1].to_owned(), context.assignment().to_owned()));
            out.push((
                CTX_HEADERS[2].to_owned(),
                context.revision().to_string(),
            ));
            out.push((
                CTX_HEADERS[3].to_owned(),
                context.assignment_version().to_string(),
            ));
            if let Some(branch) = context.branch() {
                out.push((CTX_HEADERS[4].to_owned(), branch.to_owned()));
            }
            if let Some(department) = context.department() {
                out.push((CTX_HEADERS[5].to_owned(), department.to_owned()));
            }
        }
        if !out
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
        {
            out.push(("accept".to_owned(), "application/json".to_owned()));
        }
        out
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/support{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn send(&self, suffix: &str) -> Result<TransportResponse, FetchError> {
        if self.slug.is_empty() {
            return Err(FetchError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(FetchError::Transport)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body)
                .unwrap_or_else(|| format!("http {status}")),
        })
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, SupportError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, SupportError> {
        match self.send(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(FetchError::Http {
                status: 404,
                code: Some(code),
                ..
            }) if not_found_codes.contains(&code.as_str()) => Ok(None),
            Err(error) => Err(error.into_error()),
        }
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
    fn into_error(self) -> SupportError {
        match self {
            FetchError::Transport(message) => SupportError::Unavailable(message),
            FetchError::Invalid(message) => SupportError::Invalid(message),
            FetchError::Http {
                status, message, ..
            } => match status {
                401 | 403 => SupportError::Unauthorized,
                404 => SupportError::NotFound,
                400 | 422 => SupportError::Invalid(message),
                _ => SupportError::Unavailable(message),
            },
        }
    }
}

fn error_message(body: &str) -> Option<String> {
    let root: Value = serde_json::from_str(body).ok()?;
    root.get("error")?
        .get("message")?
        .as_str()
        .map(str::to_owned)
}

fn error_code(body: &str) -> Option<String> {
    let root: Value = serde_json::from_str(body).ok()?;
    root.get("error")?
        .get("code")?
        .as_str()
        .map(str::to_owned)
}

fn escape(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn malformed(kind: &str) -> SupportError {
    SupportError::Unavailable(format!("malformed {kind} row in Support response"))
}

fn req_text(row: &Value, key: &str, kind: &str) -> Result<String, SupportError> {
    row.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| malformed(kind))
}

fn opt_text(row: &Value, key: &str, kind: &str) -> Result<String, SupportError> {
    match row.get(key) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(value)) => Ok(value.clone()),
        Some(_) => Err(malformed(kind)),
    }
}

fn req_num(row: &Value, key: &str, kind: &str) -> Result<i64, SupportError> {
    row.get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| malformed(kind))
}

fn ticket_of(row: &Value) -> Result<Ticket, SupportError> {
    let id = req_text(row, "id", "ticket")?;
    if id.is_empty() {
        return Err(malformed("ticket"));
    }
    let source_kind = req_text(row, "source_kind", "ticket")?;
    Ok(Ticket {
        id,
        title: req_text(row, "title", "ticket")?,
        issue: opt_text(row, "issue", "ticket")?,
        status: req_text(row, "status", "ticket")?,
        due_date: opt_text(row, "due_date", "ticket")?,
        owner_id: opt_text(row, "owner_id", "ticket")?,
        owner_name: opt_text(row, "owner_name", "ticket")?,
        customer_name: opt_text(row, "customer_name", "ticket")?,
        order_number: opt_text(row, "order_number", "ticket")?,
        resolution: opt_text(row, "resolution", "ticket")?,
        managed: source_kind == "field_service",
        source_kind,
        version: req_num(row, "version", "ticket")?,
    })
}

fn incident_of(row: &Value) -> Result<Incident, SupportError> {
    let id = req_text(row, "id", "incident")?;
    if id.is_empty() {
        return Err(malformed("incident"));
    }
    Ok(Incident {
        id,
        title: req_text(row, "title", "incident")?,
        impact: req_text(row, "impact", "incident")?,
        severity: req_text(row, "severity", "incident")?,
        status: req_text(row, "status", "incident")?,
        owner_id: req_text(row, "owner_id", "incident")?,
        due_date: req_text(row, "due_date", "incident")?,
        version: req_num(row, "version", "incident")?,
    })
}

fn data_of(body: &str) -> Result<Value, SupportError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| SupportError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| SupportError::Unavailable("missing data envelope".into()))
}

fn items_of(data: &Value) -> Result<&Vec<Value>, SupportError> {
    data.get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| SupportError::Unavailable("missing items in Support response".into()))
}

fn row_of<'a>(data: &'a Value, kind: &str) -> Result<&'a Value, SupportError> {
    data.get("row")
        .filter(|value| value.is_object())
        .ok_or_else(|| {
            SupportError::Unavailable(format!("missing {kind} row in Support response"))
        })
}

fn by_id(id: &str) -> String {
    format!("?id={}", escape(id))
}

impl<T: Transport + Send + Sync> SupportPort for HttpSupportPort<T> {
    fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
        Box::pin(async move {
            let reply = self.get("")?;
            let data = data_of(&reply.body)?;
            let rows = items_of(&data)?;
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                items.push(ticket_of(row)?);
            }
            Ok(TicketPage { items })
        })
    }

    fn get_ticket<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Ticket>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SupportError::Invalid("ticket id is required".into()));
            }
            let suffix = by_id(id);
            let Some(reply) = self.get_opt(&suffix, &["SUPPORT_TICKET_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let mut ticket = ticket_of(row_of(&data, "ticket")?)?;
            ticket.managed = data
                .get("managedInFieldService")
                .and_then(Value::as_bool)
                .ok_or_else(|| malformed("ticket"))?;
            Ok(Some(ticket))
        })
    }

    fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
        Box::pin(async move {
            let reply = self.get("/incidents")?;
            let data = data_of(&reply.body)?;
            let rows = items_of(&data)?;
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                items.push(incident_of(row)?);
            }
            Ok(IncidentPage { items })
        })
    }

    fn get_incident<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Incident>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SupportError::Invalid("incident id is required".into()));
            }
            let suffix = format!("/incidents{}", by_id(id));
            let Some(reply) = self.get_opt(&suffix, &["SUPPORT_INCIDENT_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(incident_of(row_of(&data, "incident")?)?))
        })
    }
}

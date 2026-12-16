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

    fn get(&self, suffix: &str) -> Result<TransportResponse, SupportError> {
        if self.slug.is_empty() {
            return Err(SupportError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(SupportError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_opt(&self, suffix: &str) -> Result<Option<TransportResponse>, SupportError> {
        match self.get(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(SupportError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

fn map_status(status: u16, body: &str) -> SupportError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => SupportError::Unauthorized,
        404 => SupportError::NotFound,
        400 | 422 => SupportError::Invalid(message),
        _ => SupportError::Unavailable(message),
    }
}

fn error_message(body: &str) -> Option<String> {
    let root: Value = serde_json::from_str(body).ok()?;
    root.get("error")?
        .get("message")?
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

fn text_of(row: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_str))
        .map(str::to_owned)
        .unwrap_or_default()
}

fn num_of(row: &Value, keys: &[&str]) -> i64 {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_i64))
        .unwrap_or(0)
}

fn ticket_of(row: &Value) -> Option<Ticket> {
    let id = row.get("id")?.as_str()?.to_owned();
    let source_kind = text_of(row, &["source_kind"]);
    Some(Ticket {
        id,
        title: text_of(row, &["title"]),
        issue: text_of(row, &["issue"]),
        status: text_of(row, &["status", "state"]),
        due_date: text_of(row, &["due_date"]),
        owner_id: text_of(row, &["owner_id"]),
        owner_name: text_of(row, &["owner_name"]),
        customer_name: text_of(row, &["customer_name"]),
        order_number: text_of(row, &["order_number"]),
        resolution: text_of(row, &["resolution"]),
        managed: source_kind == "field_service",
        source_kind,
        version: num_of(row, &["version"]),
    })
}

fn incident_of(row: &Value) -> Option<Incident> {
    let id = row.get("id")?.as_str()?.to_owned();
    Some(Incident {
        id,
        title: text_of(row, &["title"]),
        impact: text_of(row, &["impact"]),
        severity: text_of(row, &["severity"]),
        status: text_of(row, &["status", "state"]),
        owner_id: text_of(row, &["owner_id"]),
        due_date: text_of(row, &["due_date"]),
        version: num_of(row, &["version"]),
    })
}

fn data_of(body: &str) -> Result<Value, SupportError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| SupportError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| SupportError::Unavailable("missing data envelope".into()))
}

fn nested<'a>(data: &'a Value, key: &str) -> &'a Value {
    data.get(key).unwrap_or(data)
}

fn by_id(id: &str) -> String {
    format!("?id={}", escape(id))
}

impl<T: Transport + Send + Sync> SupportPort for HttpSupportPort<T> {
    fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
        Box::pin(async move {
            let reply = self.get("")?;
            let data = data_of(&reply.body)?;
            let items = data
                .get("items")
                .and_then(Value::as_array)
                .map(|rows| rows.iter().filter_map(ticket_of).collect())
                .unwrap_or_default();
            Ok(TicketPage { items })
        })
    }

    fn get_ticket<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Ticket>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SupportError::Invalid("ticket id is required".into()));
            }
            let suffix = by_id(id);
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(ticket_of(nested(&data, "row")).map(|mut ticket| {
                if let Some(managed) = data.get("managedInFieldService").and_then(Value::as_bool)
                {
                    ticket.managed = managed;
                }
                ticket
            }))
        })
    }

    fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
        Box::pin(async move {
            let reply = self.get("/incidents")?;
            let data = data_of(&reply.body)?;
            let items = data
                .get("items")
                .and_then(Value::as_array)
                .map(|rows| rows.iter().filter_map(incident_of).collect())
                .unwrap_or_default();
            Ok(IncidentPage { items })
        })
    }

    fn get_incident<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Incident>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SupportError::Invalid("incident id is required".into()));
            }
            let suffix = format!("/incidents{}", by_id(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(incident_of(nested(&data, "row")))
        })
    }
}

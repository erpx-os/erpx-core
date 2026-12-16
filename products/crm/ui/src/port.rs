use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lead {
    pub id: String,
    pub title: String,
    pub contact_name: String,
    pub state: String,
    pub owner_name: String,
    pub customer_name: String,
    pub expected_minor: Option<i64>,
    pub currency: String,
    pub due_date: String,
    pub close_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Activity {
    pub id: String,
    pub lead_title: String,
    pub subject: String,
    pub kind: String,
    pub owner_name: String,
    pub due_date: String,
    pub state: String,
    pub outcome: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeadPage {
    pub items: Vec<Lead>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityPage {
    pub items: Vec<Activity>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CrmError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for CrmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CrmError::Unauthorized => write!(f, "unauthorized"),
            CrmError::NotFound => write!(f, "not found"),
            CrmError::Unavailable(message) => write!(f, "unavailable: {message}"),
            CrmError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for CrmError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, CrmError>> + Send + 'a>>;

pub trait CrmPort: Send + Sync {
    fn list_leads<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, LeadPage>;
    fn get_lead<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Lead>>;
    fn list_activities<'a>(&'a self, lead_id: &'a str) -> Fut<'a, ActivityPage>;
    fn get_activity<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Activity>>;
}

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub struct HttpCrmPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpCrmPort<T> {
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
            "{}/api/v1/holdings/{}/crm{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, CrmError> {
        if self.slug.is_empty() {
            return Err(CrmError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(CrmError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_opt(&self, suffix: &str) -> Result<Option<TransportResponse>, CrmError> {
        match self.get(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(CrmError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

fn map_status(status: u16, body: &str) -> CrmError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => CrmError::Unauthorized,
        404 => CrmError::NotFound,
        400 | 422 => CrmError::Invalid(message),
        _ => CrmError::Unavailable(message),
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

fn minor_of(row: &Value) -> Option<i64> {
    row.get("expected_minor").and_then(Value::as_i64).or_else(|| {
        row.get("expected_minor")
            .and_then(Value::as_str)
            .and_then(|value| value.trim().parse::<i64>().ok())
    })
}

fn lead_of(row: &Value) -> Option<Lead> {
    let id = row.get("id")?.as_str()?.to_owned();
    let title = {
        let found = text_of(row, &["title"]);
        if found.is_empty() { id.clone() } else { found }
    };
    let stage = text_of(row, &["stage"]);
    let state = if stage.is_empty() {
        text_of(row, &["status", "state"])
    } else {
        stage
    };
    Some(Lead {
        id,
        title,
        contact_name: text_of(row, &["contact_name", "contactName"]),
        state,
        owner_name: text_of(row, &["owner_name", "owner_id"]),
        customer_name: text_of(row, &["customer_name", "customer_id"]),
        expected_minor: minor_of(row),
        currency: text_of(row, &["currency"]),
        due_date: text_of(row, &["due_date", "dueDate"]),
        close_date: text_of(row, &["close_date", "closeDate"]),
    })
}

fn activity_of(row: &Value) -> Option<Activity> {
    let id = row.get("id")?.as_str()?.to_owned();
    let subject = {
        let found = text_of(row, &["subject"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(Activity {
        id,
        lead_title: text_of(row, &["lead_title"]),
        subject,
        kind: text_of(row, &["activity_type", "type"]),
        owner_name: text_of(row, &["owner_name", "owner_id"]),
        due_date: text_of(row, &["due_date", "dueDate"]),
        state: text_of(row, &["status", "state"]),
        outcome: text_of(row, &["outcome"]),
    })
}

fn data_of(body: &str) -> Result<Value, CrmError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| CrmError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| CrmError::Unavailable("missing data envelope".into()))
}

fn nested<'a>(data: &'a Value, key: &str) -> &'a Value {
    data.get(key).unwrap_or(data)
}

fn cursor_suffix(cursor: Option<&str>) -> String {
    match cursor {
        Some(cursor) if !cursor.is_empty() => format!("?cursor={}", escape(cursor)),
        _ => String::new(),
    }
}

impl<T: Transport + Send + Sync> CrmPort for HttpCrmPort<T> {
    fn list_leads<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, LeadPage> {
        Box::pin(async move {
            let suffix = format!("/leads{}", cursor_suffix(cursor));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let items = data
                .get("items")
                .and_then(Value::as_array)
                .map(|rows| rows.iter().filter_map(lead_of).collect())
                .unwrap_or_default();
            Ok(LeadPage {
                items,
                next_cursor: data
                    .get("nextCursor")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            })
        })
    }

    fn get_lead<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Lead>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(CrmError::Invalid("lead id is required".into()));
            }
            let suffix = format!("/workspace/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(lead_of(nested(&data, "row")))
        })
    }

    fn list_activities<'a>(&'a self, lead_id: &'a str) -> Fut<'a, ActivityPage> {
        Box::pin(async move {
            if lead_id.is_empty() {
                return Err(CrmError::Invalid("lead id is required".into()));
            }
            let suffix = format!("/activities?leadId={}", escape(lead_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let items = data
                .get("items")
                .and_then(Value::as_array)
                .map(|rows| rows.iter().filter_map(activity_of).collect())
                .unwrap_or_default();
            Ok(ActivityPage { items })
        })
    }

    fn get_activity<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Activity>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(CrmError::Invalid("activity id is required".into()));
            }
            let suffix = format!("/collaboration-lead?id={}", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let lead_id = text_of(&data, &["lead_id", "leadId"]);
            if lead_id.is_empty() {
                return Ok(None);
            }
            let suffix = format!("/activities?leadId={}", escape(&lead_id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let found = data
                .get("items")
                .and_then(Value::as_array)
                .and_then(|rows| {
                    rows.iter()
                        .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
                })
                .and_then(activity_of);
            Ok(found)
        })
    }
}

use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub email: String,
    pub user_id: String,
    pub person_id: String,
    pub connection_id: String,
    pub external_id: String,
    pub source: String,
    pub status: String,
    pub account: String,
    pub sync: String,
    pub access_status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assignment {
    pub id: String,
    pub user_id: String,
    pub role: String,
    pub scope_kind: String,
    pub source: String,
    pub version: i64,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryDetail {
    pub entry: Entry,
    pub assignments: Vec<Assignment>,
    pub linked: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryPage {
    pub items: Vec<Entry>,
    pub total: i64,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssignmentPage {
    pub items: Vec<Assignment>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for ItError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ItError::Unauthorized => write!(f, "unauthorized"),
            ItError::NotFound => write!(f, "not found"),
            ItError::Unavailable(message) => write!(f, "unavailable: {message}"),
            ItError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for ItError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, ItError>> + Send + 'a>>;

pub trait ItPort: Send + Sync {
    fn list_entries<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, EntryPage>;
    fn get_entry<'a>(&'a self, id: &'a str) -> Fut<'a, Option<EntryDetail>>;
    fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage>;
    fn get_assignment<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Assignment>>;
}

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub struct HttpItPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpItPort<T> {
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
            "{}/api/v1/holdings/{}{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, ItError> {
        if self.slug.is_empty() {
            return Err(ItError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(ItError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_opt(&self, suffix: &str) -> Result<Option<TransportResponse>, ItError> {
        match self.get(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(ItError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn check_record(&self, id: &str, missing: &str) -> Result<(), ItError> {
        if id.is_empty() {
            return Err(ItError::Invalid(missing.into()));
        }
        if self.slug.is_empty() {
            return Err(ItError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }
}

fn map_status(status: u16, body: &str) -> ItError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => ItError::Unauthorized,
        404 => ItError::NotFound,
        400 | 422 => ItError::Invalid(message),
        _ => ItError::Unavailable(message),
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

fn bool_of(row: &Value, keys: &[&str]) -> bool {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_bool))
        .unwrap_or(false)
}

fn entry_of(row: &Value) -> Option<Entry> {
    let id = row.get("id")?.as_str()?.to_owned();
    let label = {
        let found = text_of(row, &["label"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(Entry {
        id,
        kind: text_of(row, &["kind"]),
        label,
        email: text_of(row, &["email"]),
        user_id: text_of(row, &["userId", "user_id"]),
        person_id: text_of(row, &["personId", "person_id"]),
        connection_id: text_of(row, &["connectionId", "connection_id"]),
        external_id: text_of(row, &["externalId", "external_id"]),
        source: text_of(row, &["source"]),
        status: text_of(row, &["status", "state"]),
        account: text_of(row, &["account"]),
        sync: text_of(row, &["sync"]),
        access_status: text_of(row, &["accessStatus", "access_status"]),
    })
}

fn assignment_of(row: &Value) -> Option<Assignment> {
    let id = row.get("id")?.as_str()?.to_owned();
    let role = {
        let found = text_of(row, &["role"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(Assignment {
        id,
        user_id: text_of(row, &["user_id", "userId"]),
        role,
        scope_kind: text_of(row, &["scope_kind", "scopeKind"]),
        source: text_of(row, &["source"]),
        version: num_of(row, &["version"]),
        active: bool_of(row, &["active"]),
    })
}

fn data_of(body: &str) -> Result<Value, ItError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| ItError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| ItError::Unavailable("missing data envelope".into()))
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

fn rows_req<'a>(data: &'a Value, key: &str) -> Result<Vec<&'a Value>, ItError> {
    data.get(key)
        .and_then(Value::as_array)
        .map(|rows| rows.iter().collect())
        .ok_or_else(|| ItError::Unavailable(format!("missing {key} list")))
}

impl<T: Transport + Send + Sync> ItPort for HttpItPort<T> {
    fn list_entries<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, EntryPage> {
        Box::pin(async move {
            let suffix = format!("/people/access/entries{}", cursor_suffix(cursor));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let items = rows_req(&data, "items")?
                .iter()
                .filter_map(|row| entry_of(row))
                .collect();
            Ok(EntryPage {
                items,
                total: num_of(&data, &["total"]),
                next_cursor: data
                    .get("nextCursor")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            })
        })
    }

    fn get_entry<'a>(&'a self, id: &'a str) -> Fut<'a, Option<EntryDetail>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(ItError::Invalid("entry id is required".into()));
            }
            let suffix = format!("/people/access/objects/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let Some(entry) = entry_of(nested(&data, "entry")) else {
                return Err(ItError::Unavailable("malformed entry record".into()));
            };
            Ok(Some(EntryDetail {
                entry,
                assignments: rows_req(&data, "assignments")?
                    .iter()
                    .filter_map(|row| assignment_of(row))
                    .collect(),
                linked: rows_req(&data, "linked")?
                    .iter()
                    .filter_map(|row| entry_of(row))
                    .collect(),
            }))
        })
    }

    fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage> {
        Box::pin(async move {
            let reply = self.get("/iam/assignments")?;
            let data = data_of(&reply.body)?;
            let items = rows_req(&data, "assignments")?
                .iter()
                .filter_map(|row| assignment_of(row))
                .collect();
            Ok(AssignmentPage { items })
        })
    }

    fn get_assignment<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Assignment>> {
        Box::pin(async move {
            self.check_record(id, "assignment id is required")?;
            let Some(reply) = self.get_opt("/iam/assignments")? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let found = rows_req(&data, "assignments")?
                .iter()
                .find(|row| text_of(row, &["id"]) == id)
                .and_then(|row| assignment_of(row));
            Ok(found)
        })
    }
}

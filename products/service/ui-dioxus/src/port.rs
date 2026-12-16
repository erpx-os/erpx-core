use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub id: String,
    pub issue: String,
    pub site: String,
    pub status: String,
    pub technician: String,
    pub scheduled_at: Option<i64>,
    pub version: i64,
    pub exception_reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exception {
    pub id: String,
    pub title: String,
    pub issue: String,
    pub status: String,
    pub priority: String,
    pub area: String,
    pub source_id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobPage {
    pub items: Vec<Job>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExceptionPage {
    pub items: Vec<Exception>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServiceError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ServiceError::Unauthorized => write!(f, "unauthorized"),
            ServiceError::NotFound => write!(f, "not found"),
            ServiceError::Unavailable(message) => write!(f, "unavailable: {message}"),
            ServiceError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for ServiceError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, ServiceError>> + Send + 'a>>;

pub trait ServicePort: Send + Sync {
    fn list_jobs<'a>(&'a self) -> Fut<'a, JobPage>;
    fn get_job<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Job>>;
    fn list_exceptions<'a>(&'a self) -> Fut<'a, ExceptionPage>;
    fn get_exception<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Exception>>;
}

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub struct HttpServicePort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpServicePort<T> {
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
            "{}/api/v1/holdings/{}/field-service{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, ServiceError> {
        if self.slug.is_empty() {
            return Err(ServiceError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(ServiceError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_opt(&self, suffix: &str) -> Result<Option<TransportResponse>, ServiceError> {
        match self.get(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(ServiceError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn check_record(&self, id: &str, missing: &str) -> Result<(), ServiceError> {
        if id.is_empty() {
            return Err(ServiceError::Invalid(missing.into()));
        }
        if self.slug.is_empty() {
            return Err(ServiceError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }
}

fn map_status(status: u16, body: &str) -> ServiceError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => ServiceError::Unauthorized,
        404 => ServiceError::NotFound,
        400 | 422 => ServiceError::Invalid(message),
        _ => ServiceError::Unavailable(message),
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

fn int_of(row: &Value, keys: &[&str]) -> i64 {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_i64))
        .unwrap_or(0)
}

fn stamp_of(row: &Value, keys: &[&str]) -> Option<i64> {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_i64))
}

fn job_of(row: &Value) -> Option<Job> {
    let id = text_of(row, &["id"]);
    if id.is_empty() {
        return None;
    }
    Some(Job {
        id,
        issue: text_of(row, &["issue"]),
        site: text_of(row, &["site"]),
        status: text_of(row, &["status", "state"]),
        technician: text_of(row, &["technician_id", "technicianId"]),
        scheduled_at: stamp_of(row, &["scheduled_at", "scheduledAt"]),
        version: int_of(row, &["version"]),
        exception_reason: text_of(row, &["exception_reason", "exceptionReason"]),
    })
}

fn exception_of(row: &Value) -> Option<Exception> {
    let id = text_of(row, &["id"]);
    if id.is_empty() {
        return None;
    }
    Some(Exception {
        id,
        title: text_of(row, &["title"]),
        issue: text_of(row, &["issue"]),
        status: text_of(row, &["status", "state"]),
        priority: text_of(row, &["priority"]),
        area: text_of(row, &["area"]),
        source_id: text_of(row, &["source_id", "sourceId"]),
        version: int_of(row, &["version"]),
    })
}

fn data_of(body: &str) -> Result<Value, ServiceError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| ServiceError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| ServiceError::Unavailable("missing data envelope".into()))
}

fn nested<'a>(data: &'a Value, key: &str) -> &'a Value {
    data.get(key).unwrap_or(data)
}

fn rows_of<'a>(data: &'a Value, keys: &[&str]) -> Vec<&'a Value> {
    if let Some(rows) = data.as_array() {
        return rows.iter().collect();
    }
    for key in keys {
        if let Some(rows) = data.get(*key).and_then(Value::as_array) {
            return rows.iter().collect();
        }
    }
    Vec::new()
}

impl<T: Transport + Send + Sync> ServicePort for HttpServicePort<T> {
    fn list_jobs<'a>(&'a self) -> Fut<'a, JobPage> {
        Box::pin(async move {
            let reply = self.get("/workspace")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, &["orders", "items"])
                .iter()
                .filter_map(|row| job_of(row))
                .collect();
            Ok(JobPage { items })
        })
    }

    fn get_job<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Job>> {
        Box::pin(async move {
            self.check_record(id, "job id is required")?;
            let suffix = format!("/orders/{}/detail", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(job_of(nested(&data, "order")))
        })
    }

    fn list_exceptions<'a>(&'a self) -> Fut<'a, ExceptionPage> {
        Box::pin(async move {
            let reply = self.get("/operations")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, &["exceptions", "items"])
                .iter()
                .filter_map(|row| exception_of(row))
                .collect();
            Ok(ExceptionPage { items })
        })
    }

    fn get_exception<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Exception>> {
        Box::pin(async move {
            self.check_record(id, "exception id is required")?;
            let suffix = format!("/operations/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(exception_of(nested(&data, "row")))
        })
    }
}

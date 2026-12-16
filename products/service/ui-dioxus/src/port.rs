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
            out.push((CTX_HEADERS[2].to_owned(), context.revision().to_string()));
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
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        })
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, ServiceError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, ServiceError> {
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
    fn into_error(self) -> ServiceError {
        match self {
            FetchError::Transport(message) => ServiceError::Unavailable(message),
            FetchError::Invalid(message) => ServiceError::Invalid(message),
            FetchError::Http {
                status, message, ..
            } => match status {
                401 | 403 => ServiceError::Unauthorized,
                404 => ServiceError::NotFound,
                400 | 422 => ServiceError::Invalid(message),
                _ => ServiceError::Unavailable(message),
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
    root.get("error")?.get("code")?.as_str().map(str::to_owned)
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

fn req_text(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn req_int(row: &Value, key: &str) -> Option<i64> {
    row.get(key).and_then(Value::as_i64)
}

fn opt_text(row: &Value, key: &str) -> Option<String> {
    match row.get(key) {
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Null) => Some(String::new()),
        _ => None,
    }
}

fn opt_int(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(Value::Number(number)) => number.as_i64().map(Some),
        _ => None,
    }
}

fn job_of(row: &Value) -> Option<Job> {
    let id = req_text(row, "id")?;
    let issue = req_text(row, "issue")?;
    if id.is_empty() || issue.is_empty() {
        return None;
    }
    Some(Job {
        id,
        issue,
        site: req_text(row, "site")?,
        status: req_text(row, "status")?,
        technician: req_text(row, "technician_id")?,
        scheduled_at: opt_int(row, "scheduled_at")?,
        version: req_int(row, "version")?,
        exception_reason: opt_text(row, "exception_reason")?,
    })
}

fn exception_of(row: &Value) -> Option<Exception> {
    let id = req_text(row, "id")?;
    let title = req_text(row, "title")?;
    if id.is_empty() || title.is_empty() {
        return None;
    }
    Some(Exception {
        id,
        title,
        issue: req_text(row, "issue")?,
        status: req_text(row, "status")?,
        priority: req_text(row, "priority")?,
        area: req_text(row, "area")?,
        source_id: req_text(row, "source_id")?,
        version: req_int(row, "version")?,
    })
}

fn data_of(body: &str) -> Result<Value, ServiceError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| ServiceError::Unavailable(error.to_string()))?;
    match root.get("data") {
        Some(value) if value.is_object() => Ok(value.clone()),
        Some(_) => Err(ServiceError::Unavailable("data is not an object".into())),
        None => Err(ServiceError::Unavailable("missing data envelope".into())),
    }
}

fn array_of(parent: &Value, key: &str) -> Result<(), ServiceError> {
    match parent.get(key) {
        Some(Value::Array(_)) => Ok(()),
        _ => Err(ServiceError::Unavailable(format!("missing {key}"))),
    }
}

fn bool_of(parent: &Value, key: &str) -> Result<(), ServiceError> {
    match parent.get(key) {
        Some(Value::Bool(_)) => Ok(()),
        _ => Err(ServiceError::Unavailable(format!("missing {key}"))),
    }
}

impl<T: Transport + Send + Sync> ServicePort for HttpServicePort<T> {
    fn list_jobs<'a>(&'a self) -> Fut<'a, JobPage> {
        Box::pin(async move {
            let reply = self.get("/workspace")?;
            let data = data_of(&reply.body)?;
            let rows = data
                .get("orders")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    ServiceError::Unavailable("missing orders in Service response".into())
                })?;
            let items = rows
                .iter()
                .map(|row| {
                    job_of(row).ok_or_else(|| ServiceError::Unavailable("malformed job row".into()))
                })
                .collect::<Result<Vec<Job>, ServiceError>>()?;
            Ok(JobPage { items })
        })
    }

    fn get_job<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Job>> {
        Box::pin(async move {
            self.check_record(id, "job id is required")?;
            let suffix = format!("/orders/{}/detail", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["FIELD_SERVICE_ORDER_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("order")
                .filter(|value| value.is_object())
                .ok_or_else(|| ServiceError::Unavailable("missing order".into()))?;
            let spares = data
                .get("spares")
                .filter(|value| value.is_object())
                .ok_or_else(|| ServiceError::Unavailable("missing spares".into()))?;
            array_of(spares, "stock")?;
            array_of(spares, "lots")?;
            for key in ["parts", "consumptions", "history"] {
                array_of(&data, key)?;
            }
            match data.get("billing") {
                Some(Value::Null) | Some(Value::Object(_)) => {}
                _ => return Err(ServiceError::Unavailable("missing billing".into())),
            }
            bool_of(&data, "canEditVisitFiles")?;
            let job =
                job_of(raw).ok_or_else(|| ServiceError::Unavailable("malformed job".into()))?;
            if job.id != id {
                return Err(ServiceError::Unavailable("job id mismatch".into()));
            }
            Ok(Some(job))
        })
    }

    fn list_exceptions<'a>(&'a self) -> Fut<'a, ExceptionPage> {
        Box::pin(async move {
            let reply = self.get("/operations")?;
            let data = data_of(&reply.body)?;
            let rows = data
                .get("exceptions")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    ServiceError::Unavailable("missing exceptions in Service response".into())
                })?;
            let items = rows
                .iter()
                .map(|row| {
                    exception_of(row)
                        .ok_or_else(|| ServiceError::Unavailable("malformed exception row".into()))
                })
                .collect::<Result<Vec<Exception>, ServiceError>>()?;
            Ok(ExceptionPage { items })
        })
    }

    fn get_exception<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Exception>> {
        Box::pin(async move {
            self.check_record(id, "exception id is required")?;
            let suffix = format!("/operations/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["OPERATIONS_EXCEPTION_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("row")
                .filter(|value| value.is_object())
                .ok_or_else(|| ServiceError::Unavailable("missing row".into()))?;
            array_of(&data, "history")?;
            match data.get("source") {
                Some(Value::Object(_)) => {}
                _ => return Err(ServiceError::Unavailable("missing source".into())),
            }
            bool_of(&data, "canWrite")?;
            bool_of(&data, "canReview")?;
            let exception = exception_of(raw)
                .ok_or_else(|| ServiceError::Unavailable("malformed exception".into()))?;
            if exception.id != id {
                return Err(ServiceError::Unavailable("exception id mismatch".into()));
            }
            Ok(Some(exception))
        })
    }
}

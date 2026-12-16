use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Requisition {
    pub id: String,
    pub title: String,
    pub openings: i64,
    pub starts: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Application {
    pub id: String,
    pub title: String,
    pub candidate: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequisitionPage {
    pub items: Vec<Requisition>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationPage {
    pub items: Vec<Application>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecruitError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for RecruitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecruitError::Unauthorized => write!(f, "unauthorized"),
            RecruitError::NotFound => write!(f, "not found"),
            RecruitError::Unavailable(message) => write!(f, "unavailable: {message}"),
            RecruitError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for RecruitError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, RecruitError>> + Send + 'a>>;

pub trait RecruitPort: Send + Sync {
    fn list_requisitions<'a>(&'a self) -> Fut<'a, RequisitionPage>;
    fn get_requisition<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Requisition>>;
    fn list_applications<'a>(&'a self) -> Fut<'a, ApplicationPage>;
    fn get_application<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Application>>;
}

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub struct HttpRecruitPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpRecruitPort<T> {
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
            "{}/api/v1/holdings/{}/talent{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, RecruitError> {
        if self.slug.is_empty() {
            return Err(RecruitError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(RecruitError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_opt(&self, suffix: &str) -> Result<Option<TransportResponse>, RecruitError> {
        match self.get(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(RecruitError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

fn check_id(id: &str, message: &str) -> Result<(), RecruitError> {
    if id.is_empty() {
        return Err(RecruitError::Invalid(message.into()));
    }
    Ok(())
}

fn map_status(status: u16, body: &str) -> RecruitError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => RecruitError::Unauthorized,
        404 => RecruitError::NotFound,
        400 | 422 => RecruitError::Invalid(message),
        _ => RecruitError::Unavailable(message),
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

fn requisition_of(row: &Value) -> Option<Requisition> {
    let id = row.get("id")?.as_str()?.to_owned();
    let title = {
        let found = text_of(row, &["job_title", "title"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(Requisition {
        id,
        title,
        openings: int_of(row, &["openings"]),
        starts: text_of(row, &["target_start_date", "starts"]),
        state: text_of(row, &["status", "state"]),
        version: int_of(row, &["version"]),
    })
}

fn application_of(row: &Value) -> Option<Application> {
    let id = row.get("id")?.as_str()?.to_owned();
    let title = {
        let found = text_of(row, &["job_title", "title"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(Application {
        id,
        title,
        candidate: text_of(row, &["candidate_name", "candidate"]),
        state: text_of(row, &["status", "state"]),
    })
}

fn data_of(body: &str) -> Result<Value, RecruitError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| RecruitError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| RecruitError::Unavailable("missing data envelope".into()))
}

fn nested<'a>(data: &'a Value, key: &str) -> &'a Value {
    data.get(key).unwrap_or(data)
}

fn rows_of<'a>(data: &'a Value, key: &str) -> Vec<&'a Value> {
    data.get(key)
        .and_then(Value::as_array)
        .map(|rows| rows.iter().collect())
        .unwrap_or_default()
}

impl<T: Transport + Send + Sync> RecruitPort for HttpRecruitPort<T> {
    fn list_requisitions<'a>(&'a self) -> Fut<'a, RequisitionPage> {
        Box::pin(async move {
            let reply = self.get("/requisitions")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "requisitions")
                .iter()
                .filter_map(|row| requisition_of(row))
                .collect();
            Ok(RequisitionPage { items })
        })
    }

    fn get_requisition<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Requisition>> {
        Box::pin(async move {
            check_id(id, "requisition id is required")?;
            let suffix = format!("/requisitions/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(requisition_of(nested(&data, "requisition")))
        })
    }

    fn list_applications<'a>(&'a self) -> Fut<'a, ApplicationPage> {
        Box::pin(async move {
            let reply = self.get("/workspace")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "applications")
                .iter()
                .filter_map(|row| application_of(row))
                .collect();
            Ok(ApplicationPage { items })
        })
    }

    fn get_application<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Application>> {
        Box::pin(async move {
            check_id(id, "application id is required")?;
            let suffix = format!("/applications/{}/detail", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(application_of(nested(&data, "application")))
        })
    }
}

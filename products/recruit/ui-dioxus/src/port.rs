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

    fn send(&self, suffix: &str) -> Result<TransportResponse, Fetch> {
        if self.slug.is_empty() {
            return Err(Fetch::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(Fetch::Transport)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(Fetch::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body)
                .unwrap_or_else(|| format!("http {status}")),
        })
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, RecruitError> {
        self.send(suffix).map_err(Fetch::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, RecruitError> {
        match self.send(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(Fetch::Http {
                status: 404,
                code: Some(code),
                ..
            }) if not_found_codes.contains(&code.as_str()) => Ok(None),
            Err(error) => Err(error.into_error()),
        }
    }
}

enum Fetch {
    Transport(String),
    Http {
        status: u16,
        code: Option<String>,
        message: String,
    },
    Invalid(String),
}

impl Fetch {
    fn into_error(self) -> RecruitError {
        match self {
            Fetch::Transport(message) => RecruitError::Unavailable(message),
            Fetch::Invalid(message) => RecruitError::Invalid(message),
            Fetch::Http {
                status, message, ..
            } => match status {
                401 | 403 => RecruitError::Unauthorized,
                404 => RecruitError::NotFound,
                400 | 422 => RecruitError::Invalid(message),
                _ => RecruitError::Unavailable(message),
            },
        }
    }
}

fn check_id(id: &str, message: &str) -> Result<(), RecruitError> {
    if id.is_empty() {
        return Err(RecruitError::Invalid(message.into()));
    }
    Ok(())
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

fn req_text(row: &Value, key: &str) -> Option<String> {
    row.get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn req_int(row: &Value, key: &str) -> Option<i64> {
    row.get(key).and_then(Value::as_i64)
}

fn requisition_of(row: &Value) -> Option<Requisition> {
    let openings = req_int(row, "openings")?;
    let version = req_int(row, "version")?;
    if openings < 1 || version < 1 {
        return None;
    }
    Some(Requisition {
        id: req_text(row, "id")?,
        title: req_text(row, "job_title")?,
        openings,
        starts: req_text(row, "target_start_date")?,
        state: req_text(row, "status")?,
        version,
    })
}

fn application_of(row: &Value) -> Option<Application> {
    Some(Application {
        id: req_text(row, "id")?,
        title: req_text(row, "job_title")?,
        candidate: req_text(row, "candidate_name")?,
        state: req_text(row, "status")?,
    })
}

fn data_of(body: &str) -> Result<Value, RecruitError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| RecruitError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| RecruitError::Unavailable("missing data envelope".into()))
}

fn rows_of<'a>(data: &'a Value, key: &str, label: &str) -> Result<&'a Vec<Value>, RecruitError> {
    data.get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| RecruitError::Unavailable(format!("missing {label} list")))
}

impl<T: Transport + Send + Sync> RecruitPort for HttpRecruitPort<T> {
    fn list_requisitions<'a>(&'a self) -> Fut<'a, RequisitionPage> {
        Box::pin(async move {
            let reply = self.get("/requisitions")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "requisitions", "requisition")?
                .iter()
                .map(|row| {
                    requisition_of(row)
                        .ok_or_else(|| RecruitError::Unavailable("malformed requisition row".into()))
                })
                .collect::<Result<Vec<Requisition>, RecruitError>>()?;
            Ok(RequisitionPage { items })
        })
    }

    fn get_requisition<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Requisition>> {
        Box::pin(async move {
            check_id(id, "requisition id is required")?;
            let suffix = format!("/requisitions/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["TALENT_REQUISITION_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("requisition")
                .ok_or_else(|| RecruitError::Unavailable("missing requisition".into()))?;
            let req = requisition_of(raw)
                .ok_or_else(|| RecruitError::Unavailable("malformed requisition".into()))?;
            if req.id != id {
                return Err(RecruitError::Unavailable("requisition id mismatch".into()));
            }
            Ok(Some(req))
        })
    }

    fn list_applications<'a>(&'a self) -> Fut<'a, ApplicationPage> {
        Box::pin(async move {
            let reply = self.get("/workspace")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "applications", "application")?
                .iter()
                .map(|row| {
                    application_of(row)
                        .ok_or_else(|| RecruitError::Unavailable("malformed application row".into()))
                })
                .collect::<Result<Vec<Application>, RecruitError>>()?;
            Ok(ApplicationPage { items })
        })
    }

    fn get_application<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Application>> {
        Box::pin(async move {
            check_id(id, "application id is required")?;
            let suffix = format!("/applications/{}/detail", escape(id));
            let Some(reply) =
                self.get_opt(&suffix, &["TALENT_APPLICATION_NOT_FOUND"])?
            else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("application")
                .ok_or_else(|| RecruitError::Unavailable("missing application".into()))?;
            let app = application_of(raw)
                .ok_or_else(|| RecruitError::Unavailable("malformed application".into()))?;
            if app.id != id {
                return Err(RecruitError::Unavailable("application id mismatch".into()));
            }
            Ok(Some(app))
        })
    }
}

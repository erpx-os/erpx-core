use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Course {
    pub id: String,
    pub title: String,
    pub description: String,
    pub provider: String,
    pub duration_min: i64,
    pub required_for: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assignment {
    pub id: String,
    pub course_id: String,
    pub course_title: String,
    pub learner_name: String,
    pub due_date: String,
    pub state: String,
    pub score_bps: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoursePage {
    pub items: Vec<Course>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssignmentPage {
    pub items: Vec<Assignment>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LearnError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for LearnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LearnError::Unauthorized => write!(f, "unauthorized"),
            LearnError::NotFound => write!(f, "not found"),
            LearnError::Unavailable(message) => write!(f, "unavailable: {message}"),
            LearnError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for LearnError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, LearnError>> + Send + 'a>>;

pub trait LearnPort: Send + Sync {
    fn list_courses<'a>(&'a self) -> Fut<'a, CoursePage>;
    fn get_course<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Course>>;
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

pub struct HttpLearnPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpLearnPort<T> {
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
            "{}/api/v1/holdings/{}/learning{}",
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

    fn get(&self, suffix: &str) -> Result<TransportResponse, LearnError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, LearnError> {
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

    fn check_record(&self, id: &str, missing: &str) -> Result<(), LearnError> {
        if id.is_empty() {
            return Err(LearnError::Invalid(missing.into()));
        }
        if self.slug.is_empty() {
            return Err(LearnError::Invalid("holding slug is required".into()));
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
    fn into_error(self) -> LearnError {
        match self {
            FetchError::Transport(message) => LearnError::Unavailable(message),
            FetchError::Invalid(message) => LearnError::Invalid(message),
            FetchError::Http {
                status, message, ..
            } => match status {
                401 | 403 => LearnError::Unauthorized,
                404 => LearnError::NotFound,
                400 | 422 => LearnError::Invalid(message),
                _ => LearnError::Unavailable(message),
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

fn req_nullable_text(row: &Value, key: &str) -> Option<String> {
    match row.get(key) {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Null) => Some(String::new()),
        _ => None,
    }
}

fn req_nullable_int(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(value) => value.as_i64().map(Some),
        None => None,
    }
}

fn course_of(row: &Value) -> Option<Course> {
    let id = req_text(row, "id")?;
    let title = req_text(row, "title")?;
    if id.is_empty() || title.is_empty() {
        return None;
    }
    Some(Course {
        id,
        title,
        description: req_text(row, "description")?,
        provider: req_text(row, "provider")?,
        duration_min: row.get("duration_minutes").and_then(Value::as_i64)?,
        required_for: req_nullable_text(row, "required_for")?,
        state: req_text(row, "status")?,
    })
}

fn assignment_of(row: &Value) -> Option<Assignment> {
    let id = req_text(row, "id")?;
    let course_title = req_text(row, "course_title")?;
    if id.is_empty() || course_title.is_empty() {
        return None;
    }
    Some(Assignment {
        id,
        course_id: req_text(row, "course_id")?,
        course_title,
        learner_name: req_nullable_text(row, "learner_name")?,
        due_date: req_text(row, "due_date")?,
        state: req_text(row, "status")?,
        score_bps: req_nullable_int(row, "score_bps")?,
    })
}

fn data_of(body: &str) -> Result<Value, LearnError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| LearnError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| LearnError::Unavailable("missing data envelope".into()))
}

fn course_rows(data: &Value) -> Result<Vec<Course>, LearnError> {
    let rows = data.get("courses").and_then(Value::as_array).ok_or_else(|| {
        LearnError::Unavailable("missing courses in Learning response".into())
    })?;
    rows.iter()
        .map(|row| {
            course_of(row).ok_or_else(|| LearnError::Unavailable("malformed course row".into()))
        })
        .collect::<Result<Vec<Course>, LearnError>>()
}

fn assignment_rows(data: &Value) -> Result<Vec<Assignment>, LearnError> {
    let rows = data
        .get("assignments")
        .and_then(Value::as_array)
        .ok_or_else(|| LearnError::Unavailable("missing assignments in Learning response".into()))?;
    rows.iter()
        .map(|row| {
            assignment_of(row)
                .ok_or_else(|| LearnError::Unavailable("malformed assignment row".into()))
        })
        .collect::<Result<Vec<Assignment>, LearnError>>()
}

impl<T: Transport + Send + Sync> LearnPort for HttpLearnPort<T> {
    fn list_courses<'a>(&'a self) -> Fut<'a, CoursePage> {
        Box::pin(async move {
            let reply = self.get("/workspace")?;
            let data = data_of(&reply.body)?;
            Ok(CoursePage {
                items: course_rows(&data)?,
            })
        })
    }

    fn get_course<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Course>> {
        Box::pin(async move {
            self.check_record(id, "course id is required")?;
            let reply = self.get("/workspace")?;
            let data = data_of(&reply.body)?;
            let items = course_rows(&data)?;
            Ok(items.into_iter().find(|course| course.id == id))
        })
    }

    fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage> {
        Box::pin(async move {
            let reply = self.get("/workspace")?;
            let data = data_of(&reply.body)?;
            Ok(AssignmentPage {
                items: assignment_rows(&data)?,
            })
        })
    }

    fn get_assignment<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Assignment>> {
        Box::pin(async move {
            self.check_record(id, "assignment id is required")?;
            let suffix = format!("/assignments/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["LEARNING_ASSIGNMENT_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("assignment")
                .filter(|value| value.is_object())
                .ok_or_else(|| LearnError::Unavailable("missing assignment".into()))?;
            let assignment = assignment_of(raw)
                .ok_or_else(|| LearnError::Unavailable("malformed assignment row".into()))?;
            if assignment.id != id {
                return Err(LearnError::Unavailable("assignment id mismatch".into()));
            }
            Ok(Some(assignment))
        })
    }
}

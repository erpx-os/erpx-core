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

    fn get(&self, suffix: &str) -> Result<TransportResponse, LearnError> {
        if self.slug.is_empty() {
            return Err(LearnError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(LearnError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_opt(&self, suffix: &str) -> Result<Option<TransportResponse>, LearnError> {
        match self.get(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(LearnError::NotFound) => Ok(None),
            Err(error) => Err(error),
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

fn map_status(status: u16, body: &str) -> LearnError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => LearnError::Unauthorized,
        404 => LearnError::NotFound,
        400 | 422 => LearnError::Invalid(message),
        _ => LearnError::Unavailable(message),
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

fn opt_of(row: &Value, keys: &[&str]) -> Option<i64> {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_i64))
}

fn course_of(row: &Value) -> Option<Course> {
    let id = text_of(row, &["id", "course_id"]);
    if id.is_empty() {
        return None;
    }
    Some(Course {
        id,
        title: text_of(row, &["title"]),
        description: text_of(row, &["description"]),
        provider: text_of(row, &["provider"]),
        duration_min: int_of(row, &["duration_minutes", "durationMinutes"]),
        required_for: text_of(row, &["required_for", "requiredFor"]),
        state: text_of(row, &["status", "state"]),
    })
}

fn assignment_of(row: &Value) -> Option<Assignment> {
    let id = text_of(row, &["id", "assignment_id"]);
    if id.is_empty() {
        return None;
    }
    let learner_name = {
        let found = text_of(row, &["learner_name", "learnerName"]);
        if found.is_empty() {
            text_of(row, &["learner_id", "learnerId"])
        } else {
            found
        }
    };
    Some(Assignment {
        id,
        course_id: text_of(row, &["course_id", "courseId"]),
        course_title: text_of(row, &["course_title", "courseTitle"]),
        learner_name,
        due_date: text_of(row, &["due_date", "dueDate"]),
        state: text_of(row, &["status", "state"]),
        score_bps: opt_of(row, &["score_bps", "scoreBps"]),
    })
}

fn data_of(body: &str) -> Result<Value, LearnError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| LearnError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| LearnError::Unavailable("missing data envelope".into()))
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

impl<T: Transport + Send + Sync> LearnPort for HttpLearnPort<T> {
    fn list_courses<'a>(&'a self) -> Fut<'a, CoursePage> {
        Box::pin(async move {
            let reply = self.get("/workspace")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, &["courses", "items"])
                .iter()
                .filter_map(|row| course_of(row))
                .collect();
            Ok(CoursePage { items })
        })
    }

    fn get_course<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Course>> {
        Box::pin(async move {
            self.check_record(id, "course id is required")?;
            let Some(reply) = self.get_opt("/workspace")? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let found = rows_of(&data, &["courses", "items"])
                .iter()
                .find(|row| text_of(row, &["id", "course_id"]) == id)
                .and_then(|row| course_of(row));
            Ok(found)
        })
    }

    fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage> {
        Box::pin(async move {
            let reply = self.get("/workspace")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, &["assignments", "items"])
                .iter()
                .filter_map(|row| assignment_of(row))
                .collect();
            Ok(AssignmentPage { items })
        })
    }

    fn get_assignment<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Assignment>> {
        Box::pin(async move {
            self.check_record(id, "assignment id is required")?;
            let suffix = format!("/assignments/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(assignment_of(nested(&data, "assignment")))
        })
    }
}

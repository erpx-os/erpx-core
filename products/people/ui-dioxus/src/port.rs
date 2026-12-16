use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub email: String,
    pub job_title: String,
    pub branch: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub id: String,
    pub period_start: String,
    pub period_end: String,
    pub pay_date: String,
    pub currency: String,
    pub state: String,
    pub net_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonPage {
    pub items: Vec<Person>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunPage {
    pub items: Vec<Run>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeopleError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for PeopleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PeopleError::Unauthorized => write!(f, "unauthorized"),
            PeopleError::NotFound => write!(f, "not found"),
            PeopleError::Unavailable(message) => write!(f, "unavailable: {message}"),
            PeopleError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for PeopleError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, PeopleError>> + Send + 'a>>;

pub trait PeoplePort: Send + Sync {
    fn list_people<'a>(&'a self) -> Fut<'a, PersonPage>;
    fn get_person<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Person>>;
    fn list_runs<'a>(&'a self) -> Fut<'a, RunPage>;
    fn get_run<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Run>>;
}

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub struct HttpPeoplePort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpPeoplePort<T> {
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
            "{}/api/v1/holdings/{}{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, PeopleError> {
        if self.slug.is_empty() {
            return Err(PeopleError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(PeopleError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_opt(&self, suffix: &str) -> Result<Option<TransportResponse>, PeopleError> {
        match self.get(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(PeopleError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn check_record(&self, id: &str, missing: &str) -> Result<(), PeopleError> {
        if id.is_empty() {
            return Err(PeopleError::Invalid(missing.into()));
        }
        if self.slug.is_empty() {
            return Err(PeopleError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }
}

fn map_status(status: u16, body: &str) -> PeopleError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => PeopleError::Unauthorized,
        404 => PeopleError::NotFound,
        400 | 422 => PeopleError::Invalid(message),
        _ => PeopleError::Unavailable(message),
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

fn minor_of(row: &Value, keys: &[&str]) -> i64 {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_i64))
        .unwrap_or(0)
}

fn net_of(row: &Value) -> i64 {
    let direct = minor_of(row, &["net_payable_minor", "netMinor", "net_minor"]);
    if direct != 0 {
        return direct;
    }
    match row.get("totals_json") {
        Some(Value::String(text)) => serde_json::from_str::<Value>(text)
            .ok()
            .and_then(|totals| totals.get("net").and_then(Value::as_i64))
            .unwrap_or(0),
        Some(Value::Object(_)) => row
            .get("totals_json")
            .and_then(|totals| totals.get("net"))
            .and_then(Value::as_i64)
            .unwrap_or(0),
        _ => 0,
    }
}

fn person_of(row: &Value) -> Option<Person> {
    let id = text_of(row, &["id", "person_id"]);
    if id.is_empty() {
        return None;
    }
    let name = {
        let found = text_of(row, &["legal_name", "preferred_name", "name"]);
        if found.is_empty() { id.clone() } else { found }
    };
    let job_title = {
        let found = text_of(row, &["job_title", "jobTitle"]);
        if found.is_empty() {
            text_of(row, &["pay_group_id"])
        } else {
            found
        }
    };
    Some(Person {
        id,
        name,
        email: text_of(row, &["email", "work_email"]),
        job_title,
        branch: text_of(row, &["branch_name", "branch_id"]),
        state: text_of(row, &["status", "engagement_status", "state"]),
    })
}

fn run_of(row: &Value) -> Option<Run> {
    let id = text_of(row, &["id", "run_id"]);
    if id.is_empty() {
        return None;
    }
    Some(Run {
        id,
        period_start: text_of(row, &["period_start", "periodStart"]),
        period_end: text_of(row, &["period_end", "periodEnd"]),
        pay_date: text_of(row, &["pay_date", "payDate"]),
        currency: text_of(row, &["currency"]),
        state: text_of(row, &["status", "state"]),
        net_minor: net_of(row),
    })
}

fn data_of(body: &str) -> Result<Value, PeopleError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| PeopleError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| PeopleError::Unavailable("missing data envelope".into()))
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

impl<T: Transport + Send + Sync> PeoplePort for HttpPeoplePort<T> {
    fn list_people<'a>(&'a self) -> Fut<'a, PersonPage> {
        Box::pin(async move {
            let reply = self.get("/people-payroll/people-list")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, &["items", "people"])
                .iter()
                .filter_map(|row| person_of(row))
                .collect();
            Ok(PersonPage { items })
        })
    }

    fn get_person<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Person>> {
        Box::pin(async move {
            self.check_record(id, "person id is required")?;
            let suffix = format!("/people/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(person_of(nested(&data, "person")))
        })
    }

    fn list_runs<'a>(&'a self) -> Fut<'a, RunPage> {
        Box::pin(async move {
            let reply = self.get("/people/payroll/runs")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, &["items", "runs"])
                .iter()
                .filter_map(|row| run_of(row))
                .collect();
            Ok(RunPage { items })
        })
    }

    fn get_run<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Run>> {
        Box::pin(async move {
            self.check_record(id, "payroll run id is required")?;
            let suffix = format!("/people/payroll/runs/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(run_of(nested(&data, "run")))
        })
    }
}

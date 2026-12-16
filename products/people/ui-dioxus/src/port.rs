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
    pub net_minor: Option<i64>,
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

    fn get(&self, suffix: &str) -> Result<TransportResponse, PeopleError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, PeopleError> {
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
    fn into_error(self) -> PeopleError {
        match self {
            FetchError::Transport(message) => PeopleError::Unavailable(message),
            FetchError::Invalid(message) => PeopleError::Invalid(message),
            FetchError::Http {
                status, message, ..
            } => match status {
                401 | 403 => PeopleError::Unauthorized,
                404 => PeopleError::NotFound,
                400 | 422 => PeopleError::Invalid(message),
                _ => PeopleError::Unavailable(message),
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

fn id_of(row: &Value) -> Option<String> {
    let id = row.get("id")?.as_str()?;
    if id.is_empty() {
        None
    } else {
        Some(id.to_owned())
    }
}

fn req_str(row: &Value, key: &str) -> Option<String> {
    row.get(key)?.as_str().map(str::to_owned)
}

fn opt_str(row: &Value, key: &str) -> Option<String> {
    match row.get(key) {
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Null) => Some(String::new()),
        _ => None,
    }
}

fn net_of(row: &Value) -> Option<Option<i64>> {
    if let Some(value) = row.get("net_payable_minor") {
        match value {
            Value::Null => {}
            Value::Number(number) => return number.as_i64().map(Some),
            _ => return None,
        }
    }
    match row.get("totals_json") {
        Some(Value::Null) => {
            if row.get("net_payable_minor").is_some() {
                Some(None)
            } else {
                None
            }
        }
        Some(Value::String(text)) => {
            let totals: Value = serde_json::from_str(text).ok()?;
            if !totals.is_object() {
                return None;
            }
            match totals.get("net") {
                None => Some(None),
                Some(Value::Number(number)) => number.as_i64().map(Some),
                Some(_) => None,
            }
        }
        _ => None,
    }
}

fn person_list_of(row: &Value) -> Option<Person> {
    let legal = opt_str(row, "legal_name")?;
    let preferred = opt_str(row, "preferred_name")?;
    Some(Person {
        id: id_of(row)?,
        name: if legal.is_empty() { preferred } else { legal },
        email: opt_str(row, "email")?,
        job_title: opt_str(row, "job_title")?,
        branch: opt_str(row, "branch_name")?,
        state: opt_str(row, "status")?,
    })
}

fn person_detail_of(row: &Value) -> Option<Person> {
    let id = id_of(row)?;
    if row.get("legal_name").is_none()
        && row.get("pay_group_id").is_some()
        && row.get("engagement_version").is_some()
        && row.get("currency").is_some()
    {
        return Some(Person {
            id,
            name: String::new(),
            email: String::new(),
            job_title: String::new(),
            branch: String::new(),
            state: String::new(),
        });
    }
    let legal = opt_str(row, "legal_name")?;
    let preferred = opt_str(row, "preferred_name")?;
    Some(Person {
        id,
        name: if legal.is_empty() { preferred } else { legal },
        email: opt_str(row, "email")?,
        job_title: opt_str(row, "job_title")?,
        branch: opt_str(row, "branch_id")?,
        state: opt_str(row, "status")?,
    })
}

fn run_of(row: &Value) -> Option<Run> {
    Some(Run {
        id: id_of(row)?,
        period_start: req_str(row, "period_start")?,
        period_end: req_str(row, "period_end")?,
        pay_date: req_str(row, "pay_date")?,
        currency: req_str(row, "currency")?,
        state: req_str(row, "status")?,
        net_minor: net_of(row)?,
    })
}

fn data_of(body: &str) -> Result<Value, PeopleError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| PeopleError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| PeopleError::Unavailable("missing data envelope".into()))
}

fn rows_of<'a>(data: &'a Value, label: &str) -> Result<&'a Vec<Value>, PeopleError> {
    data.as_array()
        .ok_or_else(|| PeopleError::Unavailable(format!("missing {label} list")))
}

impl<T: Transport + Send + Sync> PeoplePort for HttpPeoplePort<T> {
    fn list_people<'a>(&'a self) -> Fut<'a, PersonPage> {
        Box::pin(async move {
            let reply = self.get("/people-payroll/people-list")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "people")?
                .iter()
                .map(|row| {
                    person_list_of(row)
                        .ok_or_else(|| PeopleError::Unavailable("malformed person row".into()))
                })
                .collect::<Result<Vec<Person>, PeopleError>>()?;
            Ok(PersonPage { items })
        })
    }

    fn get_person<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Person>> {
        Box::pin(async move {
            self.check_record(id, "person id is required")?;
            let suffix = format!("/people/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["PERSON_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("person")
                .ok_or_else(|| PeopleError::Unavailable("missing person".into()))?;
            let person = person_detail_of(raw)
                .ok_or_else(|| PeopleError::Unavailable("malformed person".into()))?;
            if person.id != id {
                return Err(PeopleError::Unavailable("person id mismatch".into()));
            }
            Ok(Some(person))
        })
    }

    fn list_runs<'a>(&'a self) -> Fut<'a, RunPage> {
        Box::pin(async move {
            let reply = self.get("/people/payroll/runs")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "runs")?
                .iter()
                .map(|row| {
                    run_of(row).ok_or_else(|| PeopleError::Unavailable("malformed run row".into()))
                })
                .collect::<Result<Vec<Run>, PeopleError>>()?;
            Ok(RunPage { items })
        })
    }

    fn get_run<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Run>> {
        Box::pin(async move {
            self.check_record(id, "payroll run id is required")?;
            let suffix = format!("/people/payroll/runs/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["PAYROLL_RUN_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("run")
                .ok_or_else(|| PeopleError::Unavailable("missing run".into()))?;
            let entry =
                run_of(raw).ok_or_else(|| PeopleError::Unavailable("malformed run".into()))?;
            if entry.id != id {
                return Err(PeopleError::Unavailable("run id mismatch".into()));
            }
            Ok(Some(entry))
        })
    }
}

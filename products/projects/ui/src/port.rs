use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub id: String,
    pub title: String,
    pub description: String,
    pub owner: String,
    pub state: String,
    pub version: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Milestone {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub description: String,
    pub state: String,
    pub due_at: i64,
    pub owner: String,
    pub overdue: bool,
    pub depends_on: Vec<String>,
    pub blocked_by: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectPage {
    pub items: Vec<Project>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MilestonePage {
    pub items: Vec<Milestone>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wbs {
    pub project: Project,
    pub milestones: Vec<Milestone>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectsError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for ProjectsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProjectsError::Unauthorized => write!(f, "unauthorized"),
            ProjectsError::NotFound => write!(f, "not found"),
            ProjectsError::Unavailable(message) => write!(f, "unavailable: {message}"),
            ProjectsError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for ProjectsError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, ProjectsError>> + Send + 'a>>;

pub trait ProjectsPort: Send + Sync {
    fn list_projects<'a>(&'a self) -> Fut<'a, ProjectPage>;
    fn get_project<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Project>>;
    fn list_milestones<'a>(&'a self, project_id: &'a str) -> Fut<'a, MilestonePage>;
    fn get_wbs<'a>(&'a self, project_id: &'a str) -> Fut<'a, Option<Wbs>>;
}

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub struct HttpProjectsPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpProjectsPort<T> {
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
            "{}/api/v1/holdings/{}/projects{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, ProjectsError> {
        if self.slug.is_empty() {
            return Err(ProjectsError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(ProjectsError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_opt(&self, suffix: &str) -> Result<Option<TransportResponse>, ProjectsError> {
        match self.get(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(ProjectsError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

fn map_status(status: u16, body: &str) -> ProjectsError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => ProjectsError::Unauthorized,
        404 if error_code(body).as_deref() == Some("PROJECT_NOT_FOUND") => ProjectsError::NotFound,
        404 => ProjectsError::Unavailable(message),
        400 | 422 => ProjectsError::Invalid(message),
        _ => ProjectsError::Unavailable(message),
    }
}

fn error_code(body: &str) -> Option<String> {
    let root: Value = serde_json::from_str(body).ok()?;
    root.get("error")?
        .get("code")?
        .as_str()
        .map(str::to_owned)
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

fn malformed(kind: &str) -> ProjectsError {
    ProjectsError::Unavailable(format!("malformed {kind} row in projects response"))
}

fn req_text(row: &Value, key: &str, kind: &str) -> Result<String, ProjectsError> {
    row.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| malformed(kind))
}

fn req_nonempty(row: &Value, key: &str, kind: &str) -> Result<String, ProjectsError> {
    let found = req_text(row, key, kind)?;
    if found.is_empty() {
        Err(malformed(kind))
    } else {
        Ok(found)
    }
}

fn req_num(row: &Value, key: &str, kind: &str) -> Result<i64, ProjectsError> {
    row.get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| malformed(kind))
}

fn req_bool(row: &Value, key: &str, kind: &str) -> Result<bool, ProjectsError> {
    row.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| malformed(kind))
}

fn req_list(row: &Value, key: &str, kind: &str) -> Result<Vec<String>, ProjectsError> {
    let rows = row
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| malformed(kind))?;
    rows.iter()
        .map(|found| {
            found
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| malformed(kind))
        })
        .collect()
}

fn owner_name_of(row: &Value) -> Result<String, ProjectsError> {
    match row.get("owner_name") {
        Some(Value::Null) => Ok(String::new()),
        Some(Value::String(found)) => Ok(found.clone()),
        _ => Err(malformed("milestone")),
    }
}

fn project_of(row: &Value) -> Result<Project, ProjectsError> {
    let state = req_text(row, "lifecycle_status", "project")?;
    if !matches!(
        state.as_str(),
        "active" | "handoff_pending" | "completed" | "cancelled"
    ) {
        return Err(malformed("project"));
    }
    let version = req_num(row, "version", "project")?;
    let updated_at = req_num(row, "updated_at", "project")?;
    if version < 1 || updated_at < 0 {
        return Err(malformed("project"));
    }
    Ok(Project {
        id: req_nonempty(row, "id", "project")?,
        title: req_nonempty(row, "title", "project")?,
        description: req_text(row, "description", "project")?,
        owner: req_nonempty(row, "owner_user_id", "project")?,
        state,
        version,
        updated_at,
    })
}

fn milestone_of(row: &Value) -> Result<Milestone, ProjectsError> {
    let state = req_text(row, "state", "milestone")?;
    if !matches!(
        state.as_str(),
        "planned" | "in_progress" | "completed" | "cancelled"
    ) {
        return Err(malformed("milestone"));
    }
    let due_at = req_num(row, "due_at", "milestone")?;
    if due_at < 0 {
        return Err(malformed("milestone"));
    }
    req_nonempty(row, "owner_user_id", "milestone")?;
    Ok(Milestone {
        id: req_nonempty(row, "id", "milestone")?,
        project_id: req_nonempty(row, "project_id", "milestone")?,
        title: req_nonempty(row, "title", "milestone")?,
        description: req_text(row, "description", "milestone")?,
        state,
        due_at,
        owner: owner_name_of(row)?,
        overdue: req_bool(row, "is_overdue", "milestone")?,
        depends_on: req_list(row, "depends_on_titles", "milestone")?,
        blocked_by: req_list(row, "blocked_by_titles", "milestone")?,
    })
}

fn data_of(body: &str) -> Result<Value, ProjectsError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| ProjectsError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| ProjectsError::Unavailable("missing data envelope".into()))
}

fn rows_of<'a>(data: &'a Value, kind: &str) -> Result<&'a [Value], ProjectsError> {
    data.as_array().map(Vec::as_slice).ok_or_else(|| {
        ProjectsError::Unavailable(format!("malformed {kind} list in projects response"))
    })
}

impl<T: Transport + Send + Sync> ProjectsPort for HttpProjectsPort<T> {
    fn list_projects<'a>(&'a self) -> Fut<'a, ProjectPage> {
        Box::pin(async move {
            let reply = self.get("")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "project")?
                .iter()
                .map(project_of)
                .collect::<Result<Vec<Project>, ProjectsError>>()?;
            Ok(ProjectPage { items })
        })
    }

    fn get_project<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Project>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(ProjectsError::Invalid("project id is required".into()));
            }
            let suffix = format!("/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let project = project_of(&data)?;
            if project.id != id {
                return Err(malformed("project"));
            }
            Ok(Some(project))
        })
    }

    fn list_milestones<'a>(&'a self, project_id: &'a str) -> Fut<'a, MilestonePage> {
        Box::pin(async move {
            if project_id.is_empty() {
                return Err(ProjectsError::Invalid("project id is required".into()));
            }
            let suffix = format!("/{}/milestones", escape(project_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "milestone")?
                .iter()
                .map(milestone_of)
                .collect::<Result<Vec<Milestone>, ProjectsError>>()?;
            if items.iter().any(|found| found.project_id != project_id) {
                return Err(malformed("milestone"));
            }
            Ok(MilestonePage { items })
        })
    }

    fn get_wbs<'a>(&'a self, project_id: &'a str) -> Fut<'a, Option<Wbs>> {
        Box::pin(async move {
            if project_id.is_empty() {
                return Err(ProjectsError::Invalid("project id is required".into()));
            }
            let suffix = format!("/{}/wbs", escape(project_id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let row = data.get("project").ok_or_else(|| malformed("wbs"))?;
            let project = project_of(row)?;
            if project.id != project_id {
                return Err(malformed("project"));
            }
            let rows = data
                .get("milestones")
                .and_then(Value::as_array)
                .ok_or_else(|| malformed("wbs"))?;
            let milestones = rows
                .iter()
                .map(milestone_of)
                .collect::<Result<Vec<Milestone>, ProjectsError>>()?;
            if milestones.iter().any(|found| found.project_id != project_id) {
                return Err(malformed("milestone"));
            }
            Ok(Some(Wbs {
                project,
                milestones,
            }))
        })
    }
}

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
        404 => ProjectsError::NotFound,
        400 | 422 => ProjectsError::Invalid(message),
        _ => ProjectsError::Unavailable(message),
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

fn list_of<'a>(row: &Value, keys: &[&str]) -> Vec<String> {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_array))
        .map(|rows| {
            rows.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn project_of(row: &Value) -> Option<Project> {
    let id = row.get("id")?.as_str()?.to_owned();
    let title = {
        let found = text_of(row, &["title"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(Project {
        id,
        title,
        description: text_of(row, &["description"]),
        owner: text_of(row, &["owner_user_id", "owner_id", "owner"]),
        state: text_of(row, &["lifecycle_status", "status", "state"]),
        version: num_of(row, &["version"]),
        updated_at: num_of(row, &["updated_at", "updatedAt"]),
    })
}

fn milestone_of(row: &Value) -> Option<Milestone> {
    let id = row.get("id")?.as_str()?.to_owned();
    let title = {
        let found = text_of(row, &["title"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(Milestone {
        id,
        project_id: text_of(row, &["project_id", "projectId"]),
        title,
        description: text_of(row, &["description"]),
        state: text_of(row, &["state", "status"]),
        due_at: num_of(row, &["due_at", "dueAt"]),
        owner: text_of(row, &["owner_name", "ownerName", "owner_user_id", "owner_id"]),
        overdue: row
            .get("is_overdue")
            .and_then(Value::as_bool)
            .or_else(|| row.get("isOverdue").and_then(Value::as_bool))
            .unwrap_or(false),
        depends_on: list_of(row, &["depends_on_titles", "dependsOnTitles"]),
        blocked_by: list_of(row, &["blocked_by_titles", "blockedByTitles"]),
    })
}

fn data_of(body: &str) -> Result<Value, ProjectsError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| ProjectsError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| ProjectsError::Unavailable("missing data envelope".into()))
}

fn nested<'a>(data: &'a Value, key: &str) -> &'a Value {
    data.get(key).unwrap_or(data)
}

fn rows_of<'a>(data: &'a Value) -> &'a [Value] {
    if let Some(rows) = data.as_array() {
        return rows;
    }
    data.get("items")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn wbs_of(data: &Value) -> Option<Wbs> {
    let project = project_of(nested(data, "project"))?;
    let milestones = data
        .get("milestones")
        .and_then(Value::as_array)
        .map(|rows| rows.iter().filter_map(milestone_of).collect())
        .unwrap_or_default();
    Some(Wbs {
        project,
        milestones,
    })
}

impl<T: Transport + Send + Sync> ProjectsPort for HttpProjectsPort<T> {
    fn list_projects<'a>(&'a self) -> Fut<'a, ProjectPage> {
        Box::pin(async move {
            let reply = self.get("")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data).iter().filter_map(project_of).collect();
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
            Ok(project_of(nested(&data, "project")))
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
            let items = rows_of(&data).iter().filter_map(milestone_of).collect();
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
            Ok(wbs_of(&data))
        })
    }
}

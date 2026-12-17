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
    pub version: i64,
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
pub struct ProjectMember {
    pub user_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberPage {
    pub items: Vec<ProjectMember>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wbs {
    pub project: Project,
    pub milestones: Vec<Milestone>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveProject {
    pub id: Option<String>,
    pub title: String,
    pub description: String,
    pub member_user_ids: Vec<String>,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitionMilestone {
    pub project_id: String,
    pub milestone_id: String,
    pub action: String,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitionReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectsError {
    Unauthorized,
    NotFound,
    Conflict(String),
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for ProjectsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProjectsError::Unauthorized => write!(f, "unauthorized"),
            ProjectsError::NotFound => write!(f, "not found"),
            ProjectsError::Conflict(message) => write!(f, "conflict: {message}"),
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
    fn list_members<'a>(&'a self, _project_id: &'a str) -> Fut<'a, MemberPage> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "member roster is unavailable".to_owned(),
            ))
        })
    }
    fn save_project<'a>(&'a self, _input: &'a SaveProject) -> Fut<'a, SaveReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "project save is unavailable".to_owned(),
            ))
        })
    }
    fn transition_milestone<'a>(
        &'a self,
        _input: &'a TransitionMilestone,
    ) -> Fut<'a, TransitionReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "milestone transition is unavailable".to_owned(),
            ))
        })
    }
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

    fn post(
        &self,
        suffix: &str,
        body: &str,
        key: &str,
    ) -> Result<TransportResponse, ProjectsError> {
        if self.slug.is_empty() {
            return Err(ProjectsError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
        headers.retain(|(name, _)| !name.eq_ignore_ascii_case("idempotency-key"));
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(ProjectsError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }
}

fn map_status(status: u16, body: &str) -> ProjectsError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => ProjectsError::Unauthorized,
        404 if matches!(error_code(body).as_deref(), Some("PROJECT_NOT_FOUND" | "PROJECT_MILESTONE_NOT_FOUND")) => {
            ProjectsError::NotFound
        }
        404 => ProjectsError::Unavailable(message),
        409 => ProjectsError::Conflict(message),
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

fn member_of(row: &Value) -> Result<ProjectMember, ProjectsError> {
    let user_id = req_nonempty(row, "user_id", "member")?;
    if user_id.encode_utf16().count() > 200 || user_id.chars().any(char::is_control) {
        return Err(malformed("member"));
    }
    Ok(ProjectMember { user_id })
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
    let version = req_num(row, "version", "milestone")?;
    if version < 1 {
        return Err(malformed("milestone"));
    }
    req_nonempty(row, "owner_user_id", "milestone")?;
    Ok(Milestone {
        id: req_nonempty(row, "id", "milestone")?,
        project_id: req_nonempty(row, "project_id", "milestone")?,
        title: req_nonempty(row, "title", "milestone")?,
        description: req_text(row, "description", "milestone")?,
        state,
        version,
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

pub fn js_trim(value: &str) -> &str {
    value.trim_matches(|c| {
        matches!(
            c,
            '\u{0009}'..='\u{000d}'
                | '\u{0020}'
                | '\u{00a0}'
                | '\u{1680}'
                | '\u{2000}'..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
        )
    })
}

fn save_invalid(message: &str) -> ProjectsError {
    ProjectsError::Invalid(message.to_owned())
}

pub fn validate_save(input: &SaveProject) -> Result<(), ProjectsError> {
    let title_len = js_trim(&input.title).chars().count();
    if !(2..=200).contains(&title_len) {
        return Err(save_invalid("Enter a title of 2 to 200 characters."));
    }
    if js_trim(&input.description).chars().count() > 10_000 {
        return Err(save_invalid("Review the project brief."));
    }
    if input.id.is_some() && input.expected_version < 1 {
        return Err(save_invalid("Reload the project and try again."));
    }
    if input.member_user_ids.len() > 200
        || input
            .member_user_ids
            .iter()
            .any(|member| {
                let len = member.chars().count();
                !(1..=160).contains(&len) || member.chars().any(char::is_control)
            })
    {
        return Err(save_invalid("Review the member list."));
    }
    Ok(())
}

pub fn save_command_key(input: &SaveProject) -> String {
    let raw = format!(
        "proj-save-{}-v{}-{}-{}\n{}\n{}",
        input.id.as_deref().unwrap_or("new"),
        input.expected_version,
        js_trim(&input.title),
        input.member_user_ids.join(","),
        js_trim(&input.description),
        input.member_user_ids.len()
    );
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in raw.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("proj-save-{hash:016x}-v{}", input.expected_version)
}

fn save_body(input: &SaveProject) -> String {
    serde_json::json!({
        "title": js_trim(&input.title),
        "description": js_trim(&input.description),
        "memberUserIds": input.member_user_ids,
        "expectedVersion": input.expected_version,
    })
    .to_string()
}

fn receipt_of(data: &Value) -> Result<SaveReceipt, ProjectsError> {
    let id = req_nonempty(data, "id", "save")?;
    let version = req_num(data, "version", "save")?;
    if version < 1 {
        return Err(malformed("save"));
    }
    Ok(SaveReceipt { id, version })
}

pub fn transition_next_state(action: &str) -> Option<&'static str> {
    match action {
        "start" | "reopen" => Some("in_progress"),
        "complete" => Some("completed"),
        "cancel" => Some("cancelled"),
        _ => None,
    }
}

pub fn validate_transition(input: &TransitionMilestone) -> Result<(), ProjectsError> {
    if input.project_id.is_empty()
        || input.milestone_id.is_empty()
        || input.project_id.chars().any(char::is_control)
        || input.milestone_id.chars().any(char::is_control)
        || input.project_id.contains('/')
        || input.milestone_id.contains('/')
    {
        return Err(ProjectsError::Invalid(
            "Reload the milestone and try again.".to_owned(),
        ));
    }
    if transition_next_state(&input.action).is_none() {
        return Err(ProjectsError::Invalid(
            "Choose a supported milestone transition.".to_owned(),
        ));
    }
    if input.expected_version < 1 {
        return Err(ProjectsError::Invalid(
            "Reload the milestone and try again.".to_owned(),
        ));
    }
    let reason_len = js_trim(&input.reason).chars().count();
    if !(3..=2000).contains(&reason_len) {
        return Err(ProjectsError::Invalid(
            "Enter a reason of 3 to 2000 characters.".to_owned(),
        ));
    }
    let key_len = input.key.chars().count();
    if !(8..=180).contains(&key_len)
        || input.key.chars().any(|c| char::is_control(c) || char::is_whitespace(c))
    {
        return Err(ProjectsError::Invalid(
            "Reload the milestone and try again.".to_owned(),
        ));
    }
    Ok(())
}

fn transition_body(input: &TransitionMilestone) -> String {
    serde_json::json!({
        "action": input.action,
        "expectedVersion": input.expected_version,
        "reason": js_trim(&input.reason),
    })
    .to_string()
}

fn transition_receipt_of(
    data: &Value,
    input: &TransitionMilestone,
) -> Result<TransitionReceipt, ProjectsError> {
    let id = req_nonempty(data, "id", "milestone transition")?;
    let version = req_num(data, "version", "milestone transition")?;
    let state = req_text(data, "state", "milestone transition")?;
    let want_version = input.expected_version.checked_add(1).unwrap_or(-1);
    let want_state = transition_next_state(&input.action).unwrap_or_default();
    if id != input.milestone_id || version != want_version || state != want_state {
        return Err(malformed("milestone transition"));
    }
    Ok(TransitionReceipt { id, version, state })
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

    fn list_members<'a>(&'a self, project_id: &'a str) -> Fut<'a, MemberPage> {
        Box::pin(async move {
            if project_id.is_empty() {
                return Err(ProjectsError::Invalid("project id is required".into()));
            }
            let suffix = format!("/{}/members", escape(project_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "member")?
                .iter()
                .map(member_of)
                .collect::<Result<Vec<ProjectMember>, ProjectsError>>()?;
            let mut seen = std::collections::BTreeSet::new();
            if items
                .iter()
                .any(|found| !seen.insert(found.user_id.clone()))
            {
                return Err(malformed("member"));
            }
            Ok(MemberPage { items })
        })
    }

    fn save_project<'a>(&'a self, input: &'a SaveProject) -> Fut<'a, SaveReceipt> {
        Box::pin(async move {
            validate_save(input)?;
            let suffix = match &input.id {
                Some(id) if !id.is_empty() => format!("/{}", escape(id)),
                Some(_) => {
                    return Err(ProjectsError::Invalid("project id is required".into()));
                }
                None => String::new(),
            };
            let reply = self.post(&suffix, &save_body(input), &save_command_key(input))?;
            let data = data_of(&reply.body)?;
            let receipt = receipt_of(&data)?;
            if let Some(id) = &input.id {
                if receipt.id != *id {
                    return Err(malformed("save"));
                }
            }
            Ok(receipt)
        })
    }

    fn transition_milestone<'a>(
        &'a self,
        input: &'a TransitionMilestone,
    ) -> Fut<'a, TransitionReceipt> {
        Box::pin(async move {
            validate_transition(input)?;
            let suffix = format!(
                "/{}/milestones/{}/transition",
                escape(&input.project_id),
                escape(&input.milestone_id)
            );
            let reply = self.post(&suffix, &transition_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            transition_receipt_of(&data, input)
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

    fn run<T>(future: impl Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        let waker = Waker::noop();
        let mut cx = TaskContext::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    struct Rec {
        log: Arc<Mutex<Vec<String>>>,
        status: u16,
        body: String,
    }

    impl Transport for Rec {
        fn get(&self, url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push(url.to_owned());
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            let head = headers
                .iter()
                .map(|(name, value)| format!("{name}:{value}"))
                .collect::<Vec<String>>()
                .join(",");
            self.log
                .lock()
                .expect("log lock")
                .push(format!("POST {url} | {body} | {head}"));
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }
    }

    fn http(rec: Rec) -> HttpProjectsPort<Rec> {
        HttpProjectsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            rec,
        )
    }

    #[test]
    fn list_members_reads_roster_in_wire_order() {
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: r#"{"data":[{"user_id":"user-2"},{"user_id":"user-1"}]}"#.to_owned(),
        };
        let log = rec.log.clone();
        let page = run(http(rec).list_members("project-1")).expect("member page");
        assert_eq!(
            page.items
                .iter()
                .map(|member| member.user_id.clone())
                .collect::<Vec<String>>(),
            vec!["user-2".to_owned(), "user-1".to_owned()]
        );
        assert_eq!(
            log.lock().expect("log lock").as_slice(),
            ["http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/members"]
        );
        let empty = run(http(Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: r#"{"data":[]}"#.to_owned(),
        })
        .list_members("project-1"));
        assert!(empty.expect("empty page").items.is_empty());
    }

    #[test]
    fn list_members_rejects_malformed_and_duplicate_rows() {
        let bad = ProjectsError::Unavailable(
            "malformed member row in projects response".to_owned(),
        );
        for body in [
            r#"{"data":[{"user_id":""}]}"#,
            "{\"data\":[{\"user_id\":\"bad\\nid\"}]}",
            r#"{"data":[{"user_id":"user-1"},{"user_id":"user-1"}]}"#,
            r#"{"data":[{}]}"#,
        ] {
            let err = run(http(Rec {
                log: Arc::new(Mutex::new(Vec::new())),
                status: 200,
                body: body.to_owned(),
            })
            .list_members("project-1"))
            .expect_err("must fail");
            assert_eq!(err, bad, "{body}");
            assert_eq!(
                run(http(Rec {
                    log: Arc::new(Mutex::new(Vec::new())),
                    status: 200,
                    body: "{}".to_owned(),
                })
                .list_members("")),
                Err(ProjectsError::Invalid("project id is required".to_owned()))
            );
        }
    }

    #[test]
    fn list_members_denied_and_down_never_empty() {
        let err = run(http(Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 403,
            body: r#"{"error":{"code":"PACKAGE_REQUIRED","message":"No access"}}"#.to_owned(),
        })
        .list_members("project-1"))
        .expect_err("denied must fail");
        assert_eq!(err, ProjectsError::Unauthorized);
    }

    fn sample_save() -> SaveProject {
        SaveProject {
            id: Some("project-1".to_owned()),
            title: "  Alpha site  ".to_owned(),
            description: "  Pour slab  ".to_owned(),
            member_user_ids: vec!["user-1".to_owned(), "user-2".to_owned()],
            expected_version: 2,
        }
    }

    #[test]
    fn save_project_posts_update_and_reads_receipt() {
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: r#"{"data":{"id":"project-1","version":3},"context":{"userId":"user-1"}}"#
                .to_owned(),
        };
        let log = rec.log.clone();
        let receipt = run(http(rec).save_project(&sample_save())).expect("save receipt");
        assert_eq!(
            receipt,
            SaveReceipt {
                id: "project-1".to_owned(),
                version: 3
            }
        );
        let seen = log.lock().expect("log lock").clone();
        assert_eq!(seen.len(), 1);
        let line = &seen[0];
        assert!(
            line.starts_with(
                "POST http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1 | "
            ),
            "{line}"
        );
        for fragment in [
            r#""title":"Alpha site""#,
            r#""description":"Pour slab""#,
            r#""memberUserIds":["user-1","user-2"]"#,
            r#""expectedVersion":2"#,
        ] {
            assert!(line.contains(fragment), "{line}");
        }
        assert!(line.contains("content-type:application/json"), "{line}");
        let key = line
            .split("idempotency-key:")
            .nth(1)
            .expect("key header")
            .split(',')
            .next()
            .expect("key value")
            .to_owned();
        assert_eq!(key, save_command_key(&sample_save()));
        assert!((8..=180).contains(&key.len()), "{key}");
    }

    #[test]
    fn save_project_key_is_stable_for_same_content_only() {
        let first = save_command_key(&sample_save());
        assert_eq!(first, save_command_key(&sample_save()));
        let mut changed = sample_save();
        changed.title = "Beta site".to_owned();
        assert_ne!(first, save_command_key(&changed));
        let mut bumped = sample_save();
        bumped.expected_version = 3;
        assert_ne!(first, save_command_key(&bumped));
    }

    #[test]
    fn save_project_denied_conflict_and_malformed_never_succeed() {
        let denied = run(http(Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 403,
            body: r#"{"error":{"code":"PROJECT_OWNER_REQUIRED","message":"Only owner"}}"#
                .to_owned(),
        })
        .save_project(&sample_save()))
        .expect_err("denied must fail");
        assert_eq!(denied, ProjectsError::Unauthorized);
        let conflict = run(http(Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 409,
            body: r#"{"error":{"code":"PROJECT_SOURCE_CHANGED","message":"Reload it"}}"#
                .to_owned(),
        })
        .save_project(&sample_save()))
        .expect_err("conflict must fail");
        assert_eq!(
            conflict,
            ProjectsError::Conflict("Reload it".to_owned())
        );
        for body in [
            r#"{"data":{"id":"project-2","version":3}}"#,
            r#"{"data":{"id":"project-1","version":0}}"#,
            r#"{"data":{"id":"","version":3}}"#,
        ] {
            let err = run(http(Rec {
                log: Arc::new(Mutex::new(Vec::new())),
                status: 200,
                body: body.to_owned(),
            })
            .save_project(&sample_save()))
            .expect_err("malformed must fail");
            assert_eq!(
                err,
                ProjectsError::Unavailable(
                    "malformed save row in projects response".to_owned()
                ),
                "{body}"
            );
        }
    }

    #[test]
    fn save_project_validates_before_any_request() {
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: r#"{"data":{"id":"project-1","version":3}}"#.to_owned(),
        };
        let log = rec.log.clone();
        let mut bad = sample_save();
        bad.title = " x ".to_owned();
        let err = run(http(rec).save_project(&bad)).expect_err("short title must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("Enter a title of 2 to 200 characters.".to_owned())
        );
        assert!(log.lock().expect("log lock").is_empty());
    }

    fn sample_transition() -> TransitionMilestone {
        TransitionMilestone {
            project_id: "project-1".to_owned(),
            milestone_id: "milestone-1".to_owned(),
            action: "start".to_owned(),
            expected_version: 2,
            reason: "  Kick off foundation  ".to_owned(),
            key: "mile-trans-0123456789abcdef0123456789abcdef-v2".to_owned(),
        }
    }

    #[test]
    fn transition_posts_and_reads_receipt() {
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: r#"{"data":{"id":"milestone-1","version":3,"state":"in_progress"},"context":{}}"#
                .to_owned(),
        };
        let log = rec.log.clone();
        let receipt = run(http(rec).transition_milestone(&sample_transition()))
            .expect("transition receipt");
        assert_eq!(
            receipt,
            TransitionReceipt {
                id: "milestone-1".to_owned(),
                version: 3,
                state: "in_progress".to_owned(),
            }
        );
        let seen = log.lock().expect("log lock").clone();
        assert_eq!(seen.len(), 1);
        let line = &seen[0];
        assert!(
            line.starts_with(
                "POST http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/milestones/milestone-1/transition | "
            ),
            "{line}"
        );
        for fragment in [
            r#""action":"start""#,
            r#""expectedVersion":2"#,
            r#""reason":"Kick off foundation""#,
            "idempotency-key:mile-trans-0123456789abcdef0123456789abcdef-v2",
        ] {
            assert!(line.contains(fragment), "{line}");
        }
    }

    #[test]
    fn transition_denied_conflict_and_malformed_never_succeed() {
        let denied = run(http(Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 403,
            body: r#"{"error":{"code":"PROJECT_OWNER_REQUIRED","message":"Only owner"}}"#
                .to_owned(),
        })
        .transition_milestone(&sample_transition()))
        .expect_err("denied must fail");
        assert_eq!(denied, ProjectsError::Unauthorized);
        let conflict = run(http(Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 409,
            body: r#"{"error":{"code":"PROJECT_MILESTONE_CHANGED","message":"Reload it"}}"#
                .to_owned(),
        })
        .transition_milestone(&sample_transition()))
        .expect_err("conflict must fail");
        assert_eq!(conflict, ProjectsError::Conflict("Reload it".to_owned()));
        let missing = run(http(Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 404,
            body: r#"{"error":{"code":"PROJECT_MILESTONE_NOT_FOUND","message":"Gone"}}"#
                .to_owned(),
        })
        .transition_milestone(&sample_transition()))
        .expect_err("missing must fail");
        assert_eq!(missing, ProjectsError::NotFound);
        for body in [
            r#"{"data":{"id":"milestone-2","version":3,"state":"in_progress"}}"#,
            r#"{"data":{"id":"milestone-1","version":2,"state":"in_progress"}}"#,
            r#"{"data":{"id":"milestone-1","version":3,"state":"completed"}}"#,
            r#"{"data":{"id":"milestone-1","version":3}}"#,
        ] {
            let err = run(http(Rec {
                log: Arc::new(Mutex::new(Vec::new())),
                status: 200,
                body: body.to_owned(),
            })
            .transition_milestone(&sample_transition()))
            .expect_err("malformed must fail");
            assert_eq!(
                err,
                ProjectsError::Unavailable(
                    "malformed milestone transition row in projects response".to_owned()
                ),
                "{body}"
            );
        }
    }

    #[test]
    fn transition_validates_before_any_request() {
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: r#"{"data":{"id":"milestone-1","version":3,"state":"in_progress"}}"#
                .to_owned(),
        };
        let log = rec.log.clone();
        let mut bad = sample_transition();
        bad.reason = " x ".to_owned();
        let err = run(http(rec).transition_milestone(&bad)).expect_err("short reason must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("Enter a reason of 3 to 2000 characters.".to_owned())
        );
        assert!(log.lock().expect("log lock").is_empty());
    }
}

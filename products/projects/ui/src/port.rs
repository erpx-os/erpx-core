use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::wire::{command_key, error_code, error_message, escape};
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
    pub owner_user_id: String,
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
pub struct CreateMilestone {
    pub project_id: String,
    pub title: String,
    pub description: String,
    pub due_at: String,
    pub owner_user_id: String,
    pub reason: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviseMilestone {
    pub project_id: String,
    pub milestone_id: String,
    pub title: String,
    pub description: String,
    pub due_at: String,
    pub owner_user_id: String,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviseReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkLog {
    pub id: String,
    pub project_id: String,
    pub user_id: String,
    pub work_date: String,
    pub minutes: i64,
    pub state: String,
    pub version: i64,
    pub reviewed_by: String,
    pub rejection_reason: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub is_actor: bool,
    pub can_review: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkLogPage {
    pub items: Vec<WorkLog>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CostAllocation {
    pub id: String,
    pub project_id: String,
    pub journal_line_id: String,
    pub amount: String,
    pub currency: String,
    pub state: String,
    pub version: i64,
    pub created_by: String,
    pub approved_by: String,
    pub rejection_reason: String,
    pub entry_date: String,
    pub journal_number: String,
    pub account_code: String,
    pub account_name: String,
    pub can_review: bool,
    pub is_creator: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CostAllocationPage {
    pub items: Vec<CostAllocation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveWorkLog {
    pub project_id: String,
    pub work_date: String,
    pub minutes: i64,
    pub expected_version: Option<i64>,
    pub expected_id: Option<String>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkLogReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecideWorkLog {
    pub project_id: String,
    pub log_id: String,
    pub action: String,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecideReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecideCost {
    pub project_id: String,
    pub allocation_id: String,
    pub action: String,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecideCostReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CostSource {
    pub source_line_id: String,
    pub journal_id: String,
    pub journal_number: String,
    pub entry_date: String,
    pub currency: String,
    pub account_id: String,
    pub account_code: String,
    pub account_name: String,
    pub description: String,
    pub debit_minor: String,
    pub remaining_minor: String,
    pub debit: String,
    pub remaining: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CostSourcePage {
    pub items: Vec<CostSource>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateCost {
    pub project_id: String,
    pub source_line_id: String,
    pub amount: String,
    pub expected_version: Option<i64>,
    pub expected_id: Option<String>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateCostReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectsError {
    Unauthorized,
    Forbidden(String),
    NotFound,
    Conflict(String),
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for ProjectsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProjectsError::Unauthorized => write!(f, "unauthorized"),
            ProjectsError::Forbidden(message) => write!(f, "forbidden: {message}"),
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
    fn create_milestone<'a>(
        &'a self,
        _input: &'a CreateMilestone,
    ) -> Fut<'a, CreateReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "milestone create is unavailable".to_owned(),
            ))
        })
    }
    fn revise_milestone<'a>(
        &'a self,
        _input: &'a ReviseMilestone,
    ) -> Fut<'a, ReviseReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "milestone revise is unavailable".to_owned(),
            ))
        })
    }
    fn list_work_logs<'a>(&'a self, _project_id: &'a str) -> Fut<'a, WorkLogPage> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "work log list is unavailable".to_owned(),
            ))
        })
    }
    fn list_cost_allocations<'a>(
        &'a self,
        _project_id: &'a str,
    ) -> Fut<'a, CostAllocationPage> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "cost allocation list is unavailable".to_owned(),
            ))
        })
    }
    fn save_work_log<'a>(&'a self, _input: &'a SaveWorkLog) -> Fut<'a, WorkLogReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "work log save is unavailable".to_owned(),
            ))
        })
    }
    fn decide_work_log<'a>(
        &'a self,
        _input: &'a DecideWorkLog,
    ) -> Fut<'a, DecideReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "work log decision is unavailable".to_owned(),
            ))
        })
    }
    fn decide_cost<'a>(&'a self, _input: &'a DecideCost) -> Fut<'a, DecideCostReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "cost decision is unavailable".to_owned(),
            ))
        })
    }
    fn list_cost_sources<'a>(&'a self, _project_id: &'a str) -> Fut<'a, CostSourcePage> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "cost source list is unavailable".to_owned(),
            ))
        })
    }
    fn create_cost_allocation<'a>(
        &'a self,
        _input: &'a CreateCost,
    ) -> Fut<'a, CreateCostReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "cost allocation create is unavailable".to_owned(),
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
        401 => ProjectsError::Unauthorized,
        403 => ProjectsError::Forbidden(message),
        404 if matches!(error_code(body).as_deref(), Some("PROJECT_NOT_FOUND" | "PROJECT_MILESTONE_NOT_FOUND")) => {
            ProjectsError::NotFound
        }
        404 => ProjectsError::Unavailable(message),
        409 => ProjectsError::Conflict(message),
        400 | 422 => ProjectsError::Invalid(message),
        _ => ProjectsError::Unavailable(message),
    }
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

fn opt_text(row: &Value, key: &str, kind: &str) -> Result<String, ProjectsError> {
    match row.get(key) {
        Some(Value::Null) => Ok(String::new()),
        Some(Value::String(found)) => Ok(found.clone()),
        _ => Err(malformed(kind)),
    }
}

fn valid_day(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return false;
    }
    let Some(year) = digits_at(bytes, 0, 4) else {
        return false;
    };
    let Some(month) = digits_at(bytes, 5, 2) else {
        return false;
    };
    let Some(day) = digits_at(bytes, 8, 2) else {
        return false;
    };
    (1..=9999).contains(&year)
        && (1..=12).contains(&month)
        && day >= 1
        && day <= month_days(year, month)
}

fn work_log_of(row: &Value) -> Result<WorkLog, ProjectsError> {
    let state = req_text(row, "state", "work log")?;
    if !matches!(state.as_str(), "submitted" | "approved" | "rejected") {
        return Err(malformed("work log"));
    }
    let work_date = req_text(row, "work_date", "work log")?;
    if !valid_day(&work_date) {
        return Err(malformed("work log"));
    }
    let minutes = req_num(row, "minutes", "work log")?;
    let version = req_num(row, "version", "work log")?;
    let created_at = req_num(row, "created_at", "work log")?;
    let updated_at = req_num(row, "updated_at", "work log")?;
    if !(1..=1440).contains(&minutes) || version < 1 || created_at < 0 || updated_at < 0 {
        return Err(malformed("work log"));
    }
    Ok(WorkLog {
        id: req_nonempty(row, "id", "work log")?,
        project_id: req_nonempty(row, "project_id", "work log")?,
        user_id: req_nonempty(row, "user_id", "work log")?,
        work_date,
        minutes,
        state,
        version,
        reviewed_by: opt_text(row, "reviewed_by", "work log")?,
        rejection_reason: req_text(row, "rejection_reason", "work log")?,
        created_at,
        updated_at,
        is_actor: req_bool(row, "is_actor", "work log")?,
        can_review: req_bool(row, "can_review", "work log")?,
    })
}

fn cost_allocation_of(row: &Value) -> Result<CostAllocation, ProjectsError> {
    let state = req_text(row, "state", "cost allocation")?;
    if !matches!(state.as_str(), "draft" | "approved" | "rejected") {
        return Err(malformed("cost allocation"));
    }
    let entry_date = req_text(row, "entry_date", "cost allocation")?;
    if !valid_day(&entry_date) {
        return Err(malformed("cost allocation"));
    }
    let amount_minor = req_text(row, "amount_minor", "cost allocation")?;
    if amount_minor.parse::<i64>().is_err() {
        return Err(malformed("cost allocation"));
    }
    let version = req_num(row, "version", "cost allocation")?;
    let created_at = req_num(row, "created_at", "cost allocation")?;
    let updated_at = req_num(row, "updated_at", "cost allocation")?;
    if version < 1 || created_at < 0 || updated_at < 0 {
        return Err(malformed("cost allocation"));
    }
    Ok(CostAllocation {
        id: req_nonempty(row, "id", "cost allocation")?,
        project_id: req_nonempty(row, "project_id", "cost allocation")?,
        journal_line_id: req_nonempty(row, "journal_line_id", "cost allocation")?,
        amount: req_text(row, "amount", "cost allocation")?,
        currency: req_nonempty(row, "currency", "cost allocation")?,
        state,
        version,
        created_by: req_nonempty(row, "created_by", "cost allocation")?,
        approved_by: opt_text(row, "approved_by", "cost allocation")?,
        rejection_reason: req_text(row, "rejection_reason", "cost allocation")?,
        entry_date,
        journal_number: req_text(row, "journal_number", "cost allocation")?,
        account_code: req_text(row, "account_code", "cost allocation")?,
        account_name: req_text(row, "account_name", "cost allocation")?,
        can_review: req_bool(row, "can_review", "cost allocation")?,
        is_creator: req_bool(row, "is_creator", "cost allocation")?,
    })
}

fn minor_of(row: &Value, key: &str, kind: &str) -> Result<i64, ProjectsError> {
    let found = req_text(row, key, kind)?;
    if found.is_empty() || !found.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(malformed(kind));
    }
    found.parse::<i64>().map_err(|_| malformed(kind))
}

pub fn amount_minor_of(value: &str) -> Option<i64> {
    let found = js_trim(value);
    let (whole, fraction) = match found.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (found, None),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.is_some_and(|fraction| {
            fraction.is_empty()
                || fraction.len() > 2
                || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return None;
    }
    let whole: i128 = whole.parse().ok()?;
    let fraction: i128 = match fraction {
        Some("") | None => 0,
        Some("0") => 0,
        Some("00") => 0,
        Some(value) if value.len() == 1 => value.parse::<i128>().ok()? * 10,
        Some(value) => value.parse().ok()?,
    };
    let minor = whole.checked_mul(100)?.checked_add(fraction)?;
    (0..=i64::MAX as i128).contains(&minor).then_some(minor as i64)
}

fn cost_source_of(row: &Value) -> Result<CostSource, ProjectsError> {
    let entry_date = req_text(row, "entry_date", "cost source")?;
    if !valid_day(&entry_date) {
        return Err(malformed("cost source"));
    }
    let debit_minor = minor_of(row, "debit_minor", "cost source")?;
    let remaining_minor = minor_of(row, "remaining_minor", "cost source")?;
    let debit = req_text(row, "debit", "cost source")?;
    let remaining = req_text(row, "remaining", "cost source")?;
    if remaining_minor > debit_minor
        || amount_minor_of(&debit) != Some(debit_minor)
        || amount_minor_of(&remaining) != Some(remaining_minor)
    {
        return Err(malformed("cost source"));
    }
    Ok(CostSource {
        source_line_id: req_nonempty(row, "source_line_id", "cost source")?,
        journal_id: req_nonempty(row, "journal_id", "cost source")?,
        journal_number: req_text(row, "journal_number", "cost source")?,
        entry_date,
        currency: req_nonempty(row, "currency", "cost source")?,
        account_id: req_nonempty(row, "account_id", "cost source")?,
        account_code: req_text(row, "account_code", "cost source")?,
        account_name: req_text(row, "account_name", "cost source")?,
        description: req_text(row, "description", "cost source")?,
        debit_minor: req_text(row, "debit_minor", "cost source")?,
        remaining_minor: req_text(row, "remaining_minor", "cost source")?,
        debit,
        remaining,
    })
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
    let owner_user_id = req_nonempty(row, "owner_user_id", "milestone")?;
    Ok(Milestone {
        id: req_nonempty(row, "id", "milestone")?,
        project_id: req_nonempty(row, "project_id", "milestone")?,
        title: req_nonempty(row, "title", "milestone")?,
        description: req_text(row, "description", "milestone")?,
        state,
        version,
        due_at,
        owner: owner_name_of(row)?,
        owner_user_id,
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
    let version = input.expected_version.to_string();
    let mut parts = vec![
        input.id.as_deref().unwrap_or("new"),
        version.as_str(),
        js_trim(&input.title),
    ];
    parts.extend(input.member_user_ids.iter().map(String::as_str));
    parts.push(js_trim(&input.description));
    command_key("projects-save", &parts)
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


fn digits_at(bytes: &[u8], start: usize, count: usize) -> Option<i64> {
    let end = start.checked_add(count)?;
    let slice = bytes.get(start..end)?;
    let mut value = 0_i64;
    for byte in slice {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value
            .checked_mul(10)?
            .checked_add(i64::from(*byte - b'0'))?;
    }
    Some(value)
}

fn month_days(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 0,
    }
}

fn civil_days(year: i64, month: i64, day: i64) -> Option<i64> {
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = shifted.div_euclid(400);
    let yoe = shifted.rem_euclid(400);
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era.checked_mul(146_097)?
        .checked_add(doe)?
        .checked_sub(719_468)
}

fn due_millis(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    if bytes.len() < 20
        || bytes.get(4) != Some(&b'-')
        || bytes.get(7) != Some(&b'-')
        || !matches!(bytes.get(10), Some(&b'T') | Some(&b't'))
        || bytes.get(13) != Some(&b':')
        || bytes.get(16) != Some(&b':')
    {
        return None;
    }
    let year = digits_at(bytes, 0, 4)?;
    let month = digits_at(bytes, 5, 2)?;
    let day = digits_at(bytes, 8, 2)?;
    let hour = digits_at(bytes, 11, 2)?;
    let minute = digits_at(bytes, 14, 2)?;
    let second = digits_at(bytes, 17, 2)?;
    if !(1..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || day > month_days(year, month)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    let mut index = 19;
    let mut millis = 0_i64;
    if bytes.get(index) == Some(&b'.') {
        index += 1;
        let start = index;
        while bytes.get(index).is_some_and(|byte| byte.is_ascii_digit()) {
            index += 1;
        }
        let count = index - start;
        if count == 0 || count > 9 {
            return None;
        }
        let fraction = digits_at(bytes, start, count)?;
        millis = fraction * 10_i64.pow((9 - count) as u32) / 1_000_000;
    }
    let offset_minutes = match bytes.get(index) {
        Some(b'Z' | b'z') => {
            index += 1;
            0_i64
        }
        Some(&sign) if sign == b'+' || sign == b'-' => {
            let hours = digits_at(bytes, index + 1, 2)?;
            if bytes.get(index + 3) != Some(&b':') {
                return None;
            }
            let minutes = digits_at(bytes, index + 4, 2)?;
            if hours > 23 || minutes > 59 {
                return None;
            }
            index += 6;
            let value = hours * 60 + minutes;
            if sign == b'+' { value } else { -value }
        }
        _ => return None,
    };
    if index != bytes.len() {
        return None;
    }
    let days = civil_days(year, month, day)?;
    let local = days
        .checked_mul(86_400_000)?
        .checked_add(hour * 3_600_000)?
        .checked_add(minute * 60_000)?
        .checked_add(second * 1_000)?
        .checked_add(millis)?;
    let utc = local.checked_sub(offset_minutes.checked_mul(60_000)?)?;
    (0..=253_402_300_799_999).contains(&utc).then_some(utc)
}

pub fn validate_create(input: &CreateMilestone) -> Result<(), ProjectsError> {
    if input.project_id.is_empty()
        || input.project_id.chars().any(char::is_control)
        || input.project_id.contains('/')
    {
        return Err(ProjectsError::Invalid(
            "Reload the project and try again.".to_owned(),
        ));
    }
    let title_len = js_trim(&input.title).chars().count();
    if !(2..=200).contains(&title_len) {
        return Err(ProjectsError::Invalid(
            "Enter a title of 2 to 200 characters.".to_owned(),
        ));
    }
    if js_trim(&input.description).chars().count() > 10_000 {
        return Err(ProjectsError::Invalid(
            "Review the milestone details.".to_owned(),
        ));
    }
    if due_millis(&input.due_at).is_none() {
        return Err(ProjectsError::Invalid(
            "Enter a valid due date.".to_owned(),
        ));
    }
    if input.owner_user_id.is_empty()
        || input.owner_user_id.encode_utf16().count() > 200
        || input.owner_user_id.chars().any(char::is_control)
    {
        return Err(ProjectsError::Invalid(
            "Choose a milestone owner from the project members.".to_owned(),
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
            "Reload the milestones and try again.".to_owned(),
        ));
    }
    Ok(())
}

fn create_body(input: &CreateMilestone) -> String {
    serde_json::json!({
        "title": js_trim(&input.title),
        "description": js_trim(&input.description),
        "dueAt": input.due_at,
        "ownerUserId": input.owner_user_id,
        "reason": js_trim(&input.reason),
    })
    .to_string()
}

fn create_receipt_of(
    data: &Value,
    input: &CreateMilestone,
) -> Result<CreateReceipt, ProjectsError> {
    let id = req_nonempty(data, "id", "milestone create")?;
    let version = req_num(data, "version", "milestone create")?;
    if id != format!("milestone-{}", input.key) || version != 1 {
        return Err(malformed("milestone create"));
    }
    Ok(CreateReceipt { id, version })
}

pub fn validate_revise(input: &ReviseMilestone) -> Result<(), ProjectsError> {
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
    let title_len = js_trim(&input.title).chars().count();
    if !(2..=200).contains(&title_len) {
        return Err(ProjectsError::Invalid(
            "Enter a title of 2 to 200 characters.".to_owned(),
        ));
    }
    if js_trim(&input.description).chars().count() > 10_000 {
        return Err(ProjectsError::Invalid(
            "Review the milestone details.".to_owned(),
        ));
    }
    if due_millis(&input.due_at).is_none() {
        return Err(ProjectsError::Invalid(
            "Enter a valid due date.".to_owned(),
        ));
    }
    if input.owner_user_id.is_empty()
        || input.owner_user_id.encode_utf16().count() > 200
        || input.owner_user_id.chars().any(char::is_control)
    {
        return Err(ProjectsError::Invalid(
            "Choose a milestone owner from the project members.".to_owned(),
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

fn revise_body(input: &ReviseMilestone) -> String {
    serde_json::json!({
        "title": js_trim(&input.title),
        "description": js_trim(&input.description),
        "dueAt": input.due_at,
        "ownerUserId": input.owner_user_id,
        "expectedVersion": input.expected_version,
        "reason": js_trim(&input.reason),
    })
    .to_string()
}

fn revise_receipt_of(
    data: &Value,
    input: &ReviseMilestone,
) -> Result<ReviseReceipt, ProjectsError> {
    let id = req_nonempty(data, "id", "milestone revise")?;
    let version = req_num(data, "version", "milestone revise")?;
    let want_version = input.expected_version.checked_add(1).unwrap_or(-1);
    if id != input.milestone_id
        || version != want_version
        || matches!(data.get("state"), Some(Value::String(_)))
    {
        return Err(malformed("milestone revise"));
    }
    Ok(ReviseReceipt { id, version })
}

fn bare_id(value: &str) -> bool {
    !value.is_empty()
        && !value.chars().any(char::is_control)
        && !value.contains('/')
}

fn key_ok(key: &str) -> bool {
    (8..=180).contains(&key.chars().count())
        && !key.chars().any(|c| char::is_control(c) || char::is_whitespace(c))
}

pub fn validate_save_work_log(input: &SaveWorkLog) -> Result<(), ProjectsError> {
    if !bare_id(&input.project_id) {
        return Err(ProjectsError::Invalid(
            "Reload the project and try again.".to_owned(),
        ));
    }
    if !valid_day(&input.work_date) {
        return Err(ProjectsError::Invalid(
            "Enter a valid work date.".to_owned(),
        ));
    }
    if !(1..=1440).contains(&input.minutes) {
        return Err(ProjectsError::Invalid(
            "Enter minutes between 1 and 1440.".to_owned(),
        ));
    }
    match (&input.expected_id, input.expected_version) {
        (Some(id), Some(version)) if bare_id(id) && version >= 1 => {}
        (None, None) => {}
        _ => {
            return Err(ProjectsError::Invalid(
                "Reload the time entry and try again.".to_owned(),
            ));
        }
    }
    if !key_ok(&input.key) {
        return Err(ProjectsError::Invalid(
            "Reload the time entries and try again.".to_owned(),
        ));
    }
    Ok(())
}

fn save_work_log_body(input: &SaveWorkLog) -> String {
    let mut body = serde_json::json!({
        "workDate": input.work_date,
        "minutes": input.minutes,
    });
    if let Some(version) = input.expected_version {
        body["expectedVersion"] = serde_json::json!(version);
    }
    body.to_string()
}

fn work_log_receipt_of(
    data: &Value,
    input: &SaveWorkLog,
) -> Result<WorkLogReceipt, ProjectsError> {
    let id = req_nonempty(data, "id", "work log save")?;
    let version = req_num(data, "version", "work log save")?;
    let state = req_text(data, "state", "work log save")?;
    let shape_ok = match (&input.expected_id, input.expected_version) {
        (Some(want_id), Some(want_version)) => {
            id == *want_id && version == want_version.checked_add(1).unwrap_or(-1)
        }
        _ => id == format!("project-time-{}", input.key) && version == 1,
    };
    if !shape_ok || state != "submitted" {
        return Err(malformed("work log save"));
    }
    Ok(WorkLogReceipt { id, version, state })
}

pub fn decide_next_state(action: &str) -> Option<&'static str> {
    match action {
        "approve" => Some("approved"),
        "reject" => Some("rejected"),
        _ => None,
    }
}

pub fn validate_decide_work_log(input: &DecideWorkLog) -> Result<(), ProjectsError> {
    if !bare_id(&input.project_id) || !bare_id(&input.log_id) {
        return Err(ProjectsError::Invalid(
            "Reload the time entry and try again.".to_owned(),
        ));
    }
    if decide_next_state(&input.action).is_none() {
        return Err(ProjectsError::Invalid(
            "Choose approve or reject.".to_owned(),
        ));
    }
    if input.expected_version < 1 {
        return Err(ProjectsError::Invalid(
            "Reload the time entry and try again.".to_owned(),
        ));
    }
    let reason_len = js_trim(&input.reason).chars().count();
    if !(3..=2000).contains(&reason_len) {
        return Err(ProjectsError::Invalid(
            "Enter a reason of 3 to 2000 characters.".to_owned(),
        ));
    }
    if !key_ok(&input.key) {
        return Err(ProjectsError::Invalid(
            "Reload the time entries and try again.".to_owned(),
        ));
    }
    Ok(())
}

fn decide_work_log_body(input: &DecideWorkLog) -> String {
    serde_json::json!({
        "action": input.action,
        "expectedVersion": input.expected_version,
        "reason": js_trim(&input.reason),
    })
    .to_string()
}

fn decide_receipt_of(
    data: &Value,
    input: &DecideWorkLog,
) -> Result<DecideReceipt, ProjectsError> {
    let id = req_nonempty(data, "id", "work log decision")?;
    let version = req_num(data, "version", "work log decision")?;
    let state = req_text(data, "state", "work log decision")?;
    let want_version = input.expected_version.checked_add(1).unwrap_or(-1);
    let want_state = decide_next_state(&input.action).unwrap_or_default();
    if id != input.log_id || version != want_version || state != want_state {
        return Err(malformed("work log decision"));
    }
    Ok(DecideReceipt { id, version, state })
}

pub fn validate_decide_cost(input: &DecideCost) -> Result<(), ProjectsError> {
    if !bare_id(&input.project_id) || !bare_id(&input.allocation_id) {
        return Err(ProjectsError::Invalid(
            "Reload the cost allocation and try again.".to_owned(),
        ));
    }
    if decide_next_state(&input.action).is_none() {
        return Err(ProjectsError::Invalid(
            "Choose approve or reject.".to_owned(),
        ));
    }
    if input.expected_version < 1 {
        return Err(ProjectsError::Invalid(
            "Reload the cost allocation and try again.".to_owned(),
        ));
    }
    let reason_len = js_trim(&input.reason).chars().count();
    if !(3..=2000).contains(&reason_len) {
        return Err(ProjectsError::Invalid(
            "Enter a reason of 3 to 2000 characters.".to_owned(),
        ));
    }
    if !key_ok(&input.key) {
        return Err(ProjectsError::Invalid(
            "Reload the cost allocations and try again.".to_owned(),
        ));
    }
    Ok(())
}

fn decide_cost_body(input: &DecideCost) -> String {
    serde_json::json!({
        "action": input.action,
        "expectedVersion": input.expected_version,
        "reason": js_trim(&input.reason),
    })
    .to_string()
}

fn decide_cost_receipt_of(
    data: &Value,
    input: &DecideCost,
) -> Result<DecideCostReceipt, ProjectsError> {
    let id = req_nonempty(data, "id", "cost decision")?;
    let version = req_num(data, "version", "cost decision")?;
    let state = req_text(data, "state", "cost decision")?;
    let want_version = input.expected_version.checked_add(1).unwrap_or(-1);
    let want_state = decide_next_state(&input.action).unwrap_or_default();
    if id != input.allocation_id || version != want_version || state != want_state {
        return Err(malformed("cost decision"));
    }
    Ok(DecideCostReceipt { id, version, state })
}

pub fn validate_create_cost(input: &CreateCost) -> Result<(), ProjectsError> {
    if !bare_id(&input.project_id) || !bare_id(&input.source_line_id) {
        return Err(ProjectsError::Invalid(
            "Reload the posted expense lines and try again.".to_owned(),
        ));
    }
    match amount_minor_of(&input.amount) {
        Some(minor) if minor > 0 => {}
        _ => {
            return Err(ProjectsError::Invalid(
                "Enter an amount greater than zero with up to two decimals.".to_owned(),
            ));
        }
    }
    match (&input.expected_id, input.expected_version) {
        (Some(id), Some(version)) if bare_id(id) && version >= 1 => {}
        (None, None) => {}
        _ => {
            return Err(ProjectsError::Invalid(
                "Reload the cost allocation and try again.".to_owned(),
            ));
        }
    }
    if !key_ok(&input.key) {
        return Err(ProjectsError::Invalid(
            "Reload the cost allocations and try again.".to_owned(),
        ));
    }
    Ok(())
}

fn create_cost_body(input: &CreateCost) -> String {
    let mut body = serde_json::json!({
        "projectId": input.project_id,
        "sourceLineId": input.source_line_id,
        "amount": js_trim(&input.amount),
    });
    if let Some(version) = input.expected_version {
        body["expectedVersion"] = serde_json::json!(version);
    }
    body.to_string()
}

fn create_cost_receipt_of(
    data: &Value,
    input: &CreateCost,
) -> Result<CreateCostReceipt, ProjectsError> {
    let id = req_nonempty(data, "id", "cost allocation create")?;
    let version = req_num(data, "version", "cost allocation create")?;
    let state = req_text(data, "state", "cost allocation create")?;
    let shape_ok = match (&input.expected_id, input.expected_version) {
        (Some(want_id), Some(want_version)) => {
            id == *want_id && version == want_version.checked_add(1).unwrap_or(-1)
        }
        _ => id == format!("project-cost-{}", input.key) && version == 1,
    };
    if !shape_ok || state != "draft" {
        return Err(malformed("cost allocation create"));
    }
    Ok(CreateCostReceipt { id, version, state })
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
            let key = save_command_key(input);
            let reply = self.post(&suffix, &save_body(input), &key)?;
            let data = data_of(&reply.body)?;
            let receipt = receipt_of(&data)?;
            match &input.id {
                Some(id) => {
                    if receipt.id != *id {
                        return Err(malformed("save"));
                    }
                }
                None => {
                    if receipt.version != 1 || receipt.id != format!("project-{key}") {
                        return Err(malformed("save"));
                    }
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

    fn create_milestone<'a>(
        &'a self,
        input: &'a CreateMilestone,
    ) -> Fut<'a, CreateReceipt> {
        Box::pin(async move {
            validate_create(input)?;
            let suffix = format!("/{}/milestones", escape(&input.project_id));
            let reply = self.post(&suffix, &create_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            create_receipt_of(&data, input)
        })
    }

    fn revise_milestone<'a>(
        &'a self,
        input: &'a ReviseMilestone,
    ) -> Fut<'a, ReviseReceipt> {
        Box::pin(async move {
            validate_revise(input)?;
            let suffix = format!(
                "/{}/milestones/{}",
                escape(&input.project_id),
                escape(&input.milestone_id)
            );
            let reply = self.post(&suffix, &revise_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            revise_receipt_of(&data, input)
        })
    }

    fn list_work_logs<'a>(&'a self, project_id: &'a str) -> Fut<'a, WorkLogPage> {
        Box::pin(async move {
            if project_id.is_empty() {
                return Err(ProjectsError::Invalid("project id is required".into()));
            }
            let suffix = format!("/{}/work-logs", escape(project_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "work log")?
                .iter()
                .map(work_log_of)
                .collect::<Result<Vec<WorkLog>, ProjectsError>>()?;
            let mut seen = std::collections::BTreeSet::new();
            if items.iter().any(|found| {
                found.project_id != project_id || !seen.insert(found.id.clone())
            }) {
                return Err(malformed("work log"));
            }
            Ok(WorkLogPage { items })
        })
    }

    fn list_cost_allocations<'a>(
        &'a self,
        project_id: &'a str,
    ) -> Fut<'a, CostAllocationPage> {
        Box::pin(async move {
            if project_id.is_empty() {
                return Err(ProjectsError::Invalid("project id is required".into()));
            }
            let suffix = format!("/{}/cost-allocations", escape(project_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "cost allocation")?
                .iter()
                .map(cost_allocation_of)
                .collect::<Result<Vec<CostAllocation>, ProjectsError>>()?;
            let mut seen = std::collections::BTreeSet::new();
            if items.iter().any(|found| {
                found.project_id != project_id || !seen.insert(found.id.clone())
            }) {
                return Err(malformed("cost allocation"));
            }
            Ok(CostAllocationPage { items })
        })
    }

    fn save_work_log<'a>(&'a self, input: &'a SaveWorkLog) -> Fut<'a, WorkLogReceipt> {
        Box::pin(async move {
            validate_save_work_log(input)?;
            let suffix = format!("/{}/work-logs", escape(&input.project_id));
            let reply = self.post(&suffix, &save_work_log_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            work_log_receipt_of(&data, input)
        })
    }

    fn decide_work_log<'a>(
        &'a self,
        input: &'a DecideWorkLog,
    ) -> Fut<'a, DecideReceipt> {
        Box::pin(async move {
            validate_decide_work_log(input)?;
            let suffix = format!(
                "/{}/work-logs/{}/decision",
                escape(&input.project_id),
                escape(&input.log_id)
            );
            let reply = self.post(&suffix, &decide_work_log_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            decide_receipt_of(&data, input)
        })
    }

    fn decide_cost<'a>(&'a self, input: &'a DecideCost) -> Fut<'a, DecideCostReceipt> {
        Box::pin(async move {
            validate_decide_cost(input)?;
            let suffix = format!(
                "/{}/cost-allocations/{}/decision",
                escape(&input.project_id),
                escape(&input.allocation_id)
            );
            let reply = self.post(&suffix, &decide_cost_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            decide_cost_receipt_of(&data, input)
        })
    }

    fn list_cost_sources<'a>(
        &'a self,
        project_id: &'a str,
    ) -> Fut<'a, CostSourcePage> {
        Box::pin(async move {
            if project_id.is_empty() {
                return Err(ProjectsError::Invalid("project id is required".into()));
            }
            let suffix = format!("/{}/cost-sources", escape(project_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "cost source")?
                .iter()
                .map(cost_source_of)
                .collect::<Result<Vec<CostSource>, ProjectsError>>()?;
            let mut seen = std::collections::BTreeSet::new();
            if items
                .iter()
                .any(|found| !seen.insert(found.source_line_id.clone()))
            {
                return Err(malformed("cost source"));
            }
            Ok(CostSourcePage { items })
        })
    }

    fn create_cost_allocation<'a>(
        &'a self,
        input: &'a CreateCost,
    ) -> Fut<'a, CreateCostReceipt> {
        Box::pin(async move {
            validate_create_cost(input)?;
            let suffix = format!("/{}/cost-allocations", escape(&input.project_id));
            let reply = self.post(&suffix, &create_cost_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            create_cost_receipt_of(&data, input)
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

        fn patch(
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
                .push(format!("PATCH {url} | {body} | {head}"));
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
        assert_eq!(err, ProjectsError::Forbidden("No access".to_owned()));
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
        assert_eq!(denied, ProjectsError::Forbidden("Only owner".to_owned()));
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

    fn sample_create_save() -> SaveProject {
        SaveProject {
            id: None,
            title: "  New site  ".to_owned(),
            description: "  Pour slab  ".to_owned(),
            member_user_ids: vec!["user-1".to_owned()],
            expected_version: 1,
        }
    }

    #[test]
    fn save_create_posts_to_collection_and_reads_strict_receipt() {
        let expected_id = format!("project-{}", save_command_key(&sample_create_save()));
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: format!(
                r#"{{"data":{{"id":"{expected_id}","version":1}},"context":{{"userId":"user-1"}}}}"#
            ),
        };
        let log = rec.log.clone();
        let receipt = run(http(rec).save_project(&sample_create_save())).expect("create receipt");
        assert_eq!(
            receipt,
            SaveReceipt {
                id: expected_id,
                version: 1
            }
        );
        let seen = log.lock().expect("log lock").clone();
        assert_eq!(seen.len(), 1);
        let line = &seen[0];
        assert!(
            line.starts_with(
                "POST http://127.0.0.1:4100/api/v1/holdings/acme/projects | "
            ),
            "{line}"
        );
        for fragment in [
            r#""title":"New site""#,
            r#""memberUserIds":["user-1"]"#,
            r#""expectedVersion":1"#,
        ] {
            assert!(line.contains(fragment), "{line}");
        }
    }

    #[test]
    fn save_create_denied_conflict_and_malformed_never_succeed() {
        let denied = run(http(Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 403,
            body: r#"{"error":{"code":"PACKAGE_REQUIRED","message":"Purchased capability required"}}"#
                .to_owned(),
        })
        .save_project(&sample_create_save()))
        .expect_err("denied must fail");
        assert_eq!(
            denied,
            ProjectsError::Forbidden("Purchased capability required".to_owned())
        );
        let conflict = run(http(Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 409,
            body: r#"{"error":{"code":"STAFF_LINK_REQUIRED","message":"Active staff required"}}"#
                .to_owned(),
        })
        .save_project(&sample_create_save()))
        .expect_err("conflict must fail");
        assert_eq!(
            conflict,
            ProjectsError::Conflict("Active staff required".to_owned())
        );
        let key = save_command_key(&sample_create_save());
        for body in [
            r#"{"data":{"id":"project-other","version":1}}"#.to_owned(),
            format!(r#"{{"data":{{"id":"project-{key}","version":2}}}}"#),
            format!(r#"{{"data":{{"id":"project-{key}","version":0}}}}"#),
        ] {
            let err = run(http(Rec {
                log: Arc::new(Mutex::new(Vec::new())),
                status: 200,
                body,
            })
            .save_project(&sample_create_save()))
            .expect_err("malformed create must fail");
            assert_eq!(
                err,
                ProjectsError::Unavailable(
                    "malformed save row in projects response".to_owned()
                )
            );
        }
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
        assert_eq!(denied, ProjectsError::Forbidden("Only owner".to_owned()));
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

    fn sample_create() -> CreateMilestone {
        CreateMilestone {
            project_id: "project-1".to_owned(),
            title: "  Pour slab  ".to_owned(),
            description: "  Ground floor  ".to_owned(),
            due_at: "2026-03-01T00:00:00Z".to_owned(),
            owner_user_id: "user-2".to_owned(),
            reason: "  Scope confirmed  ".to_owned(),
            key: "mile-new-0123456789abcdef0123456789abcdef".to_owned(),
        }
    }

    #[test]
    fn create_posts_and_reads_receipt() {
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: r#"{"data":{"id":"milestone-mile-new-0123456789abcdef0123456789abcdef","version":1},"context":{}}"#
                .to_owned(),
        };
        let log = rec.log.clone();
        let receipt = run(http(rec).create_milestone(&sample_create())).expect("create receipt");
        assert_eq!(
            receipt,
            CreateReceipt {
                id: "milestone-mile-new-0123456789abcdef0123456789abcdef".to_owned(),
                version: 1,
            }
        );
        let seen = log.lock().expect("log lock").clone();
        assert_eq!(seen.len(), 1);
        let line = &seen[0];
        assert!(
            line.starts_with(
                "POST http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/milestones | "
            ),
            "{line}"
        );
        for fragment in [
            r#""title":"Pour slab""#,
            r#""description":"Ground floor""#,
            r#""dueAt":"2026-03-01T00:00:00Z""#,
            r#""ownerUserId":"user-2""#,
            r#""reason":"Scope confirmed""#,
            "idempotency-key:mile-new-0123456789abcdef0123456789abcdef",
        ] {
            assert!(line.contains(fragment), "{line}");
        }
    }

    #[test]
    fn create_denied_conflict_and_malformed_never_succeed() {
        let denied = run(http(Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 403,
            body: r#"{"error":{"code":"PROJECT_OWNER_REQUIRED","message":"Only owner"}}"#.to_owned(),
        })
        .create_milestone(&sample_create()))
        .expect_err("denied must fail");
        assert_eq!(denied, ProjectsError::Forbidden("Only owner".to_owned()));
        let conflict = run(http(Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 409,
            body: r#"{"error":{"code":"PROJECT_SOURCE_CHANGED","message":"Reload it"}}"#.to_owned(),
        })
        .create_milestone(&sample_create()))
        .expect_err("conflict must fail");
        assert_eq!(conflict, ProjectsError::Conflict("Reload it".to_owned()));
        let missing = run(http(Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 404,
            body: r#"{"error":{"code":"PROJECT_NOT_FOUND","message":"Gone"}}"#.to_owned(),
        })
        .create_milestone(&sample_create()))
        .expect_err("missing must fail");
        assert_eq!(missing, ProjectsError::NotFound);
        for body in [
            r#"{"data":{"id":"milestone-other","version":1}}"#,
            r#"{"data":{"id":"milestone-mile-new-0123456789abcdef0123456789abcdef","version":2}}"#,
            r#"{"data":{"id":"milestone-mile-new-0123456789abcdef0123456789abcdef","version":0}}"#,
            r#"{"data":{"version":1}}"#,
        ] {
            let err = run(http(Rec {
                log: Arc::new(Mutex::new(Vec::new())),
                status: 200,
                body: body.to_owned(),
            })
            .create_milestone(&sample_create()))
            .expect_err("malformed must fail");
            assert_eq!(
                err,
                ProjectsError::Unavailable(
                    "malformed milestone create row in projects response".to_owned()
                ),
                "{body}"
            );
        }
    }

    #[test]
    fn create_validates_before_any_request() {
        assert_eq!(due_millis("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(due_millis("1970-01-01T01:00:00+01:00"), Some(0));
        assert_eq!(due_millis("1970-01-01T00:00:00.500Z"), Some(500));
        assert_eq!(due_millis("2026-02-30T00:00:00Z"), None);
        assert_eq!(due_millis("2026-03-01T00:00:00"), None);
        assert_eq!(due_millis("2026-03-01 00:00:00Z"), None);
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: r#"{"data":{"id":"milestone-mile-new-0123456789abcdef0123456789abcdef","version":1}}"#
                .to_owned(),
        };
        let log = rec.log.clone();
        let mut bad = sample_create();
        bad.due_at = "2026-02-30T00:00:00Z".to_owned();
        let err = run(http(rec).create_milestone(&bad)).expect_err("bad due must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("Enter a valid due date.".to_owned())
        );
        assert!(log.lock().expect("log lock").is_empty());
    }

    fn sample_revise() -> ReviseMilestone {
        ReviseMilestone {
            project_id: "project-1".to_owned(),
            milestone_id: "milestone-1".to_owned(),
            title: "  Pour slab  ".to_owned(),
            description: "  Ground floor  ".to_owned(),
            due_at: "2026-03-01T00:00:00Z".to_owned(),
            owner_user_id: "user-2".to_owned(),
            expected_version: 2,
            reason: "  Scope confirmed  ".to_owned(),
            key: "mile-revise-0123456789abcdef0123456789abcdef-v2".to_owned(),
        }
    }

    #[test]
    fn revise_posts_and_reads_receipt() {
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: r#"{"data":{"id":"milestone-1","version":3},"context":{}}"#.to_owned(),
        };
        let log = rec.log.clone();
        let receipt = run(http(rec).revise_milestone(&sample_revise())).expect("revise receipt");
        assert_eq!(
            receipt,
            ReviseReceipt {
                id: "milestone-1".to_owned(),
                version: 3
            }
        );
        let seen = log.lock().expect("log lock").clone();
        assert_eq!(seen.len(), 1);
        let line = &seen[0];
        assert!(
            line.starts_with(
                "POST http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/milestones/milestone-1 | "
            ),
            "{line}"
        );
        for fragment in [
            r#""title":"Pour slab""#,
            r#""description":"Ground floor""#,
            r#""dueAt":"2026-03-01T00:00:00Z""#,
            r#""ownerUserId":"user-2""#,
            r#""expectedVersion":2"#,
            r#""reason":"Scope confirmed""#,
            "idempotency-key:mile-revise-0123456789abcdef0123456789abcdef-v2",
        ] {
            assert!(line.contains(fragment), "{line}");
        }
    }

    #[test]
    fn revise_denied_conflict_and_malformed_never_succeed() {
        let denied = run(http(Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 403,
            body: r#"{"error":{"code":"PROJECT_OWNER_REQUIRED","message":"Only owner"}}"#.to_owned(),
        })
        .revise_milestone(&sample_revise()))
        .expect_err("denied must fail");
        assert_eq!(denied, ProjectsError::Forbidden("Only owner".to_owned()));
        let conflict = run(http(Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 409,
            body: r#"{"error":{"code":"PROJECT_MILESTONE_CHANGED","message":"Reload it"}}"#.to_owned(),
        })
        .revise_milestone(&sample_revise()))
        .expect_err("conflict must fail");
        assert_eq!(
            conflict,
            ProjectsError::Conflict("Reload it".to_owned())
        );
        let missing = run(http(Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 404,
            body: r#"{"error":{"code":"PROJECT_MILESTONE_NOT_FOUND","message":"Gone"}}"#
                .to_owned(),
        })
        .revise_milestone(&sample_revise()))
        .expect_err("missing must fail");
        assert_eq!(missing, ProjectsError::NotFound);
        for body in [
            r#"{"data":{"id":"milestone-2","version":3}}"#,
            r#"{"data":{"id":"milestone-1","version":2}}"#,
            r#"{"data":{"id":"milestone-1","version":4}}"#,
            r#"{"data":{"id":"milestone-1","version":0}}"#,
            r#"{"data":{"id":"milestone-1","version":3,"state":"in_progress"}}"#,
            r#"{"data":{"version":3}}"#,
        ] {
            let err = run(http(Rec {
                log: Arc::new(Mutex::new(Vec::new())),
                status: 200,
                body: body.to_owned(),
            })
            .revise_milestone(&sample_revise()))
            .expect_err("malformed must fail");
            assert_eq!(
                err,
                ProjectsError::Unavailable(
                    "malformed milestone revise row in projects response".to_owned()
                ),
                "{body}"
            );
        }
    }

    #[test]
    fn revise_validates_before_any_request() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut bad = sample_revise();
        bad.expected_version = 0;
        let err = run(http(Rec {
            log: log.clone(),
            status: 200,
            body: r#"{"data":{"id":"milestone-1","version":3}}"#.to_owned(),
        })
        .revise_milestone(&bad))
        .expect_err("bad version must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("Reload the milestone and try again.".to_owned())
        );
        assert!(log.lock().expect("log lock").is_empty());
        let mut bad = sample_revise();
        bad.key = "short".to_owned();
        let err = run(http(Rec {
            log: log.clone(),
            status: 200,
            body: r#"{"data":{"id":"milestone-1","version":3}}"#.to_owned(),
        })
        .revise_milestone(&bad))
        .expect_err("bad key must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("Reload the milestone and try again.".to_owned())
        );
        assert!(log.lock().expect("log lock").is_empty());
    }

    const LOG_ROW: &str = r#"{"id":"log-1","project_id":"project-1","user_id":"user-2","work_date":"2026-01-14","minutes":480,"state":"submitted","version":1,"reviewed_by":null,"rejection_reason":"","created_at":1768435200000,"updated_at":1768435200000,"is_actor":false,"can_review":true}"#;
    const COST_ROW: &str = r#"{"id":"alloc-1","project_id":"project-1","journal_line_id":"line-1","amount_minor":"15000","amount":"150.00","state":"draft","version":1,"created_by":"user-2","approved_by":null,"rejection_reason":"","created_at":1768435200000,"updated_at":1768435200000,"journal_id":"journal-1","journal_number":"JV-7","entry_date":"2026-01-10","currency":"THB","journal_status":"posted","account_code":"5100","account_name":"Site costs","can_review":true,"is_creator":false}"#;

    #[test]
    fn list_work_logs_reads_rows_in_wire_order() {
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: format!(r#"{{"data":[{LOG_ROW}]}}"#),
        };
        let log = rec.log.clone();
        let page = run(http(rec).list_work_logs("project-1")).expect("log page");
        assert_eq!(page.items.len(), 1);
        let found = &page.items[0];
        assert_eq!(found.user_id, "user-2");
        assert_eq!(found.work_date, "2026-01-14");
        assert_eq!(found.minutes, 480);
        assert_eq!(found.state, "submitted");
        assert_eq!(found.reviewed_by, "");
        assert!(found.can_review);
        assert!(!found.is_actor);
        assert_eq!(
            log.lock().expect("log lock").as_slice(),
            ["http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/work-logs"]
        );
    }

    #[test]
    fn list_work_logs_rejects_malformed_rows() {
        let bad = ProjectsError::Unavailable(
            "malformed work log row in projects response".to_owned(),
        );
        for body in [
            format!(r#"{{"data":[{}]}}"#, LOG_ROW.replace(r#""state":"submitted""#, r#""state":"open""#)),
            format!(r#"{{"data":[{}]}}"#, LOG_ROW.replace(r#""minutes":480"#, r#""minutes":0"#)),
            format!(r#"{{"data":[{}]}}"#, LOG_ROW.replace(r#""work_date":"2026-01-14""#, r#""work_date":"2026-02-30""#)),
            format!(r#"{{"data":[{}]}}"#, LOG_ROW.replace(r#""can_review":true"#, r#""can_review":"yes""#)),
            format!(r#"{{"data":[{}]}}"#, LOG_ROW.replace(r#""project_id":"project-1""#, r#""project_id":"project-2""#)),
            format!(r#"{{"data":[{LOG_ROW},{LOG_ROW}]}}"#),
        ] {
            let err = run(http(Rec {
                log: Arc::new(Mutex::new(Vec::new())),
                status: 200,
                body: body.clone(),
            })
            .list_work_logs("project-1"))
            .expect_err("must fail");
            assert_eq!(err, bad, "{body}");
        }
        let denied = run(http(Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 403,
            body: r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No read"}}"#.to_owned(),
        })
        .list_work_logs("project-1"))
        .expect_err("denied must fail");
        assert_eq!(denied, ProjectsError::Forbidden("No read".to_owned()));
    }

    #[test]
    fn list_cost_allocations_reads_rows_and_denies_without_finance() {
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: format!(r#"{{"data":[{COST_ROW}]}}"#),
        };
        let log = rec.log.clone();
        let page = run(http(rec).list_cost_allocations("project-1")).expect("cost page");
        assert_eq!(page.items.len(), 1);
        let found = &page.items[0];
        assert_eq!(found.amount, "150.00");
        assert_eq!(found.state, "draft");
        assert_eq!(found.currency, "THB");
        assert_eq!(found.account_code, "5100");
        assert_eq!(found.approved_by, "");
        assert!(found.can_review);
        assert!(!found.is_creator);
        assert_eq!(
            log.lock().expect("log lock").as_slice(),
            ["http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/cost-allocations"]
        );
        let denied = run(http(Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 403,
            body: r#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"The finance permission is required for project cost actuals."}}"#.to_owned(),
        })
        .list_cost_allocations("project-1"))
        .expect_err("denied must fail");
        assert_eq!(
            denied,
            ProjectsError::Forbidden(
                "The finance permission is required for project cost actuals.".to_owned()
            )
        );
        let bad = ProjectsError::Unavailable(
            "malformed cost allocation row in projects response".to_owned(),
        );
        for body in [
            format!(r#"{{"data":[{}]}}"#, COST_ROW.replace(r#""amount_minor":"15000""#, r#""amount_minor":"soon""#)),
            format!(r#"{{"data":[{}]}}"#, COST_ROW.replace(r#""state":"draft""#, r#""state":"submitted""#)),
            format!(r#"{{"data":[{}]}}"#, COST_ROW.replace(r#""entry_date":"2026-01-10""#, r#""entry_date":"10/01/2026""#)),
        ] {
            let err = run(http(Rec {
                log: Arc::new(Mutex::new(Vec::new())),
                status: 200,
                body: body.clone(),
            })
            .list_cost_allocations("project-1"))
            .expect_err("must fail");
            assert_eq!(err, bad, "{body}");
        }
    }

    fn sample_save_log() -> SaveWorkLog {
        SaveWorkLog {
            project_id: "project-1".to_owned(),
            work_date: "2026-01-14".to_owned(),
            minutes: 480,
            expected_version: None,
            expected_id: None,
            key: "proj-time-0123456789abcdef0123456789abcdef".to_owned(),
        }
    }

    #[test]
    fn save_work_log_posts_new_entry_and_reads_strict_receipt() {
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: r#"{"data":{"id":"project-time-proj-time-0123456789abcdef0123456789abcdef","version":1,"state":"submitted"}}"#.to_owned(),
        };
        let log = rec.log.clone();
        let receipt = run(http(rec).save_work_log(&sample_save_log())).expect("log receipt");
        assert_eq!(receipt.version, 1);
        assert_eq!(receipt.state, "submitted");
        let seen = log.lock().expect("log lock").clone();
        assert_eq!(seen.len(), 1);
        assert!(
            seen[0].starts_with(
                "POST http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/work-logs | "
            ),
            "{}",
            seen[0]
        );
        for fragment in [r#""workDate":"2026-01-14""#, r#""minutes":480"#] {
            assert!(seen[0].contains(fragment), "{}", seen[0]);
        }
        assert!(!seen[0].contains("expectedVersion"), "{}", seen[0]);
        for body in [
            r#"{"data":{"id":"log-other","version":1,"state":"submitted"}}"#,
            r#"{"data":{"id":"project-time-proj-time-0123456789abcdef0123456789abcdef","version":2,"state":"submitted"}}"#,
            r#"{"data":{"id":"project-time-proj-time-0123456789abcdef0123456789abcdef","version":1,"state":"approved"}}"#,
        ] {
            let err = run(http(Rec {
                log: Arc::new(Mutex::new(Vec::new())),
                status: 200,
                body: body.to_owned(),
            })
            .save_work_log(&sample_save_log()))
            .expect_err("malformed must fail");
            assert_eq!(
                err,
                ProjectsError::Unavailable(
                    "malformed work log save row in projects response".to_owned()
                ),
                "{body}"
            );
        }
    }

    #[test]
    fn save_work_log_revise_posts_expected_version() {
        let mut input = sample_save_log();
        input.expected_id = Some("log-9".to_owned());
        input.expected_version = Some(2);
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: r#"{"data":{"id":"log-9","version":3,"state":"submitted"}}"#.to_owned(),
        };
        let log = rec.log.clone();
        let receipt = run(http(rec).save_work_log(&input)).expect("revise receipt");
        assert_eq!(receipt.id, "log-9");
        assert_eq!(receipt.version, 3);
        let seen = log.lock().expect("log lock").clone();
        assert!(seen[0].contains(r#""expectedVersion":2"#), "{}", seen[0]);
    }

    #[test]
    fn save_work_log_validates_before_any_request() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut bad = sample_save_log();
        bad.minutes = 0;
        let err = run(http(Rec {
            log: log.clone(),
            status: 200,
            body: "{}".to_owned(),
        })
        .save_work_log(&bad))
        .expect_err("bad minutes must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("Enter minutes between 1 and 1440.".to_owned())
        );
        let mut bad = sample_save_log();
        bad.expected_id = Some("log-9".to_owned());
        let err = run(http(Rec {
            log: log.clone(),
            status: 200,
            body: "{}".to_owned(),
        })
        .save_work_log(&bad))
        .expect_err("half revision must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("Reload the time entry and try again.".to_owned())
        );
        assert!(log.lock().expect("log lock").is_empty());
    }

    fn sample_decide_log() -> DecideWorkLog {
        DecideWorkLog {
            project_id: "project-1".to_owned(),
            log_id: "log-1".to_owned(),
            action: "approve".to_owned(),
            expected_version: 1,
            reason: "  Reviewed against site diary  ".to_owned(),
            key: "proj-time-decide-0123456789abcdef0123456789abcdef-v1".to_owned(),
        }
    }

    #[test]
    fn decide_work_log_posts_and_reads_receipt() {
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: r#"{"data":{"id":"log-1","version":2,"state":"approved"}}"#.to_owned(),
        };
        let log = rec.log.clone();
        let receipt = run(http(rec).decide_work_log(&sample_decide_log())).expect("decision");
        assert_eq!(
            receipt,
            DecideReceipt {
                id: "log-1".to_owned(),
                version: 2,
                state: "approved".to_owned(),
            }
        );
        let seen = log.lock().expect("log lock").clone();
        assert!(
            seen[0].starts_with(
                "POST http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/work-logs/log-1/decision | "
            ),
            "{}",
            seen[0]
        );
        for fragment in [
            r#""action":"approve""#,
            r#""expectedVersion":1"#,
            r#""reason":"Reviewed against site diary""#,
        ] {
            assert!(seen[0].contains(fragment), "{}", seen[0]);
        }
        for body in [
            r#"{"data":{"id":"log-1","version":2,"state":"rejected"}}"#,
            r#"{"data":{"id":"log-2","version":2,"state":"approved"}}"#,
            r#"{"data":{"id":"log-1","version":3,"state":"approved"}}"#,
        ] {
            let err = run(http(Rec {
                log: Arc::new(Mutex::new(Vec::new())),
                status: 200,
                body: body.to_owned(),
            })
            .decide_work_log(&sample_decide_log()))
            .expect_err("malformed must fail");
            assert_eq!(
                err,
                ProjectsError::Unavailable(
                    "malformed work log decision row in projects response".to_owned()
                ),
                "{body}"
            );
        }
    }

    #[test]
    fn decide_work_log_validates_before_any_request() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut bad = sample_decide_log();
        bad.reason = " no ".to_owned();
        let err = run(http(Rec {
            log: log.clone(),
            status: 200,
            body: "{}".to_owned(),
        })
        .decide_work_log(&bad))
        .expect_err("short reason must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("Enter a reason of 3 to 2000 characters.".to_owned())
        );
        let mut bad = sample_decide_log();
        bad.action = "cancel".to_owned();
        let err = run(http(Rec {
            log: log.clone(),
            status: 200,
            body: "{}".to_owned(),
        })
        .decide_work_log(&bad))
        .expect_err("bad action must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("Choose approve or reject.".to_owned())
        );
        assert!(log.lock().expect("log lock").is_empty());
    }

    fn sample_decide_cost() -> DecideCost {
        DecideCost {
            project_id: "project-1".to_owned(),
            allocation_id: "alloc-1".to_owned(),
            action: "approve".to_owned(),
            expected_version: 1,
            reason: "  Checked against posted journal  ".to_owned(),
            key: "proj-cost-decide-0123456789abcdef0123456789abcdef-v1".to_owned(),
        }
    }

    #[test]
    fn decide_cost_posts_and_reads_receipt() {
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: r#"{"data":{"id":"alloc-1","version":2,"state":"approved"}}"#.to_owned(),
        };
        let log = rec.log.clone();
        let receipt = run(http(rec).decide_cost(&sample_decide_cost())).expect("decision");
        assert_eq!(
            receipt,
            DecideCostReceipt {
                id: "alloc-1".to_owned(),
                version: 2,
                state: "approved".to_owned(),
            }
        );
        let seen = log.lock().expect("log lock").clone();
        assert!(
            seen[0].starts_with(
                "POST http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/cost-allocations/alloc-1/decision | "
            ),
            "{}",
            seen[0]
        );
        for fragment in [
            r#""action":"approve""#,
            r#""expectedVersion":1"#,
            r#""reason":"Checked against posted journal""#,
            "idempotency-key:proj-cost-decide-0123456789abcdef0123456789abcdef-v1",
        ] {
            assert!(seen[0].contains(fragment), "{}", seen[0]);
        }
        for body in [
            r#"{"data":{"id":"alloc-1","version":2,"state":"rejected"}}"#,
            r#"{"data":{"id":"alloc-2","version":2,"state":"approved"}}"#,
            r#"{"data":{"id":"alloc-1","version":3,"state":"approved"}}"#,
            r#"{"data":{"id":"alloc-1","version":2,"state":"draft"}}"#,
        ] {
            let err = run(http(Rec {
                log: Arc::new(Mutex::new(Vec::new())),
                status: 200,
                body: body.to_owned(),
            })
            .decide_cost(&sample_decide_cost()))
            .expect_err("malformed must fail");
            assert_eq!(
                err,
                ProjectsError::Unavailable(
                    "malformed cost decision row in projects response".to_owned()
                ),
                "{body}"
            );
        }
        let denied = run(http(Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 403,
            body: r#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"The finance permission is required to approve project costs."}}"#.to_owned(),
        })
        .decide_cost(&sample_decide_cost()))
        .expect_err("denied must fail");
        assert_eq!(
            denied,
            ProjectsError::Forbidden(
                "The finance permission is required to approve project costs.".to_owned()
            )
        );
        let stale = run(http(Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 409,
            body: r#"{"error":{"code":"PROJECT_COST_REVIEW_STALE","message":"This allocation changed. Reload and try again."}}"#.to_owned(),
        })
        .decide_cost(&sample_decide_cost()))
        .expect_err("stale must fail");
        assert_eq!(
            stale,
            ProjectsError::Conflict(
                "This allocation changed. Reload and try again.".to_owned()
            )
        );
    }

    #[test]
    fn decide_cost_validates_before_any_request() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut bad = sample_decide_cost();
        bad.reason = " no ".to_owned();
        let err = run(http(Rec {
            log: log.clone(),
            status: 200,
            body: "{}".to_owned(),
        })
        .decide_cost(&bad))
        .expect_err("short reason must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("Enter a reason of 3 to 2000 characters.".to_owned())
        );
        let mut bad = sample_decide_cost();
        bad.action = "cancel".to_owned();
        let err = run(http(Rec {
            log: log.clone(),
            status: 200,
            body: "{}".to_owned(),
        })
        .decide_cost(&bad))
        .expect_err("bad action must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("Choose approve or reject.".to_owned())
        );
        let mut bad = sample_decide_cost();
        bad.allocation_id = "a/b".to_owned();
        let err = run(http(Rec {
            log: log.clone(),
            status: 200,
            body: "{}".to_owned(),
        })
        .decide_cost(&bad))
        .expect_err("path id must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("Reload the cost allocation and try again.".to_owned())
        );
        assert!(log.lock().expect("log lock").is_empty());
    }

    const SOURCE_JSON: &str = r#"{"source_line_id":"line-1","journal_id":"journal-1","journal_number":"JV-7","entry_date":"2026-01-10","currency":"THB","account_id":"acct-1","account_code":"5100","account_name":"Site costs","description":"Materials","debit_minor":"15000","remaining_minor":"9000","debit":"150","remaining":"90"}"#;

    fn sample_create_cost() -> CreateCost {
        CreateCost {
            project_id: "project-1".to_owned(),
            source_line_id: "line-1".to_owned(),
            amount: "90".to_owned(),
            expected_version: None,
            expected_id: None,
            key: "proj-cost-new-0123456789abcdef0123456789abcdef".to_owned(),
        }
    }

    fn bad_source() -> ProjectsError {
        ProjectsError::Unavailable("malformed cost source row in projects response".to_owned())
    }

    fn rec(status: u16, body: &str) -> Rec {
        Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status,
            body: body.to_owned(),
        }
    }

    #[test]
    fn list_cost_sources_reads_rows_in_wire_order() {
        let second = SOURCE_JSON
            .replace("line-1", "line-2")
            .replace("JV-7", "JV-8")
            .replace(r#""remaining_minor":"9000""#, r#""remaining_minor":"2000""#)
            .replace(r#""remaining":"90""#, r#""remaining":"20""#);
        let body = format!(r#"{{"data":[{SOURCE_JSON},{second}]}}"#);
        let holder = rec(200, &body);
        let log = holder.log.clone();
        let page = run(http(holder).list_cost_sources("project-1")).expect("source page");
        assert_eq!(page.items.len(), 2);
        let first = &page.items[0];
        assert_eq!(first.source_line_id, "line-1");
        assert_eq!(first.journal_number, "JV-7");
        assert_eq!(first.entry_date, "2026-01-10");
        assert_eq!(first.currency, "THB");
        assert_eq!(first.account_code, "5100");
        assert_eq!(first.debit_minor, "15000");
        assert_eq!(first.remaining_minor, "9000");
        assert_eq!(first.debit, "150");
        assert_eq!(first.remaining, "90");
        assert_eq!(page.items[1].source_line_id, "line-2");
        assert_eq!(page.items[1].remaining, "20");
        let seen = log.lock().expect("log lock").clone();
        assert_eq!(
            seen[0],
            "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/cost-sources"
        );
    }

    #[test]
    fn list_cost_sources_rejects_malformed_rows() {
        let cases: Vec<String> = vec![
            format!(
                r#"{{"data":[{}]}}"#,
                SOURCE_JSON.replace(r#""remaining_minor":"9000","#, "")
            ),
            format!(
                r#"{{"data":[{}]}}"#,
                SOURCE_JSON
                    .replace(r#""remaining_minor":"9000""#, r#""remaining_minor":"15001""#)
                    .replace(r#""remaining":"90""#, r#""remaining":"150.01""#)
            ),
            format!(
                r#"{{"data":[{}]}}"#,
                SOURCE_JSON.replace(r#""debit":"150""#, r#""debit":"151""#)
            ),
            format!(
                r#"{{"data":[{}]}}"#,
                SOURCE_JSON.replace(r#""entry_date":"2026-01-10""#, r#""entry_date":"2026-02-30""#)
            ),
            format!(
                r#"{{"data":[{}]}}"#,
                SOURCE_JSON.replace(r#""debit_minor":"15000""#, r#""debit_minor":"150.00""#)
            ),
            format!(r#"{{"data":[{SOURCE_JSON},{SOURCE_JSON}]}}"#),
            format!(
                r#"{{"data":[{}]}}"#,
                SOURCE_JSON.replace(r#""source_line_id":"line-1","#, "")
            ),
        ];
        for body in cases {
            let err = run(http(rec(200, &body)).list_cost_sources("project-1"))
                .expect_err("must fail");
            assert_eq!(err, bad_source(), "{body}");
        }
        let err = run(http(rec(200, "{}")).list_cost_sources("")).expect_err("empty id must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("project id is required".to_owned())
        );
    }

    #[test]
    fn list_cost_sources_denied_and_absent_project() {
        let err = run(http(rec(
            403,
            r#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"The finance permission is required for project cost actuals."}}"#,
        ))
        .list_cost_sources("project-1"))
        .expect_err("denied must fail");
        assert_eq!(
            err,
            ProjectsError::Forbidden(
                "The finance permission is required for project cost actuals.".to_owned()
            )
        );
        let err = run(http(rec(
            404,
            r#"{"error":{"code":"PROJECT_NOT_FOUND","message":"Project not found."}}"#,
        ))
        .list_cost_sources("gone"))
        .expect_err("absent project must fail");
        assert_eq!(err, ProjectsError::NotFound);
        let err = run(http(rec(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        ))
        .list_cost_sources("gone"))
        .expect_err("generic 404 must fail");
        assert_eq!(err, ProjectsError::Unavailable("Not found.".to_owned()));
    }

    #[test]
    fn create_cost_posts_and_reads_strict_receipt() {
        let key = "proj-cost-new-0123456789abcdef0123456789abcdef";
        let body = format!(
            r#"{{"data":{{"id":"project-cost-{key}","version":1,"state":"draft"}}}}"#
        );
        let holder = rec(200, &body);
        let log = holder.log.clone();
        let receipt = run(http(holder).create_cost_allocation(&sample_create_cost()))
            .expect("create receipt");
        assert_eq!(
            receipt,
            CreateCostReceipt {
                id: format!("project-cost-{key}"),
                version: 1,
                state: "draft".to_owned(),
            }
        );
        let seen = log.lock().expect("log lock").clone();
        assert_eq!(seen.len(), 1);
        assert!(
            seen[0].starts_with(
                "POST http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/cost-allocations | "
            ),
            "{}",
            seen[0]
        );
        for fragment in [
            r#""projectId":"project-1""#,
            r#""sourceLineId":"line-1""#,
            r#""amount":"90""#,
            &format!("idempotency-key:{key}"),
        ] {
            assert!(seen[0].contains(fragment), "{}", seen[0]);
        }
        assert!(!seen[0].contains("expectedVersion"), "{}", seen[0]);
        for body in [
            r#"{"data":{"id":"project-cost-proj-cost-new-0123456789abcdef0123456789abcdef","version":1,"state":"approved"}}"#.to_owned(),
            r#"{"data":{"id":"project-cost-proj-cost-new-0123456789abcdef0123456789abcdef","version":2,"state":"draft"}}"#.to_owned(),
            r#"{"data":{"id":"alloc-9","version":1,"state":"draft"}}"#.to_owned(),
            r#"{"data":{"version":1,"state":"draft"}}"#.to_owned(),
        ] {
            let err = run(http(rec(200, &body)).create_cost_allocation(&sample_create_cost()))
                .expect_err("malformed must fail");
            assert_eq!(
                err,
                ProjectsError::Unavailable(
                    "malformed cost allocation create row in projects response".to_owned()
                ),
                "{body}"
            );
        }
        let denied = run(http(rec(
            403,
            r#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"The finance permission is required to allocate project costs."}}"#,
        ))
        .create_cost_allocation(&sample_create_cost()))
        .expect_err("denied must fail");
        assert_eq!(
            denied,
            ProjectsError::Forbidden(
                "The finance permission is required to allocate project costs.".to_owned()
            )
        );
        let stale = run(http(rec(
            409,
            r#"{"error":{"code":"PROJECT_COST_ALLOCATION_STALE","message":"This expense line changed. Reload and try again."}}"#,
        ))
        .create_cost_allocation(&sample_create_cost()))
        .expect_err("stale must fail");
        assert_eq!(
            stale,
            ProjectsError::Conflict(
                "This expense line changed. Reload and try again.".to_owned()
            )
        );
    }

    #[test]
    fn create_cost_revise_posts_expected_version() {
        let mut input = sample_create_cost();
        input.amount = "45.50".to_owned();
        input.expected_version = Some(2);
        input.expected_id = Some("alloc-1".to_owned());
        input.key = "proj-cost-revise-0123456789abcdef0123456789abcdef-v2".to_owned();
        let holder = rec(200, r#"{"data":{"id":"alloc-1","version":3,"state":"draft"}}"#);
        let log = holder.log.clone();
        let receipt = run(http(holder).create_cost_allocation(&input)).expect("revise receipt");
        assert_eq!(
            receipt,
            CreateCostReceipt {
                id: "alloc-1".to_owned(),
                version: 3,
                state: "draft".to_owned(),
            }
        );
        let seen = log.lock().expect("log lock").clone();
        assert!(seen[0].contains(r#""expectedVersion":2"#), "{}", seen[0]);
        assert!(seen[0].contains(r#""amount":"45.50""#), "{}", seen[0]);
        let err = run(http(rec(
            200,
            r#"{"data":{"id":"alloc-1","version":2,"state":"draft"}}"#,
        ))
        .create_cost_allocation(&input))
        .expect_err("stale version must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable(
                "malformed cost allocation create row in projects response".to_owned()
            )
        );
    }

    #[test]
    fn create_cost_validates_before_any_request() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let check = |input: &CreateCost, want: &str| {
            let err = run(http(Rec {
                log: log.clone(),
                status: 200,
                body: "{}".to_owned(),
            })
            .create_cost_allocation(input))
            .expect_err("must fail locally");
            assert_eq!(err, ProjectsError::Invalid(want.to_owned()));
        };
        let amount_msg = "Enter an amount greater than zero with up to two decimals.";
        let mut bad = sample_create_cost();
        bad.amount = "0".to_owned();
        check(&bad, amount_msg);
        let mut bad = sample_create_cost();
        bad.amount = "1.005".to_owned();
        check(&bad, amount_msg);
        let mut bad = sample_create_cost();
        bad.amount = "-5".to_owned();
        check(&bad, amount_msg);
        let mut bad = sample_create_cost();
        bad.amount = "nine".to_owned();
        check(&bad, amount_msg);
        let mut bad = sample_create_cost();
        bad.source_line_id = "a/b".to_owned();
        check(&bad, "Reload the posted expense lines and try again.");
        let mut bad = sample_create_cost();
        bad.expected_id = Some("alloc-1".to_owned());
        check(&bad, "Reload the cost allocation and try again.");
        let mut bad = sample_create_cost();
        bad.key = "short".to_owned();
        check(&bad, "Reload the cost allocations and try again.");
        assert!(log.lock().expect("log lock").is_empty());
    }
}

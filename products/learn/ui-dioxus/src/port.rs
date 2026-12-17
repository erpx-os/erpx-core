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
pub struct HistoryEvent {
    pub id: String,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub state: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handoff {
    pub id: String,
    pub status: String,
    pub eligibility_code: String,
    pub source_assignment_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Certificate {
    pub id: String,
    pub completion_kind: String,
    pub eligibility_code: String,
    pub valid_from: String,
    pub expires_on: String,
    pub evidence_ref: String,
    pub revocation_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssignmentDetail {
    pub assignment: Assignment,
    pub attendance: String,
    pub result_evidence: String,
    pub completion_reason: String,
    pub required_for: String,
    pub history: Vec<HistoryEvent>,
    pub handoff: Option<Handoff>,
    pub certificate: Option<Certificate>,
    pub benefit_code: Option<String>,
    pub version: i64,
    pub learner_id: String,
    pub learner_eligible: bool,
    pub can_write: bool,
    pub can_review: bool,
    pub actor_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssignmentAction {
    Start,
    Complete,
    Waive,
    Cancel,
}

impl AssignmentAction {
    pub fn wire(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Complete => "complete",
            Self::Waive => "waive",
            Self::Cancel => "cancel",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Start => "Start",
            Self::Complete => "Complete",
            Self::Waive => "Waive",
            Self::Cancel => "Cancel",
        }
    }

    pub fn status(self) -> &'static str {
        match self {
            Self::Start => "in_progress",
            Self::Complete => "completed",
            Self::Waive => "waived",
            Self::Cancel => "cancelled",
        }
    }

    pub fn allows(self, state: &str) -> bool {
        match self {
            Self::Start => state == "assigned",
            Self::Complete => state == "in_progress",
            Self::Waive | Self::Cancel => matches!(state, "assigned" | "in_progress"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssignmentChange {
    pub action: AssignmentAction,
    pub expected_version: i64,
    pub reason: String,
    pub attendance: Option<String>,
    pub score_bps: Option<i64>,
    pub evidence: Option<String>,
}

pub fn command_key(id: &str, version: i64, action: AssignmentAction, attempt: u64) -> String {
    let raw = format!("learn:{id}:v{version}:{}:{attempt}", action.wire());
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-') {
            out.push(byte as char);
        } else {
            out.push('-');
        }
    }
    if out.len() > 180 {
        out.truncate(180);
    }
    out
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

    fn list_assignments_personal<'a>(&'a self, _personal: bool) -> Fut<'a, AssignmentPage> {
        self.list_assignments()
    }

    fn get_assignment_detail<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<AssignmentDetail>> {
        Box::pin(async move {
            let assignment = self.get_assignment(id).await?;
            Ok(assignment.map(|assignment| AssignmentDetail {
                assignment,
                attendance: String::new(),
                result_evidence: String::new(),
                completion_reason: String::new(),
                required_for: String::new(),
                history: Vec::new(),
                handoff: None,
                certificate: None,
                benefit_code: None,
                version: 0,
                learner_id: String::new(),
                learner_eligible: false,
                can_write: false,
                can_review: false,
                actor_id: String::new(),
            }))
        })
    }

    fn change_assignment<'a>(
        &'a self,
        _id: &'a str,
        _change: &'a AssignmentChange,
        _key: &'a str,
    ) -> Fut<'a, AssignmentDetail> {
        Box::pin(async move {
            Err(LearnError::Invalid(
                "This workspace cannot record Learning actions.".into(),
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

    fn post(&self, suffix: &str, body: &str, key: &str) -> Result<TransportResponse, LearnError> {
        if self.slug.is_empty() {
            return Err(LearnError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(FetchError::Transport)
            .map_err(FetchError::into_error)?;
        if !(200..300).contains(&reply.status) {
            return Err(FetchError::Http {
                status: reply.status,
                code: error_code(&reply.body),
                message: error_message(&reply.body)
                    .unwrap_or_else(|| format!("http {}", reply.status)),
            }
            .into_error());
        }
        data_of(&reply.body)?;
        Ok(reply)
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

fn reason_ok(reason: &str) -> Option<String> {
    let trimmed = reason.trim();
    if (3..=3000).contains(&trimmed.chars().count()) {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn key_ok(key: &str) -> bool {
    (8..=180).contains(&key.len())
        && key.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-')
        })
}

fn change_body(change: &AssignmentChange) -> Result<String, LearnError> {
    if change.expected_version < 1 {
        return Err(LearnError::Invalid(
            "Refresh the enrollment before continuing.".into(),
        ));
    }
    let Some(reason) = reason_ok(&change.reason) else {
        return Err(LearnError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    let mut body = serde_json::json!({
        "action": change.action.wire(),
        "expectedVersion": change.expected_version,
        "reason": reason,
        "attachmentSetIds": [],
    });
    match change.action {
        AssignmentAction::Complete => {
            let attendance = change.attendance.as_deref().unwrap_or_default();
            if !matches!(attendance, "attended" | "absent") {
                return Err(LearnError::Invalid(
                    "Choose whether the learner attended.".into(),
                ));
            }
            let Some(score_bps) = change
                .score_bps
                .filter(|score| (0..=10_000).contains(score))
            else {
                return Err(LearnError::Invalid(
                    "Enter a score from 0% to 100%.".into(),
                ));
            };
            let Some(evidence) = change.evidence.as_deref().and_then(reason_ok) else {
                return Err(LearnError::Invalid(
                    "Give result evidence of at least 3 characters.".into(),
                ));
            };
            body["attendance"] = serde_json::json!(attendance);
            body["scoreBps"] = serde_json::json!(score_bps);
            body["evidence"] = serde_json::json!(evidence);
        }
        AssignmentAction::Start | AssignmentAction::Waive | AssignmentAction::Cancel => {
            if change.attendance.is_some()
                || change.score_bps.is_some()
                || change.evidence.is_some()
            {
                return Err(LearnError::Invalid(
                    "This action does not take attendance, score or evidence.".into(),
                ));
            }
        }
    }
    Ok(body.to_string())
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

fn opt_nullable_text(row: &Value, key: &str) -> Option<String> {
    match row.get(key) {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Null) | None => Some(String::new()),
        Some(_) => None,
    }
}

fn event_of(row: &Value) -> Option<HistoryEvent> {
    let id = req_text(row, "id")?;
    if id.is_empty() {
        return None;
    }
    Some(HistoryEvent {
        id,
        action: req_text(row, "action")?,
        actor_id: req_text(row, "actor_id")?,
        reason: req_text(row, "reason")?,
        state: req_text(row, "status")?,
        created_at: row.get("created_at").and_then(Value::as_i64)?,
    })
}

fn handoff_of(row: &Value) -> Option<Handoff> {
    let id = req_text(row, "id")?;
    if id.is_empty() {
        return None;
    }
    Some(Handoff {
        id,
        status: req_text(row, "status")?,
        eligibility_code: req_text(row, "eligibility_code")?,
        source_assignment_version: row
            .get("source_assignment_version")
            .and_then(Value::as_i64)?,
    })
}

fn certificate_of(row: &Value) -> Option<Certificate> {
    let id = req_text(row, "id")?;
    if id.is_empty() {
        return None;
    }
    Some(Certificate {
        id,
        completion_kind: req_text(row, "completion_kind")?,
        eligibility_code: req_text(row, "eligibility_code")?,
        valid_from: req_text(row, "valid_from")?,
        expires_on: opt_nullable_text(row, "expires_on")?,
        evidence_ref: req_text(row, "evidence_ref")?,
        revocation_id: opt_nullable_text(row, "revocation_id")?,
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

    fn list_assignments_personal<'a>(&'a self, personal: bool) -> Fut<'a, AssignmentPage> {
        Box::pin(async move {
            let suffix = if personal {
                "/workspace?personal=true"
            } else {
                "/workspace"
            };
            let reply = self.get(suffix)?;
            let data = data_of(&reply.body)?;
            Ok(AssignmentPage {
                items: assignment_rows(&data)?,
            })
        })
    }

    fn get_assignment_detail<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<AssignmentDetail>> {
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
            let malformed = || LearnError::Unavailable("malformed assignment row".into());
            let attendance = opt_nullable_text(raw, "attendance").ok_or_else(malformed)?;
            let result_evidence =
                opt_nullable_text(raw, "result_evidence").ok_or_else(malformed)?;
            let completion_reason =
                opt_nullable_text(raw, "completion_reason").ok_or_else(malformed)?;
            let required_for = opt_nullable_text(raw, "required_for").ok_or_else(malformed)?;
            let version = raw
                .get("version")
                .and_then(Value::as_i64)
                .filter(|value| *value >= 1)
                .ok_or_else(malformed)?;
            let learner_id = req_text(raw, "learner_id")
                .filter(|value| !value.is_empty())
                .ok_or_else(malformed)?;
            let learner_eligible = match raw.get("learner_eligible") {
                Some(Value::Bool(flag)) => *flag,
                Some(value) => value
                    .as_i64()
                    .map(|n| n != 0)
                    .ok_or_else(malformed)?,
                None => return Err(malformed()),
            };
            let can_write = data
                .get("canWrite")
                .and_then(Value::as_bool)
                .ok_or_else(|| {
                    LearnError::Unavailable("missing canWrite in Learning detail".into())
                })?;
            let can_review = data
                .get("canReview")
                .and_then(Value::as_bool)
                .ok_or_else(|| {
                    LearnError::Unavailable("missing canReview in Learning detail".into())
                })?;
            let actor_id = req_text(&data, "actorId")
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    LearnError::Unavailable("missing actorId in Learning detail".into())
                })?;
            let history_rows = data
                .get("history")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    LearnError::Unavailable("missing history in Learning detail".into())
                })?;
            let mut history = Vec::with_capacity(history_rows.len());
            for row in history_rows {
                history.push(event_of(row).ok_or_else(|| {
                    LearnError::Unavailable("malformed history event".into())
                })?);
            }
            let handoff = match data.get("handoff") {
                Some(Value::Null) => None,
                Some(value) => Some(handoff_of(value).ok_or_else(|| {
                    LearnError::Unavailable("malformed handoff".into())
                })?),
                None => {
                    return Err(LearnError::Unavailable(
                        "missing handoff in Learning detail".into(),
                    ))
                }
            };
            let certificate = match data.get("certificate") {
                Some(Value::Null) => None,
                Some(value) => Some(certificate_of(value).ok_or_else(|| {
                    LearnError::Unavailable("malformed certificate".into())
                })?),
                None => {
                    return Err(LearnError::Unavailable(
                        "missing certificate in Learning detail".into(),
                    ))
                }
            };
            let benefit_code = match data.get("benefitContinuation") {
                Some(Value::Null) | None => None,
                Some(value) => Some(
                    value
                        .get("eligibilityCode")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .ok_or_else(|| {
                            LearnError::Unavailable("malformed benefit continuation".into())
                        })?,
                ),
            };
            Ok(Some(AssignmentDetail {
                assignment,
                attendance,
                result_evidence,
                completion_reason,
                required_for,
                history,
                handoff,
                certificate,
                benefit_code,
                version,
                learner_id,
                learner_eligible,
                can_write,
                can_review,
                actor_id,
            }))
        })
    }

    fn change_assignment<'a>(
        &'a self,
        id: &'a str,
        change: &'a AssignmentChange,
        key: &'a str,
    ) -> Fut<'a, AssignmentDetail> {
        Box::pin(async move {
            self.check_record(id, "assignment id is required")?;
            let key = key.trim();
            if !key_ok(key) {
                return Err(LearnError::Invalid(
                    "Use a valid action key. Retry the action.".into(),
                ));
            }
            let body = change_body(change)?;
            let suffix = format!("/assignments/{}", escape(id));
            self.post(&suffix, &body, key)?;
            match self.get_assignment_detail(id).await? {
                Some(detail) if detail.assignment.state == change.action.status() => Ok(detail),
                Some(_) => Err(LearnError::Unavailable(format!(
                    "Saved, but the enrollment state did not become {} after saving. Refresh the enrollment.",
                    change.action.status()
                ))),
                None => Err(LearnError::Unavailable(
                    "Saved, but the updated enrollment could not be re-read. Refresh the enrollment.".into(),
                )),
            }
        })
    }
}

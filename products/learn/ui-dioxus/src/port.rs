use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse};
use erpx_client::wire::{error_code, error_message, escape, valid_command_key};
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
    pub version: i64,
    pub created_by: String,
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
    pub source_assignment_version: i64,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CertificateRevocation {
    pub expected_assignment_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EligibilityQuery {
    pub person_id: String,
    pub eligibility_code: String,
    pub effective_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EligibilityConsumption {
    pub id: String,
    pub election_id: String,
    pub purpose: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EligibilityCertificate {
    pub id: String,
    pub valid_from: String,
    pub expires_on: String,
    pub completion_kind: String,
    pub current: bool,
    pub consumptions: Vec<EligibilityConsumption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EligibilityFacts {
    pub person_id: String,
    pub eligibility_code: String,
    pub effective_date: String,
    pub eligible: bool,
    pub certificates: Vec<EligibilityCertificate>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitConsumption {
    pub person_id: String,
    pub required_code: String,
    pub effective_date: String,
    pub election_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitReceipt {
    pub id: String,
    pub certificate_id: String,
    pub election_id: String,
    pub person_id: String,
    pub eligibility_code: String,
    pub purpose: String,
    pub command_id: String,
    pub created_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecutiveMetricKind {
    Completions,
    OverdueRequired,
}

impl ExecutiveMetricKind {
    pub fn wire(self) -> &'static str {
        match self {
            Self::Completions => "learning-completions",
            Self::OverdueRequired => "overdue-required-learning",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Completions => "Completions",
            Self::OverdueRequired => "Overdue required learning",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetricBreakdown {
    Default,
    Month,
    Branch,
    Department,
    Status,
}

impl MetricBreakdown {
    pub fn wire(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Month => "month",
            Self::Branch => "branch",
            Self::Department => "department",
            Self::Status => "status",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveMetricQuery {
    pub kind: ExecutiveMetricKind,
    pub breakdown: MetricBreakdown,
    pub from_ms: Option<i64>,
    pub to_ms: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetricRow {
    pub label: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetricPage {
    pub rows: Vec<MetricRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssignmentRequest {
    pub course_id: String,
    pub course_version: i64,
    pub learner_id: String,
    pub due_date: String,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CourseAction {
    Publish,
    Reject,
    Retire,
}

impl CourseAction {
    pub fn wire(self) -> &'static str {
        match self {
            Self::Publish => "publish",
            Self::Reject => "reject",
            Self::Retire => "retire",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Publish => "Publish",
            Self::Reject => "Reject",
            Self::Retire => "Retire",
        }
    }

    pub fn status(self) -> &'static str {
        match self {
            Self::Publish => "published",
            Self::Reject => "rejected",
            Self::Retire => "retired",
        }
    }

    pub fn allows(self, state: &str) -> bool {
        match self {
            Self::Publish | Self::Reject => state == "draft",
            Self::Retire => state == "published",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CourseRequest {
    pub title: String,
    pub description: String,
    pub provider: String,
    pub duration_minutes: i64,
    pub required_for: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CourseChange {
    pub action: CourseAction,
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceAccess {
    pub can_write: bool,
    pub can_review: bool,
    pub actor_id: String,
    pub people: Vec<Person>,
}

pub fn command_key(id: &str, version: i64, action: AssignmentAction, attempt: u64) -> String {
    let version = version.to_string();
    let attempt = attempt.to_string();
    erpx_client::wire::command_key("learn", &[id, &version, action.wire(), &attempt])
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

    fn list_assignments_personal<'a>(&'a self, personal: bool) -> Fut<'a, AssignmentPage> {
        if personal {
            Box::pin(async move {
                Err(LearnError::Unavailable(
                    "Personal assignment list is not available in this workspace.".into(),
                ))
            })
        } else {
            self.list_assignments()
        }
    }

    fn get_assignment_detail<'a>(
        &'a self,
        _id: &'a str,
    ) -> Fut<'a, Option<AssignmentDetail>> {
        Box::pin(async move {
            Err(LearnError::Unavailable(
                "Assignment detail is not available in this workspace.".into(),
            ))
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

    fn revoke_certificate<'a>(
        &'a self,
        _id: &'a str,
        _certificate_id: &'a str,
        _revocation: &'a CertificateRevocation,
        _key: &'a str,
    ) -> Fut<'a, AssignmentDetail> {
        Box::pin(async move {
            Err(LearnError::Invalid(
                "This workspace cannot revoke certificates.".into(),
            ))
        })
    }

    fn get_workspace_access<'a>(&'a self) -> Fut<'a, WorkspaceAccess> {
        Box::pin(async move {
            Err(LearnError::Unavailable(
                "Learning workspace access is not available in this workspace.".into(),
            ))
        })
    }

    fn create_assignment<'a>(
        &'a self,
        _request: &'a AssignmentRequest,
        _key: &'a str,
    ) -> Fut<'a, Assignment> {
        Box::pin(async move {
            Err(LearnError::Invalid(
                "This workspace cannot enroll learners.".into(),
            ))
        })
    }

    fn create_course<'a>(
        &'a self,
        _request: &'a CourseRequest,
        _key: &'a str,
    ) -> Fut<'a, Course> {
        Box::pin(async move {
            Err(LearnError::Invalid(
                "This workspace cannot create courses.".into(),
            ))
        })
    }

    fn change_course<'a>(
        &'a self,
        _id: &'a str,
        _change: &'a CourseChange,
        _key: &'a str,
    ) -> Fut<'a, Course> {
        Box::pin(async move {
            Err(LearnError::Invalid(
                "This workspace cannot review courses.".into(),
            ))
        })
    }

    fn get_eligibility_facts<'a>(
        &'a self,
        _query: &'a EligibilityQuery,
    ) -> Fut<'a, Option<EligibilityFacts>> {
        Box::pin(async move {
            Err(LearnError::Invalid(
                "This workspace cannot check benefit eligibility.".into(),
            ))
        })
    }

    fn consume_benefit<'a>(
        &'a self,
        _request: &'a BenefitConsumption,
        _key: &'a str,
    ) -> Fut<'a, BenefitReceipt> {
        Box::pin(async move {
            Err(LearnError::Invalid(
                "This workspace cannot record benefit continuation.".into(),
            ))
        })
    }

    fn get_executive_metric<'a>(
        &'a self,
        _query: &'a ExecutiveMetricQuery,
    ) -> Fut<'a, MetricPage> {
        Box::pin(async move {
            Err(LearnError::Invalid(
                "This workspace cannot read learning metrics.".into(),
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

    fn post_read(&self, suffix: &str, body: &str) -> Result<TransportResponse, LearnError> {
        self.send_post(suffix, body, None)
    }

    fn post(&self, suffix: &str, body: &str, key: &str) -> Result<TransportResponse, LearnError> {
        self.send_post(suffix, body, Some(key))
    }

    fn send_post(
        &self,
        suffix: &str,
        body: &str,
        key: Option<&str>,
    ) -> Result<TransportResponse, LearnError> {
        if self.slug.is_empty() {
            return Err(LearnError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        if let Some(key) = key {
            headers.push(("idempotency-key".to_owned(), key.to_owned()));
        }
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

fn reason_ok(reason: &str) -> Option<String> {
    let trimmed = reason.trim();
    if (3..=3000).contains(&trimmed.chars().count()) {
        Some(trimmed.to_owned())
    } else {
        None
    }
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

fn revoke_body(revocation: &CertificateRevocation) -> Result<String, LearnError> {
    if revocation.expected_assignment_version < 1 {
        return Err(LearnError::Invalid(
            "Refresh the enrollment before continuing.".into(),
        ));
    }
    let reason = revocation.reason.trim();
    if !(8..=2000).contains(&reason.chars().count()) {
        return Err(LearnError::Invalid(
            "Give a revocation reason of at least 8 characters.".into(),
        ));
    }
    Ok(serde_json::json!({
        "expectedAssignmentVersion": revocation.expected_assignment_version,
        "reason": reason,
    })
    .to_string())
}

fn valid_due(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
    {
        return false;
    }
    let Ok(year) = value[0..4].parse::<i64>() else {
        return false;
    };
    let Ok(month) = value[5..7].parse::<i64>() else {
        return false;
    };
    let Ok(day) = value[8..10].parse::<i64>() else {
        return false;
    };
    if !(1900..=2200).contains(&year) || !(1..=12).contains(&month) {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        _ => 28,
    };
    (1..=max_day).contains(&day)
}

fn create_body(request: &AssignmentRequest) -> Result<String, LearnError> {
    if request.course_id.trim().is_empty() {
        return Err(LearnError::Invalid("Open a course before enrolling.".into()));
    }
    if request.course_version < 1 {
        return Err(LearnError::Invalid(
            "Refresh the course before enrolling.".into(),
        ));
    }
    if request.learner_id.trim().is_empty() {
        return Err(LearnError::Invalid("Choose a learner to enroll.".into()));
    }
    if !valid_due(request.due_date.trim()) {
        return Err(LearnError::Invalid(
            "Enter a due date as YYYY-MM-DD.".into(),
        ));
    }
    let Some(reason) = reason_ok(&request.reason) else {
        return Err(LearnError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    Ok(serde_json::json!({
        "courseId": request.course_id.trim(),
        "courseVersion": request.course_version,
        "learnerId": request.learner_id.trim(),
        "dueDate": request.due_date.trim(),
        "reason": reason,
    })
    .to_string())
}

fn course_text(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    if (min..=max).contains(&trimmed.chars().count()) && !trimmed.contains('\0') {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn course_create_body(request: &CourseRequest) -> Result<String, LearnError> {
    let Some(title) = course_text(&request.title, 3, 160) else {
        return Err(LearnError::Invalid(
            "Give a course title of at least 3 characters.".into(),
        ));
    };
    let Some(description) = course_text(&request.description, 3, 3000) else {
        return Err(LearnError::Invalid(
            "Give a course description of at least 3 characters.".into(),
        ));
    };
    let Some(provider) = course_text(&request.provider, 2, 160) else {
        return Err(LearnError::Invalid(
            "Give a course provider of at least 2 characters.".into(),
        ));
    };
    if !(1..=9_007_199_254_740_991).contains(&request.duration_minutes) {
        return Err(LearnError::Invalid(
            "Enter a duration of at least 1 minute.".into(),
        ));
    }
    let required_for = match request.required_for.as_deref() {
        None => serde_json::Value::Null,
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                serde_json::Value::Null
            } else if (2..=120).contains(&trimmed.chars().count())
                && !trimmed.contains('\0')
            {
                serde_json::json!(trimmed)
            } else {
                return Err(LearnError::Invalid(
                    "Give a required-for code of at least 2 characters, or leave it empty.".into(),
                ));
            }
        }
    };
    Ok(serde_json::json!({
        "title": title,
        "description": description,
        "provider": provider,
        "durationMinutes": request.duration_minutes,
        "requiredFor": required_for,
    })
    .to_string())
}

fn course_change_body(change: &CourseChange) -> Result<String, LearnError> {
    if change.expected_version < 1 {
        return Err(LearnError::Invalid(
            "Refresh the course before continuing.".into(),
        ));
    }
    let Some(reason) = reason_ok(&change.reason).filter(|value| !value.contains('\0')) else {
        return Err(LearnError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    };
    Ok(serde_json::json!({
        "action": change.action.wire(),
        "expectedVersion": change.expected_version,
        "reason": reason,
    })
    .to_string())
}

fn benefit_purpose() -> &'static str {
    "Benefits eligibility at election creation"
}

fn code_text(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 120 || trimmed.contains('\0') {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn election_text(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > 256
        || trimmed
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn eligibility_target(
    query: &EligibilityQuery,
) -> Result<(String, String, String), LearnError> {
    if query.person_id.trim().is_empty() {
        return Err(LearnError::Invalid(
            "Open an enrollment before checking eligibility.".into(),
        ));
    }
    let Some(code) = code_text(&query.eligibility_code) else {
        return Err(LearnError::Invalid(
            "No benefit eligibility code is available for this enrollment.".into(),
        ));
    };
    if !valid_due(query.effective_date.trim()) {
        return Err(LearnError::Invalid(
            "Enter an effective date as YYYY-MM-DD.".into(),
        ));
    }
    Ok((
        query.person_id.trim().to_owned(),
        code,
        query.effective_date.trim().to_owned(),
    ))
}

fn benefit_body(request: &BenefitConsumption) -> Result<String, LearnError> {
    if request.person_id.trim().is_empty() {
        return Err(LearnError::Invalid(
            "Open an enrollment before continuing.".into(),
        ));
    }
    let Some(code) = code_text(&request.required_code) else {
        return Err(LearnError::Invalid(
            "No benefit eligibility code is available for this enrollment.".into(),
        ));
    };
    if !valid_due(request.effective_date.trim()) {
        return Err(LearnError::Invalid(
            "Enter an effective date as YYYY-MM-DD.".into(),
        ));
    }
    let Some(election_id) = election_text(&request.election_id) else {
        return Err(LearnError::Invalid(
            "Enter the Benefits election ID to continue.".into(),
        ));
    };
    Ok(serde_json::json!({
        "personId": request.person_id.trim(),
        "requiredCode": code,
        "effectiveDate": request.effective_date.trim(),
        "electionId": election_id,
    })
    .to_string())
}

fn metric_body(query: &ExecutiveMetricQuery) -> Result<String, LearnError> {
    const MAX_SAFE: i64 = 9_007_199_254_740_991;
    let mut body = serde_json::json!({
        "metric": query.kind.wire(),
        "breakdown": query.breakdown.wire(),
    });
    match query.kind {
        ExecutiveMetricKind::Completions => {
            if query.breakdown == MetricBreakdown::Status {
                return Err(LearnError::Invalid(
                    "Status breakdown is not available for completions.".into(),
                ));
            }
            let (Some(from), Some(to)) = (query.from_ms, query.to_ms) else {
                return Err(LearnError::Invalid(
                    "Enter From and To dates for completions.".into(),
                ));
            };
            if from >= to || !(-MAX_SAFE..=MAX_SAFE).contains(&from) || !(-MAX_SAFE..=MAX_SAFE).contains(&to) {
                return Err(LearnError::Invalid(
                    "Enter From before To for completions.".into(),
                ));
            }
            body["from"] = serde_json::json!(from);
            body["toExclusive"] = serde_json::json!(to);
        }
        ExecutiveMetricKind::OverdueRequired => {
            if query.breakdown == MetricBreakdown::Month {
                return Err(LearnError::Invalid(
                    "Month breakdown is not available for overdue learning.".into(),
                ));
            }
            if query.from_ms.is_some() || query.to_ms.is_some() {
                return Err(LearnError::Invalid(
                    "Overdue learning does not take a date range.".into(),
                ));
            }
        }
    }
    Ok(body.to_string())
}

fn metric_rows(data: &Value) -> Result<Vec<MetricRow>, LearnError> {
    let malformed = || LearnError::Unavailable("malformed learning metric response".into());
    let rows = data.as_array().ok_or_else(malformed)?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let label = req_text(row, "label").filter(|value| !value.is_empty()).ok_or_else(malformed)?;
        let value = req_text(row, "value").ok_or_else(malformed)?;
        out.push(MetricRow { label, value });
    }
    Ok(out)
}

fn consumption_of(row: &Value) -> Option<EligibilityConsumption> {
    let id = req_text(row, "id")?;
    let election_id = req_text(row, "election_id")?;
    if id.is_empty() || election_id.is_empty() {
        return None;
    }
    Some(EligibilityConsumption {
        id,
        election_id,
        purpose: req_text(row, "purpose")?,
        created_at: row
            .get("created_at")
            .and_then(Value::as_i64)
            .filter(|value| *value >= 0)?,
    })
}

fn eligibility_certificate_of(row: &Value) -> Option<EligibilityCertificate> {
    let id = req_text(row, "id")?;
    if id.is_empty() {
        return None;
    }
    let current = match row.get("current") {
        Some(Value::Bool(flag)) => *flag,
        _ => return None,
    };
    let rows = row.get("consumptions").and_then(Value::as_array)?;
    let mut consumptions = Vec::with_capacity(rows.len());
    for item in rows {
        consumptions.push(consumption_of(item)?);
    }
    Some(EligibilityCertificate {
        id,
        valid_from: req_text(row, "valid_from")?,
        expires_on: req_nullable_text(row, "expires_on")?,
        completion_kind: req_text(row, "completion_kind")?,
        current,
        consumptions,
    })
}

fn eligibility_facts_of(
    data: &Value,
    person_id: &str,
    code: &str,
    date: &str,
) -> Result<EligibilityFacts, LearnError> {
    let malformed = || LearnError::Unavailable("malformed eligibility response".into());
    let found_person = req_text(data, "person_id").ok_or_else(malformed)?;
    let found_code = req_text(data, "eligibility_code").ok_or_else(malformed)?;
    let found_date = req_text(data, "effective_date").ok_or_else(malformed)?;
    if found_person != person_id || found_code != code || found_date != date {
        return Err(LearnError::Unavailable(
            "Eligibility response did not match this learner, code and date. Check again."
                .into(),
        ));
    }
    let eligible = match data.get("eligible") {
        Some(Value::Bool(flag)) => *flag,
        _ => return Err(malformed()),
    };
    let rows = data
        .get("certificates")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if rows.is_empty() || rows.len() > 100 {
        return Err(malformed());
    }
    let mut certificates = Vec::with_capacity(rows.len());
    for row in rows {
        certificates.push(eligibility_certificate_of(row).ok_or_else(malformed)?);
    }
    Ok(EligibilityFacts {
        person_id: found_person,
        eligibility_code: found_code,
        effective_date: found_date,
        eligible,
        certificates,
    })
}

fn benefit_receipt_of(
    reply: &TransportResponse,
    request: &BenefitConsumption,
) -> Result<BenefitReceipt, LearnError> {
    let data = data_of(&reply.body)?;
    let malformed = || LearnError::Unavailable("missing benefit receipt after saving".into());
    let receipt = BenefitReceipt {
        id: req_text(&data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        certificate_id: req_text(&data, "certificateId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        election_id: req_text(&data, "electionId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        person_id: req_text(&data, "personId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        eligibility_code: req_text(&data, "eligibilityCode")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        purpose: req_text(&data, "purpose").ok_or_else(malformed)?,
        command_id: req_text(&data, "commandId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        created_at: data
            .get("createdAt")
            .and_then(Value::as_i64)
            .filter(|value| *value >= 0)
            .ok_or_else(malformed)?,
    };
    if receipt.person_id != request.person_id.trim()
        || receipt.election_id != request.election_id.trim()
        || receipt.eligibility_code != request.required_code.trim()
        || receipt.purpose != benefit_purpose()
    {
        return Err(LearnError::Unavailable(
            "Saved, but the benefit receipt did not match after saving. Check eligibility again."
                .into(),
        ));
    }
    Ok(receipt)
}

fn course_receipt(
    reply: &TransportResponse,
    status: &str,
    version: i64,
) -> Result<String, LearnError> {
    let data = data_of(&reply.body)?;
    let id = req_text(&data, "id")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| LearnError::Unavailable("missing course id after saving".into()))?;
    let receipt_status = req_text(&data, "status").ok_or_else(|| {
        LearnError::Unavailable("missing course status after saving".into())
    })?;
    let receipt_version = data
        .get("version")
        .and_then(Value::as_i64)
        .filter(|value| *value >= 1)
        .ok_or_else(|| LearnError::Unavailable("missing course version after saving".into()))?;
    if receipt_status != status || receipt_version != version {
        return Err(LearnError::Unavailable(
            "Saved, but the course receipt did not match after saving. Refresh the courses.".into(),
        ));
    }
    Ok(id)
}

fn person_of(row: &Value) -> Option<Person> {
    let id = req_text(row, "id")?;
    let name = req_text(row, "name")?;
    if id.is_empty() || name.is_empty() {
        return None;
    }
    Some(Person { id, name })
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
        version: row
            .get("version")
            .and_then(Value::as_i64)
            .filter(|value| *value >= 1)?,
        created_by: req_text(row, "created_by").filter(|value| !value.is_empty())?,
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
        created_at: row
            .get("created_at")
            .and_then(Value::as_i64)
            .filter(|value| *value >= 0)?,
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
            .and_then(Value::as_i64)
            .filter(|value| *value >= 1)?,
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
        expires_on: req_nullable_text(row, "expires_on")?,
        evidence_ref: req_text(row, "evidence_ref")?,
        source_assignment_version: row
            .get("source_assignment_version")
            .and_then(Value::as_i64)
            .filter(|value| *value >= 1)?,
        revocation_id: req_nullable_text(row, "revocation_id")?,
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
            let suffix = format!("/courses/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["LEARNING_COURSE_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let course = course_of(&data)
                .ok_or_else(|| LearnError::Unavailable("malformed course row".into()))?;
            if course.id != id {
                return Err(LearnError::Unavailable("course id mismatch".into()));
            }
            Ok(Some(course))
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
            let attendance = req_nullable_text(raw, "attendance").ok_or_else(malformed)?;
            let result_evidence =
                req_nullable_text(raw, "result_evidence").ok_or_else(malformed)?;
            let completion_reason =
                req_nullable_text(raw, "completion_reason").ok_or_else(malformed)?;
            let required_for = req_nullable_text(raw, "required_for").ok_or_else(malformed)?;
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
                Some(Value::Null) => None,
                Some(value) => Some(
                    value
                        .get("eligibilityCode")
                        .and_then(Value::as_str)
                        .filter(|code| !code.is_empty())
                        .map(str::to_owned)
                        .ok_or_else(|| {
                            LearnError::Unavailable("malformed benefit continuation".into())
                        })?,
                ),
                None => {
                    return Err(LearnError::Unavailable(
                        "missing benefit continuation in Learning detail".into(),
                    ))
                }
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
            if !valid_command_key(key) {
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

    fn revoke_certificate<'a>(
        &'a self,
        id: &'a str,
        certificate_id: &'a str,
        revocation: &'a CertificateRevocation,
        key: &'a str,
    ) -> Fut<'a, AssignmentDetail> {
        Box::pin(async move {
            self.check_record(id, "assignment id is required")?;
            self.check_record(certificate_id, "certificate id is required")?;
            let key = key.trim();
            if !valid_command_key(key) {
                return Err(LearnError::Invalid(
                    "Use a valid action key. Retry the action.".into(),
                ));
            }
            let body = revoke_body(revocation)?;
            let suffix = format!("/certificates/{}/revoke", escape(certificate_id));
            self.post(&suffix, &body, key)?;
            match self.get_assignment_detail(id).await? {
                Some(detail)
                    if detail.certificate.as_ref().is_some_and(|cert| {
                        cert.id == certificate_id && !cert.revocation_id.is_empty()
                    }) =>
                {
                    Ok(detail)
                }
                Some(_) => Err(LearnError::Unavailable(
                    "Saved, but the certificate did not become revoked after saving. Refresh the enrollment.".into(),
                )),
                None => Err(LearnError::Unavailable(
                    "Saved, but the updated enrollment could not be re-read. Refresh the enrollment.".into(),
                )),
            }
        })
    }

    fn get_workspace_access<'a>(&'a self) -> Fut<'a, WorkspaceAccess> {
        Box::pin(async move {
            let reply = self.get("/workspace")?;
            let data = data_of(&reply.body)?;
            let can_write = data
                .get("canWrite")
                .and_then(Value::as_bool)
                .ok_or_else(|| {
                    LearnError::Unavailable("missing canWrite in Learning workspace".into())
                })?;
            let can_review = data
                .get("canReview")
                .and_then(Value::as_bool)
                .ok_or_else(|| {
                    LearnError::Unavailable("missing canReview in Learning workspace".into())
                })?;
            let actor_id = req_text(&data, "actorId")
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    LearnError::Unavailable("missing actorId in Learning workspace".into())
                })?;
            let people_rows = data
                .get("people")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    LearnError::Unavailable("missing people in Learning workspace".into())
                })?;
            let mut people = Vec::with_capacity(people_rows.len());
            for row in people_rows {
                people.push(person_of(row).ok_or_else(|| {
                    LearnError::Unavailable("malformed person row".into())
                })?);
            }
            Ok(WorkspaceAccess {
                can_write,
                can_review,
                actor_id,
                people,
            })
        })
    }

    fn create_assignment<'a>(
        &'a self,
        request: &'a AssignmentRequest,
        key: &'a str,
    ) -> Fut<'a, Assignment> {
        Box::pin(async move {
            self.check_record(&request.course_id, "course id is required")?;
            let key = key.trim();
            if !valid_command_key(key) {
                return Err(LearnError::Invalid(
                    "Use a valid enrollment key. Retry enrolling.".into(),
                ));
            }
            let body = create_body(request)?;
            let reply = self.post("/assignments", &body, key)?;
            let data = data_of(&reply.body)?;
            let receipt_id = req_text(&data, "id")
                .filter(|value| !value.is_empty())
                .ok_or_else(|| LearnError::Unavailable("missing enrollment id after saving".into()))?;
            let receipt_status = req_text(&data, "status").ok_or_else(|| {
                LearnError::Unavailable("missing enrollment status after saving".into())
            })?;
            let receipt_version = data
                .get("version")
                .and_then(Value::as_i64)
                .filter(|value| *value >= 1)
                .ok_or_else(|| LearnError::Unavailable("missing enrollment version after saving".into()))?;
            if receipt_status != "assigned" || receipt_version != 1 {
                return Err(LearnError::Unavailable(
                    "Saved, but the enrollment receipt was not assigned at version 1. Refresh the course.".into(),
                ));
            }
            match self.get_assignment_detail(&receipt_id).await? {
                Some(detail)
                    if detail.assignment.id == receipt_id
                        && detail.assignment.course_id == request.course_id.trim()
                        && detail.learner_id == request.learner_id.trim()
                        && detail.assignment.due_date == request.due_date.trim()
                        && detail.assignment.state == "assigned" =>
                {
                    Ok(detail.assignment)
                }
                Some(_) => Err(LearnError::Unavailable(
                    "Saved, but the new enrollment did not match after saving. Refresh the course.".into(),
                )),
                None => Err(LearnError::Unavailable(
                    "Saved, but the new enrollment could not be re-read. Refresh the course.".into(),
                )),
            }
        })
    }

    fn create_course<'a>(
        &'a self,
        request: &'a CourseRequest,
        key: &'a str,
    ) -> Fut<'a, Course> {
        Box::pin(async move {
            let key = key.trim();
            if !valid_command_key(key) {
                return Err(LearnError::Invalid(
                    "Use a valid course key. Retry creating the course.".into(),
                ));
            }
            let body = course_create_body(request)?;
            let reply = self.post("/courses", &body, key)?;
            let id = course_receipt(&reply, "draft", 1)?;
            let required_for = request
                .required_for
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or_default();
            match self.get_course(&id).await? {
                Some(course)
                    if course.id == id
                        && course.title == request.title.trim()
                        && course.description == request.description.trim()
                        && course.provider == request.provider.trim()
                        && course.duration_min == request.duration_minutes
                        && course.required_for == required_for
                        && course.state == "draft"
                        && course.version == 1
                        && !course.created_by.is_empty() =>
                {
                    Ok(course)
                }
                Some(_) => Err(LearnError::Unavailable(
                    "Saved, but the new course did not match after saving. Refresh the courses.".into(),
                )),
                None => Err(LearnError::Unavailable(
                    "Saved, but the new course could not be re-read. Refresh the courses.".into(),
                )),
            }
        })
    }

    fn change_course<'a>(
        &'a self,
        id: &'a str,
        change: &'a CourseChange,
        key: &'a str,
    ) -> Fut<'a, Course> {
        Box::pin(async move {
            self.check_record(id, "course id is required")?;
            let key = key.trim();
            if !valid_command_key(key) {
                return Err(LearnError::Invalid(
                    "Use a valid review key. Retry reviewing the course.".into(),
                ));
            }
            let body = course_change_body(change)?;
            let suffix = format!("/courses/{}", escape(id));
            let reply = self.post(&suffix, &body, key)?;
            let receipt_id = course_receipt(
                &reply,
                change.action.status(),
                change.expected_version + 1,
            )?;
            if receipt_id != id {
                return Err(LearnError::Unavailable(
                    "Saved, but the reviewed course did not match after saving. Refresh the course.".into(),
                ));
            }
            match self.get_course(id).await? {
                Some(course)
                    if course.id == id
                        && course.state == change.action.status()
                        && course.version == change.expected_version + 1 =>
                {
                    Ok(course)
                }
                Some(_) => Err(LearnError::Unavailable(
                    "Saved, but the course review did not match after saving. Refresh the course.".into(),
                )),
                None => Err(LearnError::Unavailable(
                    "Saved, but the reviewed course could not be re-read. Refresh the course.".into(),
                )),
            }
        })
    }

    fn get_eligibility_facts<'a>(
        &'a self,
        query: &'a EligibilityQuery,
    ) -> Fut<'a, Option<EligibilityFacts>> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(LearnError::Invalid("holding slug is required".into()));
            }
            let (person_id, code, date) = eligibility_target(query)?;
            let suffix = format!(
                "/eligibility/{}?code={}&effectiveDate={}",
                escape(&person_id),
                escape(&code),
                escape(&date),
            );
            let Some(reply) = self.get_opt(&suffix, &["LEARNING_ELIGIBILITY_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(eligibility_facts_of(&data, &person_id, &code, &date)?))
        })
    }

    fn consume_benefit<'a>(
        &'a self,
        request: &'a BenefitConsumption,
        key: &'a str,
    ) -> Fut<'a, BenefitReceipt> {
        Box::pin(async move {
            self.check_record(&request.person_id, "learner id is required")?;
            let key = key.trim();
            if !valid_command_key(key) {
                return Err(LearnError::Invalid(
                    "Use a valid continuation key. Retry recording the continuation.".into(),
                ));
            }
            let body = benefit_body(request)?;
            let reply = self.post("/benefits/consumption", &body, key)?;
            benefit_receipt_of(&reply, request)
        })
    }

    fn get_executive_metric<'a>(
        &'a self,
        query: &'a ExecutiveMetricQuery,
    ) -> Fut<'a, MetricPage> {
        Box::pin(async move {
            let body = metric_body(query)?;
            let reply = self.post_read("/executive-metric", &body)?;
            let data = data_of(&reply.body)?;
            Ok(MetricPage {
                rows: metric_rows(&data)?,
            })
        })
    }
}

use std::collections::BTreeMap;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use erpx_client::{Context, Transport, TransportResponse};
use erpx_client::wire::{
    data_envelope, error_fields, escape, public_headers, text_of, valid_command_key,
};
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
    pub can_read_documents: bool,
    pub can_manage_documents: bool,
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
    pub can_read_documents: bool,
    pub can_manage_documents: bool,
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
    pub attachment_set_ids: Vec<String>,
    pub certificate_valid_from: Option<String>,
    pub certificate_expires_on: Option<String>,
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
pub struct EvidenceRow {
    pub id: String,
    pub assignment_id: Option<String>,
    pub event_version: Option<i64>,
    pub version: Option<i64>,
    pub status: String,
    pub created_at: Option<i64>,
    pub due_date: Option<String>,
    pub updated_at: Option<i64>,
    pub course_title: String,
    pub required_for: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceQuery {
    pub kind: ExecutiveMetricKind,
    pub id: String,
    pub from_ms: Option<i64>,
    pub to_ms: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceCursor {
    pub created_at: Option<i64>,
    pub due_date: Option<String>,
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceSearchQuery {
    pub kind: ExecutiveMetricKind,
    pub query: String,
    pub from_ms: Option<i64>,
    pub to_ms: Option<i64>,
    pub limit: i64,
    pub cursor: Option<EvidenceCursor>,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurchaseControl {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

pub type PurchaseControls = BTreeMap<String, PurchaseControl>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PurchasePurpose {
    NewWork,
    SettleExisting,
    History,
}

impl PurchasePurpose {
    pub fn granted(self, control: &PurchaseControl) -> bool {
        match self {
            Self::NewWork => control.new_work,
            Self::SettleExisting => control.settle_existing,
            Self::History => control.history,
        }
    }
}

pub const CAP_COURSES: &str = "learn.courses";
pub const CAP_ASSIGNMENTS: &str = "learn.assignments";
pub const CAP_RESULTS: &str = "learn.results";
pub const CAP_CERTIFICATES: &str = "learn.certificates";
pub const CAP_LEARNER_REF: &str = "people.learner-reference";

pub fn purchased(
    controls: Option<&PurchaseControls>,
    capability: &str,
    purpose: PurchasePurpose,
) -> bool {
    match controls {
        None => true,
        Some(map) => map
            .get(capability)
            .is_some_and(|control| purpose.granted(control)),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerAccount {
    pub id: String,
    pub name: String,
    pub email: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerPersonRef {
    pub id: String,
    pub legal_name: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerEngagement {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub position_id: Option<String>,
    pub level_id: Option<String>,
    pub manager_person_id: Option<String>,
    pub start_date: String,
    pub currency: String,
    pub job_title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerPlacement {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub effective_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerNamed {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerDepartment {
    pub id: String,
    pub name: String,
    pub branch_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerPosition {
    pub id: String,
    pub title: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub level_id: String,
    pub is_ceo: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerView {
    pub company_id: String,
    pub available: bool,
    pub schema_available: bool,
    pub context_key: Option<String>,
    pub account: Option<WorkerAccount>,
    pub person: Option<WorkerPersonRef>,
    pub engagement: Option<WorkerEngagement>,
    pub placement: Option<WorkerPlacement>,
    pub readiness: String,
    pub can_prepare: bool,
    pub can_link: bool,
    pub can_preview_placement: bool,
    pub can_submit_placement: bool,
    pub can_cancel_placement: bool,
    pub branches: Vec<WorkerNamed>,
    pub departments: Vec<WorkerDepartment>,
    pub levels: Vec<WorkerNamed>,
    pub positions: Vec<WorkerPosition>,
    pub managers: Vec<WorkerNamed>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct WorkerSelection {
    pub account_id: Option<String>,
    pub person_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerAccounts {
    pub company_id: String,
    pub accounts: Vec<WorkerAccount>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerPersonOption {
    pub id: String,
    pub legal_name: String,
    pub version: i64,
    pub engagement_id: String,
    pub engagement_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerPeople {
    pub company_id: String,
    pub people: Vec<WorkerPersonOption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerProfile {
    pub legal_name: String,
    pub preferred_name: String,
    pub email: String,
    pub phone: String,
    pub country_code: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub job_title: String,
    pub employment_type: String,
    pub start_date: String,
    pub currency: String,
    pub manager_person_id: Option<String>,
    pub level_id: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkerPrepare {
    Create {
        account_id: String,
        context_key: String,
        profile: WorkerProfile,
    },
    Link {
        account_id: String,
        person_id: String,
        expected_version: i64,
        expected_engagement_version: i64,
        context_key: String,
        reason: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerPlacementRequest {
    pub position_id: String,
    pub manager_person_id: Option<String>,
    pub effective_at: i64,
    pub timezone: String,
    pub reason: String,
    pub context_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerPreview {
    pub token: String,
    pub ready: bool,
    pub blockers: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerReceipt {
    pub id: String,
    pub version: Option<i64>,
    pub status: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerOutcome {
    pub receipt: WorkerReceipt,
    pub view: WorkerView,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRoleOption {
    pub assignment_id: String,
    pub assignment_version: i64,
    pub role: String,
    pub label: String,
    pub href: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRoleChoices {
    pub company_id: String,
    pub revision: i64,
    pub selected_id: Option<String>,
    pub selected_version: Option<i64>,
    pub valid: bool,
    pub options: Vec<WorkRoleOption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRoleSelected {
    pub assignment_id: String,
    pub revision: i64,
    pub href: String,
    pub company_id: String,
}

fn work_role_id_ok(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 128
}

fn work_role_href_ok(value: &str) -> bool {
    !value.is_empty()
        && value.starts_with('/')
        && !value.starts_with("//")
        && value.chars().all(|ch| ch != ' ' && !ch.is_control())
}

fn work_role_select_input_ok(
    company_id: &str,
    assignment_id: &str,
    assignment_version: i64,
    revision: i64,
) -> bool {
    work_role_id_ok(company_id)
        && work_role_id_ok(assignment_id)
        && (1..=MAX_SAFE_VERSION).contains(&assignment_version)
        && (0..MAX_SAFE_VERSION).contains(&revision)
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

pub const ASSIGNMENT_QUEUE_DEFAULT_LIMIT: usize = 100;
pub const ASSIGNMENT_QUEUE_MAX_LIMIT: usize = 200;
pub const ASSIGNMENT_QUEUE_MAX_SEARCH: usize = 120;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssignmentQueueCursor {
    pub updated_at: i64,
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssignmentQueueQuery {
    pub personal: bool,
    pub search: Option<String>,
    pub status: Option<String>,
    pub limit: usize,
    pub cursor: Option<AssignmentQueueCursor>,
}

impl Default for AssignmentQueueQuery {
    fn default() -> Self {
        Self {
            personal: false,
            search: None,
            status: None,
            limit: ASSIGNMENT_QUEUE_DEFAULT_LIMIT,
            cursor: None,
        }
    }
}

impl AssignmentQueueQuery {
    pub fn validate(&self) -> Result<(), LearnError> {
        let invalid = || {
            LearnError::Invalid("Review the assignment search before searching.".into())
        };
        if !(1..=ASSIGNMENT_QUEUE_MAX_LIMIT).contains(&self.limit) {
            return Err(invalid());
        }
        if let Some(search) = &self.search {
            if search.chars().count() > ASSIGNMENT_QUEUE_MAX_SEARCH
                || search
                    .chars()
                    .any(|value| value <= '\u{1f}' || value == '\u{7f}')
            {
                return Err(invalid());
            }
        }
        if let Some(status) = &self.status {
            if !matches!(
                status.as_str(),
                "assigned" | "in_progress" | "completed" | "waived" | "cancelled"
            ) {
                return Err(invalid());
            }
        }
        if let Some(cursor) = &self.cursor {
            if cursor.id.is_empty() || cursor.id.chars().count() > 200 {
                return Err(invalid());
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssignmentQueuePage {
    pub items: Vec<Assignment>,
    pub next: Option<AssignmentQueueCursor>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentLink {
    pub id: String,
    pub filename: String,
    pub media_type: String,
    pub bytes: Option<i64>,
    pub source_state: Option<String>,
    pub link_state: String,
    pub preview_available: bool,
    pub created_at: i64,
    pub expires_at: i64,
}

impl DocumentLink {
    pub fn ready(&self) -> bool {
        self.source_state.as_deref() == Some("available") && self.link_state == "bound"
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentSet {
    pub id: String,
    pub state: String,
    pub required_count: i64,
    pub expected_target_version: i64,
    pub links: Vec<DocumentLink>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentPage {
    pub items: Vec<DocumentSet>,
}

pub const UPLOAD_MAX_BYTES: i64 = 10 * 1024 * 1024;

#[derive(Clone, PartialEq, Eq)]
pub struct UploadFile {
    pub name: String,
    pub media_type: String,
    pub bytes: Arc<Vec<u8>>,
}

impl UploadFile {
    pub fn new(name: String, media_type: String, bytes: Vec<u8>) -> Option<Self> {
        let file = Self {
            name,
            media_type,
            bytes: Arc::new(bytes),
        };
        upload_file_ok(&file).then_some(file)
    }
}

impl fmt::Debug for UploadFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UploadFile")
            .field("name", &self.name)
            .field("media_type", &self.media_type)
            .field("bytes_len", &self.bytes.len())
            .finish()
    }
}

pub fn upload_media_type(name: &str, content_type: Option<&str>) -> Option<String> {
    const MEDIA: [&str; 6] = [
        "application/pdf",
        "image/jpeg",
        "image/png",
        "image/webp",
        "image/heic",
        "image/heif",
    ];
    if let Some(content_type) = content_type {
        let lowered = content_type.trim().to_lowercase();
        if MEDIA.contains(&lowered.as_str()) {
            return Some(lowered);
        }
    }
    let lowered = name.to_lowercase();
    let media = if lowered.ends_with(".pdf") {
        "application/pdf"
    } else if lowered.ends_with(".jpg") || lowered.ends_with(".jpeg") {
        "image/jpeg"
    } else if lowered.ends_with(".png") {
        "image/png"
    } else if lowered.ends_with(".webp") {
        "image/webp"
    } else if lowered.ends_with(".heic") {
        "image/heic"
    } else if lowered.ends_with(".heif") {
        "image/heif"
    } else {
        return None;
    };
    Some(media.to_owned())
}

pub fn upload_file_ok(file: &UploadFile) -> bool {
    let name = file.name.trim();
    !name.is_empty()
        && name.chars().count() <= 255
        && !name.chars().any(char::is_control)
        && upload_media_type(&file.name, Some(&file.media_type)).as_deref()
            == Some(file.media_type.as_str())
        && (1..=UPLOAD_MAX_BYTES as usize).contains(&file.bytes.len())
}

pub fn document_key(parts: &[&str]) -> String {
    erpx_client::wire::command_key("learn-document", parts)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentReservation {
    pub upload_intent_id: String,
    pub attachment_link_id: String,
    pub upload_url: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentUpload {
    pub upload_intent_id: String,
    pub attachment_link_id: String,
    pub source_id: String,
    pub state: String,
}

pub trait BytesTransport: Send + Sync {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<TransportResponse, String>;
}

pub struct AuthorizedBytesTransport<F>
where
    F: Fn(&str, &[(String, String)], &[u8]) -> Result<TransportResponse, String> + Send + Sync,
{
    send: F,
}

impl<F> AuthorizedBytesTransport<F>
where
    F: Fn(&str, &[(String, String)], &[u8]) -> Result<TransportResponse, String> + Send + Sync,
{
    pub fn new(send: F) -> Self {
        Self { send }
    }
}

impl<F> BytesTransport for AuthorizedBytesTransport<F>
where
    F: Fn(&str, &[(String, String)], &[u8]) -> Result<TransportResponse, String> + Send + Sync,
{
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<TransportResponse, String> {
        (self.send)(url, headers, body)
    }
}

#[cfg(target_arch = "wasm32")]
impl BytesTransport for erpx_client::Browser {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<TransportResponse, String> {
        let xhr = web_sys::XmlHttpRequest::new().map_err(xhr_text)?;
        xhr.open_with_async("PUT", url, false).map_err(xhr_text)?;
        xhr.set_with_credentials(true);
        for (name, value) in headers {
            if !name.eq_ignore_ascii_case("cookie") {
                xhr.set_request_header(name, value).map_err(xhr_text)?;
            }
        }
        let array = web_sys::js_sys::Uint8Array::new_with_length(body.len() as u32);
        array.copy_from(body);
        xhr.send_with_opt_js_u8_array(Some(&array))
            .map_err(xhr_text)?;
        Ok(TransportResponse {
            status: xhr.status().map_err(xhr_text)?,
            body: xhr.response_text().map_err(xhr_text)?.unwrap_or_default(),
        })
    }
}

#[cfg(target_arch = "wasm32")]
fn xhr_text(error: web_sys::wasm_bindgen::JsValue) -> String {
    error
        .as_string()
        .unwrap_or_else(|| "browser request failed: network unavailable".to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LearnError {
    Unauthorized,
    Forbidden,
    PackageRequired,
    NotFound,
    Conflict(String),
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for LearnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LearnError::Unauthorized => write!(f, "unauthorized"),
            LearnError::Forbidden => write!(f, "forbidden"),
            LearnError::PackageRequired => write!(f, "package required"),
            LearnError::NotFound => write!(f, "not found"),
            LearnError::Conflict(message) => write!(f, "conflict: {message}"),
            LearnError::Unavailable(message) => write!(f, "unavailable: {message}"),
            LearnError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for LearnError {}

fn encoded_path_bad(path: &str) -> bool {
    let bytes = path.as_bytes();
    let mut index = 0;
    while index + 2 < bytes.len() {
        if bytes[index] == b'%' {
            if let Ok(hex) = std::str::from_utf8(&bytes[index + 1..index + 3]) {
                if let Ok(byte) = u8::from_str_radix(hex, 16) {
                    if byte == 0x2f || byte == 0x5c || byte <= 0x1f {
                        return true;
                    }
                }
            }
        }
        index += 1;
    }
    false
}

fn strict_decoded(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = value.get(index + 1..index + 3)?;
            if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return None;
            }
            out.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn decoded_param_name(name: &str) -> String {
    let bytes = name.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (
                (bytes[index + 1] as char).to_digit(16),
                (bytes[index + 2] as char).to_digit(16),
            ) {
                out.push((high * 16 + low) as u8);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn dot_kind(segment: &str) -> u8 {
    let lowered = segment.replace("%2e", ".").replace("%2E", ".");
    match lowered.as_str() {
        "." => 1,
        ".." => 2,
        _ => 0,
    }
}

pub fn safe_return_path(value: &str) -> Option<String> {
    if value.encode_utf16().count() > 2000
        || value.contains('\\')
        || value.contains('\u{7f}')
        || value.chars().any(|character| {
            character <= ' '
                || matches!(
                    character,
                    '\u{00a0}'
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
    {
        return None;
    }
    let decoded = strict_decoded(value)?;
    if decoded.starts_with("//")
        || decoded.chars().any(|character| {
            matches!(character, '\\' | '\u{0000}'..='\u{001f}' | '\u{007f}')
        })
    {
        return None;
    }
    let before_hash = match value.split_once('#') {
        Some((head, _tail)) => head,
        None => value,
    };
    let (path, query) = match before_hash.split_once('?') {
        Some((head, tail)) => (head, Some(tail)),
        None => (before_hash, None),
    };
    if !path.starts_with('/') || path.contains('\\') || encoded_path_bad(path) {
        return None;
    }
    let parts: Vec<&str> = path.split('/').collect();
    let mut segments: Vec<&str> = Vec::new();
    for segment in parts.iter().skip(1) {
        if dot_kind(segment) != 0 {
            return None;
        }
        segments.push(segment);
    }
    if !matches!(segments.first(), Some(&"holdings") | Some(&"platform")) {
        return None;
    }
    if segments.get(1).is_none_or(|slug| slug.is_empty()) {
        return None;
    }
    let mut out = format!("/{}", segments.join("/"));
    if let Some(query) = query {
        let kept: Vec<&str> = query
            .split('&')
            .filter(|pair| !pair.is_empty())
            .filter(|pair| {
                let name = pair.split('=').next().unwrap_or_default();
                let decoded = decoded_param_name(name);
                !["code", "state", "token", "session_token", "_rsc"]
                    .iter()
                    .any(|candidate| candidate.eq_ignore_ascii_case(&decoded))
            })
            .collect();
        if !kept.is_empty() {
            out.push('?');
            out.push_str(&kept.join("&"));
        }
    }
    Some(out)
}

pub fn login_href(current: &str) -> String {
    match safe_return_path(current) {
        Some(next) => format!("/login?next={}", escape(&next)),
        None => "/login".to_owned(),
    }
}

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

    fn list_assignment_queue<'a>(
        &'a self,
        query: &'a AssignmentQueueQuery,
    ) -> Fut<'a, AssignmentQueuePage> {
        Box::pin(async move {
            query.validate()?;
            let page = self.list_assignments_personal(query.personal).await?;
            let term = query
                .search
                .as_deref()
                .map(str::trim)
                .unwrap_or("")
                .to_lowercase();
            let items = page
                .items
                .into_iter()
                .filter(|item| {
                    query
                        .status
                        .as_ref()
                        .is_none_or(|status| &item.state == status)
                        && (term.is_empty()
                            || item.course_title.to_lowercase().contains(&term)
                            || item.learner_name.to_lowercase().contains(&term))
                })
                .collect();
            Ok(AssignmentQueuePage { items, next: None })
        })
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

    fn list_course_documents<'a>(
        &'a self,
        _course_id: &'a str,
        _expected_version: i64,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            Err(LearnError::Unavailable(
                "Course documents are not available in this workspace.".into(),
            ))
        })
    }

    fn list_certificate_documents<'a>(
        &'a self,
        _assignment_id: &'a str,
        _expected_version: i64,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            Err(LearnError::Unavailable(
                "Certificate documents are not available in this workspace.".into(),
            ))
        })
    }

    fn document_upload_available<'a>(&'a self) -> Fut<'a, bool> {
        Box::pin(async move { Ok(false) })
    }

    fn document_href(&self, _link_id: &str, _preview: bool) -> Option<String> {
        None
    }

    fn add_course_document<'a>(
        &'a self,
        _file: &'a UploadFile,
        _course_id: &'a str,
        _expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            Err(LearnError::Invalid(
                "This workspace cannot add course documents.".into(),
            ))
        })
    }

    fn add_certificate_document<'a>(
        &'a self,
        _file: &'a UploadFile,
        _assignment_id: &'a str,
        _expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            Err(LearnError::Invalid(
                "This workspace cannot add certificate documents.".into(),
            ))
        })
    }

    fn bind_course_documents<'a>(
        &'a self,
        _set_id: &'a str,
        _course_id: &'a str,
        _expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            Err(LearnError::Invalid(
                "This workspace cannot bind course documents.".into(),
            ))
        })
    }

    fn bind_certificate_documents<'a>(
        &'a self,
        _set_id: &'a str,
        _assignment_id: &'a str,
        _expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            Err(LearnError::Invalid(
                "This workspace cannot bind certificate documents.".into(),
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

    fn get_evidence<'a>(&'a self, _query: &'a EvidenceQuery) -> Fut<'a, Option<EvidenceRow>> {
        Box::pin(async move {
            Err(LearnError::Unavailable(
                "Learning evidence detail is not available in this workspace.".into(),
            ))
        })
    }

    fn search_evidence<'a>(
        &'a self,
        _query: &'a EvidenceSearchQuery,
    ) -> Fut<'a, Vec<EvidenceRow>> {
        Box::pin(async move {
            Err(LearnError::Unavailable(
                "Learning evidence search is not available in this workspace.".into(),
            ))
        })
    }

    fn get_purchase_controls<'a>(&'a self) -> Fut<'a, Option<PurchaseControls>> {
        Box::pin(async move { Ok(None) })
    }

    fn get_worker_startup<'a>(
        &'a self,
        _selection: &'a WorkerSelection,
    ) -> Fut<'a, WorkerView> {
        Box::pin(async move {
            Err(LearnError::Unavailable(
                "Learning worker setup is not available in this workspace.".into(),
            ))
        })
    }

    fn list_worker_accounts<'a>(&'a self, _query: &'a str) -> Fut<'a, WorkerAccounts> {
        Box::pin(async move {
            Err(LearnError::Unavailable(
                "Eligible Company accounts are unavailable.".into(),
            ))
        })
    }

    fn list_worker_people<'a>(&'a self, _query: &'a str) -> Fut<'a, WorkerPeople> {
        Box::pin(async move {
            Err(LearnError::Unavailable(
                "Eligible employee profiles are unavailable.".into(),
            ))
        })
    }

    fn prepare_worker<'a>(
        &'a self,
        _request: &'a WorkerPrepare,
        _key: &'a str,
    ) -> Fut<'a, WorkerOutcome> {
        Box::pin(async move {
            Err(LearnError::Invalid(
                "This workspace cannot prepare learners.".into(),
            ))
        })
    }

    fn preview_worker_placement<'a>(
        &'a self,
        _person_id: &'a str,
        _request: &'a WorkerPlacementRequest,
    ) -> Fut<'a, WorkerPreview> {
        Box::pin(async move {
            Err(LearnError::Invalid(
                "This workspace cannot preview placement.".into(),
            ))
        })
    }

    fn submit_worker_placement<'a>(
        &'a self,
        _person_id: &'a str,
        _request: &'a WorkerPlacementRequest,
        _token: &'a str,
        _key: &'a str,
    ) -> Fut<'a, WorkerOutcome> {
        Box::pin(async move {
            Err(LearnError::Invalid(
                "This workspace cannot submit placement.".into(),
            ))
        })
    }

    fn cancel_worker_placement<'a>(
        &'a self,
        _person_id: &'a str,
        _case_id: &'a str,
        _expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, WorkerOutcome> {
        Box::pin(async move {
            Err(LearnError::Invalid(
                "This workspace cannot cancel placement.".into(),
            ))
        })
    }

    fn get_work_role_choices<'a>(&'a self, _company_id: &'a str) -> Fut<'a, WorkRoleChoices> {
        Box::pin(async move {
            Err(LearnError::Unavailable(
                "Work role choices are unavailable in this workspace.".into(),
            ))
        })
    }

    fn select_work_role<'a>(
        &'a self,
        _company_id: &'a str,
        _assignment_id: &'a str,
        _assignment_version: i64,
        _revision: i64,
    ) -> Fut<'a, WorkRoleSelected> {
        Box::pin(async move {
            Err(LearnError::Invalid(
                "This workspace cannot select a work role.".into(),
            ))
        })
    }
}

const CTX_HEADERS: [&str; 24] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
    "x-erpx-context-branch",
    "x-erpx-context-department",
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
    "x-erpx-context-user",
    "x-erpx-context-permissions",
    "x-erpx-context-role",
    "x-erpx-context-roles",
    "x-erpx-context-branch-id",
    "x-erpx-context-department-id",
    "x-erpx-context-actor",
    "x-erpx-context-holding",
    "x-erpx-context-session",
    "x-erpx-context-expires-at",
    "x-erpx-context-record",
    "idempotency-key",
    "content-type",
];

pub struct HttpLearnPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
    documents: Option<Arc<dyn BytesTransport>>,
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
            documents: None,
        }
    }

    pub fn with_document_transport(mut self, transport: Arc<dyn BytesTransport>) -> Self {
        self.documents = Some(transport);
        self
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut out = public_headers(&self.headers, &CTX_HEADERS);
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

    fn worker_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/people/learning-worker-startup{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn files_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get_files(&self, suffix: &str) -> Result<TransportResponse, LearnError> {
        let url = self.files_url(suffix);
        self.send_url(&url).map_err(FetchError::into_error)
    }

    fn list_documents(
        &self,
        target_type: &str,
        target_id: &str,
        purpose: &str,
        expected_version: i64,
    ) -> Result<DocumentPage, LearnError> {
        let suffix = format!(
            "/attachment-sets?targetType={}&purposeKey={}&componentKind=record&targetId={}&expectedTargetVersion={}",
            escape(target_type),
            escape(purpose),
            escape(target_id),
            expected_version,
        );
        let reply = self.get_files(&suffix)?;
        let data = data_of(&reply.body)?;
        document_page_of(&data, target_type, target_id, purpose, expected_version)
    }

    fn check_document_write(
        &self,
        target_id: &str,
        missing: &str,
        expected_version: i64,
        key: &str,
        adding: bool,
    ) -> Result<String, LearnError> {
        if target_id.trim().is_empty() {
            return Err(LearnError::Invalid(missing.into()));
        }
        self.check_record(target_id, missing)?;
        if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
            return Err(LearnError::Invalid(
                if adding {
                    "Refresh the record before adding documents."
                } else {
                    "Refresh the record before binding documents."
                }
                .into(),
            ));
        }
        let key = key.trim();
        if !valid_command_key(key) {
            return Err(LearnError::Invalid(
                "Use a valid action key. Retry the action.".into(),
            ));
        }
        Ok(key.to_owned())
    }

    fn create_document_set(
        &self,
        target_type: &str,
        target_id: &str,
        purpose: &str,
        expected_version: i64,
        key: &str,
    ) -> Result<String, LearnError> {
        let body = serde_json::json!({
            "targetType": target_type,
            "targetId": target_id.trim(),
            "componentKind": "record",
            "purposeKey": purpose,
            "expectedTargetVersion": expected_version,
        });
        let url = self.files_url("/attachment-sets");
        let reply = self.send_post_url(&url, &body.to_string(), Some(key))?;
        created_set_id_of(
            &data_of(&reply.body)?,
            target_type,
            target_id.trim(),
            purpose,
            expected_version,
        )
    }

    fn reserve_document_file(
        &self,
        set_id: &str,
        file: &UploadFile,
        key: &str,
    ) -> Result<DocumentReservation, LearnError> {
        let body = serde_json::json!({
            "filename": file.name.trim(),
            "mediaType": file.media_type,
            "bytes": file.bytes.len() as i64,
        });
        let url = self.files_url(&format!("/attachment-sets/{}/files", escape(set_id)));
        let reply = self.send_post_url(&url, &body.to_string(), Some(key))?;
        reservation_of(&data_of(&reply.body)?)
    }

    fn document_upload_url_for(
        &self,
        reservation: &DocumentReservation,
    ) -> Result<String, LearnError> {
        let malformed = || LearnError::Unavailable("malformed document response".into());
        let expected = format!(
            "/api/v1/holdings/{}/uploads/{}/content",
            escape(&self.slug),
            escape(&reservation.upload_intent_id)
        );
        if reservation.upload_url == expected {
            return Ok(format!("{}{expected}", self.base));
        }
        if reservation
            .upload_url
            .strip_prefix(self.base.as_str())
            .is_some_and(|path| path == expected)
        {
            return Ok(reservation.upload_url.clone());
        }
        Err(malformed())
    }

    fn upload_document_bytes(
        &self,
        reservation: &DocumentReservation,
        file: &UploadFile,
    ) -> Result<DocumentUpload, LearnError> {
        let transport = self.documents.as_ref().ok_or_else(|| {
            LearnError::Invalid("Adding documents is not available in this workspace.".into())
        })?;
        let url = self.document_upload_url_for(reservation)?;
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("content-type")
                && !name.eq_ignore_ascii_case("content-length")
                && !name.eq_ignore_ascii_case("idempotency-key")
        });
        headers.push(("content-type".to_owned(), file.media_type.clone()));
        headers.push((
            "content-length".to_owned(),
            file.bytes.len().to_string(),
        ));
        let reply = transport
            .put_bytes(&url, &headers, &file.bytes)
            .map_err(FetchError::Transport)
            .map_err(FetchError::into_error)?;
        if !(200..300).contains(&reply.status) {
            let (code, message) = error_fields(&reply.body);
            return Err(FetchError::Http {
                status: reply.status,
                code,
                message: message.unwrap_or_else(|| format!("http {}", reply.status)),
            }
            .into_error());
        }
        upload_of(&data_of(&reply.body)?, reservation)
    }

    fn add_document(
        &self,
        target_type: &str,
        target_id: &str,
        purpose: &str,
        expected_version: i64,
        file: &UploadFile,
        key: &str,
    ) -> Result<DocumentPage, LearnError> {
        let missing = if target_type == "learning_course" {
            "course id is required"
        } else {
            "assignment id is required"
        };
        let key = self.check_document_write(target_id, missing, expected_version, key, true)?;
        if !upload_file_ok(file) {
            return Err(LearnError::Invalid(
                "Select a document between 1 byte and 10 MB.".into(),
            ));
        }
        if self.documents.is_none() {
            return Err(LearnError::Invalid(
                "Adding documents is not available in this workspace.".into(),
            ));
        }
        let target_id = target_id.trim();
        let page = self.list_documents(target_type, target_id, purpose, expected_version)?;
        let set_id = match page.items.iter().find(|set| set.state == "draft") {
            Some(set) => set.id.clone(),
            None => {
                let version = expected_version.to_string();
                let create_key = document_key(&[
                    "create",
                    target_type,
                    target_id,
                    purpose,
                    version.as_str(),
                    key.as_str(),
                ]);
                self.create_document_set(
                    target_type,
                    target_id,
                    purpose,
                    expected_version,
                    &create_key,
                )?
            }
        };
        let len = file.bytes.len().to_string();
        let reserve_key = document_key(&[
            "reserve",
            set_id.as_str(),
            file.name.trim(),
            len.as_str(),
            key.as_str(),
        ]);
        let reservation = self.reserve_document_file(&set_id, file, &reserve_key)?;
        let upload = self.upload_document_bytes(&reservation, file)?;
        let page = self
            .list_documents(target_type, target_id, purpose, expected_version)
            .map_err(|error| {
                saved_but(
                    error,
                    "Saved, but the uploaded document could not be re-read. Refresh the documents.",
                )
            })?;
        let appeared = page.items.iter().any(|set| {
            set.id == set_id
                && set.links.iter().any(|link| {
                    link.id == reservation.attachment_link_id
                        && link.filename == file.name.trim()
                        && link.media_type == file.media_type
                        && link.bytes == Some(file.bytes.len() as i64)
                        && (link.source_state.as_deref() == Some(upload.state.as_str())
                            || link.source_state.as_deref() == Some("available"))
                })
        });
        if !appeared {
            return Err(LearnError::Unavailable(
                "The uploaded document did not appear after saving. Refresh the documents."
                    .into(),
            ));
        }
        Ok(page)
    }

    fn bind_document(
        &self,
        target_type: &str,
        target_id: &str,
        purpose: &str,
        expected_version: i64,
        set_id: &str,
        key: &str,
    ) -> Result<DocumentPage, LearnError> {
        let missing = if target_type == "learning_course" {
            "course id is required"
        } else {
            "assignment id is required"
        };
        let key = self.check_document_write(target_id, missing, expected_version, key, false)?;
        if !doc_id(set_id) {
            return Err(LearnError::Invalid("document set is required".into()));
        }
        let target_id = target_id.trim();
        let page = self.list_documents(target_type, target_id, purpose, expected_version)?;
        let set = page
            .items
            .iter()
            .find(|item| item.id == set_id)
            .ok_or_else(|| {
                LearnError::Unavailable("The document set is no longer available.".into())
            })?;
        let bound = set.state == "bound"
            && !set.links.is_empty()
            && set.links.iter().all(|link| link.ready());
        if bound {
            return Ok(page);
        }
        if set.state != "draft"
            || set.links.is_empty()
            || !set.links.iter().all(|link| {
                !matches!(link.link_state.as_str(), "withdrawn" | "expired")
                    && link.source_state.as_deref() == Some("available")
            })
        {
            return Err(LearnError::Invalid(
                "Wait for every selected file to pass its security scan.".into(),
            ));
        }
        let link_ids: Vec<String> = set.links.iter().map(|link| link.id.clone()).collect();
        let body = serde_json::json!({ "expectedTargetVersion": expected_version });
        let url = self.files_url(&format!("/attachment-sets/{}/bind", escape(set_id)));
        let reply = self.send_post_url(&url, &body.to_string(), Some(&key))?;
        bind_manifest_ok(&data_of(&reply.body)?, set_id, purpose, &link_ids)?;
        let page = self
            .list_documents(target_type, target_id, purpose, expected_version)
            .map_err(|error| {
                saved_but(
                    error,
                    "Saved, but the bound documents could not be re-read. Refresh the documents.",
                )
            })?;
        let bound = page.items.iter().any(|item| {
            item.id == set_id
                && item.state == "bound"
                && !item.links.is_empty()
                && item.links.iter().all(|link| link.ready())
        });
        if !bound {
            return Err(LearnError::Unavailable(
                "The bound documents did not appear after saving. Refresh the documents."
                    .into(),
            ));
        }
        Ok(page)
    }

    fn send_url(&self, url: &str) -> Result<TransportResponse, FetchError> {
        if self.slug.is_empty() {
            return Err(FetchError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(url, &self.send_headers())
            .map_err(FetchError::Transport)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        let (code, message) = error_fields(&reply.body);
        Err(FetchError::Http {
            status,
            code,
            message: message.unwrap_or_else(|| format!("http {status}")),
        })
    }

    fn send(&self, suffix: &str) -> Result<TransportResponse, FetchError> {
        let url = self.url(suffix);
        self.send_url(&url)
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, LearnError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn worker_get(&self, suffix: &str) -> Result<TransportResponse, LearnError> {
        let url = self.worker_url(suffix);
        self.send_url(&url).map_err(FetchError::into_error)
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

    fn post_evidence(&self, suffix: &str, body: &str) -> Result<TransportResponse, LearnError> {
        if self.slug.is_empty() {
            return Err(LearnError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        let url = self.url(suffix);
        let reply = self
            .transport
            .post(&url, &headers, body)
            .map_err(FetchError::Transport)
            .map_err(FetchError::into_error)?;
        if !(200..300).contains(&reply.status) {
            let (code, message) = error_fields(&reply.body);
            return Err(FetchError::Http {
                status: reply.status,
                code,
                message: message.unwrap_or_else(|| format!("http {}", reply.status)),
            }
            .into_error());
        }
        Ok(reply)
    }

    fn post(&self, suffix: &str, body: &str, key: &str) -> Result<TransportResponse, LearnError> {
        self.send_post(suffix, body, Some(key))
    }

    fn worker_post_read(
        &self,
        suffix: &str,
        body: &str,
    ) -> Result<TransportResponse, LearnError> {
        let url = self.worker_url(suffix);
        self.send_post_url(&url, body, None)
    }

    fn worker_post(
        &self,
        suffix: &str,
        body: &str,
        key: &str,
    ) -> Result<TransportResponse, LearnError> {
        let url = self.worker_url(suffix);
        self.send_post_url(&url, body, Some(key))
    }

    fn send_post(
        &self,
        suffix: &str,
        body: &str,
        key: Option<&str>,
    ) -> Result<TransportResponse, LearnError> {
        let url = self.url(suffix);
        self.send_post_url(&url, body, key)
    }

    fn send_post_url(
        &self,
        url: &str,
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
            .post(url, &headers, body)
            .map_err(FetchError::Transport)
            .map_err(FetchError::into_error)?;
        if !(200..300).contains(&reply.status) {
            let (code, message) = error_fields(&reply.body);
            return Err(FetchError::Http {
                status: reply.status,
                code,
                message: message.unwrap_or_else(|| format!("http {}", reply.status)),
            }
            .into_error());
        }
        data_of(&reply.body)?;
        Ok(reply)
    }

    fn check_record(&self, id: &str, missing: &str) -> Result<(), LearnError> {
        if id.trim().is_empty() {
            return Err(LearnError::Invalid(missing.into()));
        }
        if self.slug.is_empty() {
            return Err(LearnError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }

    fn role_headers(&self, company_id: &str) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = self
            .send_headers()
            .into_iter()
            .filter(|(name, _)| {
                !name.to_ascii_lowercase().starts_with("x-erpx-context-")
                    && !name.to_ascii_lowercase().starts_with("x-erpx-workspace-")
                    && !name.eq_ignore_ascii_case("x-erpx-requested-company")
                    && !name.eq_ignore_ascii_case("content-type")
                    && !name.eq_ignore_ascii_case("origin")
            })
            .collect();
        out.push(("x-erpx-context-company".to_owned(), company_id.to_owned()));
        out.push((
            "x-erpx-requested-company".to_owned(),
            company_id.to_owned(),
        ));
        out
    }

    fn role_origin(&self) -> Option<String> {
        let (scheme, rest) = self.base.split_once("://")?;
        if scheme.is_empty() {
            return None;
        }
        let authority = rest.split('/').next()?;
        if authority.is_empty() {
            None
        } else {
            Some(format!("{scheme}://{authority}"))
        }
    }

    fn check_role_scope(&self, company_id: &str) -> Result<(), LearnError> {
        if self.slug.is_empty() {
            return Err(LearnError::Invalid("holding slug is required".into()));
        }
        if !work_role_id_ok(company_id) {
            return Err(LearnError::Invalid("company id is required".into()));
        }
        Ok(())
    }

    fn role_reply(&self, reply: TransportResponse) -> Result<TransportResponse, LearnError> {
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        let (code, message) = error_fields(&reply.body);
        Err(FetchError::Http {
            status,
            code,
            message: message.unwrap_or_else(|| format!("http {status}")),
        }
        .into_error())
    }

    fn get_work_roles(&self, company_id: &str) -> Result<TransportResponse, LearnError> {
        self.check_role_scope(company_id)?;
        let url = self.files_url("/assignments/active");
        let reply = self
            .transport
            .get(&url, &self.role_headers(company_id))
            .map_err(FetchError::Transport)
            .map_err(FetchError::into_error)?;
        self.role_reply(reply)
    }

    fn post_work_role(
        &self,
        company_id: &str,
        body: &str,
    ) -> Result<TransportResponse, LearnError> {
        self.check_role_scope(company_id)?;
        let mut headers = self.role_headers(company_id);
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        if let Some(origin) = self.role_origin() {
            headers.push(("origin".to_owned(), origin));
        }
        let url = self.files_url("/assignments/active");
        let reply = self
            .transport
            .post(&url, &headers, body)
            .map_err(FetchError::Transport)
            .map_err(FetchError::into_error)?;
        self.role_reply(reply)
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
                code: Some(code), ..
            } if code == "PACKAGE_REQUIRED" || code == "LEARNING_PURCHASE_REQUIRED" => {
                LearnError::PackageRequired
            }
            FetchError::Http {
                code: Some(code), ..
            } if code == "UNAUTHENTICATED" || code == "SESSION_EXPIRED" => {
                LearnError::Unauthorized
            }
            FetchError::Http {
                status, message, ..
            } => match status {
                401 => LearnError::Unauthorized,
                403 => LearnError::Forbidden,
                404 => LearnError::NotFound,
                409 => LearnError::Conflict(message),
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
    if change.attachment_set_ids.len() > 20
        || change
            .attachment_set_ids
            .iter()
            .any(|id| !doc_id(id))
    {
        return Err(LearnError::Invalid(
            "Attach up to 20 valid evidence files.".into(),
        ));
    }
    let cert_from = change
        .certificate_valid_from
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let cert_until = change
        .certificate_expires_on
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if cert_from.is_some_and(|value| !valid_due(value))
        || cert_until.is_some_and(|value| !valid_due(value))
        || matches!((cert_from, cert_until), (Some(from), Some(until)) if until < from)
    {
        return Err(LearnError::Invalid(
            "Certificate dates must be valid, with the end on or after the start.".into(),
        ));
    }
    let mut body = serde_json::json!({
        "action": change.action.wire(),
        "expectedVersion": change.expected_version,
        "reason": reason,
        "attachmentSetIds": change.attachment_set_ids,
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
            if let Some(from) = cert_from {
                body["certificateValidFrom"] = serde_json::json!(from);
            }
            if let Some(until) = cert_until {
                body["certificateExpiresOn"] = serde_json::json!(until);
            }
        }
        AssignmentAction::Waive => {
            if change.attendance.is_some()
                || change.score_bps.is_some()
                || change.evidence.is_some()
                || cert_from.is_some()
                || cert_until.is_some()
            {
                return Err(LearnError::Invalid(
                    "Waiving does not take attendance, score, evidence or certificate dates."
                        .into(),
                ));
            }
        }
        AssignmentAction::Start | AssignmentAction::Cancel => {
            if change.attendance.is_some()
                || change.score_bps.is_some()
                || change.evidence.is_some()
                || !change.attachment_set_ids.is_empty()
                || cert_from.is_some()
                || cert_until.is_some()
            {
                return Err(LearnError::Invalid(
                    "This action does not take attendance, score, evidence or certificate dates."
                        .into(),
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
    if !(1..=MAX_SAFE_VERSION).contains(&change.expected_version) {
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

const MAX_SAFE_MS: i64 = 9_007_199_254_740_991;

fn evidence_date_shape(value: &str) -> bool {
    value.chars().count() == 10
        && value.as_bytes().get(4) == Some(&b'-')
        && value.as_bytes().get(7) == Some(&b'-')
        && value
            .bytes()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
}

fn evidence_range(
    kind: ExecutiveMetricKind,
    from_ms: Option<i64>,
    to_ms: Option<i64>,
) -> Result<(), LearnError> {
    match kind {
        ExecutiveMetricKind::Completions => {
            let (Some(from), Some(to)) = (from_ms, to_ms) else {
                return Err(LearnError::Invalid(
                    "Enter From and To dates for completions evidence.".into(),
                ));
            };
            if from >= to
                || !(-MAX_SAFE_MS..=MAX_SAFE_MS).contains(&from)
                || !(-MAX_SAFE_MS..=MAX_SAFE_MS).contains(&to)
            {
                return Err(LearnError::Invalid(
                    "Enter From before To for completions evidence.".into(),
                ));
            }
            Ok(())
        }
        ExecutiveMetricKind::OverdueRequired => {
            if from_ms.is_some() || to_ms.is_some() {
                return Err(LearnError::Invalid(
                    "Overdue evidence does not take a date range.".into(),
                ));
            }
            Ok(())
        }
    }
}

fn evidence_body(query: &EvidenceQuery) -> Result<String, LearnError> {
    let id = query.id.trim();
    if id.is_empty() || id.chars().count() > 200 {
        return Err(LearnError::Invalid(
            "Give one bounded evidence id.".into(),
        ));
    }
    evidence_range(query.kind, query.from_ms, query.to_ms)?;
    let mut body = serde_json::json!({
        "kind": query.kind.wire(),
        "id": id,
    });
    if let ExecutiveMetricKind::Completions = query.kind {
        body["from"] = serde_json::json!(query.from_ms);
        body["toExclusive"] = serde_json::json!(query.to_ms);
    }
    Ok(body.to_string())
}

fn evidence_search_body(query: &EvidenceSearchQuery) -> Result<String, LearnError> {
    let text = query.query.trim();
    if text.chars().count() > 100 {
        return Err(LearnError::Invalid(
            "Keep the evidence search to 100 characters.".into(),
        ));
    }
    if !(1..=50).contains(&query.limit) {
        return Err(LearnError::Invalid(
            "Evidence search takes between 1 and 50 rows.".into(),
        ));
    }
    evidence_range(query.kind, query.from_ms, query.to_ms)?;
    if let Some(cursor) = &query.cursor {
        if cursor.id.is_empty() || cursor.id.chars().count() > 200 {
            return Err(LearnError::Invalid(
                "Evidence page cursor needs one bounded id.".into(),
            ));
        }
        let bad = match query.kind {
            ExecutiveMetricKind::Completions => {
                cursor.created_at.is_none() || cursor.due_date.is_some()
            }
            ExecutiveMetricKind::OverdueRequired => {
                cursor.created_at.is_some()
                    || !cursor
                        .due_date
                        .as_deref()
                        .is_some_and(evidence_date_shape)
            }
        };
        if bad {
            return Err(LearnError::Invalid(
                "Evidence page cursor does not match this evidence kind.".into(),
            ));
        }
    }
    let mut body = serde_json::json!({
        "kind": query.kind.wire(),
        "query": text,
        "limit": query.limit,
    });
    if let ExecutiveMetricKind::Completions = query.kind {
        body["from"] = serde_json::json!(query.from_ms);
        body["toExclusive"] = serde_json::json!(query.to_ms);
    }
    if let Some(cursor) = &query.cursor {
        body["cursor"] = serde_json::json!({
            "createdAt": cursor.created_at,
            "dueDate": cursor.due_date,
            "id": cursor.id,
        });
    }
    Ok(body.to_string())
}

fn ev_opt_text(row: &Value, key: &str, max: usize) -> Option<Option<String>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(text)) if text.chars().count() <= max => Some(Some(text.clone())),
        _ => None,
    }
}

fn ev_opt_int(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(value) => value
            .as_i64()
            .filter(|found| (0..=9_007_199_254_740_991).contains(found))
            .map(Some),
    }
}

fn evidence_row_of(row: &Value) -> Option<EvidenceRow> {
    let id = req_text(row, "id")?;
    let status = req_text(row, "status")?;
    let course_title = req_text(row, "course_title")?;
    if id.is_empty()
        || id.chars().count() > 200
        || status.is_empty()
        || status.chars().count() > 200
        || course_title.is_empty()
        || course_title.chars().count() > 2000
    {
        return None;
    }
    let due_date = ev_opt_text(row, "due_date", 10)?;
    if due_date
        .as_deref()
        .is_some_and(|due| !evidence_date_shape(due))
    {
        return None;
    }
    Some(EvidenceRow {
        id,
        assignment_id: ev_opt_text(row, "assignment_id", 200)?.filter(|v| !v.is_empty()),
        event_version: ev_opt_int(row, "event_version")?,
        version: ev_opt_int(row, "version")?,
        status,
        created_at: ev_opt_int(row, "created_at")?,
        due_date,
        updated_at: ev_opt_int(row, "updated_at")?,
        course_title,
        required_for: ev_opt_text(row, "required_for", 2000)?,
    })
}

fn evidence_root(body: &str) -> Result<Value, LearnError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| LearnError::Unavailable(error.to_string()))?;
    if let Some(data) = root.get("data") {
        if data.get("row").is_some() || data.get("rows").is_some() {
            return Ok(data.clone());
        }
    }
    Ok(root)
}

fn evidence_one_of(root: &Value) -> Result<Option<EvidenceRow>, LearnError> {
    let malformed = || LearnError::Unavailable("malformed learning evidence response".into());
    match root.get("row") {
        Some(Value::Null) => Ok(None),
        Some(row) => evidence_row_of(row).map(Some).ok_or_else(malformed),
        None => Err(malformed()),
    }
}

fn evidence_as_of(root: &Value) -> Result<Option<String>, LearnError> {
    match root.get("as_of") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if valid_due(text) => Ok(Some(text.clone())),
        _ => Err(LearnError::Unavailable(
            "malformed learning evidence response".into(),
        )),
    }
}

fn overdue_due(due_date: &str, as_of: &str) -> bool {
    due_date < as_of
}

fn evidence_rows_of(
    root: &Value,
    query: &EvidenceSearchQuery,
) -> Result<Vec<EvidenceRow>, LearnError> {
    let malformed = || LearnError::Unavailable("malformed learning evidence response".into());
    let as_of = evidence_as_of(root)?;
    let rows = root
        .get("rows")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if rows.len() as i64 > query.limit + 1 {
        return Err(malformed());
    }
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let parsed = evidence_row_of(row).ok_or_else(malformed)?;
        if !evidence_row_scoped(query, &parsed)
            || out
                .last()
                .is_some_and(|prev| !evidence_row_after(query.kind, prev, &parsed))
        {
            return Err(malformed());
        }
        if query.kind == ExecutiveMetricKind::OverdueRequired {
            if let Some(as_of) = &as_of {
                let past_due = parsed
                    .due_date
                    .as_deref()
                    .is_some_and(|due| overdue_due(due, as_of));
                if !past_due {
                    return Err(malformed());
                }
            }
        }
        out.push(parsed);
    }
    Ok(out)
}

fn evidence_utc_date(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let doe = shifted - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}-{day:02}")
}

fn evidence_row_scoped(query: &EvidenceSearchQuery, row: &EvidenceRow) -> bool {
    let needle = query.query.trim().to_lowercase();
    match query.kind {
        ExecutiveMetricKind::Completions => {
            let Some(created_at) = row.created_at else {
                return false;
            };
            row.status == "completed"
                && row.assignment_id.is_some()
                && row.event_version.is_some()
                && row.version.is_none()
                && row.due_date.is_none()
                && row.updated_at.is_none()
                && row.required_for.is_none()
                && query.from_ms.is_some_and(|from| from <= created_at)
                && query.to_ms.is_some_and(|to| created_at < to)
                && (needle.is_empty()
                    || row.course_title.to_lowercase().contains(&needle)
                    || evidence_utc_date(created_at).contains(&needle))
                && query.cursor.as_ref().map_or(true, |cursor| {
                    cursor.created_at.is_some_and(|at| {
                        created_at < at || (created_at == at && row.id < cursor.id)
                    })
                })
        }
        ExecutiveMetricKind::OverdueRequired => {
            let Some(due_date) = &row.due_date else {
                return false;
            };
            matches!(row.status.as_str(), "assigned" | "in_progress")
                && row.assignment_id.is_none()
                && row.event_version.is_none()
                && row.version.is_some()
                && row.created_at.is_none()
                && row.required_for.is_some()
                && (needle.is_empty()
                    || row.course_title.to_lowercase().contains(&needle)
                    || row.status.to_lowercase().contains(&needle)
                    || due_date.contains(&needle)
                    || row.required_for
                        .as_deref()
                        .is_some_and(|value| value.to_lowercase().contains(&needle)))
                && query.cursor.as_ref().map_or(true, |cursor| {
                    cursor.due_date.as_deref().is_some_and(|at| {
                        due_date.as_str() > at
                            || (due_date.as_str() == at && row.id > cursor.id)
                    })
                })
        }
    }
}

fn evidence_row_after(kind: ExecutiveMetricKind, prev: &EvidenceRow, row: &EvidenceRow) -> bool {
    match kind {
        ExecutiveMetricKind::Completions => match (prev.created_at, row.created_at) {
            (Some(before), Some(after)) => before > after || (before == after && prev.id > row.id),
            _ => false,
        },
        ExecutiveMetricKind::OverdueRequired => match (&prev.due_date, &row.due_date) {
            (Some(before), Some(after)) => before < after || (before == after && prev.id < row.id),
            _ => false,
        },
    }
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
            .filter(|value| (0..=MAX_SAFE_VERSION).contains(value))?,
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
            .filter(|value| (0..=MAX_SAFE_VERSION).contains(value))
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
    text_of(row, key).map(str::to_owned)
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

fn doc_flags(row: &Value, read_key: &str, manage_key: &str) -> Option<(bool, bool)> {
    let manage = match row.get(manage_key) {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(_) => return None,
    };
    let read = match row.get(read_key) {
        None | Some(Value::Null) => manage,
        Some(Value::Bool(flag)) => *flag,
        Some(_) => return None,
    };
    Some((read, manage))
}

fn course_of(row: &Value) -> Option<Course> {
    let id = req_text(row, "id")?;
    let title = req_text(row, "title")?;
    if id.is_empty() || title.is_empty() {
        return None;
    }
    let (can_read_documents, can_manage_documents) =
        doc_flags(row, "can_read_documents", "can_manage_documents")?;
    Some(Course {
        id,
        title,
        description: req_text(row, "description")?,
        provider: req_text(row, "provider")?,
        duration_min: row
            .get("duration_minutes")
            .and_then(Value::as_i64)
            .filter(|value| (1..=MAX_SAFE_VERSION).contains(value))?,
        required_for: req_nullable_text(row, "required_for")?,
        state: req_text(row, "status")?,
        version: row
            .get("version")
            .and_then(Value::as_i64)
            .filter(|value| (1..=MAX_SAFE_VERSION).contains(value))?,
        created_by: req_text(row, "created_by").filter(|value| !value.is_empty())?,
        can_read_documents,
        can_manage_documents,
    })
}

fn assignment_of(row: &Value) -> Option<Assignment> {
    let id = req_text(row, "id")?;
    let course_title = req_text(row, "course_title")?;
    if id.is_empty() || course_title.is_empty() {
        return None;
    }
    let score_bps = req_nullable_int(row, "score_bps")?;
    if score_bps.is_some_and(|value| !(0..=10_000).contains(&value)) {
        return None;
    }
    Some(Assignment {
        id,
        course_id: req_text(row, "course_id")?,
        course_title,
        learner_name: req_nullable_text(row, "learner_name")?,
        due_date: req_text(row, "due_date")?,
        state: req_text(row, "status")?,
        score_bps,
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
            .filter(|value| (0..=MAX_SAFE_VERSION).contains(value))?,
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
            .filter(|value| (1..=MAX_SAFE_VERSION).contains(value))?,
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
            .filter(|value| (1..=MAX_SAFE_VERSION).contains(value))?,
        revocation_id: req_nullable_text(row, "revocation_id")?,
    })
}

const MAX_SAFE_VERSION: i64 = 9_007_199_254_740_991;

fn doc_bounded(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.chars().count() <= max
        && !value.chars().any(char::is_control)
}

fn doc_id(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= 200
        && !value.chars().any(char::is_control)
}

fn doc_opt_text(row: &Value, key: &str, max: usize) -> Option<Option<String>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(Value::String(text)) if doc_bounded(text, max) => Some(Some(text.clone())),
        _ => None,
    }
}

fn doc_opt_int(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(value) => value
            .as_i64()
            .filter(|found| (0..=MAX_SAFE_VERSION).contains(found))
            .map(Some),
        None => None,
    }
}

fn document_link_of(row: &Value) -> Option<DocumentLink> {
    let id = req_text(row, "id")?;
    let filename = req_text(row, "filename")?;
    let media_type = req_text(row, "mediaType")?;
    let link_state = req_text(row, "linkState")?;
    if !doc_id(&id)
        || !doc_bounded(&filename, 255)
        || !doc_bounded(&media_type, 100)
        || !doc_bounded(&link_state, 64)
    {
        return None;
    }
    Some(DocumentLink {
        id,
        filename,
        media_type,
        bytes: doc_opt_int(row, "bytes")?,
        source_state: doc_opt_text(row, "sourceState", 64)?,
        link_state,
        preview_available: row.get("previewAvailable").and_then(Value::as_bool)?,
        created_at: row
            .get("createdAt")
            .and_then(Value::as_i64)
            .filter(|value| (0..=MAX_SAFE_VERSION).contains(value))?,
        expires_at: row
            .get("expiresAt")
            .and_then(Value::as_i64)
            .filter(|value| (0..=MAX_SAFE_VERSION).contains(value))?,
    })
}

fn document_set_of(
    row: &Value,
    target_type: &str,
    target_id: &str,
    purpose: &str,
    expected_version: i64,
) -> Option<DocumentSet> {
    let id = req_text(row, "id")?;
    let state = req_text(row, "state")?;
    if !doc_id(&id)
        || !doc_bounded(&state, 32)
        || req_text(row, "targetType").as_deref() != Some(target_type)
        || req_text(row, "targetId").as_deref() != Some(target_id)
        || req_text(row, "componentKind").as_deref() != Some("record")
        || req_text(row, "purposeKey").as_deref() != Some(purpose)
    {
        return None;
    }
    let version = row
        .get("expectedTargetVersion")
        .and_then(Value::as_i64)
        .filter(|value| *value == expected_version)?;
    let links = match row.get("links") {
        Some(Value::Array(rows)) if rows.len() <= 100 => {
            rows.iter().map(document_link_of).collect::<Option<Vec<_>>>()?
        }
        _ => return None,
    };
    let mut seen = std::collections::BTreeSet::new();
    if links.iter().any(|link| !seen.insert(link.id.clone())) {
        return None;
    }
    Some(DocumentSet {
        id,
        state,
        required_count: row
            .get("requiredCount")
            .and_then(Value::as_i64)
            .filter(|value| (0..=MAX_SAFE_VERSION).contains(value))?,
        expected_target_version: version,
        links,
    })
}

fn document_page_of(
    data: &Value,
    target_type: &str,
    target_id: &str,
    purpose: &str,
    expected_version: i64,
) -> Result<DocumentPage, LearnError> {
    let malformed = || LearnError::Unavailable("malformed document response".into());
    let rows = data.as_array().ok_or_else(malformed)?;
    if rows.len() > 20 {
        return Err(malformed());
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let set =
            document_set_of(row, target_type, target_id, purpose, expected_version)
                .ok_or_else(malformed)?;
        if !seen.insert(set.id.clone()) {
            return Err(malformed());
        }
        items.push(set);
    }
    Ok(DocumentPage { items })
}

fn created_set_id_of(
    data: &Value,
    target_type: &str,
    target_id: &str,
    purpose: &str,
    expected_version: i64,
) -> Result<String, LearnError> {
    let malformed = || LearnError::Unavailable("malformed document response".into());
    let id = req_text(data, "id").filter(|value| doc_id(value)).ok_or_else(malformed)?;
    if req_text(data, "targetType").as_deref() != Some(target_type)
        || req_text(data, "targetId").as_deref() != Some(target_id)
        || req_text(data, "componentKind").as_deref() != Some("record")
        || req_text(data, "purposeKey").as_deref() != Some(purpose)
        || data
            .get("expectedTargetVersion")
            .and_then(Value::as_i64)
            .filter(|value| *value == expected_version)
            .is_none()
        || req_text(data, "state").as_deref() != Some("draft")
    {
        return Err(malformed());
    }
    Ok(id)
}

fn reservation_of(data: &Value) -> Result<DocumentReservation, LearnError> {
    let malformed = || LearnError::Unavailable("malformed document response".into());
    Ok(DocumentReservation {
        upload_intent_id: req_text(data, "uploadIntentId")
            .filter(|value| doc_id(value))
            .ok_or_else(malformed)?,
        attachment_link_id: req_text(data, "attachmentLinkId")
            .filter(|value| doc_id(value))
            .ok_or_else(malformed)?,
        upload_url: req_text(data, "uploadUrl")
            .filter(|value| doc_bounded(value, 2048))
            .ok_or_else(malformed)?,
        expires_at: data
            .get("expiresAt")
            .and_then(Value::as_i64)
            .filter(|value| (0..=MAX_SAFE_VERSION).contains(value))
            .ok_or_else(malformed)?,
    })
}

fn upload_of(
    data: &Value,
    reservation: &DocumentReservation,
) -> Result<DocumentUpload, LearnError> {
    let malformed = || LearnError::Unavailable("malformed document response".into());
    let upload = DocumentUpload {
        upload_intent_id: req_text(data, "uploadIntentId").ok_or_else(malformed)?,
        attachment_link_id: req_text(data, "attachmentLinkId").ok_or_else(malformed)?,
        source_id: req_text(data, "sourceId")
            .filter(|value| doc_id(value))
            .ok_or_else(malformed)?,
        state: req_text(data, "state")
            .filter(|value| doc_bounded(value, 64))
            .ok_or_else(malformed)?,
    };
    if upload.upload_intent_id != reservation.upload_intent_id
        || upload.attachment_link_id != reservation.attachment_link_id
        || upload.state != "quarantined"
        || req_text(data, "status").as_deref() != Some("scan_pending")
    {
        return Err(malformed());
    }
    Ok(upload)
}

fn bind_manifest_ok(
    data: &Value,
    set_id: &str,
    purpose: &str,
    link_ids: &[String],
) -> Result<(), LearnError> {
    let malformed = || LearnError::Unavailable("malformed document response".into());
    if req_text(data, "setId").as_deref() != Some(set_id)
        || data
            .get("version")
            .and_then(Value::as_i64)
            .filter(|value| (1..=MAX_SAFE_VERSION).contains(value))
            .is_none()
    {
        return Err(malformed());
    }
    let rows = data
        .get("manifest")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if rows.len() != link_ids.len() || rows.is_empty() || rows.len() > 100 {
        return Err(malformed());
    }
    let mut seen = std::collections::BTreeSet::new();
    for row in rows {
        let link_id = req_text(row, "linkId")
            .filter(|value| doc_id(value))
            .ok_or_else(malformed)?;
        if !link_ids.iter().any(|known| known == &link_id) || !seen.insert(link_id) {
            return Err(malformed());
        }
        let checksum = req_text(row, "checksumSha256").ok_or_else(malformed)?;
        if checksum.len() != 64
            || !checksum
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            || req_text(row, "sourceId")
                .filter(|value| doc_id(value))
                .is_none()
            || req_text(row, "purposeKey").as_deref() != Some(purpose)
            || req_text(row, "mediaType")
                .filter(|value| doc_bounded(value, 100))
                .is_none()
            || row.get("bytes")
                .and_then(Value::as_i64)
                .filter(|value| (1..=UPLOAD_MAX_BYTES).contains(value))
                .is_none()
        {
            return Err(malformed());
        }
    }
    Ok(())
}

fn valid_worker_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 180
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn valid_context_key(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn worker_reason(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if (3..=1000).contains(&trimmed.chars().count()) && !trimmed.contains('\0') {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn worker_query(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.chars().count() <= 120 && !trimmed.contains('\0') {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn worker_nullable_id(value: &Option<String>) -> Option<Value> {
    match value {
        None => Some(Value::Null),
        Some(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                Some(Value::Null)
            } else if valid_worker_id(trimmed) {
                Some(serde_json::json!(trimmed))
            } else {
                None
            }
        }
    }
}

fn worker_selection_suffix(selection: &WorkerSelection) -> Result<String, LearnError> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(account) = selection.account_id.as_deref().map(str::trim) {
        if !valid_worker_id(account) {
            return Err(LearnError::Invalid(
                "Review one exact Company account.".into(),
            ));
        }
        parts.push(format!("accountId={}", escape(account)));
    }
    if let Some(person) = selection.person_id.as_deref().map(str::trim) {
        if !valid_worker_id(person) {
            return Err(LearnError::Invalid(
                "Review one exact employee profile.".into(),
            ));
        }
        parts.push(format!("personId={}", escape(person)));
    }
    if parts.is_empty() {
        Ok(String::new())
    } else {
        Ok(format!("?{}", parts.join("&")))
    }
}

fn worker_profile_body(profile: &WorkerProfile) -> Result<Value, LearnError> {
    let invalid = || LearnError::Invalid("Review the employee profile before saving.".into());
    let legal = profile.legal_name.trim();
    if !(2..=200).contains(&legal.chars().count()) || legal.contains('\0') {
        return Err(invalid());
    }
    let preferred = profile.preferred_name.trim();
    if preferred.chars().count() > 160 || preferred.contains('\0') {
        return Err(invalid());
    }
    let email = profile.email.trim();
    let mut email_parts = email.split('@');
    let (local, domain) = (email_parts.next(), email_parts.next());
    if email_parts.next().is_some()
        || local.is_none_or(|value| value.is_empty() || value.len() > 64)
        || domain.is_none_or(|value| {
            value.is_empty()
                || value.len() > 253
                || !value.contains('.')
                || value.starts_with('.')
                || value.ends_with('.')
        })
        || email.len() > 254
        || email
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(invalid());
    }
    let phone = profile.phone.trim();
    if phone.chars().count() > 60 || phone.contains('\0') {
        return Err(invalid());
    }
    let country = profile.country_code.trim();
    if country.len() != 2 || !country.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err(invalid());
    }
    let branch = profile.branch_id.trim();
    if !valid_worker_id(branch) {
        return Err(invalid());
    }
    let title = profile.job_title.trim();
    if !(2..=160).contains(&title.chars().count()) || title.contains('\0') {
        return Err(invalid());
    }
    if !["salaried", "daily", "hourly", "shift", "contractor"]
        .contains(&profile.employment_type.trim())
    {
        return Err(invalid());
    }
    if !valid_due(profile.start_date.trim()) {
        return Err(invalid());
    }
    if !["USD", "EUR", "GBP", "THB", "SGD", "CAD"].contains(&profile.currency.trim()) {
        return Err(invalid());
    }
    let Some(reason) = worker_reason(&profile.reason) else {
        return Err(invalid());
    };
    let Some(department) = worker_nullable_id(&profile.department_id) else {
        return Err(invalid());
    };
    let Some(manager) = worker_nullable_id(&profile.manager_person_id) else {
        return Err(invalid());
    };
    let Some(level) = worker_nullable_id(&profile.level_id) else {
        return Err(invalid());
    };
    Ok(serde_json::json!({
        "legalName": legal,
        "preferredName": preferred,
        "email": email,
        "phone": phone,
        "countryCode": country,
        "branchId": branch,
        "departmentId": department,
        "jobTitle": title,
        "workerType": "employee",
        "employmentType": profile.employment_type.trim(),
        "startDate": profile.start_date.trim(),
        "currency": profile.currency.trim(),
        "managerPersonId": manager,
        "levelId": level,
        "acceptRecommendedPay": false,
        "acceptRecommendedLeave": false,
        "reason": reason,
    }))
}

fn worker_prepare_body(request: &WorkerPrepare) -> Result<String, LearnError> {
    let invalid = || LearnError::Invalid("Review the worker preparation before saving.".into());
    match request {
        WorkerPrepare::Create {
            account_id,
            context_key,
            profile,
        } => {
            let account = account_id.trim();
            if !valid_worker_id(account) || !valid_context_key(context_key.trim()) {
                return Err(invalid());
            }
            Ok(serde_json::json!({
                "mode": "create",
                "accountId": account,
                "expectedVersion": 0,
                "contextKey": context_key.trim(),
                "input": worker_profile_body(profile)?,
            })
            .to_string())
        }
        WorkerPrepare::Link {
            account_id,
            person_id,
            expected_version,
            expected_engagement_version,
            context_key,
            reason,
        } => {
            let account = account_id.trim();
            let person = person_id.trim();
            let Some(reason) = worker_reason(reason) else {
                return Err(invalid());
            };
            if !valid_worker_id(account)
                || !valid_worker_id(person)
                || !(1..=MAX_SAFE_VERSION).contains(expected_version)
                || !(1..=MAX_SAFE_VERSION).contains(expected_engagement_version)
                || !valid_context_key(context_key.trim())
            {
                return Err(invalid());
            }
            Ok(serde_json::json!({
                "mode": "link",
                "accountId": account,
                "personId": person,
                "expectedVersion": expected_version,
                "expectedEngagementVersion": expected_engagement_version,
                "contextKey": context_key.trim(),
                "reason": reason,
            })
            .to_string())
        }
    }
}

fn worker_placement_body(
    request: &WorkerPlacementRequest,
    token: Option<&str>,
) -> Result<String, LearnError> {
    let invalid = || LearnError::Invalid("Review the placement before continuing.".into());
    if !valid_worker_id(request.position_id.trim())
        || !valid_context_key(request.context_key.trim())
        || !(1..=9_007_199_254_740_991).contains(&request.effective_at)
    {
        return Err(invalid());
    }
    let timezone = request.timezone.trim();
    if timezone.is_empty() || timezone.chars().count() > 80 || timezone.contains('\0') {
        return Err(invalid());
    }
    let Some(manager) = worker_nullable_id(&request.manager_person_id) else {
        return Err(invalid());
    };
    let Some(reason) = worker_reason(&request.reason) else {
        return Err(invalid());
    };
    let mut body = serde_json::json!({
        "positionId": request.position_id.trim(),
        "managerPersonId": manager,
        "effectiveAt": request.effective_at,
        "timezone": timezone,
        "reason": reason,
        "expectedVersion": 0,
        "contextKey": request.context_key.trim(),
    });
    if let Some(token) = token {
        if !valid_context_key(token.trim()) {
            return Err(invalid());
        }
        body["token"] = serde_json::json!(token.trim());
    }
    Ok(body.to_string())
}

const WORKER_READINESS: [&str; 12] = [
    "selection-required",
    "account-required",
    "schema-required",
    "person-required",
    "link-required",
    "placement-required",
    "placement-pending",
    "ready",
    "ambiguous",
    "unsupported-person",
    "authority-required",
    "purchase-required",
];

fn worker_bool(row: &Value, key: &str) -> Option<bool> {
    row.get(key).and_then(Value::as_bool)
}

fn worker_positive(row: &Value, key: &str) -> Option<i64> {
    row.get(key)
        .and_then(Value::as_i64)
        .filter(|value| *value >= 1 && *value <= 9_007_199_254_740_991)
}

fn worker_text(row: &Value, key: &str) -> Option<String> {
    req_text(row, key).filter(|value| !value.is_empty())
}

fn worker_nullable(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(Value::String(text)) if !text.is_empty() => Some(Some(text.clone())),
        _ => None,
    }
}

fn worker_account_of(row: &Value) -> Option<WorkerAccount> {
    Some(WorkerAccount {
        id: worker_text(row, "id")?,
        name: worker_text(row, "name")?,
        email: worker_text(row, "email")?,
    })
}

fn worker_named_rows(data: &Value, key: &str) -> Option<Vec<WorkerNamed>> {
    let rows = data.get(key).and_then(Value::as_array)?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(WorkerNamed {
            id: worker_text(row, "id")?,
            name: worker_text(row, "name")?,
        });
    }
    Some(out)
}

fn worker_view_of(data: &Value) -> Result<WorkerView, LearnError> {
    let malformed = || LearnError::Unavailable("malformed worker setup response".into());
    if !data.is_object() {
        return Err(malformed());
    }
    let company_id = worker_text(data, "companyId").ok_or_else(malformed)?;
    let available = worker_bool(data, "available").ok_or_else(malformed)?;
    let schema_available = worker_bool(data, "schemaAvailable").ok_or_else(malformed)?;
    let context_key = match data.get("contextKey") {
        Some(Value::Null) => None,
        Some(Value::String(text)) if valid_context_key(text) => Some(text.clone()),
        _ => return Err(malformed()),
    };
    let readiness = worker_text(data, "readiness").ok_or_else(malformed)?;
    if !WORKER_READINESS.contains(&readiness.as_str()) {
        return Err(malformed());
    }
    let can_prepare = worker_bool(data, "canPrepare").ok_or_else(malformed)?;
    let can_link = worker_bool(data, "canLink").ok_or_else(malformed)?;
    let can_preview = worker_bool(data, "canPreviewPlacement").ok_or_else(malformed)?;
    let can_submit = worker_bool(data, "canSubmitPlacement").ok_or_else(malformed)?;
    let can_cancel = worker_bool(data, "canCancelPlacement").ok_or_else(malformed)?;
    let account = match data.get("account") {
        Some(Value::Null) => None,
        Some(row) => Some(worker_account_of(row).ok_or_else(malformed)?),
        None => return Err(malformed()),
    };
    let person = match data.get("person") {
        Some(Value::Null) => None,
        Some(row) => Some(WorkerPersonRef {
            id: worker_text(row, "id").ok_or_else(malformed)?,
            legal_name: worker_text(row, "legalName").ok_or_else(malformed)?,
            version: worker_positive(row, "version").ok_or_else(malformed)?,
        }),
        None => return Err(malformed()),
    };
    let engagement = match data.get("engagement") {
        Some(Value::Null) => None,
        Some(row) => Some(WorkerEngagement {
            id: worker_text(row, "id").ok_or_else(malformed)?,
            version: worker_positive(row, "version").ok_or_else(malformed)?,
            status: worker_text(row, "status").ok_or_else(malformed)?,
            branch_id: worker_nullable(row, "branchId").ok_or_else(malformed)?,
            department_id: worker_nullable(row, "departmentId").ok_or_else(malformed)?,
            position_id: worker_nullable(row, "positionId").ok_or_else(malformed)?,
            level_id: worker_nullable(row, "levelId").ok_or_else(malformed)?,
            manager_person_id: worker_nullable(row, "managerPersonId").ok_or_else(malformed)?,
            start_date: worker_text(row, "startDate").ok_or_else(malformed)?,
            currency: worker_text(row, "currency").ok_or_else(malformed)?,
            job_title: worker_text(row, "jobTitle").ok_or_else(malformed)?,
        }),
        None => return Err(malformed()),
    };
    let placement = match data.get("placement") {
        Some(Value::Null) => None,
        Some(row) => Some(WorkerPlacement {
            id: worker_text(row, "id").ok_or_else(malformed)?,
            status: worker_text(row, "status").ok_or_else(malformed)?,
            version: worker_positive(row, "version").ok_or_else(malformed)?,
            effective_at: row
                .get("effectiveAt")
                .and_then(Value::as_i64)
                .filter(|value| (-9_007_199_254_740_991..=9_007_199_254_740_991).contains(value))
                .ok_or_else(malformed)?,
        }),
        None => return Err(malformed()),
    };
    let branches = worker_named_rows(data, "branches").ok_or_else(malformed)?;
    let levels = worker_named_rows(data, "levels").ok_or_else(malformed)?;
    let managers = worker_named_rows(data, "managers").ok_or_else(malformed)?;
    let dept_rows = data
        .get("departments")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut departments = Vec::with_capacity(dept_rows.len());
    for row in dept_rows {
        departments.push(WorkerDepartment {
            id: worker_text(row, "id").ok_or_else(malformed)?,
            name: worker_text(row, "name").ok_or_else(malformed)?,
            branch_id: worker_nullable(row, "branchId").ok_or_else(malformed)?,
        });
    }
    let pos_rows = data
        .get("positions")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut positions = Vec::with_capacity(pos_rows.len());
    for row in pos_rows {
        positions.push(WorkerPosition {
            id: worker_text(row, "id").ok_or_else(malformed)?,
            title: worker_text(row, "title").ok_or_else(malformed)?,
            branch_id: worker_nullable(row, "branchId").ok_or_else(malformed)?,
            department_id: worker_nullable(row, "departmentId").ok_or_else(malformed)?,
            level_id: worker_text(row, "levelId").ok_or_else(malformed)?,
            is_ceo: worker_bool(row, "isCeo").ok_or_else(malformed)?,
        });
    }
    let view = WorkerView {
        company_id,
        available,
        schema_available,
        context_key,
        account,
        person,
        engagement,
        placement,
        readiness,
        can_prepare,
        can_link,
        can_preview_placement: can_preview,
        can_submit_placement: can_submit,
        can_cancel_placement: can_cancel,
        branches,
        departments,
        levels,
        positions,
        managers,
    };
    if !view.available
        && (view.context_key.is_some()
            || view.account.is_some()
            || view.person.is_some()
            || view.engagement.is_some()
            || view.placement.is_some()
            || view.can_prepare
            || view.can_link
            || view.can_preview_placement
            || view.can_submit_placement
            || view.can_cancel_placement
            || !view.branches.is_empty()
            || !view.departments.is_empty()
            || !view.levels.is_empty()
            || !view.positions.is_empty()
            || !view.managers.is_empty())
    {
        return Err(malformed());
    }
    Ok(view)
}

fn worker_accounts_of(data: &Value) -> Result<WorkerAccounts, LearnError> {
    let malformed = || LearnError::Unavailable("malformed worker accounts response".into());
    let company_id = worker_text(data, "companyId").ok_or_else(malformed)?;
    let rows = data
        .get("accounts")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if rows.len() > 50 {
        return Err(malformed());
    }
    let mut accounts = Vec::with_capacity(rows.len());
    for row in rows {
        accounts.push(worker_account_of(row).ok_or_else(malformed)?);
    }
    Ok(WorkerAccounts {
        company_id,
        accounts,
    })
}

fn worker_people_of(data: &Value) -> Result<WorkerPeople, LearnError> {
    let malformed = || LearnError::Unavailable("malformed worker people response".into());
    let company_id = worker_text(data, "companyId").ok_or_else(malformed)?;
    let rows = data
        .get("people")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if rows.len() > 50 {
        return Err(malformed());
    }
    let mut people = Vec::with_capacity(rows.len());
    for row in rows {
        people.push(WorkerPersonOption {
            id: worker_text(row, "id").ok_or_else(malformed)?,
            legal_name: worker_text(row, "legalName").ok_or_else(malformed)?,
            version: worker_positive(row, "version").ok_or_else(malformed)?,
            engagement_id: worker_text(row, "engagementId").ok_or_else(malformed)?,
            engagement_version: worker_positive(row, "engagementVersion")
                .ok_or_else(malformed)?,
        });
    }
    Ok(WorkerPeople { company_id, people })
}

fn worker_preview_of(data: &Value) -> Result<WorkerPreview, LearnError> {
    let malformed = || LearnError::Unavailable("malformed placement preview response".into());
    let token = req_text(data, "token")
        .filter(|value| valid_context_key(value))
        .ok_or_else(malformed)?;
    let ready = worker_bool(data, "ready").ok_or_else(malformed)?;
    let rows = data
        .get("blockers")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut blockers = Vec::with_capacity(rows.len());
    for row in rows {
        blockers.push(
            row.as_str()
                .map(str::to_owned)
                .ok_or_else(malformed)?,
        );
    }
    Ok(WorkerPreview {
        token,
        ready,
        blockers,
    })
}

fn worker_receipt_of(data: &Value) -> Result<WorkerReceipt, LearnError> {
    let malformed = || LearnError::Unavailable("missing worker receipt after saving".into());
    let id = worker_text(data, "id").ok_or_else(malformed)?;
    let version = match data.get("version") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_i64()
                .filter(|number| (1..=MAX_SAFE_VERSION).contains(number))
                .ok_or_else(malformed)?,
        ),
    };
    let status = match data.get("status") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => return Err(malformed()),
    };
    Ok(WorkerReceipt {
        id,
        version,
        status,
    })
}

fn data_of(body: &str) -> Result<Value, LearnError> {
    data_envelope(body).map_err(LearnError::Unavailable)
}

fn saved_but(error: LearnError, message: &'static str) -> LearnError {
    if matches!(error, LearnError::Unauthorized | LearnError::Forbidden) {
        return error;
    }
    if matches!(&error, LearnError::Unavailable(text) if text.as_str() == "assignment id mismatch" || text.as_str() == "course id mismatch")
    {
        return error;
    }
    LearnError::Unavailable(message.into())
}

fn work_role_option_of(row: &Value, company_id: &str) -> Option<WorkRoleOption> {
    let assignment_id = req_text(row, "id")?;
    let assignment_version = row.get("version")?.as_i64()?;
    let role = req_text(row, "role")?;
    let label = req_text(row, "label")?;
    let href = req_text(row, "href")?;
    if !work_role_id_ok(&assignment_id)
        || !(1..=MAX_SAFE_VERSION).contains(&assignment_version)
        || role.trim().is_empty()
        || label.trim().is_empty()
        || !work_role_href_ok(&href)
        || req_text(row, "companyId").as_deref() != Some(company_id)
    {
        return None;
    }
    Some(WorkRoleOption {
        assignment_id,
        assignment_version,
        role,
        label,
        href,
    })
}

fn work_role_choices_of(data: &Value, company_id: &str) -> Option<WorkRoleChoices> {
    if req_text(data, "companyId").as_deref() != Some(company_id) {
        return None;
    }
    let revision = data.get("revision")?.as_i64()?;
    if !(0..=MAX_SAFE_VERSION).contains(&revision) {
        return None;
    }
    let valid = data.get("valid")?.as_bool()?;
    let rows = data.get("options")?.as_array()?;
    if rows.len() > 1000 {
        return None;
    }
    let mut options = Vec::with_capacity(rows.len());
    for row in rows {
        let option = work_role_option_of(row, company_id)?;
        if options
            .iter()
            .any(|seen: &WorkRoleOption| seen.assignment_id == option.assignment_id)
        {
            return None;
        }
        options.push(option);
    }
    let (selected_id, selected_version) = if valid {
        let id = req_text(data, "assignmentId")?;
        let version = data.get("assignmentVersion")?.as_i64()?;
        if !work_role_id_ok(&id) || !(1..=MAX_SAFE_VERSION).contains(&version) {
            return None;
        }
        if !options.iter().any(|option| {
            option.assignment_id == id && option.assignment_version == version
        }) {
            return None;
        }
        (Some(id), Some(version))
    } else {
        if data.get("assignmentId").is_some_and(|value| !value.is_null())
            || data
                .get("assignmentVersion")
                .is_some_and(|value| !value.is_null())
        {
            return None;
        }
        (None, None)
    };
    Some(WorkRoleChoices {
        company_id: company_id.to_owned(),
        revision,
        selected_id,
        selected_version,
        valid,
        options,
    })
}

fn work_role_selected_of(
    data: &Value,
    company_id: &str,
    assignment_id: &str,
) -> Option<WorkRoleSelected> {
    if req_text(data, "companyId").as_deref() != Some(company_id) {
        return None;
    }
    let selected_id = req_text(data, "assignmentId")?;
    if selected_id != assignment_id {
        return None;
    }
    let revision = data.get("revision")?.as_i64()?;
    let href = req_text(data, "href")?;
    if !work_role_id_ok(&selected_id)
        || !(0..=MAX_SAFE_VERSION).contains(&revision)
        || !work_role_href_ok(&href)
    {
        return None;
    }
    Some(WorkRoleSelected {
        assignment_id: selected_id,
        revision,
        href,
        company_id: company_id.to_owned(),
    })
}

fn purchases_of(data: &Value) -> Result<Option<PurchaseControls>, LearnError> {
    let Some(raw) = data.get("purchases") else {
        return Ok(None);
    };
    let malformed =
        || LearnError::Unavailable("malformed purchases in Learning workspace".into());
    let Some(object) = raw.as_object() else {
        return Err(malformed());
    };
    let mut out = PurchaseControls::new();
    for (capability, control) in object {
        let Some(fields) = control.as_object() else {
            return Err(malformed());
        };
        let new_work = fields
            .get("newWork")
            .and_then(Value::as_bool)
            .ok_or_else(malformed)?;
        let settle_existing = fields
            .get("settleExisting")
            .and_then(Value::as_bool)
            .ok_or_else(malformed)?;
        let history = fields
            .get("history")
            .and_then(Value::as_bool)
            .ok_or_else(malformed)?;
        let revision = fields
            .get("revision")
            .and_then(Value::as_str)
            .ok_or_else(malformed)?
            .to_owned();
        out.insert(
            capability.clone(),
            PurchaseControl {
                new_work,
                settle_existing,
                history,
                revision,
            },
        );
    }
    Ok(Some(out))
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

fn assignment_queue_suffix(query: &AssignmentQueueQuery) -> String {
    let mut suffix = String::from("/workspace?personal=");
    suffix.push_str(if query.personal { "true" } else { "false" });
    if let Some(search) = &query.search {
        suffix.push_str("&q=");
        suffix.push_str(&escape(search));
    }
    if let Some(status) = &query.status {
        suffix.push_str("&status=");
        suffix.push_str(&escape(status));
    }
    suffix.push_str(&format!("&limit={}", query.limit));
    if let Some(cursor) = &query.cursor {
        suffix.push_str(&format!(
            "&after_updated_at={}&after_id={}",
            cursor.updated_at,
            escape(&cursor.id)
        ));
    }
    suffix
}

fn assignment_queue_page_of(
    data: &Value,
    limit: usize,
) -> Result<AssignmentQueuePage, LearnError> {
    let items = assignment_rows(data)?;
    let malformed = || LearnError::Unavailable("malformed assignment queue page".into());
    if items.len() > limit {
        return Err(malformed());
    }
    let next = match data.get("assignmentQueue") {
        Some(queue) => {
            let raw = queue.get("next").ok_or_else(malformed)?;
            if raw.is_null() {
                None
            } else {
                Some(AssignmentQueueCursor {
                    updated_at: raw
                        .get("updated_at")
                        .and_then(Value::as_i64)
                        .ok_or_else(malformed)?,
                    id: req_text(raw, "id")
                        .filter(|value| !value.is_empty())
                        .ok_or_else(malformed)?,
                })
            }
        }
        None => None,
    };
    Ok(AssignmentQueuePage { items, next })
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
            let id = id.trim();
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
            if let Some(context) = &self.context {
                let company_id = req_text(&data, "company_id").unwrap_or_default();
                if company_id.trim().is_empty() || company_id.trim() != context.company() {
                    return Err(LearnError::Unavailable(
                        "course company mismatch".into(),
                    ));
                }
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
            let id = id.trim();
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

    fn list_assignment_queue<'a>(
        &'a self,
        query: &'a AssignmentQueueQuery,
    ) -> Fut<'a, AssignmentQueuePage> {
        Box::pin(async move {
            query.validate()?;
            let suffix = assignment_queue_suffix(query);
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            assignment_queue_page_of(&data, query.limit)
        })
    }

    fn get_assignment_detail<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<AssignmentDetail>> {
        Box::pin(async move {
            let id = id.trim();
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
                .filter(|value| (1..=MAX_SAFE_VERSION).contains(value))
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
            let (can_read_documents, can_manage_documents) =
                doc_flags(&data, "canReadDocuments", "canManageDocuments").ok_or_else(|| {
                    LearnError::Unavailable("malformed document flags in Learning detail".into())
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
                can_read_documents,
                can_manage_documents,
                actor_id,
            }))
        })
    }

    fn list_course_documents<'a>(
        &'a self,
        course_id: &'a str,
        expected_version: i64,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            self.check_record(course_id, "course id is required")?;
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(LearnError::Invalid(
                    "Refresh the course before viewing its documents.".into(),
                ));
            }
            self.list_documents(
                "learning_course",
                course_id.trim(),
                "course_material",
                expected_version,
            )
        })
    }

    fn list_certificate_documents<'a>(
        &'a self,
        assignment_id: &'a str,
        expected_version: i64,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            self.check_record(assignment_id, "assignment id is required")?;
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(LearnError::Invalid(
                    "Refresh the enrollment before viewing its documents.".into(),
                ));
            }
            self.list_documents(
                "learning_assignment",
                assignment_id.trim(),
                "certificate",
                expected_version,
            )
        })
    }

    fn document_upload_available<'a>(&'a self) -> Fut<'a, bool> {
        Box::pin(async move { Ok(self.documents.is_some()) })
    }

    fn document_href(&self, link_id: &str, preview: bool) -> Option<String> {
        let link_id = link_id.trim();
        if !doc_id(link_id) {
            return None;
        }
        let variant = if preview { "preview" } else { "original" };
        Some(self.files_url(&format!(
            "/attachment-links/{}/content?variant={variant}",
            escape(link_id)
        )))
    }

    fn add_course_document<'a>(
        &'a self,
        file: &'a UploadFile,
        course_id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            self.add_document(
                "learning_course",
                course_id,
                "course_material",
                expected_version,
                file,
                key,
            )
        })
    }

    fn add_certificate_document<'a>(
        &'a self,
        file: &'a UploadFile,
        assignment_id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            self.add_document(
                "learning_assignment",
                assignment_id,
                "certificate",
                expected_version,
                file,
                key,
            )
        })
    }

    fn bind_course_documents<'a>(
        &'a self,
        set_id: &'a str,
        course_id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            self.bind_document(
                "learning_course",
                course_id,
                "course_material",
                expected_version,
                set_id,
                key,
            )
        })
    }

    fn bind_certificate_documents<'a>(
        &'a self,
        set_id: &'a str,
        assignment_id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            self.bind_document(
                "learning_assignment",
                assignment_id,
                "certificate",
                expected_version,
                set_id,
                key,
            )
        })
    }

    fn change_assignment<'a>(
        &'a self,
        id: &'a str,
        change: &'a AssignmentChange,
        key: &'a str,
    ) -> Fut<'a, AssignmentDetail> {
        Box::pin(async move {
            let id = id.trim();
            self.check_record(id, "assignment id is required")?;
            let key = key.trim();
            if !valid_command_key(key) {
                return Err(LearnError::Invalid(
                    "Use a valid action key. Retry the action.".into(),
                ));
            }
            let body = change_body(change)?;
            let suffix = format!("/assignments/{}", escape(id));
            let reply = self.post(&suffix, &body, key)?;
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
            if receipt_id != id
                || receipt_status != change.action.status()
                || receipt_version != change.expected_version + 1
            {
                return Err(LearnError::Unavailable(
                    "Saved, but the enrollment receipt did not match after saving. Refresh the enrollment.".into(),
                ));
            }
            match self
                .get_assignment_detail(id)
                .await
                .map_err(|error| {
                    saved_but(
                        error,
                        "Saved, but the updated enrollment could not be re-read. Refresh the enrollment.",
                    )
                })? {
                Some(detail)
                    if detail.assignment.id == id
                        && detail.assignment.state == change.action.status()
                        && detail.version == change.expected_version + 1 =>
                {
                    Ok(detail)
                }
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
            let id = id.trim();
            let certificate_id = certificate_id.trim();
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
            match self
                .get_assignment_detail(id)
                .await
                .map_err(|error| {
                    saved_but(
                        error,
                        "Saved, but the updated enrollment could not be re-read. Refresh the enrollment.",
                    )
                })? {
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
            match self
                .get_assignment_detail(&receipt_id)
                .await
                .map_err(|error| {
                    saved_but(
                        error,
                        "Saved, but the new enrollment could not be re-read. Refresh the course.",
                    )
                })? {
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
            match self.get_course(&id).await.map_err(|error| {
                saved_but(
                    error,
                    "Saved, but the new course could not be re-read. Refresh the courses.",
                )
            })? {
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
            let id = id.trim();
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
            match self.get_course(id).await.map_err(|error| {
                saved_but(
                    error,
                    "Saved, but the reviewed course could not be re-read. Refresh the course.",
                )
            })? {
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

    fn get_evidence<'a>(&'a self, query: &'a EvidenceQuery) -> Fut<'a, Option<EvidenceRow>> {
        Box::pin(async move {
            let body = evidence_body(query)?;
            let reply = self.post_evidence("/evidence-detail", &body)?;
            let root = evidence_root(&reply.body)?;
            let as_of = evidence_as_of(&root)?;
            let row = evidence_one_of(&root)?;
            if row.as_ref().is_some_and(|found| found.id != query.id.trim()) {
                return Err(LearnError::Unavailable("evidence id mismatch".into()));
            }
            if query.kind == ExecutiveMetricKind::OverdueRequired {
                if let (Some(found), Some(as_of)) = (&row, &as_of) {
                    let past_due = found
                        .due_date
                        .as_deref()
                        .is_some_and(|due| overdue_due(due, as_of));
                    if !past_due {
                        return Err(LearnError::Unavailable(
                            "malformed learning evidence response".into(),
                        ));
                    }
                }
            }
            Ok(row)
        })
    }

    fn search_evidence<'a>(
        &'a self,
        query: &'a EvidenceSearchQuery,
    ) -> Fut<'a, Vec<EvidenceRow>> {
        Box::pin(async move {
            let body = evidence_search_body(query)?;
            let reply = self.post_evidence("/evidence-search", &body)?;
            let root = evidence_root(&reply.body)?;
            evidence_rows_of(&root, query)
        })
    }

    fn get_purchase_controls<'a>(&'a self) -> Fut<'a, Option<PurchaseControls>> {
        Box::pin(async move {
            let reply = self.get("/workspace")?;
            let data = data_of(&reply.body)?;
            purchases_of(&data)
        })
    }

    fn get_worker_startup<'a>(
        &'a self,
        selection: &'a WorkerSelection,
    ) -> Fut<'a, WorkerView> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(LearnError::Invalid("holding slug is required".into()));
            }
            let suffix = worker_selection_suffix(selection)?;
            let reply = self.worker_get(&suffix)?;
            let data = data_of(&reply.body)?;
            let view = worker_view_of(&data)?;
            if let Some(person) = selection.person_id.as_deref().map(str::trim) {
                if !view.person.as_ref().is_some_and(|found| found.id == person) {
                    return Err(LearnError::Unavailable(
                        "Worker setup did not match this learner. Check again.".into(),
                    ));
                }
            }
            if let Some(account) = selection.account_id.as_deref().map(str::trim) {
                if !view.account.as_ref().is_some_and(|found| found.id == account) {
                    return Err(LearnError::Unavailable(
                        "Worker setup did not match this account. Check again.".into(),
                    ));
                }
            }
            Ok(view)
        })
    }

    fn list_worker_accounts<'a>(&'a self, query: &'a str) -> Fut<'a, WorkerAccounts> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(LearnError::Invalid("holding slug is required".into()));
            }
            let Some(query) = worker_query(query) else {
                return Err(LearnError::Invalid(
                    "Use a bounded account search.".into(),
                ));
            };
            let suffix = if query.is_empty() {
                "/accounts".to_owned()
            } else {
                format!("/accounts?query={}", escape(&query))
            };
            let reply = self.worker_get(&suffix)?;
            let data = data_of(&reply.body)?;
            worker_accounts_of(&data)
        })
    }

    fn list_worker_people<'a>(&'a self, query: &'a str) -> Fut<'a, WorkerPeople> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(LearnError::Invalid("holding slug is required".into()));
            }
            let Some(query) = worker_query(query) else {
                return Err(LearnError::Invalid(
                    "Use a bounded profile search.".into(),
                ));
            };
            let suffix = if query.is_empty() {
                "/people".to_owned()
            } else {
                format!("/people?query={}", escape(&query))
            };
            let reply = self.worker_get(&suffix)?;
            let data = data_of(&reply.body)?;
            worker_people_of(&data)
        })
    }

    fn prepare_worker<'a>(
        &'a self,
        request: &'a WorkerPrepare,
        key: &'a str,
    ) -> Fut<'a, WorkerOutcome> {
        Box::pin(async move {
            let key = key.trim();
            if !valid_command_key(key) {
                return Err(LearnError::Invalid(
                    "Use a valid preparation key. Retry preparing the learner.".into(),
                ));
            }
            let body = worker_prepare_body(request)?;
            let reply = self.worker_post("/prepare", &body, key)?;
            let data = data_of(&reply.body)?;
            let receipt = worker_receipt_of(&data)?;
            let (person_id, account_id) = match request {
                WorkerPrepare::Create { account_id, .. } => {
                    if receipt.id != format!("person-{key}") || receipt.version != Some(1) {
                        return Err(LearnError::Unavailable(
                            "Saved, but the preparation receipt did not match after saving. Refresh learner setup."
                                .into(),
                        ));
                    }
                    (receipt.id.clone(), account_id.trim().to_owned())
                }
                WorkerPrepare::Link {
                    account_id,
                    person_id,
                    expected_version,
                    ..
                } => {
                    if receipt.id != person_id.trim()
                        || receipt.version != Some(expected_version + 1)
                    {
                        return Err(LearnError::Unavailable(
                            "Saved, but the preparation receipt did not match after saving. Refresh learner setup."
                                .into(),
                        ));
                    }
                    (person_id.trim().to_owned(), account_id.trim().to_owned())
                }
            };
            let view = self
                .get_worker_startup(&WorkerSelection {
                    account_id: None,
                    person_id: Some(person_id.clone()),
                })
                .await
                .map_err(|error| {
                    saved_but(
                        error,
                        "Saved, but the prepared worker could not be re-read. Refresh learner setup.",
                    )
                })?;
            if !view.person.as_ref().is_some_and(|found| found.id == person_id)
                || !view
                    .account
                    .as_ref()
                    .is_some_and(|found| found.id == account_id)
            {
                return Err(LearnError::Unavailable(
                    "Saved, but the prepared worker is unavailable in the current view. Refresh learner setup."
                        .into(),
                ));
            }
            Ok(WorkerOutcome { receipt, view })
        })
    }

    fn preview_worker_placement<'a>(
        &'a self,
        person_id: &'a str,
        request: &'a WorkerPlacementRequest,
    ) -> Fut<'a, WorkerPreview> {
        Box::pin(async move {
            self.check_record(person_id, "learner id is required")?;
            if !valid_worker_id(person_id.trim()) {
                return Err(LearnError::Invalid(
                    "Review the actual worker before previewing placement.".into(),
                ));
            }
            let body = worker_placement_body(request, None)?;
            let suffix = format!("/{}/placement/preview", escape(person_id.trim()));
            let reply = self.worker_post_read(&suffix, &body)?;
            let data = data_of(&reply.body)?;
            worker_preview_of(&data)
        })
    }

    fn submit_worker_placement<'a>(
        &'a self,
        person_id: &'a str,
        request: &'a WorkerPlacementRequest,
        token: &'a str,
        key: &'a str,
    ) -> Fut<'a, WorkerOutcome> {
        Box::pin(async move {
            self.check_record(person_id, "learner id is required")?;
            if !valid_worker_id(person_id.trim()) {
                return Err(LearnError::Invalid(
                    "Review the actual worker before submitting placement.".into(),
                ));
            }
            let key = key.trim();
            if !valid_command_key(key) {
                return Err(LearnError::Invalid(
                    "Use a valid placement key. Retry submitting placement.".into(),
                ));
            }
            let body = worker_placement_body(request, Some(token))?;
            let suffix = format!("/{}/placement/submit", escape(person_id.trim()));
            let reply = self.worker_post(&suffix, &body, key)?;
            let data = data_of(&reply.body)?;
            let receipt = worker_receipt_of(&data)?;
            if receipt.id != format!("lifecycle-{key}")
                || receipt.version != Some(1)
                || receipt.status.as_deref() != Some("scheduled")
            {
                return Err(LearnError::Unavailable(
                    "Saved, but the placement receipt did not match after saving. Refresh learner setup."
                        .into(),
                ));
            }
            let view = self
                .get_worker_startup(&WorkerSelection {
                    account_id: None,
                    person_id: Some(person_id.trim().to_owned()),
                })
                .await
                .map_err(|error| {
                    saved_but(
                        error,
                        "Saved, but the placed worker could not be re-read. Refresh learner setup.",
                    )
                })?;
            if !view
                .person
                .as_ref()
                .is_some_and(|found| found.id == person_id.trim())
            {
                return Err(LearnError::Unavailable(
                    "Saved, but the placed worker is unavailable in the current view. Refresh learner setup."
                        .into(),
                ));
            }
            Ok(WorkerOutcome { receipt, view })
        })
    }

    fn cancel_worker_placement<'a>(
        &'a self,
        person_id: &'a str,
        case_id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, WorkerOutcome> {
        Box::pin(async move {
            self.check_record(person_id, "learner id is required")?;
            self.check_record(case_id, "placement id is required")?;
            if !valid_worker_id(person_id.trim()) || !valid_worker_id(case_id.trim()) {
                return Err(LearnError::Invalid(
                    "Review the actual placement before cancelling.".into(),
                ));
            }
            if expected_version < 1 {
                return Err(LearnError::Invalid(
                    "Refresh learner setup before cancelling placement.".into(),
                ));
            }
            let key = key.trim();
            if !valid_command_key(key) {
                return Err(LearnError::Invalid(
                    "Use a valid cancellation key. Retry cancelling placement.".into(),
                ));
            }
            let body = serde_json::json!({"expectedVersion": expected_version}).to_string();
            let suffix = format!(
                "/{}/placements/{}/cancel",
                escape(person_id.trim()),
                escape(case_id.trim())
            );
            let reply = self.worker_post(&suffix, &body, key)?;
            let data = data_of(&reply.body)?;
            let receipt = worker_receipt_of(&data)?;
            if receipt.id != case_id.trim() || receipt.status.as_deref() != Some("cancelled") {
                return Err(LearnError::Unavailable(
                    "Saved, but the cancellation receipt did not match after saving. Refresh learner setup."
                        .into(),
                ));
            }
            let view = self
                .get_worker_startup(&WorkerSelection {
                    account_id: None,
                    person_id: Some(person_id.trim().to_owned()),
                })
                .await
                .map_err(|error| {
                    saved_but(
                        error,
                        "Saved, but the worker could not be re-read. Refresh learner setup.",
                    )
                })?;
            if !view
                .person
                .as_ref()
                .is_some_and(|found| found.id == person_id.trim())
            {
                return Err(LearnError::Unavailable(
                    "Saved, but the worker is unavailable in the current view. Refresh learner setup."
                        .into(),
                ));
            }
            Ok(WorkerOutcome { receipt, view })
        })
    }

    fn get_work_role_choices<'a>(&'a self, company_id: &'a str) -> Fut<'a, WorkRoleChoices> {
        Box::pin(async move {
            let company_id = company_id.trim();
            let reply = self.get_work_roles(company_id)?;
            let data = data_of(&reply.body)?;
            work_role_choices_of(&data, company_id).ok_or_else(|| {
                LearnError::Unavailable("malformed work role choices".into())
            })
        })
    }

    fn select_work_role<'a>(
        &'a self,
        company_id: &'a str,
        assignment_id: &'a str,
        assignment_version: i64,
        revision: i64,
    ) -> Fut<'a, WorkRoleSelected> {
        Box::pin(async move {
            let company_id = company_id.trim();
            let assignment_id = assignment_id.trim();
            if !work_role_select_input_ok(
                company_id,
                assignment_id,
                assignment_version,
                revision,
            ) {
                return Err(LearnError::Invalid(
                    "Select a current work role and retry.".into(),
                ));
            }
            let body = serde_json::json!({
                "assignmentId": assignment_id,
                "assignmentVersion": assignment_version,
                "revision": revision,
            })
            .to_string();
            let reply = self.post_work_role(company_id, &body)?;
            let data = data_of(&reply.body)?;
            work_role_selected_of(&data, company_id, assignment_id).ok_or_else(|| {
                LearnError::Unavailable("malformed work role selection".into())
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn control(new_work: bool, settle_existing: bool, history: bool) -> PurchaseControl {
        PurchaseControl {
            new_work,
            settle_existing,
            history,
            revision: "rev-1".to_owned(),
        }
    }

    #[test]
    fn purchased_absent_map_passes_and_absent_capability_denies() {
        assert!(purchased(None, CAP_COURSES, PurchasePurpose::NewWork));
        assert!(purchased(None, CAP_ASSIGNMENTS, PurchasePurpose::History));
        let empty = PurchaseControls::new();
        assert!(!purchased(Some(&empty), CAP_COURSES, PurchasePurpose::NewWork));
        let mut map = PurchaseControls::new();
        map.insert(CAP_COURSES.to_owned(), control(true, false, true));
        assert!(purchased(Some(&map), CAP_COURSES, PurchasePurpose::NewWork));
        assert!(!purchased(
            Some(&map),
            CAP_COURSES,
            PurchasePurpose::SettleExisting
        ));
        assert!(purchased(Some(&map), CAP_COURSES, PurchasePurpose::History));
        assert!(!purchased(
            Some(&map),
            CAP_ASSIGNMENTS,
            PurchasePurpose::NewWork
        ));
    }

    #[test]
    fn purchases_of_absent_empty_and_valid() {
        assert_eq!(purchases_of(&serde_json::json!({})), Ok(None));
        assert_eq!(
            purchases_of(&serde_json::json!({"purchases": {}})),
            Ok(Some(PurchaseControls::new()))
        );
        let parsed = purchases_of(&serde_json::json!({
            "purchases": {
                "learn.courses": {"newWork": true, "settleExisting": false, "history": true, "revision": "rev-9"}
            }
        }))
        .expect("valid purchases");
        let controls = parsed.expect("present map");
        let course = controls.get(CAP_COURSES).expect("courses capability");
        assert!(course.new_work);
        assert!(!course.settle_existing);
        assert!(course.history);
        assert_eq!(course.revision, "rev-9");
        assert_eq!(controls.len(), 1);
    }

    #[test]
    fn assignment_queue_query_validate_matches_server_bounds() {
        assert!(AssignmentQueueQuery::default().validate().is_ok());
        assert!(AssignmentQueueQuery {
            limit: 0,
            ..Default::default()
        }
        .validate()
        .is_err());
        assert!(AssignmentQueueQuery {
            limit: 201,
            ..Default::default()
        }
        .validate()
        .is_err());
        assert!(AssignmentQueueQuery {
            search: Some("x".repeat(121)),
            ..Default::default()
        }
        .validate()
        .is_err());
        assert!(AssignmentQueueQuery {
            status: Some("done".into()),
            ..Default::default()
        }
        .validate()
        .is_err());
        assert!(AssignmentQueueQuery {
            status: Some("in_progress".into()),
            ..Default::default()
        }
        .validate()
        .is_ok());
        assert!(AssignmentQueueQuery {
            cursor: Some(AssignmentQueueCursor {
                updated_at: 5,
                id: String::new(),
            }),
            ..Default::default()
        }
        .validate()
        .is_err());
    }

    #[test]
    fn assignment_queue_suffix_shapes() {
        let plain = AssignmentQueueQuery {
            personal: true,
            ..Default::default()
        };
        assert_eq!(
            assignment_queue_suffix(&plain),
            "/workspace?personal=true&limit=100"
        );
        let rich = AssignmentQueueQuery {
            personal: false,
            search: Some("safe equipment".into()),
            status: Some("in_progress".into()),
            limit: 25,
            cursor: Some(AssignmentQueueCursor {
                updated_at: 42,
                id: "a/1".into(),
            }),
        };
        assert_eq!(
            assignment_queue_suffix(&rich),
            "/workspace?personal=false&q=safe%20equipment&status=in_progress&limit=25&after_updated_at=42&after_id=a%2F1"
        );
    }

    #[test]
    fn assignment_queue_page_reads_next_cursor() {
        let row = |id: &str| {
            serde_json::json!({
                "id": id,
                "course_id": "c1",
                "course_title": "Safety",
                "learner_name": "Niran",
                "due_date": "2026-01-15",
                "status": "assigned",
                "score_bps": null,
            })
        };
        let data = serde_json::json!({
            "assignments": [row("a1"), row("a2")],
            "assignmentQueue": {"next": {"updated_at": 42, "id": "a2"}},
        });
        let page = assignment_queue_page_of(&data, 2).expect("queue page");
        assert_eq!(page.items.len(), 2);
        assert_eq!(
            page.next,
            Some(AssignmentQueueCursor {
                updated_at: 42,
                id: "a2".to_owned(),
            })
        );
        let done = serde_json::json!({
            "assignments": [row("a1")],
            "assignmentQueue": {"next": null},
        });
        assert_eq!(
            assignment_queue_page_of(&done, 2).expect("done page").next,
            None
        );
        assert!(assignment_queue_page_of(&data, 1).is_err());
    }

    #[test]
    fn http_list_assignment_queue_sends_scoped_query() {
        let workspace = r#"{"data":{"courses":[],"assignments":[],"people":[],"canWrite":true,"canReview":true,"actorId":"user-1","assignmentQueue":{"next":null}},"context":{}}"#;
        let rec = DocRec::new(vec![doc_reply(200, workspace)], Vec::new(), 200, "{}");
        let port = doc_port(rec.clone());
        let query = AssignmentQueueQuery {
            personal: true,
            search: Some("safety".into()),
            status: Some("assigned".into()),
            limit: 10,
            cursor: None,
        };
        let page = ev_run(port.list_assignment_queue(&query)).expect("queue accepted");
        assert!(page.items.is_empty());
        assert_eq!(page.next, None);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "https://acme.test/api/v1/holdings/acme/learning/workspace?personal=true&q=safety&status=assigned&limit=10"
        );
    }

    #[test]
    fn assignment_of_bounds_score_bps() {
        let row = |score: Value| {
            serde_json::json!({
                "id": "a1",
                "course_id": "c1",
                "course_title": "Safety",
                "learner_name": "Niran",
                "due_date": "2026-01-15",
                "status": "completed",
                "score_bps": score,
            })
        };
        assert_eq!(assignment_of(&row(serde_json::json!(0))).expect("zero").score_bps, Some(0));
        assert_eq!(
            assignment_of(&row(serde_json::json!(10_000))).expect("max").score_bps,
            Some(10_000)
        );
        assert_eq!(assignment_of(&row(Value::Null)).expect("null").score_bps, None);
        assert!(assignment_of(&row(serde_json::json!(-1))).is_none());
        assert!(assignment_of(&row(serde_json::json!(10_001))).is_none());
        assert!(assignment_of(&row(serde_json::json!(i64::MAX))).is_none());
    }

    #[test]
    fn expected_version_bounds_reject_overflow_versions() {
        let change = |expected_version: i64| CourseChange {
            action: CourseAction::Publish,
            expected_version,
            reason: "Ready to publish now".to_owned(),
        };
        assert!(course_change_body(&change(MAX_SAFE_VERSION)).is_ok());
        assert!(matches!(
            course_change_body(&change(MAX_SAFE_VERSION + 1)),
            Err(LearnError::Invalid(_))
        ));
        assert!(matches!(
            course_change_body(&change(i64::MAX)),
            Err(LearnError::Invalid(_))
        ));
        let link = |expected_version: i64, engagement: i64| WorkerPrepare::Link {
            account_id: "acct-1".to_owned(),
            person_id: "p-1".to_owned(),
            expected_version,
            expected_engagement_version: engagement,
            context_key: "a".repeat(64),
            reason: "Link the prepared worker".to_owned(),
        };
        assert!(worker_prepare_body(&link(MAX_SAFE_VERSION, 1)).is_ok());
        assert!(matches!(
            worker_prepare_body(&link(MAX_SAFE_VERSION + 1, 1)),
            Err(LearnError::Invalid(_))
        ));
        assert!(matches!(
            worker_prepare_body(&link(1, MAX_SAFE_VERSION + 1)),
            Err(LearnError::Invalid(_))
        ));
    }

    fn ev_run<T>(future: impl Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                std::task::Poll::Ready(value) => return value,
                std::task::Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[derive(Clone)]
    struct EvRec {
        log: std::sync::Arc<std::sync::Mutex<Vec<(String, Vec<(String, String)>)>>>,
        status: u16,
        body: String,
    }

    impl EvRec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
                status,
                body: body.to_owned(),
            }
        }

        fn calls(&self) -> Vec<(String, Vec<(String, String)>)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for EvRec {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Err("get is not used by evidence reads".to_owned())
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log
                .lock()
                .expect("log lock")
                .push((format!("{url} {body}"), headers.to_vec()));
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by evidence reads".to_owned())
        }
    }

    fn ev_port(rec: EvRec) -> HttpLearnPort<EvRec> {
        HttpLearnPort::new("https://acme.test", "acme", Vec::new(), rec)
    }

    fn completion_row() -> &'static str {
        r#"{"id":"event-1","assignment_id":"a1","event_version":2,"status":"completed","created_at":1700000000000,"course_title":"Safety","required_for":null}"#
    }

    #[test]
    fn http_evidence_detail_request_and_parse() {
        let rec = EvRec::new(200, &format!(r#"{{"row":{}}}"#, completion_row()));
        let port = ev_port(rec.clone());
        let query = EvidenceQuery {
            kind: ExecutiveMetricKind::Completions,
            id: " event-1 ".to_owned(),
            from_ms: Some(100),
            to_ms: Some(200),
        };
        let row = ev_run(port.get_evidence(&query))
            .expect("detail read")
            .expect("row present");
        assert_eq!(row.id, "event-1");
        assert_eq!(row.assignment_id.as_deref(), Some("a1"));
        assert_eq!(row.event_version, Some(2));
        assert_eq!(row.version, None);
        assert_eq!(row.status, "completed");
        assert_eq!(row.created_at, Some(1700000000000));
        assert_eq!(row.due_date, None);
        assert_eq!(row.course_title, "Safety");
        assert_eq!(row.required_for, None);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(
            calls[0].0.contains("/api/v1/holdings/acme/learning/evidence-detail"),
            "{}",
            calls[0].0
        );
        assert!(calls[0].0.contains(r#""kind":"learning-completions""#), "{}", calls[0].0);
        assert!(calls[0].0.contains(r#""id":"event-1""#), "{}", calls[0].0);
        assert!(calls[0].0.contains(r#""from":100"#), "{}", calls[0].0);
        assert!(calls[0].0.contains(r#""toExclusive":200"#), "{}", calls[0].0);
    }

    #[test]
    fn http_evidence_detail_null_and_malformed() {
        let query = EvidenceQuery {
            kind: ExecutiveMetricKind::OverdueRequired,
            id: "assignment-1".to_owned(),
            from_ms: None,
            to_ms: None,
        };
        let missing = ev_port(EvRec::new(200, r#"{"row":null}"#));
        assert_eq!(ev_run(missing.get_evidence(&query)), Ok(None));
        let malformed = ev_port(EvRec::new(200, r#"{"row":{"id":"x","status":"assigned"}}"#));
        assert!(matches!(
            ev_run(malformed.get_evidence(&query)),
            Err(LearnError::Unavailable(_))
        ));
    }

    #[test]
    fn http_evidence_detail_mismatched_id_and_denied_are_closed() {
        let query = EvidenceQuery {
            kind: ExecutiveMetricKind::Completions,
            id: "event-1".to_owned(),
            from_ms: Some(100),
            to_ms: Some(200),
        };
        let mismatched = ev_port(EvRec::new(
            200,
            r#"{"row":{"id":"event-2","assignment_id":"a1","event_version":2,"status":"completed","created_at":1700000000000,"course_title":"Safety","required_for":null}}"#,
        ));
        assert!(matches!(
            ev_run(mismatched.get_evidence(&query)),
            Err(LearnError::Unavailable(_))
        ));
        let overdue_query = EvidenceQuery {
            kind: ExecutiveMetricKind::OverdueRequired,
            id: "assignment-1".to_owned(),
            from_ms: None,
            to_ms: None,
        };
        let overdue_mismatched = ev_port(EvRec::new(
            200,
            r#"{"row":{"id":"assignment-2","version":3,"status":"assigned","due_date":"2026-11-25","updated_at":1700000000000,"course_title":"Safety","required_for":"Staff"}}"#,
        ));
        assert!(matches!(
            ev_run(overdue_mismatched.get_evidence(&overdue_query)),
            Err(LearnError::Unavailable(_))
        ));
        let denied = ev_port(EvRec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"no"}}"#,
        ));
        assert_eq!(
            ev_run(denied.get_evidence(&query)),
            Err(LearnError::Forbidden)
        );
    }

    #[test]
    fn http_evidence_ints_above_safe_range_are_malformed() {
        let query = EvidenceQuery {
            kind: ExecutiveMetricKind::Completions,
            id: "event-1".to_owned(),
            from_ms: Some(100),
            to_ms: Some(200),
        };
        let over = ev_port(EvRec::new(
            200,
            r#"{"row":{"id":"event-1","event_version":9007199254740992,"status":"completed","created_at":1700000000000,"course_title":"Safety"}}"#,
        ));
        assert!(matches!(
            ev_run(over.get_evidence(&query)),
            Err(LearnError::Unavailable(_))
        ));
        let at_max = ev_port(EvRec::new(
            200,
            r#"{"row":{"id":"event-1","event_version":9007199254740991,"status":"completed","created_at":1700000000000,"course_title":"Safety"}}"#,
        ));
        let row = ev_run(at_max.get_evidence(&query))
            .expect("max safe version accepted")
            .expect("row present");
        assert_eq!(row.event_version, Some(9_007_199_254_740_991));
    }

    #[test]
    fn row_ints_above_safe_range_are_malformed() {
        let over = 9_007_199_254_740_992_i64;
        let at_max = 9_007_199_254_740_991_i64;
        let course = |duration: i64, version: i64| {
            serde_json::json!({
                "id": "course-1",
                "title": "Safety basics",
                "description": "Work safely",
                "provider": "Internal",
                "duration_minutes": duration,
                "required_for": null,
                "status": "draft",
                "version": version,
                "created_by": "user-1",
                "can_read_documents": true,
                "can_manage_documents": false,
            })
        };
        assert!(course_of(&course(over, 1)).is_none());
        assert!(course_of(&course(60, over)).is_none());
        assert!(course_of(&course(0, 1)).is_none());
        let parsed = course_of(&course(at_max, at_max)).expect("max safe course accepted");
        assert_eq!(parsed.duration_min, at_max);
        assert_eq!(parsed.version, at_max);
        let event = |created_at: i64| {
            serde_json::json!({
                "id": "event-1",
                "action": "complete",
                "actor_id": "user-1",
                "reason": "Finished the course",
                "status": "completed",
                "created_at": created_at,
            })
        };
        assert!(event_of(&event(over)).is_none());
        assert!(event_of(&event(at_max)).is_some());
        let handoff = |version: i64| {
            serde_json::json!({
                "id": "handoff-1",
                "status": "pending",
                "eligibility_code": "SAFETY",
                "source_assignment_version": version,
            })
        };
        assert!(handoff_of(&handoff(over)).is_none());
        assert!(handoff_of(&handoff(at_max)).is_some());
        let certificate = |version: i64| {
            serde_json::json!({
                "id": "cert-1",
                "completion_kind": "completed",
                "eligibility_code": "SAFETY",
                "valid_from": "2026-01-01",
                "expires_on": null,
                "evidence_ref": "evidence-1",
                "source_assignment_version": version,
                "revocation_id": null,
            })
        };
        assert!(certificate_of(&certificate(over)).is_none());
        assert!(certificate_of(&certificate(at_max)).is_some());
        let consumption = |created_at: i64| {
            serde_json::json!({
                "id": "use-1",
                "election_id": "election-1",
                "purpose": "benefit",
                "created_at": created_at,
            })
        };
        assert!(consumption_of(&consumption(over)).is_none());
        assert!(consumption_of(&consumption(at_max)).is_some());
    }

    #[test]
    fn course_of_accepts_server_row_without_document_flags() {
        let row: Value = serde_json::from_str(
            r#"{"id":"learning-course-lane276-course-1","company_id":"local-co","title":"Lane276 safety basics","description":"Practical operating and emergency-stop procedure.","provider":"Internal academy","duration_minutes":60,"required_for":"all_staff","status":"draft","created_by":"usr_first_admin_772a7ed6-703a-45d0-9172-ed2f0b856136","reviewed_by":null,"reviewed_at":null,"version":1,"created_at":1797651593023,"updated_at":1797651593023}"#,
        )
        .expect("server course row");
        let parsed = course_of(&row).expect("server course row accepted");
        assert_eq!(parsed.id, "learning-course-lane276-course-1");
        assert_eq!(parsed.title, "Lane276 safety basics");
        assert_eq!(parsed.duration_min, 60);
        assert_eq!(parsed.required_for, "all_staff");
        assert_eq!(parsed.state, "draft");
        assert!(!parsed.can_read_documents);
        assert!(!parsed.can_manage_documents);
    }

    #[test]
    fn doc_flags_derive_absent_read_from_manage_and_reject_wrong_types() {
        let base = |extra: Value| {
            let mut row = serde_json::json!({
                "id": "course-1",
                "title": "Safety basics",
                "description": "Work safely",
                "provider": "Internal",
                "duration_minutes": 60,
                "required_for": null,
                "status": "draft",
                "version": 1,
                "created_by": "user-1",
            });
            for (key, value) in extra.as_object().expect("extra object") {
                row.as_object_mut()
                    .expect("row object")
                    .insert(key.clone(), value.clone());
            }
            row
        };
        let both = course_of(&base(serde_json::json!({}))).expect("absent flags accepted");
        assert!(!both.can_read_documents && !both.can_manage_documents);
        let manage_only =
            course_of(&base(serde_json::json!({"can_manage_documents": true})))
                .expect("manage-only accepted");
        assert!(manage_only.can_read_documents && manage_only.can_manage_documents);
        let explicit = course_of(&base(serde_json::json!({
            "can_read_documents": true,
            "can_manage_documents": false,
        })))
        .expect("explicit flags accepted");
        assert!(explicit.can_read_documents && !explicit.can_manage_documents);
        let nulls = course_of(&base(serde_json::json!({
            "can_read_documents": null,
            "can_manage_documents": null,
        })))
        .expect("null flags accepted");
        assert!(!nulls.can_read_documents && !nulls.can_manage_documents);
        assert!(course_of(&base(serde_json::json!({"can_read_documents": "yes"}))).is_none());
        assert!(course_of(&base(serde_json::json!({"can_manage_documents": 1}))).is_none());
        assert_eq!(
            doc_flags(
                &serde_json::json!({}),
                "canReadDocuments",
                "canManageDocuments"
            ),
            Some((false, false))
        );
        assert_eq!(
            doc_flags(
                &serde_json::json!({"canManageDocuments": true}),
                "canReadDocuments",
                "canManageDocuments"
            ),
            Some((true, true))
        );
        assert_eq!(
            doc_flags(
                &serde_json::json!({"canReadDocuments": "yes"}),
                "canReadDocuments",
                "canManageDocuments"
            ),
            None
        );
    }

    #[test]
    fn http_course_reads_accept_server_payload_without_document_flags() {
        let course = r#"{"id":"learning-course-lane276-course-1","company_id":"local-co","title":"Lane276 safety basics","description":"Practical operating and emergency-stop procedure.","provider":"Internal academy","duration_minutes":60,"required_for":"all_staff","status":"draft","created_by":"usr_first_admin_772a7ed6-703a-45d0-9172-ed2f0b856136","reviewed_by":null,"reviewed_at":null,"version":1,"created_at":1797651593023,"updated_at":1797651593023}"#;
        let workspace = format!(
            r#"{{"data":{{"courses":[{course}],"assignments":[],"people":[],"canWrite":true,"canReview":true,"actorId":"user-1"}},"context":{{}}}}"#
        );
        let detail_body = format!(r#"{{"data":{course},"context":{{}}}}"#);
        let rec = DocRec::new(
            vec![doc_reply(200, &workspace), doc_reply(200, &detail_body)],
            Vec::new(),
            200,
            "{}",
        );
        let port = doc_port(rec);
        let page = ev_run(port.list_courses()).expect("workspace accepted");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "learning-course-lane276-course-1");
        assert!(!page.items[0].can_read_documents && !page.items[0].can_manage_documents);
        let detail = ev_run(port.get_course("learning-course-lane276-course-1"))
            .expect("course detail accepted")
            .expect("course present");
        assert_eq!(detail.title, "Lane276 safety basics");
        assert!(!detail.can_read_documents && !detail.can_manage_documents);
    }

    #[test]
    fn http_get_course_redrives_workspace_emitted_erpx_v1_id() {
        let emitted = "learning-course-erpx-v1-06ec3a6881958c29fd6ba5006c844ef8babc0220b884ffc9955b7b88ce9b6fe5";
        let course = format!(
            r#"{{"id":"{emitted}","company_id":"local-co","title":"Legacy safety basics","description":"Practical operating and emergency-stop procedure.","provider":"Internal academy","duration_minutes":60,"required_for":"all_staff","status":"draft","created_by":"usr_first_admin_772a7ed6-703a-45d0-9172-ed2f0b856136","reviewed_by":null,"reviewed_at":null,"version":1,"created_at":1797651593023,"updated_at":1797651593023}}"#
        );
        let workspace = format!(
            r#"{{"data":{{"courses":[{course}],"assignments":[],"people":[],"canWrite":true,"canReview":true,"actorId":"user-1"}},"context":{{}}}}"#
        );
        let detail_body = format!(r#"{{"data":{course},"context":{{}}}}"#);
        let rec = DocRec::new(
            vec![doc_reply(200, &workspace), doc_reply(200, &detail_body)],
            Vec::new(),
            200,
            "{}",
        );
        let port = doc_port(rec.clone());
        let page = ev_run(port.list_courses()).expect("workspace accepted");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, emitted);
        let detail = ev_run(port.get_course(&page.items[0].id))
            .expect("legacy course detail accepted")
            .expect("course present");
        assert_eq!(detail.id, emitted);
        assert_eq!(detail.title, "Legacy safety basics");
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[1].1,
            format!(
                "https://acme.test/api/v1/holdings/acme/learning/courses/{emitted}"
            )
        );
    }

    #[test]
    fn http_list_assignments_reads_workspace_rows() {
        let assignment = |id: &str, status: &str, score: &str, learner: &str| {
            format!(
                r#"{{"id":"{id}","company_id":"co1","branch_id":"br1","department_id":null,"course_id":"c1","course_version":1,"learner_id":"p1","due_date":"2026-01-15","status":"{status}","attendance":null,"score_bps":{score},"result_evidence":null,"completion_reason":null,"created_by":"user-1","version":1,"created_at":10,"updated_at":10,"course_title":"Safety basics","required_for":null,"learner_name":{learner},"learner_eligible":1}}"#
            )
        };
        let workspace = format!(
            r#"{{"data":{{"courses":[],"assignments":[{a1},{a2}],"people":[],"canWrite":true,"canReview":true,"actorId":"user-1"}},"context":{{}}}}"#,
            a1 = assignment("a1", "assigned", "null", "null"),
            a2 = assignment("a2", "completed", "8500", r#""Niran""#),
        );
        let malformed = format!(
            r#"{{"data":{{"courses":[],"assignments":[{}],"people":[],"canWrite":true,"canReview":true,"actorId":"user-1"}},"context":{{}}}}"#,
            assignment("a3", "completed", "10001", r#""Niran""#),
        );
        let rec = DocRec::new(
            vec![doc_reply(200, &workspace), doc_reply(200, &malformed)],
            Vec::new(),
            200,
            "{}",
        );
        let port = doc_port(rec.clone());
        let page = ev_run(port.list_assignments()).expect("assignments accepted");
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].id, "a1");
        assert_eq!(page.items[0].state, "assigned");
        assert_eq!(page.items[0].learner_name, "");
        assert_eq!(page.items[0].score_bps, None);
        assert_eq!(page.items[1].id, "a2");
        assert_eq!(page.items[1].course_title, "Safety basics");
        assert_eq!(page.items[1].learner_name, "Niran");
        assert_eq!(page.items[1].score_bps, Some(8500));
        assert_eq!(
            ev_run(port.list_assignments()).expect_err("malformed assignment rejected"),
            LearnError::Unavailable("malformed assignment row".to_owned())
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        for call in &calls {
            assert_eq!(call.0, "GET");
            assert_eq!(
                call.1,
                "https://acme.test/api/v1/holdings/acme/learning/workspace"
            );
        }
    }

    #[test]
    fn http_get_course_rejects_blank_id_and_foreign_company_reply() {
        let blank_rec = DocRec::new(Vec::new(), Vec::new(), 200, "{}");
        let blank_port = doc_port(blank_rec.clone());
        assert_eq!(
            ev_run(blank_port.get_course("   ")).expect_err("blank course id rejected"),
            LearnError::Invalid("course id is required".to_owned())
        );
        assert!(blank_rec.calls().is_empty());

        let row = |company_id: &str| {
            format!(
                r#"{{"id":"course-1","company_id":"{company_id}","title":"Safety basics","description":"Basics","provider":"Internal","duration_minutes":60,"required_for":"all_staff","status":"draft","created_by":"user-1","version":1}}"#
            )
        };
        let detail = |company_id: &str| {
            doc_reply(
                200,
                &format!(r#"{{"data":{},"context":{{}}}}"#, row(company_id)),
            )
        };
        let rec = DocRec::new(
            vec![detail("co2"), detail("co1")],
            Vec::new(),
            200,
            "{}",
        );
        let scoped = HttpLearnPort::new(
            "https://acme.test",
            "acme",
            Vec::new(),
            rec.clone(),
        )
        .with_context(
            Context::new("co1", "asg1", 7, 3, None, None).expect("context"),
        );
        assert_eq!(
            ev_run(scoped.get_course(" course-1 "))
                .expect_err("foreign company rejected"),
            LearnError::Unavailable("course company mismatch".to_owned())
        );
        let own = ev_run(scoped.get_course(" course-1 "))
            .expect("own company accepted")
            .expect("course present");
        assert_eq!(own.id, "course-1");
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        for call in &calls {
            assert_eq!(
                call.1,
                "https://acme.test/api/v1/holdings/acme/learning/courses/course-1"
            );
        }

        let raw_detail = |company: &str| {
            doc_reply(
                200,
                &format!(
                    r#"{{"data":{{"id":"course-1","company_id":{company},"title":"Safety basics","description":"Basics","provider":"Internal","duration_minutes":60,"required_for":"all_staff","status":"draft","created_by":"user-1","version":1}},"context":{{}}}}"#
                ),
            )
        };
        let missing_detail = doc_reply(
            200,
            r#"{"data":{"id":"course-1","title":"Safety basics","description":"Basics","provider":"Internal","duration_minutes":60,"required_for":"all_staff","status":"draft","created_by":"user-1","version":1},"context":{}}"#,
        );
        let bad_rec = DocRec::new(
            vec![
                missing_detail,
                raw_detail("\"\""),
                raw_detail("\"   \""),
                raw_detail("null"),
                raw_detail("42"),
                raw_detail("\" co1 \""),
            ],
            Vec::new(),
            200,
            "{}",
        );
        let bad_scoped = HttpLearnPort::new(
            "https://acme.test",
            "acme",
            Vec::new(),
            bad_rec.clone(),
        )
        .with_context(
            Context::new("co1", "asg1", 7, 3, None, None).expect("context"),
        );
        for _ in 0..5 {
            assert_eq!(
                ev_run(bad_scoped.get_course("course-1"))
                    .expect_err("missing or malformed company rejected"),
                LearnError::Unavailable("course company mismatch".to_owned())
            );
        }
        let padded_own = ev_run(bad_scoped.get_course("course-1"))
            .expect("padded own company accepted")
            .expect("course present");
        assert_eq!(padded_own.id, "course-1");
        assert_eq!(bad_rec.calls().len(), 6);
    }

    #[test]
    fn http_change_course_success_posts_then_rereads() {
        let receipt = doc_reply(
            200,
            r#"{"data":{"id":"course-1","status":"published","version":2},"context":{}}"#,
        );
        let reread = doc_reply(
            200,
            r#"{"data":{"id":"course-1","company_id":"co1","title":"Safety basics","description":"Basics","provider":"Internal","duration_minutes":60,"required_for":"all_staff","status":"published","created_by":"user-1","version":2},"context":{}}"#,
        );
        let assignment_row = r#"{"id":"a1","course_id":"course-1","course_title":"Safety basics","learner_name":"Niran","due_date":"2026-01-15","status":"assigned","score_bps":null,"attendance":null,"result_evidence":null,"completion_reason":null,"required_for":"all_staff","version":1,"learner_id":"p1","learner_eligible":true}"#;
        let assignment_reply = doc_reply(
            200,
            &format!(r#"{{"data":{{"assignment":{assignment_row}}},"context":{{}}}}"#),
        );
        let detail_reply = doc_reply(
            200,
            &format!(
                r#"{{"data":{{"assignment":{assignment_row},"canWrite":true,"canReview":false,"actorId":"user-1","history":[],"handoff":null,"certificate":null,"benefitContinuation":null}},"context":{{}}}}"#
            ),
        );
        let rec = DocRec::new(
            vec![reread, assignment_reply, detail_reply],
            vec![receipt],
            200,
            "{}",
        );
        let port = doc_port(rec.clone());
        let change = CourseChange {
            action: CourseAction::Publish,
            expected_version: 1,
            reason: "Ready to publish now".to_owned(),
        };
        let course = ev_run(port.change_course(" course-1 ", &change, "review-key-12345"))
            .expect("padded course id review succeeds");
        assert_eq!(course.id, "course-1");
        assert_eq!(course.state, "published");
        assert_eq!(course.version, 2);
        let assignment = ev_run(port.get_assignment(" a1 "))
            .expect("padded assignment id accepted")
            .expect("assignment present");
        assert_eq!(assignment.id, "a1");
        let detail = ev_run(port.get_assignment_detail(" a1 "))
            .expect("padded assignment detail id accepted")
            .expect("detail present");
        assert_eq!(detail.assignment.id, "a1");
        let calls = rec.calls();
        assert_eq!(calls.len(), 4);
        assert_eq!(calls[0].0, "POST");
        for call in &calls {
            assert!(!call.1.contains("%20"), "{}", call.1);
        }
        assert!(
            calls[0].1.ends_with("/learning/courses/course-1"),
            "{}",
            calls[0].1
        );
        assert!(
            calls[1].1.ends_with("/learning/courses/course-1"),
            "{}",
            calls[1].1
        );
        assert!(
            calls[2].1.ends_with("/learning/assignments/a1"),
            "{}",
            calls[2].1
        );
        assert!(
            calls[3].1.ends_with("/learning/assignments/a1"),
            "{}",
            calls[3].1
        );
    }

    #[test]
    fn http_complete_assignment_requires_matching_receipt_and_version() {
        let detail = |version: i64| {
            let row = format!(
                r#"{{"id":"a1","course_id":"course-1","course_title":"Safety basics","learner_name":"Niran","due_date":"2026-01-15","status":"completed","score_bps":9000,"attendance":"attended","result_evidence":"evidence-1","completion_reason":"Done now","required_for":"all_staff","version":{version},"learner_id":"p1","learner_eligible":true}}"#
            );
            doc_reply(
                200,
                &format!(
                    r#"{{"data":{{"assignment":{row},"canWrite":true,"canReview":false,"actorId":"user-1","history":[],"handoff":null,"certificate":null,"benefitContinuation":null}},"context":{{}}}}"#
                ),
            )
        };
        let change = AssignmentChange {
            action: AssignmentAction::Complete,
            expected_version: 2,
            reason: "Finished the course".to_owned(),
            attendance: Some("attended".to_owned()),
            score_bps: Some(9000),
            evidence: Some("evidence-1".to_owned()),
            attachment_set_ids: Vec::new(),
            certificate_valid_from: None,
            certificate_expires_on: None,
        };
        let run = |receipt: TransportResponse, reread: TransportResponse| {
            let port = doc_port(DocRec::new(vec![reread], vec![receipt], 200, "{}"));
            ev_run(port.change_assignment(" a1 ", &change, "action-key-123456"))
        };
        let ok = run(
            doc_reply(
                200,
                r#"{"data":{"id":"a1","status":"completed","version":3},"context":{}}"#,
            ),
            detail(3),
        )
        .expect("matching completion receipt succeeds");
        assert_eq!(ok.assignment.id, "a1");
        assert_eq!(ok.assignment.state, "completed");
        assert_eq!(ok.version, 3);
        assert_eq!(
            run(
                doc_reply(
                    200,
                    r#"{"data":{"id":"a9","status":"completed","version":3},"context":{}}"#,
                ),
                detail(3),
            ),
            Err(LearnError::Unavailable(
                "Saved, but the enrollment receipt did not match after saving. Refresh the enrollment."
                    .to_owned()
            ))
        );
        assert_eq!(
            run(doc_reply(200, r#"{"data":{},"context":{}}"#), detail(3)),
            Err(LearnError::Unavailable(
                "missing enrollment id after saving".to_owned()
            ))
        );
        assert!(matches!(
            run(
                doc_reply(
                    200,
                    r#"{"data":{"id":"a1","status":"completed","version":3},"context":{}}"#,
                ),
                detail(2),
            ),
            Err(LearnError::Unavailable(_))
        ));
    }

    #[test]
    fn http_saved_readback_errors_stay_saved_but_except_unauthorized() {
        let course_change = CourseChange {
            action: CourseAction::Publish,
            expected_version: 1,
            reason: "Ready to publish now".to_owned(),
        };
        let run_course = |reread: TransportResponse| {
            let rec = DocRec::new(
                vec![reread],
                vec![doc_reply(
                    200,
                    r#"{"data":{"id":"course-1","status":"published","version":2},"context":{}}"#,
                )],
                200,
                "{}",
            );
            let port = doc_port(rec.clone());
            let out = ev_run(port.change_course("course-1", &course_change, "review-key-12345"));
            assert_eq!(rec.calls().len(), 2);
            assert_eq!(rec.calls()[0].0, "POST");
            out
        };
        assert_eq!(
            run_course(doc_reply(
                409,
                r#"{"error":{"code":"LEARNING_CONFLICT","message":"stale"}}"#,
            )),
            Err(LearnError::Unavailable(
                "Saved, but the reviewed course could not be re-read. Refresh the course."
                    .to_owned()
            ))
        );
        assert_eq!(
            run_course(doc_reply(
                401,
                r#"{"error":{"code":"UNAUTHENTICATED","message":"sign in"}}"#,
            )),
            Err(LearnError::Unauthorized)
        );
        let assignment_change = AssignmentChange {
            action: AssignmentAction::Complete,
            expected_version: 2,
            reason: "Finished the course".to_owned(),
            attendance: Some("attended".to_owned()),
            score_bps: Some(9000),
            evidence: Some("evidence-1".to_owned()),
            attachment_set_ids: Vec::new(),
            certificate_valid_from: None,
            certificate_expires_on: None,
        };
        let rec = DocRec::new(
            vec![doc_reply(
                500,
                r#"{"error":{"code":"LEARNING_UNAVAILABLE","message":"offline"}}"#,
            )],
            vec![doc_reply(
                200,
                r#"{"data":{"id":"a1","status":"completed","version":3},"context":{}}"#,
            )],
            200,
            "{}",
        );
        let port = doc_port(rec.clone());
        assert_eq!(
            ev_run(port.change_assignment("a1", &assignment_change, "action-key-123456")),
            Err(LearnError::Unavailable(
                "Saved, but the updated enrollment could not be re-read. Refresh the enrollment."
                    .to_owned()
            ))
        );
        assert_eq!(rec.calls().len(), 2);
        assert_eq!(rec.calls()[0].0, "POST");
        let draft = doc_set_json(
            "set-1",
            "learning_course",
            "course-1",
            "course_material",
            3,
            "draft",
            &format!("[{}]", doc_link_json("link-1", "available", "draft")),
        );
        let checksum = "a".repeat(64);
        let bind_body = format!("{{\"setId\":\"set-1\",\"version\":4,\"manifest\":[{{\"linkId\":\"link-1\",\"sourceId\":\"src-1\",\"purposeKey\":\"course_material\",\"checksumSha256\":\"{checksum}\",\"mediaType\":\"application/pdf\",\"bytes\":15}}]}}");
        let rec = DocRec::new(
            vec![
                doc_list_reply(&draft),
                doc_reply(
                    409,
                    r#"{"error":{"code":"LEARNING_CONFLICT","message":"stale"}}"#,
                ),
            ],
            vec![doc_reply(200, &doc_data(&bind_body).body)],
            202,
            doc_upload_body(),
        );
        let port = doc_port(rec.clone());
        let snapshot = port.bind_course_documents("set-1", "course-1", 3, "learn-doc-bind-key-1");
        assert_eq!(
            ev_run(snapshot),
            Err(LearnError::Unavailable(
                "Saved, but the bound documents could not be re-read. Refresh the documents."
                    .to_owned()
            ))
        );
        assert_eq!(rec.calls().len(), 3);
        assert_eq!(
            rec.calls()
                .iter()
                .filter(|call| call.0 == "POST")
                .count(),
            1
        );
    }

    #[test]
    fn http_previous_scope_reply_never_enters_new_scope() {
        let course = r#"{"id":"c1","company_id":"co2","title":"Safety basics","description":"Basics","provider":"Internal","duration_minutes":60,"required_for":"all_staff","status":"draft","created_by":"user-2","reviewed_by":null,"reviewed_at":null,"version":1,"created_at":1,"updated_at":1}"#;
        let workspace = format!(
            r#"{{"data":{{"courses":[{course}],"assignments":[],"people":[],"canWrite":true,"canReview":false,"actorId":"user-2"}},"context":{{}}}}"#
        );
        let rec = DocRec::new(
            vec![
                doc_reply(
                    409,
                    r#"{"error":{"code":"LEARNING_CONFLICT","message":"co1 asg1 a1 already completed"}}"#,
                ),
                doc_reply(200, &workspace),
            ],
            Vec::new(),
            200,
            "{}",
        );
        let forged = vec![("x-erpx-context-company".to_owned(), "co-evil".to_owned())];
        let old = HttpLearnPort::new("https://acme.test", "acme", forged.clone(), rec.clone())
            .with_context(
                Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None)
                    .expect("old context"),
            );
        let new = HttpLearnPort::new("https://acme.test", "acme", forged, rec.clone())
            .with_context(
                Context::new(
                    "co2",
                    "asg2",
                    9,
                    5,
                    Some("sin".to_owned()),
                    Some("ops".to_owned()),
                )
                .expect("new context"),
            );
        assert_eq!(
            ev_run(old.list_courses()).expect_err("old scope keeps its failure"),
            LearnError::Conflict("co1 asg1 a1 already completed".to_owned())
        );
        let page = ev_run(new.list_courses()).expect("new scope read");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "c1");
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        let sent = |idx: usize, name: &str| -> Vec<String> {
            calls[idx]
                .3
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
                .collect()
        };
        assert_eq!(sent(0, "x-erpx-context-company"), vec!["co1".to_owned()]);
        assert_eq!(sent(0, "x-erpx-context-assignment"), vec!["asg1".to_owned()]);
        assert_eq!(sent(0, "x-erpx-workspace-branch"), vec!["bkk".to_owned()]);
        assert!(sent(0, "x-erpx-workspace-department").is_empty());
        assert_eq!(sent(1, "x-erpx-context-company"), vec!["co2".to_owned()]);
        assert_eq!(sent(1, "x-erpx-context-assignment"), vec!["asg2".to_owned()]);
        assert_eq!(sent(1, "x-erpx-workspace-branch"), vec!["sin".to_owned()]);
        assert_eq!(
            sent(1, "x-erpx-workspace-department"),
            vec!["ops".to_owned()]
        );
    }

    #[test]
    fn http_assignment_detail_accepts_server_envelope_without_document_flags() {
        let assignment = r#"{"id":"a1","company_id":"local-co","branch_id":"branch-276","department_id":"dept-276","course_id":"learning-course-lane276-course-1","course_version":1,"learner_id":"p1","due_date":"2026-01-15","status":"in_progress","attendance":null,"score_bps":9000,"result_evidence":null,"completion_reason":null,"created_by":"user-1","version":2,"created_at":1,"updated_at":2,"course_title":"Lane276 safety basics","required_for":"all_staff","learner_name":"Niran","learner_eligible":true}"#;
        let body = format!(
            r#"{{"data":{{"courses":[],"assignments":[],"people":[],"canWrite":true,"canReview":false,"actorId":"user-1","assignment":{assignment},"history":[],"handoff":null,"certificate":null,"benefitContinuation":null}},"context":{{}}}}"#
        );
        let rec = DocRec::new(vec![doc_reply(200, &body)], Vec::new(), 200, "{}");
        let port = doc_port(rec);
        let detail = ev_run(port.get_assignment_detail("a1"))
            .expect("detail accepted")
            .expect("detail present");
        assert!(detail.can_write && !detail.can_review);
        assert!(!detail.can_read_documents && !detail.can_manage_documents);
    }

    #[test]
    fn http_evidence_search_cursor_and_parse() {
        let body = r#"{"rows":[{"id":"a1","version":3,"status":"assigned","due_date":"2026-11-25","updated_at":1700000000000,"course_title":"Safety","required_for":"Staff"}]}"#;
        let rec = EvRec::new(200, body);
        let port = ev_port(rec.clone());
        let query = EvidenceSearchQuery {
            kind: ExecutiveMetricKind::OverdueRequired,
            query: " saf ".to_owned(),
            from_ms: None,
            to_ms: None,
            limit: 25,
            cursor: Some(EvidenceCursor {
                created_at: None,
                due_date: Some("2026-11-20".to_owned()),
                id: "a0".to_owned(),
            }),
        };
        let rows = ev_run(port.search_evidence(&query)).expect("search read");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].due_date.as_deref(), Some("2026-11-25"));
        assert_eq!(rows[0].required_for.as_deref(), Some("Staff"));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.contains("/learning/evidence-search"), "{}", calls[0].0);
        assert!(calls[0].0.contains(r#""kind":"overdue-required-learning""#), "{}", calls[0].0);
        assert!(calls[0].0.contains(r#""query":"saf""#), "{}", calls[0].0);
        assert!(calls[0].0.contains(r#""limit":25"#), "{}", calls[0].0);
        assert!(calls[0].0.contains(r#""dueDate":"2026-11-20""#), "{}", calls[0].0);
        assert!(!calls[0].0.contains("toExclusive"), "{}", calls[0].0);
    }

    #[test]
    fn http_evidence_search_rejects_out_of_scope_rows() {
        let run = |body: String, query: EvidenceSearchQuery| {
            let port = ev_port(EvRec::new(200, &body));
            ev_run(port.search_evidence(&query))
        };
        let completions = |cursor: Option<EvidenceCursor>| EvidenceSearchQuery {
            kind: ExecutiveMetricKind::Completions,
            query: String::new(),
            from_ms: Some(1_699_999_999_000),
            to_ms: Some(1_700_000_001_000),
            limit: 25,
            cursor,
        };
        let overdue = |cursor: Option<EvidenceCursor>| EvidenceSearchQuery {
            kind: ExecutiveMetricKind::OverdueRequired,
            query: String::new(),
            from_ms: None,
            to_ms: None,
            limit: 25,
            cursor,
        };
        let overdue_row = |id: &str, due: &str| {
            format!(
                r#"{{"id":"{id}","version":3,"status":"assigned","due_date":"{due}","updated_at":1700000000000,"course_title":"Safety","required_for":"Staff"}}"#
            )
        };
        let valid = format!(r#"{{"rows":[{}]}}"#, completion_row());
        assert_eq!(
            run(valid, completions(None)).expect("in-scope completion").len(),
            1
        );
        let cross_kind = format!(r#"{{"rows":[{}]}}"#, overdue_row("a1", "2026-11-25"));
        assert!(matches!(
            run(cross_kind, completions(None)),
            Err(LearnError::Unavailable(_))
        ));
        let out_of_range = r#"{"rows":[{"id":"event-1","assignment_id":"a1","event_version":2,"status":"completed","created_at":1700000001000,"course_title":"Safety"}]}"#.to_owned();
        assert!(matches!(
            run(out_of_range, completions(None)),
            Err(LearnError::Unavailable(_))
        ));
        let stale_cursor = format!(r#"{{"rows":[{}]}}"#, completion_row());
        let cursor = Some(EvidenceCursor {
            created_at: Some(1_699_999_999_999),
            due_date: None,
            id: "event-0".to_owned(),
        });
        assert!(matches!(
            run(stale_cursor, completions(cursor)),
            Err(LearnError::Unavailable(_))
        ));
        let before_cursor = format!(r#"{{"rows":[{}]}}"#, overdue_row("a1", "2026-11-25"));
        let cursor = Some(EvidenceCursor {
            created_at: None,
            due_date: Some("2026-11-30".to_owned()),
            id: "a0".to_owned(),
        });
        assert!(matches!(
            run(before_cursor, overdue(cursor)),
            Err(LearnError::Unavailable(_))
        ));
        let unordered = format!(
            r#"{{"rows":[{},{}]}}"#,
            overdue_row("a1", "2026-11-25"),
            overdue_row("a2", "2026-11-24")
        );
        assert!(matches!(
            run(unordered, overdue(None)),
            Err(LearnError::Unavailable(_))
        ));
        let mut small = overdue(None);
        small.limit = 1;
        let over_limit = format!(
            r#"{{"rows":[{}, {}, {}]}}"#,
            overdue_row("a1", "2026-11-25"),
            overdue_row("a2", "2026-11-26"),
            overdue_row("a3", "2026-11-27")
        );
        assert!(matches!(
            run(over_limit, small),
            Err(LearnError::Unavailable(_))
        ));
    }

    #[test]
    fn http_evidence_search_text_scope() {
        let run = |body: String, query: EvidenceSearchQuery| {
            let port = ev_port(EvRec::new(200, &body));
            ev_run(port.search_evidence(&query))
        };
        let completions = |text: &str| EvidenceSearchQuery {
            kind: ExecutiveMetricKind::Completions,
            query: text.to_owned(),
            from_ms: Some(1_699_999_999_000),
            to_ms: Some(1_700_000_001_000),
            limit: 25,
            cursor: None,
        };
        let overdue = |text: &str| EvidenceSearchQuery {
            kind: ExecutiveMetricKind::OverdueRequired,
            query: text.to_owned(),
            from_ms: None,
            to_ms: None,
            limit: 25,
            cursor: None,
        };
        let valid = format!(r#"{{"rows":[{}]}}"#, completion_row());
        assert!(matches!(
            run(valid.clone(), completions("missing")),
            Err(LearnError::Unavailable(_))
        ));
        assert_eq!(
            run(valid.clone(), completions("  SAF "))
                .expect("title text")
                .len(),
            1
        );
        assert_eq!(
            run(valid.clone(), completions("2023-11"))
                .expect("date text")
                .len(),
            1
        );
        assert_eq!(
            run(valid, completions("   ")).expect("blank text").len(),
            1
        );
        let unicode_row = r#"{"rows":[{"id":"event-9","assignment_id":"a9","event_version":2,"status":"completed","created_at":1700000000000,"course_title":"Café Safety"}]}"#;
        assert_eq!(
            run(unicode_row.to_owned(), completions("CAFÉ"))
                .expect("unicode text")
                .len(),
            1
        );
        let overdue_row = r#"{"rows":[{"id":"a1","version":3,"status":"in_progress","due_date":"2026-11-25","updated_at":1700000000000,"course_title":"Safety","required_for":"Staff"}]}"#;
        assert!(matches!(
            run(overdue_row.to_owned(), overdue("missing")),
            Err(LearnError::Unavailable(_))
        ));
        assert_eq!(
            run(overdue_row.to_owned(), overdue("IN_PROG"))
                .expect("status text")
                .len(),
            1
        );
        assert_eq!(
            run(overdue_row.to_owned(), overdue("2026-11-2"))
                .expect("due text")
                .len(),
            1
        );
        assert_eq!(
            run(overdue_row.to_owned(), overdue("staff"))
                .expect("required text")
                .len(),
            1
        );
    }

    #[test]
    fn http_evidence_search_overdue_as_of_boundary() {
        let run = |body: String, query: EvidenceSearchQuery| {
            let port = ev_port(EvRec::new(200, &body));
            ev_run(port.search_evidence(&query))
        };
        let overdue = EvidenceSearchQuery {
            kind: ExecutiveMetricKind::OverdueRequired,
            query: String::new(),
            from_ms: None,
            to_ms: None,
            limit: 25,
            cursor: None,
        };
        let row = |due: &str| {
            format!(
                r#"{{"id":"a1","version":3,"status":"assigned","due_date":"{due}","updated_at":1700000000000,"course_title":"Safety","required_for":"Staff"}}"#
            )
        };
        let with_as_of = |due: &str, as_of: &str| {
            format!(r#"{{"rows":[{}],"as_of":"{as_of}"}}"#, row(due))
        };
        assert_eq!(
            run(with_as_of("2026-11-25", "2026-11-26"), overdue.clone())
                .expect("due before as_of")
                .len(),
            1
        );
        assert!(matches!(
            run(with_as_of("2026-11-26", "2026-11-26"), overdue.clone()),
            Err(LearnError::Unavailable(_))
        ));
        assert!(matches!(
            run(with_as_of("2026-11-27", "2026-11-26"), overdue.clone()),
            Err(LearnError::Unavailable(_))
        ));
        assert!(matches!(
            run(with_as_of("2026-11-25", "2026-13-26"), overdue.clone()),
            Err(LearnError::Unavailable(_))
        ));
        let no_as_of = format!(r#"{{"rows":[{}]}}"#, row("2026-11-27"));
        assert_eq!(
            run(no_as_of, overdue.clone()).expect("no as_of").len(),
            1
        );
        let detail = EvidenceQuery {
            kind: ExecutiveMetricKind::OverdueRequired,
            id: "a1".to_owned(),
            from_ms: None,
            to_ms: None,
        };
        let at_boundary = format!(r#"{{"row":{},"as_of":"2026-11-25"}}"#, row("2026-11-25"));
        let detail_port = ev_port(EvRec::new(200, &at_boundary));
        assert!(matches!(
            ev_run(detail_port.get_evidence(&detail)),
            Err(LearnError::Unavailable(_))
        ));
        let past_boundary = format!(r#"{{"row":{},"as_of":"2026-11-26"}}"#, row("2026-11-25"));
        let detail_port = ev_port(EvRec::new(200, &past_boundary));
        assert!(ev_run(detail_port.get_evidence(&detail))
            .expect("detail due before as_of")
            .is_some());
    }

    #[test]
    fn http_evidence_sends_workspace_slugs_without_context_id_headers() {
        let rec = EvRec::new(
            200,
            &format!(r#"{{"row":{}}}"#, completion_row()),
        );
        let context = Context::new(
            "co1",
            "asg1",
            7,
            3,
            Some("bkk".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("slugged context");
        let port = HttpLearnPort::new(
            "https://acme.test",
            "acme",
            vec![
                ("x-erpx-context-branch".to_owned(), "branch-real-id".to_owned()),
                (
                    "x-erpx-context-department".to_owned(),
                    "department-real-id".to_owned(),
                ),
            ],
            rec.clone(),
        )
        .with_context(context);
        let query = EvidenceQuery {
            kind: ExecutiveMetricKind::Completions,
            id: "event-1".to_owned(),
            from_ms: Some(100),
            to_ms: Some(200),
        };
        let row = ev_run(port.get_evidence(&query))
            .expect("detail read")
            .expect("row present");
        assert_eq!(row.id, "event-1");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        let headers = &calls[0].1;
        let sent = |name: &str| -> Vec<String> {
            headers
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
                .collect()
        };
        assert_eq!(sent("x-erpx-workspace-branch"), vec!["bkk".to_owned()]);
        assert_eq!(sent("x-erpx-workspace-department"), vec!["ops".to_owned()]);
        assert!(sent("x-erpx-context-branch").is_empty());
        assert!(sent("x-erpx-context-department").is_empty());
    }

    #[test]
    fn http_send_strips_stale_role_and_id_headers_and_preserves_allowed() {
        let rec = EvRec::new(
            200,
            &format!(r#"{{"row":{}}}"#, completion_row()),
        );
        let context = Context::new("co1", "asg1", 7, 3, None, None).expect("context");
        let port = HttpLearnPort::new(
            "https://acme.test",
            "acme",
            vec![
                ("x-erpx-context-company".to_owned(), "co-evil".to_owned()),
                (
                    "X-ERPX-CONTEXT-COMPANY".to_owned(),
                    "co-evil-2".to_owned(),
                ),
                (
                    "x-erpx-workspace-branch".to_owned(),
                    "branch-evil".to_owned(),
                ),
                (
                    "x-erpx-workspace-department".to_owned(),
                    "department-evil".to_owned(),
                ),
                ("x-erpx-context-role".to_owned(), "owner".to_owned()),
                ("x-erpx-context-roles".to_owned(), "owner".to_owned()),
                (
                    "x-erpx-context-branch-id".to_owned(),
                    "branch-evil".to_owned(),
                ),
                (
                    "x-erpx-context-department-id".to_owned(),
                    "department-evil".to_owned(),
                ),
                ("x-erpx-context-actor".to_owned(), "user-evil".to_owned()),
                (
                    "x-erpx-context-holding".to_owned(),
                    "hold-evil".to_owned(),
                ),
                (
                    "x-erpx-context-session".to_owned(),
                    "session-evil".to_owned(),
                ),
                (
                    "x-erpx-context-expires-at".to_owned(),
                    "0".to_owned(),
                ),
                ("x-erpx-context-record".to_owned(), "stale-record".to_owned()),
                (
                    "X-ERPX-CONTEXT-RECORD".to_owned(),
                    "stale-record-2".to_owned(),
                ),
                ("cookie".to_owned(), "session=test".to_owned()),
                ("authorization".to_owned(), "Bearer test".to_owned()),
                (
                    "x-erpx-requested-company".to_owned(),
                    "co1".to_owned(),
                ),
            ],
            rec.clone(),
        )
        .with_context(context);
        let query = EvidenceQuery {
            kind: ExecutiveMetricKind::Completions,
            id: "event-1".to_owned(),
            from_ms: Some(100),
            to_ms: Some(200),
        };
        let row = ev_run(port.get_evidence(&query))
            .expect("detail read")
            .expect("row present");
        assert_eq!(row.id, "event-1");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        let headers = &calls[0].1;
        let sent = |name: &str| -> Vec<String> {
            headers
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
                .collect()
        };
        assert_eq!(sent("x-erpx-context-company"), vec!["co1".to_owned()]);
        for name in [
            "x-erpx-workspace-branch",
            "x-erpx-workspace-department",
            "x-erpx-context-role",
            "x-erpx-context-roles",
            "x-erpx-context-branch-id",
            "x-erpx-context-department-id",
            "x-erpx-context-actor",
            "x-erpx-context-holding",
            "x-erpx-context-session",
            "x-erpx-context-expires-at",
            "x-erpx-context-record",
        ] {
            assert!(sent(name).is_empty(), "{name}");
        }
        assert_eq!(sent("cookie"), vec!["session=test".to_owned()]);
        assert_eq!(sent("authorization"), vec!["Bearer test".to_owned()]);
        assert_eq!(
            sent("x-erpx-requested-company"),
            vec!["co1".to_owned()]
        );
    }

    #[test]
    fn http_get_post_put_strip_stale_record_preserve_fresh_and_auth() {
        let rec = DocRec::new(
            vec![doc_reply(200, "{}")],
            vec![doc_reply(200, r#"{"data":{}}"#)],
            200,
            doc_upload_body(),
        );
        let context = Context::new(
            "co1",
            "asg1",
            7,
            3,
            Some("bkk".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let port = HttpLearnPort::new(
            "https://acme.test",
            "acme",
            vec![
                ("x-erpx-context-record".to_owned(), "stale-record-1".to_owned()),
                (
                    "X-ERPX-CONTEXT-RECORD".to_owned(),
                    "stale-record-2".to_owned(),
                ),
                ("x-erpx-context-company".to_owned(), "stale-co".to_owned()),
                ("authorization".to_owned(), "Bearer test".to_owned()),
                ("cookie".to_owned(), "session=test".to_owned()),
                (
                    "x-erpx-context-record-extra".to_owned(),
                    "keep-1".to_owned(),
                ),
                ("x-erpx-context-records".to_owned(), "keep-2".to_owned()),
            ],
            rec.clone(),
        )
        .with_context(context)
        .with_document_transport(Arc::new(rec.clone()));
        port.get("/workspace").expect("get workspace");
        port.post_read("/workspace", "{}").expect("post workspace");
        let reservation = DocumentReservation {
            upload_intent_id: "up-1".to_owned(),
            attachment_link_id: "link-1".to_owned(),
            upload_url: "/api/v1/holdings/acme/uploads/up-1/content".to_owned(),
            expires_at: 9999,
        };
        let upload = port
            .upload_document_bytes(&reservation, &doc_file())
            .expect("put document");
        assert_eq!(upload.state, "quarantined");
        let sent = |headers: &[(String, String)], name: &str| -> Vec<String> {
            headers
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
                .collect()
        };
        let check = |headers: &[(String, String)]| {
            assert!(sent(headers, "x-erpx-context-record").is_empty());
            assert_eq!(
                sent(headers, "x-erpx-context-company"),
                vec!["co1".to_owned()]
            );
            assert_eq!(
                sent(headers, "authorization"),
                vec!["Bearer test".to_owned()]
            );
            assert_eq!(
                sent(headers, "x-erpx-context-record-extra"),
                vec!["keep-1".to_owned()]
            );
            assert_eq!(
                sent(headers, "x-erpx-context-records"),
                vec!["keep-2".to_owned()]
            );
            for (_, value) in headers {
                assert!(!value.starts_with("stale-"), "stale value {value}");
            }
        };
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0.as_str(), "GET");
        assert_eq!(calls[1].0.as_str(), "POST");
        check(&calls[0].3);
        check(&calls[1].3);
        assert_eq!(
            sent(&calls[0].3, "cookie"),
            vec!["session=test".to_owned()]
        );
        assert_eq!(
            sent(&calls[1].3, "cookie"),
            vec!["session=test".to_owned()]
        );
        let puts = rec.put_calls();
        assert_eq!(puts.len(), 1);
        check(&puts[0].1);
        assert_eq!(
            sent(&puts[0].1, "content-type"),
            vec!["application/pdf".to_owned()]
        );
    }

    #[test]
    fn http_mutation_sends_single_fresh_idempotency_key_over_stale_base_headers() {
        let rec = DocRec::new(
            vec![],
            vec![doc_reply(200, r#"{"data":{}}"#)],
            200,
            doc_upload_body(),
        );
        let port = HttpLearnPort::new(
            "https://acme.test",
            "acme",
            vec![
                ("idempotency-key".to_owned(), "stale-key-0001".to_owned()),
                ("IDEMPOTENCY-KEY".to_owned(), "stale-key-0002".to_owned()),
                ("content-type".to_owned(), "text/plain".to_owned()),
                ("authorization".to_owned(), "Bearer test".to_owned()),
            ],
            rec.clone(),
        );
        port.post("/courses", "{}", "fresh-key-00001")
            .expect("mutation reply");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0.as_str(), "POST");
        let sent = |name: &str| -> Vec<String> {
            calls[0]
                .3
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
                .collect()
        };
        assert_eq!(sent("idempotency-key"), vec!["fresh-key-00001".to_owned()]);
        assert_eq!(sent("content-type"), vec!["application/json".to_owned()]);
        assert_eq!(sent("authorization"), vec!["Bearer test".to_owned()]);
    }

    #[test]
    fn http_evidence_validation_stays_local() {
        let rec = EvRec::new(200, r#"{"rows":[]}"#);
        let port = ev_port(rec.clone());
        let bad_range = EvidenceQuery {
            kind: ExecutiveMetricKind::Completions,
            id: "event-1".to_owned(),
            from_ms: Some(200),
            to_ms: Some(200),
        };
        assert!(matches!(
            ev_run(port.get_evidence(&bad_range)),
            Err(LearnError::Invalid(_))
        ));
        let overdue_range = EvidenceSearchQuery {
            kind: ExecutiveMetricKind::OverdueRequired,
            query: String::new(),
            from_ms: Some(100),
            to_ms: Some(200),
            limit: 25,
            cursor: None,
        };
        assert!(matches!(
            ev_run(port.search_evidence(&overdue_range)),
            Err(LearnError::Invalid(_))
        ));
        let mut bad_limit = overdue_range.clone();
        bad_limit.from_ms = None;
        bad_limit.to_ms = None;
        bad_limit.limit = 51;
        assert!(matches!(
            ev_run(port.search_evidence(&bad_limit)),
            Err(LearnError::Invalid(_))
        ));
        let mut bad_cursor = bad_limit.clone();
        bad_cursor.limit = 25;
        bad_cursor.cursor = Some(EvidenceCursor {
            created_at: Some(15),
            due_date: None,
            id: "a1".to_owned(),
        });
        assert!(matches!(
            ev_run(port.search_evidence(&bad_cursor)),
            Err(LearnError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
    }

    struct BarePort;

    impl LearnPort for BarePort {
        fn list_courses<'a>(&'a self) -> Fut<'a, CoursePage> {
            Box::pin(async { Ok(CoursePage { items: Vec::new() }) })
        }

        fn get_course<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Course>> {
            Box::pin(async { Ok(None) })
        }

        fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage> {
            Box::pin(async { Ok(AssignmentPage { items: Vec::new() }) })
        }

        fn get_assignment<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Assignment>> {
            Box::pin(async { Ok(None) })
        }
    }

    #[test]
    fn http_document_href_builds_content_urls_without_transport() {
        let rec = EvRec::new(200, "{}");
        let port = ev_port(rec.clone());
        assert_eq!(
            port.document_href("link-1", true),
            Some(
                "https://acme.test/api/v1/holdings/acme/attachment-links/link-1/content?variant=preview"
                    .to_owned()
            )
        );
        assert_eq!(
            port.document_href("link-1", false),
            Some(
                "https://acme.test/api/v1/holdings/acme/attachment-links/link-1/content?variant=original"
                    .to_owned()
            )
        );
        assert_eq!(
            port.document_href("a/b c", true),
            Some(
                "https://acme.test/api/v1/holdings/acme/attachment-links/a%2Fb%20c/content?variant=preview"
                    .to_owned()
            )
        );
        assert_eq!(port.document_href(" link-1 ", true), port.document_href("link-1", true));
        for bad in ["", "   ", "a\tb"] {
            assert_eq!(port.document_href(bad, true), None, "{bad:?}");
            assert_eq!(port.document_href(bad, false), None, "{bad:?}");
        }
        assert_eq!(port.document_href(&"x".repeat(201), true), None);
        assert!(rec.calls().is_empty());
        assert_eq!(BarePort.document_href("link-1", true), None);
        assert_eq!(BarePort.document_href("link-1", false), None);
    }

    #[test]
    fn default_port_evidence_reads_fail_closed() {
        let port = BarePort;
        let query = EvidenceQuery {
            kind: ExecutiveMetricKind::OverdueRequired,
            id: "assignment-1".to_owned(),
            from_ms: None,
            to_ms: None,
        };
        assert!(matches!(
            ev_run(port.get_evidence(&query)),
            Err(LearnError::Unavailable(_))
        ));
        let search = EvidenceSearchQuery {
            kind: ExecutiveMetricKind::OverdueRequired,
            query: String::new(),
            from_ms: None,
            to_ms: None,
            limit: 25,
            cursor: None,
        };
        assert!(matches!(
            ev_run(port.search_evidence(&search)),
            Err(LearnError::Unavailable(_))
        ));
    }

    #[test]
    fn purchases_of_malformed_is_unavailable() {
        let cases = [
            serde_json::json!({"purchases": []}),
            serde_json::json!({"purchases": {"learn.courses": true}}),
            serde_json::json!({"purchases": {"learn.courses": {"newWork": true, "settleExisting": true, "revision": "r"}}}),
            serde_json::json!({"purchases": {"learn.courses": {"newWork": "yes", "settleExisting": true, "history": true, "revision": "r"}}}),
            serde_json::json!({"purchases": {"learn.courses": {"newWork": true, "settleExisting": true, "history": true, "revision": 7}}}),
        ];
        for case in cases {
            assert!(
                matches!(purchases_of(&case), Err(LearnError::Unavailable(_))),
                "{case}"
            );
        }
    }

    #[derive(Clone, Default)]
    struct DocRec {
        gets: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<TransportResponse>>>,
        posts: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<TransportResponse>>>,
        log: std::sync::Arc<
            std::sync::Mutex<Vec<(String, String, String, Vec<(String, String)>)>>,
        >,
        puts: std::sync::Arc<std::sync::Mutex<Vec<(String, Vec<(String, String)>, Vec<u8>)>>>,
        put_status: u16,
        put_body: String,
    }

    impl DocRec {
        fn new(
            gets: Vec<TransportResponse>,
            posts: Vec<TransportResponse>,
            put_status: u16,
            put_body: &str,
        ) -> Self {
            Self {
                gets: std::sync::Arc::new(std::sync::Mutex::new(gets.into())),
                posts: std::sync::Arc::new(std::sync::Mutex::new(posts.into())),
                log: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
                puts: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
                put_status,
                put_body: put_body.to_owned(),
            }
        }

        fn calls(&self) -> Vec<(String, String, String, Vec<(String, String)>)> {
            self.log.lock().expect("log lock").clone()
        }

        fn put_calls(&self) -> Vec<(String, Vec<(String, String)>, Vec<u8>)> {
            self.puts.lock().expect("puts lock").clone()
        }
    }

    impl Transport for DocRec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.log
                .lock()
                .expect("log lock")
                .push(("GET".to_owned(), url.to_owned(), String::new(), headers.to_vec()));
            self.gets
                .lock()
                .expect("gets lock")
                .pop_front()
                .ok_or_else(|| "no scripted get".to_owned())
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log
                .lock()
                .expect("log lock")
                .push(("POST".to_owned(), url.to_owned(), body.to_owned(), headers.to_vec()));
            self.posts
                .lock()
                .expect("posts lock")
                .pop_front()
                .ok_or_else(|| "no scripted post".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by document writes".to_owned())
        }
    }

    impl BytesTransport for DocRec {
        fn put_bytes(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &[u8],
        ) -> Result<TransportResponse, String> {
            self.puts
                .lock()
                .expect("puts lock")
                .push((url.to_owned(), headers.to_vec(), body.to_vec()));
            Ok(TransportResponse {
                status: self.put_status,
                body: self.put_body.clone(),
            })
        }
    }

    fn doc_reply(status: u16, body: &str) -> TransportResponse {
        TransportResponse {
            status,
            body: body.to_owned(),
        }
    }

    fn doc_data(body: &str) -> TransportResponse {
        doc_reply(
            200,
            &format!("{{\"data\":{body},\"context\":{{\"holdingSlug\":\"acme\"}}}}"),
        )
    }

    #[test]
    fn http_get_worker_startup_requires_selected_person_and_account() {
        let base = r#"{"companyId":"co1","available":false,"schemaAvailable":false,"contextKey":null,"account":null,"person":null,"engagement":null,"placement":null,"readiness":"authority-required","canPrepare":false,"canLink":false,"canPreviewPlacement":false,"canSubmitPlacement":false,"canCancelPlacement":false,"branches":[],"departments":[],"levels":[],"positions":[],"managers":[]}"#;
        let selected = WorkerSelection {
            account_id: Some("acct-1".to_owned()),
            person_id: Some("p-1".to_owned()),
        };
        let empty = WorkerSelection::default();
        let startup_port = |body: &str| {
            HttpLearnPort::new(
                "https://acme.test",
                "acme",
                Vec::new(),
                DocRec::new(vec![doc_data(body)], Vec::new(), 200, "{}"),
            )
        };
        let view = ev_run(startup_port(base).get_worker_startup(&empty)).expect("authority view");
        assert_eq!(view.readiness, "authority-required");
        assert!(!view.available && view.account.is_none() && view.person.is_none());
        let account_required = base
            .replace("\"available\":false", "\"available\":true")
            .replace("\"schemaAvailable\":false", "\"schemaAvailable\":true")
            .replace("\"authority-required\"", "\"account-required\"");
        let view =
            ev_run(startup_port(&account_required).get_worker_startup(&empty)).expect("account view");
        assert_eq!(view.readiness, "account-required");
        assert!(view.available && view.account.is_none() && view.person.is_none());
        let learner_mismatch = LearnError::Unavailable(
            "Worker setup did not match this learner. Check again.".to_owned(),
        );
        assert_eq!(
            ev_run(startup_port(base).get_worker_startup(&selected))
                .expect_err("selected learner absent from authority view"),
            learner_mismatch
        );
        assert_eq!(
            ev_run(startup_port(&account_required).get_worker_startup(&selected))
                .expect_err("selected learner absent from account view"),
            learner_mismatch
        );
        let person_only = base
            .replace("\"available\":false", "\"available\":true")
            .replace("\"schemaAvailable\":false", "\"schemaAvailable\":true")
            .replace("\"authority-required\"", "\"person-required\"")
            .replace(
                "\"person\":null",
                "\"person\":{\"id\":\"p-1\",\"legalName\":\"Bo\",\"version\":1}",
            );
        assert_eq!(
            ev_run(startup_port(&person_only).get_worker_startup(&selected))
                .expect_err("selected account absent from reply"),
            LearnError::Unavailable(
                "Worker setup did not match this account. Check again.".to_owned()
            )
        );
        let foreign = person_only.replace("\"id\":\"p-1\"", "\"id\":\"p-9\"");
        assert_eq!(
            ev_run(startup_port(&foreign).get_worker_startup(&selected))
                .expect_err("foreign person"),
            learner_mismatch
        );
        let matching = person_only
            .replace("\"authority-required\"", "\"ready\"")
            .replace(
                "\"account\":null",
                "\"account\":{\"id\":\"acct-1\",\"name\":\"Account One\",\"email\":\"a@example.test\"}",
            )
            .replace("\"person-required\"", "\"ready\"");
        let view =
            ev_run(startup_port(&matching).get_worker_startup(&selected)).expect("matching view");
        assert_eq!(view.readiness, "ready");
        assert_eq!(view.person.expect("person present").id, "p-1");
        assert_eq!(view.account.expect("account present").id, "acct-1");
    }

    #[test]
    fn http_get_course_session_headers_and_denied_replies() {
        let emitted = "learning-course-erpx-v1-06ec3a6881958c29fd6ba5006c844ef8babc0220b884ffc9955b7b88ce9b6fe5";
        let headers = vec![(
            "cookie".to_owned(),
            "__Host-erpx-product=session-token".to_owned(),
        )];
        let rec = DocRec::new(
            vec![
                doc_reply(
                    404,
                    r#"{"error":{"code":"LEARNING_COURSE_NOT_FOUND","message":"not found"}}"#,
                ),
                doc_reply(
                    401,
                    r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
                ),
            ],
            Vec::new(),
            200,
            "{}",
        );
        let port = HttpLearnPort::new("https://acme.test", "acme", headers, rec.clone())
            .with_context(
                Context::new("co1", "asg1", 7, 3, None, None).expect("context"),
            );
        assert!(
            ev_run(port.get_course(emitted))
                .expect("unknown emitted id is none")
                .is_none()
        );
        assert_eq!(
            ev_run(port.get_course(emitted)).expect_err("unauthenticated denied"),
            LearnError::Unauthorized
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        for call in &calls {
            assert_eq!(
                call.1,
                format!("https://acme.test/api/v1/holdings/acme/learning/courses/{emitted}")
            );
            assert!(call.3.iter().any(|(name, value)| name == "cookie"
                && value == "__Host-erpx-product=session-token"));
            assert!(call
                .3
                .iter()
                .any(|(name, value)| name == "x-erpx-context-company" && value == "co1"));
        }
    }

    #[test]
    fn http_get_worker_startup_denied_maps_forbidden_and_unauthorized_with_session_headers() {
        let selected = WorkerSelection {
            account_id: Some("acct-1".to_owned()),
            person_id: Some("p-1".to_owned()),
        };
        let headers = vec![(
            "cookie".to_owned(),
            "__Host-erpx-product=session-token".to_owned(),
        )];
        let rec = DocRec::new(
            vec![
                doc_reply(
                    403,
                    r#"{"error":{"code":"COMPANY_HR_REQUIRED","message":"Use a current Company HR and Organization assignment."}}"#,
                ),
                doc_reply(
                    401,
                    r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
                ),
            ],
            Vec::new(),
            200,
            "{}",
        );
        let port = HttpLearnPort::new("https://acme.test", "acme", headers, rec.clone());
        assert_eq!(
            ev_run(port.get_worker_startup(&selected)).expect_err("company hr denied"),
            LearnError::Forbidden
        );
        assert_eq!(
            ev_run(port.get_worker_startup(&selected)).expect_err("unauthenticated denied"),
            LearnError::Unauthorized
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        for call in &calls {
            assert_eq!(
                call.1,
                "https://acme.test/api/v1/holdings/acme/people/learning-worker-startup?accountId=acct-1&personId=p-1"
            );
            assert!(call.3.iter().any(|(name, value)| name == "cookie"
                && value == "__Host-erpx-product=session-token"));
        }
    }

    fn doc_link_json(id: &str, source: &str, link_state: &str) -> String {
        format!("{{\"id\":\"{id}\",\"filename\":\"material.pdf\",\"mediaType\":\"application/pdf\",\"bytes\":15,\"sourceState\":\"{source}\",\"linkState\":\"{link_state}\",\"previewAvailable\":false,\"createdAt\":10,\"expiresAt\":9999999999}}")
    }

    fn doc_set_json(
        id: &str,
        target_type: &str,
        target_id: &str,
        purpose: &str,
        version: i64,
        state: &str,
        links: &str,
    ) -> String {
        format!("{{\"id\":\"{id}\",\"targetType\":\"{target_type}\",\"targetId\":\"{target_id}\",\"componentKind\":\"record\",\"purposeKey\":\"{purpose}\",\"expectedTargetVersion\":{version},\"state\":\"{state}\",\"requiredCount\":0,\"maxFiles\":10,\"policyVersion\":1,\"links\":{links}}}")
    }

    fn doc_list_reply(sets: &str) -> TransportResponse {
        doc_data(&format!("[{sets}]"))
    }

    fn doc_file() -> UploadFile {
        UploadFile::new(
            "material.pdf".to_owned(),
            "application/pdf".to_owned(),
            b"%PDF-fake-bytes".to_vec(),
        )
        .expect("valid document file")
    }

    fn doc_port(rec: DocRec) -> HttpLearnPort<DocRec> {
        HttpLearnPort::new("https://acme.test", "acme", Vec::new(), rec.clone())
            .with_document_transport(Arc::new(rec))
    }

    fn doc_upload_body() -> &'static str {
        "{\"data\":{\"uploadIntentId\":\"up-1\",\"attachmentLinkId\":\"link-1\",\"sourceId\":\"src-1\",\"state\":\"quarantined\",\"status\":\"scan_pending\"},\"context\":{\"holdingSlug\":\"acme\"}}"
    }

    fn doc_reserve_body() -> &'static str {
        "{\"uploadIntentId\":\"up-1\",\"attachmentLinkId\":\"link-1\",\"uploadUrl\":\"/api/v1/holdings/acme/uploads/up-1/content\",\"expiresAt\":9999}"
    }

    #[test]
    fn http_add_course_document_creates_reserves_uploads_and_rereads() {
        let draft = doc_set_json(
            "set-1",
            "learning_course",
            "course-1",
            "course_material",
            3,
            "draft",
            &format!("[{}]", doc_link_json("link-1", "quarantined", "draft")),
        );
        let rec = DocRec::new(
            vec![doc_list_reply(""), doc_list_reply(&draft)],
            vec![
                doc_reply(
                    201,
                    &doc_data(&doc_set_json(
                        "set-1",
                        "learning_course",
                        "course-1",
                        "course_material",
                        3,
                        "draft",
                        "[]",
                    ))
                    .body,
                ),
                doc_reply(201, &doc_data(&doc_reserve_body()).body),
            ],
            202,
            doc_upload_body(),
        );
        let port = doc_port(rec.clone());
        let page = ev_run(port.add_course_document(
            &doc_file(),
            "course-1",
            3,
            "learn-doc-add-key-1",
        ))
        .expect("course document added");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].links[0].id, "link-1");
        let calls = rec.calls();
        assert_eq!(calls.len(), 4);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[1].1.ends_with("/attachment-sets"));
        assert!(calls[1].2.contains("\"targetType\":\"learning_course\""));
        assert!(calls[1].2.contains("\"purposeKey\":\"course_material\""));
        assert!(calls[2].1.ends_with("/attachment-sets/set-1/files"));
        assert!(calls[2].2.contains("\"filename\":\"material.pdf\""));
        assert_eq!(calls[3].0, "GET");
        let puts = rec.put_calls();
        assert_eq!(puts.len(), 1);
        assert_eq!(
            puts[0].0,
            "https://acme.test/api/v1/holdings/acme/uploads/up-1/content"
        );
        assert_eq!(puts[0].2, b"%PDF-fake-bytes");
        assert!(puts[0]
            .1
            .iter()
            .any(|(name, value)| name == "content-type" && value == "application/pdf"));
        assert!(ev_run(port.document_upload_available()).expect("available"));
    }

    #[test]
    fn http_add_course_document_accepts_reread_link_settled_available() {
        let draft = doc_set_json(
            "set-1",
            "learning_course",
            "course-1",
            "course_material",
            3,
            "draft",
            &format!("[{}]", doc_link_json("link-1", "available", "draft")),
        );
        let rec = DocRec::new(
            vec![doc_list_reply(""), doc_list_reply(&draft)],
            vec![
                doc_reply(
                    201,
                    &doc_data(&doc_set_json(
                        "set-1",
                        "learning_course",
                        "course-1",
                        "course_material",
                        3,
                        "draft",
                        "[]",
                    ))
                    .body,
                ),
                doc_reply(201, &doc_data(&doc_reserve_body()).body),
            ],
            202,
            doc_upload_body(),
        );
        let port = doc_port(rec.clone());
        let page = ev_run(port.add_course_document(
            &doc_file(),
            "course-1",
            3,
            "learn-doc-add-key-1",
        ))
        .expect("course document added after fast settlement");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].links[0].id, "link-1");
        assert_eq!(
            page.items[0].links[0].source_state.as_deref(),
            Some("available")
        );
        assert_eq!(page.items[0].links[0].link_state, "draft");
        assert_eq!(rec.calls().len(), 4);
        assert_eq!(rec.put_calls().len(), 1);
    }

    #[test]
    fn http_add_course_document_rejects_reread_link_destroyed() {
        let draft = doc_set_json(
            "set-1",
            "learning_course",
            "course-1",
            "course_material",
            3,
            "draft",
            &format!("[{}]", doc_link_json("link-1", "destroyed", "draft")),
        );
        let rec = DocRec::new(
            vec![doc_list_reply(""), doc_list_reply(&draft)],
            vec![
                doc_reply(
                    201,
                    &doc_data(&doc_set_json(
                        "set-1",
                        "learning_course",
                        "course-1",
                        "course_material",
                        3,
                        "draft",
                        "[]",
                    ))
                    .body,
                ),
                doc_reply(201, &doc_data(&doc_reserve_body()).body),
            ],
            202,
            doc_upload_body(),
        );
        let port = doc_port(rec.clone());
        assert!(matches!(
            ev_run(port.add_course_document(&doc_file(), "course-1", 3, "learn-doc-add-key-1")),
            Err(LearnError::Unavailable(_))
        ));
        assert_eq!(rec.put_calls().len(), 1);
        assert_eq!(rec.calls().len(), 4);
    }

    #[test]
    fn http_add_certificate_document_reuses_draft_set() {
        let before = doc_set_json(
            "set-9",
            "learning_assignment",
            "a1",
            "certificate",
            2,
            "draft",
            &format!("[{}]", doc_link_json("link-0", "available", "draft")),
        );
        let after = doc_set_json(
            "set-9",
            "learning_assignment",
            "a1",
            "certificate",
            2,
            "draft",
            &format!(
                "[{},{}]",
                doc_link_json("link-0", "available", "draft"),
                doc_link_json("link-1", "quarantined", "draft")
            ),
        );
        let reserve = "{\"uploadIntentId\":\"up-1\",\"attachmentLinkId\":\"link-1\",\"uploadUrl\":\"/api/v1/holdings/acme/uploads/up-1/content\",\"expiresAt\":9999}";
        let rec = DocRec::new(
            vec![doc_list_reply(&before), doc_list_reply(&after)],
            vec![doc_reply(201, &doc_data(reserve).body)],
            202,
            doc_upload_body(),
        );
        let port = doc_port(rec.clone());
        let page = ev_run(port.add_certificate_document(
            &doc_file(),
            "a1",
            2,
            "learn-doc-add-key-2",
        ))
        .expect("certificate document added");
        assert_eq!(page.items[0].links.len(), 2);
        let calls = rec.calls();
        assert_eq!(calls.len(), 3);
        assert!(calls[1].1.ends_with("/attachment-sets/set-9/files"));
    }

    #[test]
    fn http_add_document_validation_stays_local() {
        let rec = DocRec::new(vec![], vec![], 202, doc_upload_body());
        let port = doc_port(rec.clone());
        let bad_file = UploadFile {
            name: "notes.txt".to_owned(),
            media_type: "text/plain".to_owned(),
            bytes: Arc::new(vec![1]),
        };
        assert!(matches!(
            ev_run(port.add_course_document(&bad_file, "course-1", 3, "learn-doc-add-key-1")),
            Err(LearnError::Invalid(_))
        ));
        assert!(matches!(
            ev_run(port.add_course_document(&doc_file(), "course-1", 0, "learn-doc-add-key-1")),
            Err(LearnError::Invalid(_))
        ));
        assert!(matches!(
            ev_run(port.add_course_document(&doc_file(), "course-1", 3, "x")),
            Err(LearnError::Invalid(_))
        ));
        assert!(matches!(
            ev_run(port.add_course_document(&doc_file(), " ", 3, "learn-doc-add-key-1")),
            Err(LearnError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
        assert!(rec.put_calls().is_empty());
        let bare = HttpLearnPort::<DocRec>::new("https://acme.test", "acme", Vec::new(), rec.clone());
        assert!(!ev_run(bare.document_upload_available()).expect("available flag"));
        assert!(matches!(
            ev_run(bare.add_course_document(&doc_file(), "course-1", 3, "learn-doc-add-key-1")),
            Err(LearnError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn upload_receipt_binds_reservation_and_quarantined_state() {
        let reservation = DocumentReservation {
            upload_intent_id: "up-1".to_owned(),
            attachment_link_id: "link-1".to_owned(),
            upload_url: "/api/v1/holdings/acme/uploads/up-1/content".to_owned(),
            expires_at: 9999,
        };
        let receipt = |state: &str, intent: &str| {
            serde_json::json!({
                "uploadIntentId": intent,
                "attachmentLinkId": "link-1",
                "sourceId": "src-1",
                "state": state,
                "status": "scan_pending",
            })
        };
        assert!(upload_of(&receipt("quarantined", "up-1"), &reservation).is_ok());
        for state in ["available", "destroyed", "unknown"] {
            assert!(
                upload_of(&receipt(state, "up-1"), &reservation).is_err(),
                "{state}"
            );
        }
        assert!(upload_of(&receipt("quarantined", "up-9"), &reservation).is_err());
    }

    #[test]
    fn http_add_document_rejects_replayed_receipt_without_rereading_as_success() {
        let replayed = "{\"data\":{\"uploadIntentId\":\"up-1\",\"attachmentLinkId\":\"link-1\",\"sourceId\":\"src-1\",\"state\":\"available\",\"status\":\"scan_pending\"},\"context\":{\"holdingSlug\":\"acme\"}}";
        let rec = DocRec::new(
            vec![doc_list_reply("")],
            vec![
                doc_reply(
                    201,
                    &doc_data(&doc_set_json(
                        "set-1",
                        "learning_course",
                        "course-1",
                        "course_material",
                        3,
                        "draft",
                        "[]",
                    ))
                    .body,
                ),
                doc_reply(201, &doc_data(&doc_reserve_body()).body),
            ],
            202,
            replayed,
        );
        let port = doc_port(rec.clone());
        assert!(matches!(
            ev_run(port.add_course_document(&doc_file(), "course-1", 3, "learn-doc-add-key-1")),
            Err(LearnError::Unavailable(_))
        ));
        assert_eq!(rec.put_calls().len(), 1);
        assert_eq!(rec.calls().len(), 3);
    }

    #[test]
    fn http_add_document_rejects_reread_link_mismatching_reserved_bytes() {
        let mismatch = "{\"id\":\"link-1\",\"filename\":\"material.pdf\",\"mediaType\":\"application/pdf\",\"bytes\":999,\"sourceState\":\"quarantined\",\"linkState\":\"draft\",\"previewAvailable\":false,\"createdAt\":10,\"expiresAt\":9999999999}";
        let draft = doc_set_json(
            "set-1",
            "learning_course",
            "course-1",
            "course_material",
            3,
            "draft",
            &format!("[{mismatch}]"),
        );
        let rec = DocRec::new(
            vec![doc_list_reply(""), doc_list_reply(&draft)],
            vec![
                doc_reply(
                    201,
                    &doc_data(&doc_set_json(
                        "set-1",
                        "learning_course",
                        "course-1",
                        "course_material",
                        3,
                        "draft",
                        "[]",
                    ))
                    .body,
                ),
                doc_reply(201, &doc_data(&doc_reserve_body()).body),
            ],
            202,
            doc_upload_body(),
        );
        let port = doc_port(rec.clone());
        assert!(matches!(
            ev_run(port.add_course_document(&doc_file(), "course-1", 3, "learn-doc-add-key-1")),
            Err(LearnError::Unavailable(_))
        ));
        assert_eq!(rec.put_calls().len(), 1);
        assert_eq!(rec.calls().len(), 4);
    }

    #[test]
    fn http_add_document_forbidden_and_upload_lock_map_errors() {
        let rec = DocRec::new(
            vec![doc_list_reply("")],
            vec![doc_reply(
                403,
                "{\"error\":{\"code\":\"FORBIDDEN\",\"message\":\"no\"}}",
            )],
            202,
            doc_upload_body(),
        );
        let port = doc_port(rec);
        assert!(matches!(
            ev_run(port.add_course_document(&doc_file(), "course-1", 3, "learn-doc-add-key-1")),
            Err(LearnError::Forbidden)
        ));
        let rec = DocRec::new(
            vec![doc_list_reply("")],
            vec![
                doc_reply(
                    201,
                    &doc_data(&doc_set_json(
                        "set-1",
                        "learning_course",
                        "course-1",
                        "course_material",
                        3,
                        "draft",
                        "[]",
                    ))
                    .body,
                ),
                doc_reply(201, &doc_data(&doc_reserve_body()).body),
            ],
            423,
            "{\"error\":{\"code\":\"ATTACHMENT_NOT_AVAILABLE\",\"message\":\"scan gate\"}}",
        );
        let port = doc_port(rec);
        assert!(matches!(
            ev_run(port.add_course_document(&doc_file(), "course-1", 3, "learn-doc-add-key-1")),
            Err(LearnError::Unavailable(_))
        ));
    }

    #[test]
    fn http_bind_course_documents_posts_and_rereads_bound() {
        let draft = doc_set_json(
            "set-1",
            "learning_course",
            "course-1",
            "course_material",
            3,
            "draft",
            &format!("[{}]", doc_link_json("link-1", "available", "draft")),
        );
        let bound = doc_set_json(
            "set-1",
            "learning_course",
            "course-1",
            "course_material",
            3,
            "bound",
            &format!("[{}]", doc_link_json("link-1", "available", "bound")),
        );
        let checksum = "a".repeat(64);
        let bind_body = format!("{{\"setId\":\"set-1\",\"version\":4,\"manifest\":[{{\"linkId\":\"link-1\",\"sourceId\":\"src-1\",\"purposeKey\":\"course_material\",\"checksumSha256\":\"{checksum}\",\"mediaType\":\"application/pdf\",\"bytes\":15}}]}}");
        let rec = DocRec::new(
            vec![doc_list_reply(&draft), doc_list_reply(&bound)],
            vec![doc_reply(200, &doc_data(&bind_body).body)],
            202,
            doc_upload_body(),
        );
        let port = doc_port(rec.clone());
        let page = ev_run(port.bind_course_documents(
            "set-1",
            "course-1",
            3,
            "learn-doc-bind-key-1",
        ))
        .expect("documents bound");
        assert_eq!(page.items[0].state, "bound");
        assert!(page.items[0].links[0].ready());
        let calls = rec.calls();
        assert_eq!(calls.len(), 3);
        assert!(calls[1].1.ends_with("/attachment-sets/set-1/bind"));
        assert!(calls[1].2.contains("\"expectedTargetVersion\":3"));
    }

    #[test]
    fn http_bind_certificate_documents_posts_and_rereads_bound() {
        let draft = doc_set_json(
            "set-9",
            "learning_assignment",
            "a1",
            "certificate",
            2,
            "draft",
            &format!("[{}]", doc_link_json("link-1", "available", "draft")),
        );
        let bound = doc_set_json(
            "set-9",
            "learning_assignment",
            "a1",
            "certificate",
            2,
            "bound",
            &format!("[{}]", doc_link_json("link-1", "available", "bound")),
        );
        let checksum = "a".repeat(64);
        let bind_body = format!("{{\"setId\":\"set-9\",\"version\":3,\"manifest\":[{{\"linkId\":\"link-1\",\"sourceId\":\"src-1\",\"purposeKey\":\"certificate\",\"checksumSha256\":\"{checksum}\",\"mediaType\":\"application/pdf\",\"bytes\":15}}]}}");
        let rec = DocRec::new(
            vec![doc_list_reply(&draft), doc_list_reply(&bound)],
            vec![doc_reply(200, &doc_data(&bind_body).body)],
            202,
            doc_upload_body(),
        );
        let port = doc_port(rec.clone());
        let page = ev_run(port.bind_certificate_documents(
            "set-9",
            "a1",
            2,
            "learn-doc-cert-bind-key-1",
        ))
        .expect("certificate documents bound");
        assert_eq!(page.items[0].id, "set-9");
        assert_eq!(page.items[0].state, "bound");
        assert!(page.items[0].links[0].ready());
        let calls = rec.calls();
        assert_eq!(calls.len(), 3);
        assert!(calls[0].1.contains("targetType=learning_assignment"));
        assert!(calls[0].1.contains("purposeKey=certificate"));
        assert!(calls[0].1.contains("targetId=a1"));
        assert!(calls[1].1.ends_with("/attachment-sets/set-9/bind"));
        assert!(calls[1].2.contains("\"expectedTargetVersion\":2"));
    }

    #[test]
    fn http_bind_already_bound_replay_succeeds_without_post() {
        let bound = doc_set_json(
            "set-1",
            "learning_course",
            "course-1",
            "course_material",
            3,
            "bound",
            &format!("[{}]", doc_link_json("link-1", "available", "bound")),
        );
        let rec = DocRec::new(vec![doc_list_reply(&bound)], vec![], 202, doc_upload_body());
        let port = doc_port(rec.clone());
        let page = ev_run(port.bind_course_documents(
            "set-1",
            "course-1",
            3,
            "learn-doc-bind-key-1",
        ))
        .expect("bound replay succeeds");
        assert_eq!(page.items[0].state, "bound");
        assert!(page.items[0].links[0].ready());
        assert_eq!(rec.calls().len(), 1);
    }

    #[test]
    fn http_bind_and_upload_url_gates_stay_local() {
        let draft = doc_set_json(
            "set-1",
            "learning_course",
            "course-1",
            "course_material",
            3,
            "draft",
            &format!("[{}]", doc_link_json("link-1", "quarantined", "draft")),
        );
        let rec = DocRec::new(vec![doc_list_reply(&draft)], vec![], 202, doc_upload_body());
        let port = doc_port(rec.clone());
        assert!(matches!(
            ev_run(port.bind_course_documents("set-1", "course-1", 3, "learn-doc-bind-key-1")),
            Err(LearnError::Invalid(_))
        ));
        assert_eq!(rec.calls().len(), 1);
        let tampered = "{\"uploadIntentId\":\"up-1\",\"attachmentLinkId\":\"link-1\",\"uploadUrl\":\"/api/v1/holdings/acme/uploads/other/content\",\"expiresAt\":9999}";
        let rec = DocRec::new(
            vec![doc_list_reply("")],
            vec![
                doc_reply(
                    201,
                    &doc_data(&doc_set_json(
                        "set-1",
                        "learning_course",
                        "course-1",
                        "course_material",
                        3,
                        "draft",
                        "[]",
                    ))
                    .body,
                ),
                doc_reply(201, &doc_data(tampered).body),
            ],
            202,
            doc_upload_body(),
        );
        let port = doc_port(rec.clone());
        assert!(matches!(
            ev_run(port.add_course_document(&doc_file(), "course-1", 3, "learn-doc-add-key-1")),
            Err(LearnError::Unavailable(_))
        ));
        assert!(rec.put_calls().is_empty());
    }

    #[test]
    fn default_port_document_writes_fail_closed() {
        let port = BarePort;
        assert!(!ev_run(port.document_upload_available()).expect("available flag"));
        assert!(matches!(
            ev_run(port.add_course_document(&doc_file(), "course-1", 3, "learn-doc-add-key-1")),
            Err(LearnError::Invalid(_))
        ));
        assert!(matches!(
            ev_run(port.bind_certificate_documents("set-1", "a1", 2, "learn-doc-bind-key-1")),
            Err(LearnError::Invalid(_))
        ));
    }

    #[test]
    fn authorized_bytes_transport_forwards_binary_body_and_errors() {
        let seen: Arc<std::sync::Mutex<Vec<(String, Vec<(String, String)>, Vec<u8>)>>> =
            Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorded = seen.clone();
        let transport = AuthorizedBytesTransport::new(
            move |url: &str,
                  headers: &[(String, String)],
                  body: &[u8]|
                  -> Result<TransportResponse, String> {
                recorded
                    .lock()
                    .expect("recorded lock")
                    .push((url.to_owned(), headers.to_vec(), body.to_vec()));
                Ok(TransportResponse {
                    status: 202,
                    body: "accepted".to_owned(),
                })
            },
        );
        let headers = vec![
            ("content-type".to_owned(), "application/pdf".to_owned()),
            ("cookie".to_owned(), "session=live".to_owned()),
        ];
        let reply = transport
            .put_bytes(
                "https://acme.test/api/v1/holdings/acme/uploads/up-1/content",
                &headers,
                &[0xff, 0x00, 0xfe, b'%'],
            )
            .expect("authorized bytes accepted");
        assert_eq!(reply.status, 202);
        assert_eq!(reply.body, "accepted");
        let seen = seen.lock().expect("seen lock").clone();
        assert_eq!(seen.len(), 1);
        assert_eq!(
            seen[0].0,
            "https://acme.test/api/v1/holdings/acme/uploads/up-1/content"
        );
        assert_eq!(seen[0].1, headers);
        assert_eq!(seen[0].2, vec![0xff, 0x00, 0xfe, b'%']);
        let failing = AuthorizedBytesTransport::new(
            |_url: &str,
             _headers: &[(String, String)],
             _body: &[u8]|
             -> Result<TransportResponse, String> {
                Err("curl failed".to_owned())
            },
        );
        assert!(matches!(
            failing.put_bytes("https://acme.test", &headers, &[1]),
            Err(message) if message == "curl failed"
        ));
    }

    #[test]
    fn http_add_course_document_uploads_through_authorized_bytes_transport() {
        let draft = doc_set_json(
            "set-1",
            "learning_course",
            "course-1",
            "course_material",
            3,
            "draft",
            &format!("[{}]", doc_link_json("link-1", "quarantined", "draft")),
        );
        let rec = DocRec::new(
            vec![doc_list_reply(""), doc_list_reply(&draft)],
            vec![
                doc_reply(
                    201,
                    &doc_data(&doc_set_json(
                        "set-1",
                        "learning_course",
                        "course-1",
                        "course_material",
                        3,
                        "draft",
                        "[]",
                    ))
                    .body,
                ),
                doc_reply(201, &doc_data(&doc_reserve_body()).body),
            ],
            0,
            "",
        );
        let puts: Arc<std::sync::Mutex<Vec<(String, Vec<(String, String)>, Vec<u8>)>>> =
            Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorded = puts.clone();
        let port = HttpLearnPort::new(
            "https://acme.test",
            "acme",
            vec![("cookie".to_owned(), "session=live".to_owned())],
            rec.clone(),
        )
        .with_document_transport(Arc::new(AuthorizedBytesTransport::new(
            move |url: &str,
                  headers: &[(String, String)],
                  body: &[u8]|
                  -> Result<TransportResponse, String> {
                recorded
                    .lock()
                    .expect("puts lock")
                    .push((url.to_owned(), headers.to_vec(), body.to_vec()));
                Ok(TransportResponse {
                    status: 202,
                    body: doc_upload_body().to_owned(),
                })
            },
        )));
        assert!(ev_run(port.document_upload_available()).expect("available"));
        let page = ev_run(port.add_course_document(
            &doc_file(),
            "course-1",
            3,
            "learn-doc-live-key-1",
        ))
        .expect("course document added through authorized transport");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].links[0].id, "link-1");
        assert_eq!(rec.calls().len(), 4);
        assert!(rec.put_calls().is_empty());
        let puts = puts.lock().expect("puts lock").clone();
        assert_eq!(puts.len(), 1);
        assert_eq!(
            puts[0].0,
            "https://acme.test/api/v1/holdings/acme/uploads/up-1/content"
        );
        assert_eq!(puts[0].2, b"%PDF-fake-bytes");
        assert!(puts[0]
            .1
            .iter()
            .any(|(name, value)| name == "cookie" && value == "session=live"));
        assert!(puts[0]
            .1
            .iter()
            .any(|(name, value)| name == "content-type" && value == "application/pdf"));
        assert!(puts[0]
            .1
            .iter()
            .any(|(name, value)| name == "content-length" && value == "15"));
    }

    #[test]
    fn http_add_document_authorized_transport_error_maps_unavailable() {
        let rec = DocRec::new(
            vec![doc_list_reply("")],
            vec![
                doc_reply(
                    201,
                    &doc_data(&doc_set_json(
                        "set-1",
                        "learning_course",
                        "course-1",
                        "course_material",
                        3,
                        "draft",
                        "[]",
                    ))
                    .body,
                ),
                doc_reply(201, &doc_data(&doc_reserve_body()).body),
            ],
            0,
            "",
        );
        let port = HttpLearnPort::new("https://acme.test", "acme", Vec::new(), rec.clone())
            .with_document_transport(Arc::new(AuthorizedBytesTransport::new(
                |_url: &str,
                 _headers: &[(String, String)],
                 _body: &[u8]|
                 -> Result<TransportResponse, String> {
                    Err("curl failed".to_owned())
                },
            )));
        assert!(matches!(
            ev_run(port.add_course_document(&doc_file(), "course-1", 3, "learn-doc-live-key-2")),
            Err(LearnError::Unavailable(message)) if message == "curl failed"
        ));
        assert_eq!(rec.calls().len(), 3);
    }

    #[test]
    fn safe_return_path_mirrors_login_next_contract() {
        assert_eq!(
            safe_return_path("/holdings/acme/learn?tab=assignments#top").as_deref(),
            Some("/holdings/acme/learn?tab=assignments")
        );
        assert_eq!(
            safe_return_path("/holdings/acme/learn?code=x&tab=assignments&token=y&%63ode=z&state=s&session_token=t&_rsc=r").as_deref(),
            Some("/holdings/acme/learn?tab=assignments")
        );
        assert_eq!(
            safe_return_path("/holdings/acme/learn?code=x").as_deref(),
            Some("/holdings/acme/learn")
        );
        assert_eq!(
            safe_return_path("/platform/admin/users").as_deref(),
            Some("/platform/admin/users")
        );
        assert_eq!(
            safe_return_path("/holdings/acme/learn?Token=secret&CODE=x&tab=assignments").as_deref(),
            Some("/holdings/acme/learn?tab=assignments")
        );
        assert_eq!(
            safe_return_path("/holdings/acme/learn?SESSION_TOKEN=x&_RSC=y&STATE=z&tab=assignments")
                .as_deref(),
            Some("/holdings/acme/learn?tab=assignments")
        );
        assert_eq!(
            safe_return_path("/holdings/acme/.../front").as_deref(),
            Some("/holdings/acme/.../front")
        );
        for rejected in [
            "",
            "https://evil.test/holdings/acme/learn",
            "//evil.test/holdings/acme/learn",
            "/login?next=%2Fholdings%2Facme%2Flearn",
            "/api/auth/session",
            "/holdings",
            "/holdings/",
            "/holdings//learn",
            "/holdings/acme/%2Fetc",
            "/holdings/acme/learn tab",
            "/holdings/acme\\learn",
            "/holdings/acme/../../login",
            "/holdings/acme/learn?x=%5cevil",
            "/holdings/acme/learn?x=a\\b",
            "/holdings/acme/learn?x=%0a",
            "/holdings/acme/learn?x=\u{7f}",
            "/holdings/acme/learn/../assignments",
            "/holdings/acme/%2e%2e/login",
            "/holdings/acme/./front",
            "/holdings/acme/%2e%2e/%2e%2e/platform/admin",
            "/holdings/acme/learn?x=%zz",
            "/holdings/acme/learn?x=%",
            "/holdings/acme/learn?x=%2",
            "/holdings/acme/learn?x=%ff",
            "/holdings/acme/learn\u{00a0}tab",
            "/holdings/acme/learn\u{2003}tab",
            "/holdings/acme/learn\u{2028}tab",
            "/holdings/acme/learn\u{3000}tab",
            "/holdings/acme/learn\u{feff}tab",
        ] {
            assert_eq!(safe_return_path(rejected), None, "{rejected}");
        }
        assert_eq!(
            safe_return_path(&format!("/holdings/acme/{}", "a".repeat(2000))),
            None
        );
    }

    #[test]
    fn login_href_escapes_safe_next_and_drops_unsafe() {
        assert_eq!(
            login_href("/holdings/acme/learn?tab=assignments"),
            "/login?next=%2Fholdings%2Facme%2Flearn%3Ftab%3Dassignments"
        );
        assert_eq!(login_href("https://evil.test/holdings/acme/learn"), "/login");
        assert_eq!(login_href("/login"), "/login");
        assert_eq!(
            login_href("/holdings/acme/learn?code=secret&tab=assignments#top"),
            "/login?next=%2Fholdings%2Facme%2Flearn%3Ftab%3Dassignments"
        );
    }

    #[test]
    fn session_expired_code_maps_unauthorized_on_any_status() {
        for (status, code) in [
            (401, None),
            (403, Some("SESSION_EXPIRED")),
            (409, Some("UNAUTHENTICATED")),
            (503, Some("SESSION_EXPIRED")),
        ] {
            let error = FetchError::Http {
                status,
                code: code.map(str::to_owned),
                message: "sign in".to_owned(),
            }
            .into_error();
            assert_eq!(error, LearnError::Unauthorized, "{status} {code:?}");
        }
        let query = EvidenceQuery {
            kind: ExecutiveMetricKind::Completions,
            id: "event-1".to_owned(),
            from_ms: Some(100),
            to_ms: Some(200),
        };
        let port = ev_port(EvRec::new(
            503,
            r#"{"error":{"code":"SESSION_EXPIRED","message":"expired"}}"#,
        ));
        assert_eq!(ev_run(port.get_evidence(&query)), Err(LearnError::Unauthorized));
    }

    #[test]
    fn bare_status_maps_401_unauthorized_and_403_forbidden() {
        for (status, expected) in [
            (401, LearnError::Unauthorized),
            (403, LearnError::Forbidden),
        ] {
            let error = FetchError::Http {
                status,
                code: Some("PERMISSION_REQUIRED".to_owned()),
                message: "denied".to_owned(),
            }
            .into_error();
            assert_eq!(error, expected, "{status}");
        }
    }

    #[derive(Clone)]
    struct RoleRec {
        log: std::sync::Arc<
            std::sync::Mutex<Vec<(String, Vec<(String, String)>, String)>>,
        >,
        status: u16,
        body: String,
    }

    impl RoleRec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
                status,
                body: body.to_owned(),
            }
        }

        fn calls(&self) -> Vec<(String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for RoleRec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                format!("GET {url}"),
                headers.to_vec(),
                String::new(),
            ));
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
            self.log.lock().expect("log lock").push((
                format!("POST {url}"),
                headers.to_vec(),
                body.to_owned(),
            ));
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by work role calls".to_owned())
        }
    }

    fn role_port(rec: RoleRec) -> HttpLearnPort<RoleRec> {
        HttpLearnPort::new(
            "https://acme.test",
            "acme",
            vec![(
                "x-erpx-context-assignment".to_owned(),
                "stale-asg".to_owned(),
            )],
            rec,
        )
    }

    fn role_choices_body() -> String {
        r#"{"data":{"valid":true,"revision":7,"assignmentId":"asg-1","assignmentVersion":3,"companyId":"co1","userId":"u1","options":[{"id":"asg-1","version":3,"role":"holding_owner","companyId":"co1","label":"Holding owner","href":"/holdings/acme/home"}]}}"#
            .to_owned()
    }

    #[test]
    fn work_role_choices_reads_active_assignments_scoped_to_company() {
        let rec = RoleRec::new(200, &role_choices_body());
        let port = role_port(rec.clone());
        let choices = ev_run(port.get_work_role_choices("co1")).expect("choices read");
        assert_eq!(choices.company_id, "co1");
        assert_eq!(choices.revision, 7);
        assert!(choices.valid);
        assert_eq!(choices.selected_id.as_deref(), Some("asg-1"));
        assert_eq!(choices.selected_version, Some(3));
        assert_eq!(choices.options.len(), 1);
        assert_eq!(choices.options[0].role, "holding_owner");
        assert_eq!(choices.options[0].href, "/holdings/acme/home");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].0,
            "GET https://acme.test/api/v1/holdings/acme/assignments/active"
        );
        assert!(calls[0]
            .1
            .iter()
            .any(|(name, value)| name == "x-erpx-context-company" && value == "co1"));
        assert!(calls[0]
            .1
            .iter()
            .any(|(name, value)| name == "x-erpx-requested-company" && value == "co1"));
        assert!(!calls[0]
            .1
            .iter()
            .any(|(name, value)| name == "x-erpx-context-assignment" && value == "stale-asg"));
    }

    #[test]
    fn work_role_choices_reject_foreign_or_stale_responses() {
        let foreign = role_choices_body().replace(r#""companyId":"co1","userId""#, r#""companyId":"co2","userId""#);
        let port = role_port(RoleRec::new(200, &foreign));
        assert!(matches!(
            ev_run(port.get_work_role_choices("co1")),
            Err(LearnError::Unavailable(_))
        ));
        let stale = role_choices_body().replace(r#""assignmentVersion":3"#, r#""assignmentVersion":9"#);
        let port = role_port(RoleRec::new(200, &stale));
        assert!(matches!(
            ev_run(port.get_work_role_choices("co1")),
            Err(LearnError::Unavailable(_))
        ));
        let ghost = role_choices_body().replace(r#""companyId":"co1","label""#, r#""companyId":"co2","label""#);
        let port = role_port(RoleRec::new(200, &ghost));
        assert!(matches!(
            ev_run(port.get_work_role_choices("co1")),
            Err(LearnError::Unavailable(_))
        ));
        let invalid_selected = r#"{"data":{"valid":false,"revision":7,"assignmentId":"asg-1","assignmentVersion":3,"companyId":"co1","userId":"u1","options":[]}}"#;
        let port = role_port(RoleRec::new(200, invalid_selected));
        assert!(matches!(
            ev_run(port.get_work_role_choices("co1")),
            Err(LearnError::Unavailable(_))
        ));
    }

    #[test]
    fn work_role_choices_map_auth_errors_without_calling_for_blank_company() {
        let port = role_port(RoleRec::new(
            401,
            r#"{"error":{"code":"UNAUTHENTICATED","message":"sign in"}}"#,
        ));
        assert_eq!(
            ev_run(port.get_work_role_choices("co1")),
            Err(LearnError::Unauthorized)
        );
        let rec = RoleRec::new(200, &role_choices_body());
        let port = role_port(rec.clone());
        assert!(matches!(
            ev_run(port.get_work_role_choices(" ")),
            Err(LearnError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn select_work_role_posts_versioned_choice_and_parses_receipt() {
        let rec = RoleRec::new(
            200,
            r#"{"data":{"assignmentId":"asg-1","revision":8,"href":"/holdings/acme/home","companyId":"co1","userId":"u1","appliesToWorkspace":true}}"#,
        );
        let port = role_port(rec.clone());
        let selected = ev_run(port.select_work_role("co1", "asg-1", 3, 7))
            .expect("work role selected");
        assert_eq!(selected.assignment_id, "asg-1");
        assert_eq!(selected.revision, 8);
        assert_eq!(selected.href, "/holdings/acme/home");
        assert_eq!(selected.company_id, "co1");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].0,
            "POST https://acme.test/api/v1/holdings/acme/assignments/active"
        );
        let sent: Value =
            serde_json::from_str(&calls[0].2).expect("selection body is JSON");
        assert_eq!(sent.as_object().map(|fields| fields.len()), Some(3));
        assert_eq!(sent["assignmentId"], "asg-1");
        assert_eq!(sent["assignmentVersion"], 3);
        assert_eq!(sent["revision"], 7);
        assert!(calls[0]
            .1
            .iter()
            .any(|(name, value)| name == "origin" && value == "https://acme.test"));
        assert!(calls[0]
            .1
            .iter()
            .any(|(name, value)| name == "x-erpx-requested-company" && value == "co1"));
    }

    #[test]
    fn select_work_role_rejects_invalid_input_and_maps_conflict() {
        let rec = RoleRec::new(200, r#"{"data":{}}"#);
        let port = role_port(rec.clone());
        assert!(matches!(
            ev_run(port.select_work_role("co1", "asg-1", 0, 7)),
            Err(LearnError::Invalid(_))
        ));
        assert!(matches!(
            ev_run(port.select_work_role("co1", "asg-1", 3, -1)),
            Err(LearnError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
        let port = role_port(RoleRec::new(
            409,
            r#"{"error":{"code":"REVISION_CONFLICT","message":"stale revision"}}"#,
        ));
        assert!(matches!(
            ev_run(port.select_work_role("co1", "asg-1", 3, 7)),
            Err(LearnError::Conflict(_))
        ));
    }

    #[test]
    fn select_work_role_rejects_mismatched_or_foreign_receipt() {
        let mismatched = r#"{"data":{"assignmentId":"asg-2","revision":8,"href":"/holdings/acme/home","companyId":"co1","userId":"u1","appliesToWorkspace":true}}"#;
        let port = role_port(RoleRec::new(200, mismatched));
        assert_eq!(
            ev_run(port.select_work_role("co1", "asg-1", 3, 7)),
            Err(LearnError::Unavailable(
                "malformed work role selection".to_owned()
            ))
        );
        let foreign = r#"{"data":{"assignmentId":"asg-1","revision":8,"href":"/holdings/acme/home","companyId":"co2","userId":"u1","appliesToWorkspace":true}}"#;
        let port = role_port(RoleRec::new(200, foreign));
        assert_eq!(
            ev_run(port.select_work_role("co1", "asg-1", 3, 7)),
            Err(LearnError::Unavailable(
                "malformed work role selection".to_owned()
            ))
        );
    }

    #[test]
    fn select_work_role_sends_company_only_stamps_with_signed_in_context() {
        let rec = RoleRec::new(
            200,
            r#"{"data":{"assignmentId":"asg-1","revision":8,"href":"/holdings/acme/home","companyId":"co1","userId":"u1","appliesToWorkspace":true}}"#,
        );
        let context = Context::new(
            "co-stale",
            "asg-stale",
            1,
            1,
            Some("bkk".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("valid signed-in context");
        let port = role_port(rec.clone()).with_context(context);
        ev_run(port.select_work_role("co1", "asg-1", 3, 7)).expect("work role selected");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(!calls[0].1.iter().any(|(name, _)| {
            name.to_ascii_lowercase()
                .starts_with("x-erpx-workspace-")
        }));
        let companies: Vec<&str> = calls[0]
            .1
            .iter()
            .filter(|(name, _)| name == "x-erpx-context-company")
            .map(|(_, value)| value.as_str())
            .collect();
        assert_eq!(companies, vec!["co1"]);
        assert!(!calls[0]
            .1
            .iter()
            .any(|(name, value)| name == "x-erpx-context-assignment" && value == "asg-stale"));
    }
}

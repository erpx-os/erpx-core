use std::collections::BTreeMap;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use erpx_client::wire::{error_code, error_message, escape, valid_command_key};
use erpx_client::{Context, ContextIdentity, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Requisition {
    pub id: String,
    pub title: String,
    pub openings: i64,
    pub starts: String,
    pub state: String,
    pub version: i64,
    pub created_by: Option<String>,
    pub can_approve: Option<bool>,
    pub can_reject: Option<bool>,
    pub can_open: Option<bool>,
    pub can_close: Option<bool>,
    pub can_cancel: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequisitionEvent {
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub status: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequisitionDetail {
    pub requisition: Requisition,
    pub events: Vec<RequisitionEvent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Application {
    pub id: String,
    pub title: String,
    pub candidate: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owner {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    pub id: String,
    pub recommendation: String,
    pub score_bps: i64,
    pub evidence: String,
    pub status: String,
    pub submitted_by: Option<String>,
    pub application_id: Option<String>,
    pub version: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recommendation {
    Hire,
    Hold,
    Reject,
}

impl Recommendation {
    pub fn wire(self) -> &'static str {
        match self {
            Recommendation::Hire => "hire",
            Recommendation::Hold => "hold",
            Recommendation::Reject => "reject",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProposalAction {
    Accept,
    Reject,
}

impl ProposalAction {
    pub fn wire(self) -> &'static str {
        match self {
            ProposalAction::Accept => "accept-proposal",
            ProposalAction::Reject => "reject-proposal",
        }
    }

    pub fn status(self) -> &'static str {
        match self {
            ProposalAction::Accept => "accepted",
            ProposalAction::Reject => "rejected",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposalReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub id: String,
    pub application_id: Option<String>,
    pub application_version: i64,
    pub currency: String,
    pub base_amount_minor: i64,
    pub start_date: String,
    pub expires_on: String,
    pub terms: String,
    pub status: String,
    pub created_by: Option<String>,
    pub approved_by: Option<String>,
    pub accepted_evidence: Option<String>,
    pub version: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfferAction {
    Approve,
    Send,
    Accept,
    Decline,
    Withdraw,
}

impl OfferAction {
    pub fn wire(self) -> &'static str {
        match self {
            OfferAction::Approve => "approve-offer",
            OfferAction::Send => "send",
            OfferAction::Accept => "accept-offer",
            OfferAction::Decline => "decline",
            OfferAction::Withdraw => "withdraw",
        }
    }

    pub fn status(self) -> &'static str {
        match self {
            OfferAction::Approve => "approved",
            OfferAction::Send => "sent",
            OfferAction::Accept => "accepted",
            OfferAction::Decline => "declined",
            OfferAction::Withdraw => "withdrawn",
        }
    }

    pub fn target(self, current: &str) -> Option<&'static str> {
        match self {
            OfferAction::Approve => (current == "draft").then_some("approved"),
            OfferAction::Send => (current == "approved").then_some("sent"),
            OfferAction::Accept => (current == "sent").then_some("accepted"),
            OfferAction::Decline => (current == "sent").then_some("declined"),
            OfferAction::Withdraw => {
                matches!(current, "draft" | "approved" | "sent").then_some("withdrawn")
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub handoff_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivacyAction {
    Hold,
    Release,
    Withdraw,
    Erase,
}

impl PrivacyAction {
    pub fn wire(self) -> &'static str {
        match self {
            PrivacyAction::Hold => "hold",
            PrivacyAction::Release => "release",
            PrivacyAction::Withdraw => "withdraw",
            PrivacyAction::Erase => "erase",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivacyPurchase {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivacyEvent {
    pub id: String,
    pub action: String,
    pub candidate_version: i64,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidatePrivacy {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub retention_until: String,
    pub privacy_hold: bool,
    pub can_hold: Option<bool>,
    pub can_release: Option<bool>,
    pub can_withdraw: Option<bool>,
    pub can_erase: Option<bool>,
    pub history: Vec<PrivacyEvent>,
    pub purchase: Option<PrivacyPurchase>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivacyReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub privacy_hold: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationEvent {
    pub id: String,
    pub application_id: Option<String>,
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub status: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HireHandoff {
    pub id: String,
    pub offer_id: String,
    pub candidate_id: String,
    pub source_offer_version: i64,
    pub status: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HireHandoffQueueRow {
    pub id: String,
    pub offer_id: String,
    pub application_id: String,
    pub candidate_id: String,
    pub candidate_version: i64,
    pub offer_version: i64,
    pub currency: String,
    pub base_amount_minor: i64,
    pub start_date: String,
    pub job_title: String,
    pub legal_name: String,
    pub candidate_status: String,
    pub consumed: bool,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HireHandoffDetail {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub offer_id: String,
    pub offer_version: i64,
    pub offer_status: String,
    pub source_offer_version: i64,
    pub application_id: String,
    pub candidate_id: String,
    pub candidate_version: i64,
    pub candidate_status: String,
    pub retention_until: String,
    pub legal_name: String,
    pub email: String,
    pub phone: Option<String>,
    pub consent_evidence: String,
    pub accepted_evidence: Option<String>,
    pub currency: String,
    pub base_amount_minor: i64,
    pub start_date: String,
    pub job_title: String,
    pub status: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HirePayGroupOption {
    pub id: String,
    pub name: String,
    pub currency: String,
    pub frequency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HirePersonMatch {
    pub id: String,
    pub legal_name: String,
    pub version: i64,
    pub status: String,
    pub merged_into_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HireReceipt {
    pub id: String,
    pub person_id: String,
    pub engagement_id: String,
    pub compensation_id: String,
    pub source_offer_version: i64,
    pub source_candidate_version: i64,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HireWorkspaceHandoff {
    pub id: String,
    pub application_id: Option<String>,
    pub offer_version: i64,
    pub candidate_version: i64,
    pub legal_name: String,
    pub email: String,
    pub job_title: String,
    pub currency: String,
    pub base_amount_minor: i64,
    pub start_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HirePurchase {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HireWorkspace {
    pub company_id: String,
    pub handoff: HireWorkspaceHandoff,
    pub receipt: Option<HireReceipt>,
    pub pay_groups: Vec<HirePayGroupOption>,
    pub people: Vec<HirePersonMatch>,
    pub can_consume: bool,
    pub can_create_pay_group: Option<bool>,
    pub purchase: Option<HirePurchase>,
}

pub const HIRE_PAY_GROUP_FREQUENCIES: [&str; 4] =
    ["weekly", "fortnightly", "semimonthly", "monthly"];

pub const HIRE_PRORATION_METHODS: [&str; 2] = ["calendar_days", "none"];

pub const ERASED_CANDIDATE_LABEL: &str = "Erased candidate";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HirePayGroupCreate {
    pub handoff_id: String,
    pub expected_offer_version: i64,
    pub expected_candidate_version: i64,
    pub name: String,
    pub country_code: String,
    pub currency: String,
    pub frequency: String,
    pub timezone: Option<String>,
    pub overtime_multiplier_bps: Option<i64>,
    pub proration_method: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HirePayGroupCreated {
    pub id: String,
    pub handoff_id: String,
    pub status: String,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HireConsume {
    pub handoff_id: String,
    pub expected_offer_version: i64,
    pub expected_candidate_version: i64,
    pub country_code: String,
    pub pay_group_id: String,
    pub reconcile_person_id: Option<String>,
    pub expected_person_version: Option<i64>,
    pub evidence_ref: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HireConsumed {
    pub id: String,
    pub handoff_id: String,
    pub person_id: String,
    pub engagement_id: String,
    pub compensation_id: String,
    pub status: String,
    pub version: i64,
    pub reconciled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationDetail {
    pub application: Application,
    pub requisition_id: Option<String>,
    pub candidate_email: Option<String>,
    pub retention_until: Option<String>,
    pub candidate_status: Option<String>,
    pub interview_starts_at: Option<i64>,
    pub interview_ends_at: Option<i64>,
    pub owner_eligible: Option<bool>,
    pub version: Option<i64>,
    pub can_write: Option<bool>,
    pub proposal_status: Option<String>,
    pub owners: Vec<Owner>,
    pub proposal: Option<Proposal>,
    pub offer: Option<Offer>,
    pub can_review: Option<bool>,
    pub actor_id: Option<String>,
    pub owner_id: Option<String>,
    pub created_by: Option<String>,
    pub history: Vec<ApplicationEvent>,
    pub handoff: Option<HireHandoff>,
    pub purchases: Option<BTreeMap<String, PrivacyPurchase>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplicationAction {
    Interview,
    Select,
    Reject,
    Withdraw,
    Reassign,
    Reschedule,
}

impl ApplicationAction {
    pub fn wire(self) -> &'static str {
        match self {
            ApplicationAction::Interview => "interview",
            ApplicationAction::Select => "select",
            ApplicationAction::Reject => "reject",
            ApplicationAction::Withdraw => "withdraw",
            ApplicationAction::Reassign => "reassign",
            ApplicationAction::Reschedule => "reschedule",
        }
    }

    pub fn target<'a>(self, current: &'a str) -> Option<&'a str> {
        match self {
            ApplicationAction::Interview => (current == "applied").then_some("interview"),
            ApplicationAction::Select => (current == "interview").then_some("selected"),
            ApplicationAction::Reject => (current == "applied").then_some("rejected"),
            ApplicationAction::Withdraw => {
                matches!(current, "applied" | "interview" | "selected").then_some("withdrawn")
            }
            ApplicationAction::Reassign => known_application_status(current).then_some(current),
            ApplicationAction::Reschedule => (current == "interview").then_some("interview"),
        }
    }
}

pub fn known_application_status(status: &str) -> bool {
    matches!(
        status,
        "applied" | "interview" | "selected" | "offered" | "accepted" | "rejected" | "withdrawn"
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequisitionReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequisitionAction {
    Approve,
    Reject,
    Open,
    Close,
    Cancel,
}

impl RequisitionAction {
    pub fn wire(self) -> &'static str {
        match self {
            RequisitionAction::Approve => "approve",
            RequisitionAction::Reject => "reject",
            RequisitionAction::Open => "open",
            RequisitionAction::Close => "close",
            RequisitionAction::Cancel => "cancel",
        }
    }

    pub fn status(self) -> &'static str {
        match self {
            RequisitionAction::Approve => "approved",
            RequisitionAction::Reject => "rejected",
            RequisitionAction::Open => "open",
            RequisitionAction::Close => "closed",
            RequisitionAction::Cancel => "cancelled",
        }
    }

    pub fn expected_status(self) -> &'static str {
        match self {
            RequisitionAction::Approve | RequisitionAction::Reject | RequisitionAction::Cancel => {
                "draft"
            }
            RequisitionAction::Open => "approved",
            RequisitionAction::Close => "open",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequisitionPage {
    pub items: Vec<Requisition>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationPage {
    pub items: Vec<Application>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub id: String,
    pub name: String,
    pub email: String,
    pub phone: Option<String>,
    pub retention_until: String,
    pub status: String,
    pub version: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationDocumentContext {
    pub candidate_id: Option<String>,
    pub candidate_version: Option<i64>,
    pub can_read_documents: Option<bool>,
    pub can_manage_documents: Option<bool>,
    pub offer_documents_editable: Option<bool>,
    pub candidate_settle_existing: Option<bool>,
    pub offer_settle_existing: Option<bool>,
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
pub const CANDIDATE_DOCUMENT_PURPOSES: [&str; 4] = [
    "cv",
    "portfolio",
    "work_sample",
    "background_document",
];
pub const OFFER_DOCUMENT_PURPOSE: &str = "offer_document";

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
    erpx_client::wire::command_key("recruit-document", parts)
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    pub requisitions: Vec<Requisition>,
    pub candidates: Vec<Candidate>,
    pub people: Vec<Owner>,
    pub can_write: Option<bool>,
    pub purchases_present: bool,
    pub candidate_new_work: bool,
    pub application_new_work: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectoryMode {
    Oidc,
    Ldaps,
}

impl DirectoryMode {
    pub fn wire(self) -> &'static str {
        match self {
            DirectoryMode::Oidc => "oidc",
            DirectoryMode::Ldaps => "ldaps",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginDirectory {
    pub id: String,
    pub name: String,
    pub mode: DirectoryMode,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginEntry {
    pub next: String,
    pub session_expired: bool,
    pub directory: Option<LoginDirectory>,
    pub show_registration: bool,
}

pub fn login_entry(
    next: Option<&str>,
    connection: Option<&str>,
    reason: Option<&str>,
    show_registration: bool,
    row: Option<&Value>,
) -> LoginEntry {
    LoginEntry {
        next: login_next(next).unwrap_or_else(|| "/".to_owned()),
        session_expired: reason == Some("sign_in"),
        directory: login_connection_id(connection)
            .and_then(|want| row.and_then(|row| login_directory_of(row, want))),
        show_registration,
    }
}

fn login_directory_of(row: &Value, want: &str) -> Option<LoginDirectory> {
    if req_text(row, "id").as_deref() != Some(want)
        || req_text(row, "status").as_deref() != Some("active")
    {
        return None;
    }
    let name = req_text(row, "name")?;
    if name.chars().count() > 200
        || name.chars().any(|c| c <= '\u{1f}' || c == '\u{7f}')
    {
        return None;
    }
    let mode = match row.get("config")?.get("mode")?.as_str()? {
        "oidc" => DirectoryMode::Oidc,
        "ldaps" => DirectoryMode::Ldaps,
        _ => return None,
    };
    Some(LoginDirectory {
        id: want.to_owned(),
        name,
        mode,
    })
}

fn login_connection_id(value: Option<&str>) -> Option<&str> {
    let value = value?;
    let ok = value.len() == 36 && value.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    ok.then_some(value)
}

fn login_next(value: Option<&str>) -> Option<String> {
    let value = value?;
    if value.encode_utf16().count() > 2000 || value.chars().any(|c| c <= ' ') {
        return None;
    }
    if !value.starts_with("/holdings/") && !value.starts_with("/platform/") {
        return None;
    }
    let path = value.split(['?', '#']).next().unwrap_or(value);
    if path.contains('\\') || !login_path_ok(path) {
        return None;
    }
    Some(value.to_owned())
}

fn login_path_ok(path: &str) -> bool {
    let Some(rest) = path
        .strip_prefix("/holdings/")
        .or_else(|| path.strip_prefix("/platform/"))
    else {
        return false;
    };
    if rest.is_empty() || rest.starts_with('/') {
        return false;
    }
    if path.split('/').any(|segment| {
        let lower = segment.to_ascii_lowercase();
        matches!(lower.as_str(), "." | ".." | "%2e" | "%2e%2e" | ".%2e" | "%2e.")
    }) {
        return false;
    }
    let bytes = path.as_bytes();
    let mut index = 0;
    while index + 2 < bytes.len() {
        if bytes[index] == b'%' {
            let lower = path[index + 1..index + 3].to_ascii_lowercase();
            if lower.bytes().all(|b| b.is_ascii_hexdigit())
                && (lower == "2f"
                    || lower == "5c"
                    || lower.starts_with('0')
                    || lower.starts_with('1'))
            {
                return false;
            }
            index += 3;
        } else {
            index += 1;
        }
    }
    true
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecruitError {
    Unauthorized,
    Forbidden,
    NotFound,
    Conflict(String),
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for RecruitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecruitError::Unauthorized => write!(f, "unauthorized"),
            RecruitError::Forbidden => write!(f, "forbidden"),
            RecruitError::NotFound => write!(f, "not found"),
            RecruitError::Conflict(message) => write!(f, "conflict: {message}"),
            RecruitError::Unavailable(message) => write!(f, "unavailable: {message}"),
            RecruitError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for RecruitError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, RecruitError>> + Send + 'a>>;

pub trait RecruitPort: Send + Sync {
    fn list_requisitions<'a>(&'a self) -> Fut<'a, RequisitionPage>;
    fn get_requisition<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Requisition>>;
    fn get_requisition_detail<'a>(
        &'a self,
        _id: &'a str,
    ) -> Fut<'a, Option<RequisitionDetail>> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Requisition detail is unavailable here.".into(),
            ))
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn create_requisition<'a>(
        &'a self,
        _title: &'a str,
        _openings: i64,
        _starts: &'a str,
        _description: &'a str,
        _key: &'a str,
    ) -> Fut<'a, RequisitionReceipt> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Requisition creation is unavailable here.".into(),
            ))
        })
    }
    fn change_requisition<'a>(
        &'a self,
        _id: &'a str,
        _action: RequisitionAction,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, RequisitionReceipt> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Requisition changes are unavailable here.".into(),
            ))
        })
    }
    fn list_applications<'a>(&'a self) -> Fut<'a, ApplicationPage>;
    fn get_application<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Application>>;
    fn get_application_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<ApplicationDetail>>;
    #[allow(clippy::too_many_arguments)]
    fn change_application<'a>(
        &'a self,
        _id: &'a str,
        _action: ApplicationAction,
        _expected_version: i64,
        _reason: &'a str,
        _owner_id: Option<&'a str>,
        _schedule: Option<(i64, i64)>,
        _current_status: &'a str,
        _key: &'a str,
    ) -> Fut<'a, ApplicationReceipt> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Application changes are unavailable here.".into(),
            ))
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn create_proposal<'a>(
        &'a self,
        _application_id: &'a str,
        _application_version: i64,
        _recommendation: Recommendation,
        _score_bps: i64,
        _evidence: &'a str,
        _key: &'a str,
    ) -> Fut<'a, ProposalReceipt> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Interview feedback is unavailable here.".into(),
            ))
        })
    }
    fn change_proposal<'a>(
        &'a self,
        _proposal_id: &'a str,
        _action: ProposalAction,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, ProposalReceipt> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Proposal review is unavailable here.".into(),
            ))
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn create_offer<'a>(
        &'a self,
        _application_id: &'a str,
        _application_version: i64,
        _currency: &'a str,
        _base_amount: &'a str,
        _start_date: &'a str,
        _expires_on: &'a str,
        _terms: &'a str,
        _key: &'a str,
    ) -> Fut<'a, OfferReceipt> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Offer drafting is unavailable here.".into(),
            ))
        })
    }
    fn change_offer<'a>(
        &'a self,
        _offer_id: &'a str,
        _action: OfferAction,
        _expected_version: i64,
        _reason: &'a str,
        _acceptance_evidence: Option<&'a str>,
        _key: &'a str,
    ) -> Fut<'a, OfferReceipt> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Offer changes are unavailable here.".into(),
            ))
        })
    }
    fn get_candidate<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Candidate>> {
        Box::pin(async move {
            check_id(id, "candidate id is required")?;
            let workspace = self.get_workspace().await?;
            Ok(workspace
                .candidates
                .into_iter()
                .find(|candidate| candidate.id == id))
        })
    }
    fn get_candidate_privacy<'a>(
        &'a self,
        _id: &'a str,
    ) -> Fut<'a, Option<CandidatePrivacy>> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Candidate privacy is unavailable here.".into(),
            ))
        })
    }
    fn change_candidate_privacy<'a>(
        &'a self,
        _id: &'a str,
        _action: PrivacyAction,
        _expected_version: i64,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, PrivacyReceipt> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Candidate privacy changes are unavailable here.".into(),
            ))
        })
    }
    fn get_workspace<'a>(&'a self) -> Fut<'a, Workspace> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Recruit workspace is unavailable here.".into(),
            ))
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn create_candidate<'a>(
        &'a self,
        _legal_name: &'a str,
        _email: &'a str,
        _phone: Option<&'a str>,
        _consent_evidence: &'a str,
        _retention_until: &'a str,
        _key: &'a str,
    ) -> Fut<'a, CandidateReceipt> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Candidate creation is unavailable here.".into(),
            ))
        })
    }
    fn create_application<'a>(
        &'a self,
        _requisition_id: &'a str,
        _requisition_version: i64,
        _candidate_id: &'a str,
        _owner_id: &'a str,
        _key: &'a str,
    ) -> Fut<'a, ApplicationReceipt> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Application creation is unavailable here.".into(),
            ))
        })
    }
    fn list_hire_handoffs<'a>(&'a self) -> Fut<'a, Vec<HireHandoffQueueRow>> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Hire handoffs are unavailable here.".into(),
            ))
        })
    }
    fn get_hire_handoff<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<HireHandoffDetail>> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Hire handoffs are unavailable here.".into(),
            ))
        })
    }
    fn get_hire_workspace<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<HireWorkspace>> {
        Box::pin(async move { Ok(None) })
    }
    fn create_hire_pay_group<'a>(
        &'a self,
        _req: &'a HirePayGroupCreate,
        _key: &'a str,
    ) -> Fut<'a, HirePayGroupCreated> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Hire pay groups are unavailable here.".into(),
            ))
        })
    }
    fn consume_hire_handoff<'a>(
        &'a self,
        _req: &'a HireConsume,
        _key: &'a str,
    ) -> Fut<'a, HireConsumed> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Hire consumption is unavailable here.".into(),
            ))
        })
    }
    fn get_application_document_context<'a>(
        &'a self,
        _id: &'a str,
    ) -> Fut<'a, Option<ApplicationDocumentContext>> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Application documents are unavailable here.".into(),
            ))
        })
    }
    fn list_candidate_documents<'a>(
        &'a self,
        _candidate_id: &'a str,
        _purpose: &'a str,
        _expected_version: i64,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Candidate documents are unavailable here.".into(),
            ))
        })
    }
    fn list_offer_documents<'a>(
        &'a self,
        _offer_id: &'a str,
        _expected_version: i64,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            Err(RecruitError::Unavailable(
                "Offer documents are unavailable here.".into(),
            ))
        })
    }
    fn document_upload_available<'a>(&'a self) -> Fut<'a, bool> {
        Box::pin(async move { Ok(false) })
    }
    fn document_href(&self, _link_id: &str, _preview: bool) -> Option<String> {
        None
    }
    fn scope_stamp(&self) -> String {
        String::new()
    }
    #[allow(clippy::too_many_arguments)]
    fn add_candidate_document<'a>(
        &'a self,
        _file: &'a UploadFile,
        _candidate_id: &'a str,
        _purpose: &'a str,
        _expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            Err(RecruitError::Invalid(
                "Adding candidate documents is not available in this workspace.".into(),
            ))
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn add_offer_document<'a>(
        &'a self,
        _file: &'a UploadFile,
        _offer_id: &'a str,
        _expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            Err(RecruitError::Invalid(
                "Adding offer documents is not available in this workspace.".into(),
            ))
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn bind_candidate_documents<'a>(
        &'a self,
        _set_id: &'a str,
        _candidate_id: &'a str,
        _purpose: &'a str,
        _expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            Err(RecruitError::Invalid(
                "Binding candidate documents is not available in this workspace.".into(),
            ))
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn bind_offer_documents<'a>(
        &'a self,
        _set_id: &'a str,
        _offer_id: &'a str,
        _expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            Err(RecruitError::Invalid(
                "Binding offer documents is not available in this workspace.".into(),
            ))
        })
    }
}

const STALE_HEADERS: [&str; 13] = [
    "x-erpx-context-branch",
    "x-erpx-context-department",
    "x-erpx-context-branch-id",
    "x-erpx-context-department-id",
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
    "x-erpx-context-role",
    "x-erpx-context-roles",
    "x-erpx-context-permissions",
    "x-erpx-context-actor",
    "x-erpx-talent-documents",
    "x-erpx-talent-write",
];

pub struct HttpRecruitPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    context_user: Option<String>,
    transport: T,
    documents: Option<Arc<dyn BytesTransport>>,
}

impl<T: Transport> HttpRecruitPort<T> {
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
            context_user: None,
            transport,
            documents: None,
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    pub fn with_context_user(mut self, user_id: impl Into<String>) -> Self {
        let user_id = user_id.into();
        if !user_id.is_empty()
            && user_id.len() <= 256
            && user_id.chars().all(|ch| (' '..='~').contains(&ch))
        {
            self.context_user = Some(user_id);
        } else {
            self.context_user = None;
        }
        self
    }

    pub fn with_document_transport(mut self, transport: Arc<dyn BytesTransport>) -> Self {
        self.documents = Some(transport);
        self
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut out = erpx_client::legal_wire::scoped_headers(
            &self.headers,
            self.context.as_ref(),
            self.context_user.as_deref(),
        );
        out.retain(|(name, _)| {
            !STALE_HEADERS
                .iter()
                .any(|seen| seen.eq_ignore_ascii_case(name))
                && (self.context_user.is_some()
                    || !name.eq_ignore_ascii_case("x-erpx-context-user"))
        });
        out
    }

    fn require_hire_context(&self) -> Result<(), RecruitError> {
        match &self.context {
            Some(_) => Ok(()),
            None => Err(RecruitError::Invalid(
                "Company context is required for hire handoffs.".into(),
            )),
        }
    }

    fn check_company_scope(&self, seen: &str) -> Result<(), RecruitError> {
        match &self.context {
            Some(context) if context.company() == seen => Ok(()),
            Some(_) => Err(RecruitError::Unavailable(
                "hire handoff company mismatch".into(),
            )),
            None => Err(RecruitError::Invalid(
                "Company context is required for hire handoffs.".into(),
            )),
        }
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/talent{}",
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

    fn send_url(&self, url: &str) -> Result<TransportResponse, Fetch> {
        if self.slug.is_empty() {
            return Err(Fetch::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(url, &self.send_headers())
            .map_err(Fetch::Transport)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(Fetch::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        })
    }

    fn send(&self, suffix: &str) -> Result<TransportResponse, Fetch> {
        self.send_url(&self.url(suffix))
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, RecruitError> {
        self.send(suffix).map_err(Fetch::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, RecruitError> {
        match self.send(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(Fetch::Http {
                status: 404,
                code: Some(code),
                ..
            }) if not_found_codes.contains(&code.as_str()) => Ok(None),
            Err(error) => Err(error.into_error()),
        }
    }

    fn post_url(
        &self,
        url: &str,
        body: &str,
        key: &str,
    ) -> Result<TransportResponse, RecruitError> {
        if self.slug.is_empty() {
            return Err(RecruitError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("content-type")
                && !name.eq_ignore_ascii_case("idempotency-key")
        });
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(url, &headers, body)
            .map_err(Fetch::Transport)
            .map_err(Fetch::into_error)?;
        if !(200..300).contains(&reply.status) {
            let status = reply.status;
            return Err(Fetch::Http {
                status,
                code: error_code(&reply.body),
                message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
            }
            .into_error());
        }
        Ok(reply)
    }

    fn post(&self, suffix: &str, body: &str, key: &str) -> Result<TransportResponse, RecruitError> {
        let url = self.url(suffix);
        self.post_url(&url, body, key)
    }

    fn get_files(&self, suffix: &str) -> Result<TransportResponse, RecruitError> {
        let url = self.files_url(suffix);
        self.send_url(&url).map_err(Fetch::into_error)
    }

    fn get_files_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, RecruitError> {
        let url = self.files_url(suffix);
        match self.send_url(&url) {
            Ok(reply) => Ok(Some(reply)),
            Err(Fetch::Http {
                status: 404,
                code: Some(code),
                ..
            }) if not_found_codes.contains(&code.as_str()) => Ok(None),
            Err(error) => Err(error.into_error()),
        }
    }

    fn post_files(
        &self,
        suffix: &str,
        body: &str,
        key: &str,
    ) -> Result<TransportResponse, RecruitError> {
        let url = self.files_url(suffix);
        self.post_url(&url, body, key)
    }

    fn list_documents(
        &self,
        target_type: &str,
        target_id: &str,
        purpose: &str,
        expected_version: i64,
    ) -> Result<DocumentPage, RecruitError> {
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
    ) -> Result<String, RecruitError> {
        check_id(target_id, missing)?;
        if self.slug.is_empty() {
            return Err(RecruitError::Invalid("holding slug is required".into()));
        }
        if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
            return Err(RecruitError::Invalid(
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
            return Err(RecruitError::Invalid(
                "Use a valid Idempotency-Key for this action.".into(),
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
    ) -> Result<String, RecruitError> {
        let body = serde_json::json!({
            "targetType": target_type,
            "targetId": target_id.trim(),
            "componentKind": "record",
            "purposeKey": purpose,
            "expectedTargetVersion": expected_version,
        });
        let reply = self.post_files("/attachment-sets", &body.to_string(), key)?;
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
    ) -> Result<DocumentReservation, RecruitError> {
        let body = serde_json::json!({
            "filename": file.name.trim(),
            "mediaType": file.media_type,
            "bytes": file.bytes.len() as i64,
        });
        let suffix = format!("/attachment-sets/{}/files", escape(set_id));
        let reply = self.post_files(&suffix, &body.to_string(), key)?;
        reservation_of(&data_of(&reply.body)?)
    }

    fn document_upload_url_for(
        &self,
        reservation: &DocumentReservation,
    ) -> Result<String, RecruitError> {
        let malformed = || RecruitError::Unavailable("malformed document response".into());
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
    ) -> Result<DocumentUpload, RecruitError> {
        let transport = self.documents.as_ref().ok_or_else(|| {
            RecruitError::Invalid("Adding documents is not available in this workspace.".into())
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
            .map_err(Fetch::Transport)
            .map_err(Fetch::into_error)?;
        if !(200..300).contains(&reply.status) {
            return Err(Fetch::Http {
                status: reply.status,
                code: error_code(&reply.body),
                message: error_message(&reply.body)
                    .unwrap_or_else(|| format!("http {}", reply.status)),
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
    ) -> Result<DocumentPage, RecruitError> {
        let missing = document_missing(target_type);
        let key = self.check_document_write(target_id, missing, expected_version, key, true)?;
        if !upload_file_ok(file) {
            return Err(RecruitError::Invalid(
                "Select a document between 1 byte and 10 MB.".into(),
            ));
        }
        if self.documents.is_none() {
            return Err(RecruitError::Invalid(
                "Adding documents is not available in this workspace.".into(),
            ));
        }
        let target_id = target_id.trim();
        let page = self
            .list_documents(target_type, target_id, purpose, expected_version)
            .map_err(|err| {
                let message = format!(
                    "The documents could not be confirmed: {err}. Retry the submitted document action before adding it again, or refresh the documents if this keeps failing."
                );
                confirm_err(err, message)
            })?;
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
        self.upload_document_bytes(&reservation, file)?;
        let page = self
            .list_documents(target_type, target_id, purpose, expected_version)
            .map_err(|err| {
                let message = format!(
                    "The uploaded document was saved, but its confirmation could not be read: {err}. Retry the submitted document action before adding it again."
                );
                read_err(err, message)
            })?;
        let appeared = page.items.iter().any(|set| {
            set.id == set_id
                && set.links.iter().any(|link| {
                    link.id == reservation.attachment_link_id
                        && link.filename == file.name.trim()
                        && link.media_type == file.media_type
                        && link.bytes == Some(file.bytes.len() as i64)
                })
        });
        if !appeared {
            return Err(RecruitError::Unavailable(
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
    ) -> Result<DocumentPage, RecruitError> {
        let missing = document_missing(target_type);
        let key = self.check_document_write(target_id, missing, expected_version, key, false)?;
        if !doc_id(set_id) {
            return Err(RecruitError::Invalid("document set is required".into()));
        }
        let target_id = target_id.trim();
        let page = self
            .list_documents(target_type, target_id, purpose, expected_version)
            .map_err(|err| {
                let message = format!(
                    "The documents could not be confirmed: {err}. Retry the submitted document action before binding them again, or refresh the documents if this keeps failing."
                );
                confirm_err(err, message)
            })?;
        let set = page
            .items
            .iter()
            .find(|item| item.id == set_id)
            .ok_or_else(|| {
                RecruitError::Unavailable("The document set is no longer available.".into())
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
            return Err(RecruitError::Invalid(
                "Wait for every selected file to pass its security scan.".into(),
            ));
        }
        let link_ids: Vec<String> = set.links.iter().map(|link| link.id.clone()).collect();
        let body = serde_json::json!({ "expectedTargetVersion": expected_version });
        let suffix = format!("/attachment-sets/{}/bind", escape(set_id));
        let reply = self.post_files(&suffix, &body.to_string(), &key)?;
        bind_manifest_ok(&data_of(&reply.body)?, set_id, purpose, &link_ids)?;
        let page = self
            .list_documents(target_type, target_id, purpose, expected_version)
            .map_err(|err| {
                let message = format!(
                    "The documents were bound, but their confirmation could not be read: {err}. Retry the submitted document action before binding them again."
                );
                read_err(err, message)
            })?;
        let bound = page.items.iter().any(|item| {
            item.id == set_id
                && item.state == "bound"
                && !item.links.is_empty()
                && item.links.iter().all(|link| link.ready())
        });
        if !bound {
            return Err(RecruitError::Unavailable(
                "The bound documents did not appear after saving. Refresh the documents.".into(),
            ));
        }
        Ok(page)
    }
}

fn read_err(err: RecruitError, message: String) -> RecruitError {
    match err {
        RecruitError::Unauthorized => err,
        _ => RecruitError::Unavailable(message),
    }
}

fn confirm_err(err: RecruitError, message: String) -> RecruitError {
    if matches!(err, RecruitError::Unavailable(_)) {
        RecruitError::Unavailable(message)
    } else {
        err
    }
}

fn document_missing(target_type: &str) -> &'static str {
    match target_type {
        "talent_candidate" => "candidate id is required",
        "talent_offer" => "offer id is required",
        _ => "record id is required",
    }
}

const MAX_SAFE_VERSION: i64 = 9_007_199_254_740_991;

fn doc_bounded(value: &str, max: usize) -> bool {
    !value.is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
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
) -> Result<DocumentPage, RecruitError> {
    let malformed = || RecruitError::Unavailable("malformed document response".into());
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
) -> Result<String, RecruitError> {
    let malformed = || RecruitError::Unavailable("malformed document response".into());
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

fn reservation_of(data: &Value) -> Result<DocumentReservation, RecruitError> {
    let malformed = || RecruitError::Unavailable("malformed document response".into());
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
) -> Result<DocumentUpload, RecruitError> {
    let malformed = || RecruitError::Unavailable("malformed document response".into());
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
) -> Result<(), RecruitError> {
    let malformed = || RecruitError::Unavailable("malformed document response".into());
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

fn purchases_of(
    data: &Value,
    malformed: &str,
) -> Result<Option<BTreeMap<String, PrivacyPurchase>>, RecruitError> {
    let err = || RecruitError::Unavailable(malformed.to_owned());
    match data.get("purchases") {
        None | Some(Value::Null) => Ok(None),
        Some(controls @ Value::Object(_)) => {
            let mut out = BTreeMap::new();
            for (capability, row) in controls.as_object().ok_or_else(err)? {
                if !PURCHASE_CAPABILITIES.contains(&capability.as_str()) {
                    return Err(err());
                }
                if matches!(row, Value::Null) {
                    continue;
                }
                let Value::Object(_) = row else {
                    return Err(err());
                };
                let flag = |key: &str| -> Result<bool, RecruitError> {
                    row.get(key).and_then(Value::as_bool).ok_or_else(err)
                };
                let revision = req_text(row, "revision").ok_or_else(err)?;
                if revision.chars().count() > 4096 {
                    return Err(err());
                }
                out.insert(
                    capability.clone(),
                    PrivacyPurchase {
                        new_work: flag("newWork")?,
                        settle_existing: flag("settleExisting")?,
                        history: flag("history")?,
                        revision,
                    },
                );
            }
            Ok(Some(out))
        }
        Some(_) => Err(err()),
    }
}

fn document_context_of(data: &Value) -> Result<ApplicationDocumentContext, RecruitError> {
    let malformed = || RecruitError::Unavailable("malformed application detail".into());
    let raw = data.get("application").ok_or_else(malformed)?;
    let candidate_version = match raw.get("candidate_version") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_i64()
                .filter(|seen| *seen >= 1)
                .ok_or_else(malformed)?,
        ),
    };
    let purchases = purchases_of(data, "malformed application detail")?;
    let settle = |capability: &str| -> Option<bool> {
        purchases
            .as_ref()
            .map(|controls| controls.get(capability).is_some_and(|row| row.settle_existing))
    };
    Ok(ApplicationDocumentContext {
        candidate_id: opt_text(raw, "candidate_id")?,
        candidate_version,
        can_read_documents: opt_flag(data, "canReadDocuments")?,
        can_manage_documents: opt_flag(data, "canManageDocuments")?,
        offer_documents_editable: opt_flag(data, "offerDocumentsEditable")?,
        candidate_settle_existing: settle("recruit.candidates"),
        offer_settle_existing: settle("recruit.offers"),
    })
}

enum Fetch {
    Transport(String),
    Http {
        status: u16,
        code: Option<String>,
        message: String,
    },
    Invalid(String),
}

impl Fetch {
    fn into_error(self) -> RecruitError {
        match self {
            Fetch::Transport(message) => RecruitError::Unavailable(message),
            Fetch::Invalid(message) => RecruitError::Invalid(message),
            Fetch::Http {
                status, message, ..
            } => match status {
                401 => RecruitError::Unauthorized,
                403 => RecruitError::Forbidden,
                404 => RecruitError::NotFound,
                409 => RecruitError::Conflict(message),
                400 | 422 => RecruitError::Invalid(message),
                _ => RecruitError::Unavailable(message),
            },
        }
    }
}

fn check_id(id: &str, message: &str) -> Result<(), RecruitError> {
    if id.is_empty() {
        return Err(RecruitError::Invalid(message.into()));
    }
    Ok(())
}

fn req_text(row: &Value, key: &str) -> Option<String> {
    row.get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn req_int(row: &Value, key: &str) -> Option<i64> {
    row.get(key).and_then(Value::as_i64)
}

fn flag_of(row: &Value, key: &str) -> Option<Option<bool>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::Bool(flag)) => Some(Some(*flag)),
        Some(_) => None,
    }
}

fn requisition_of(row: &Value) -> Option<Requisition> {
    let openings = req_int(row, "openings")?;
    let version = req_int(row, "version")?;
    if openings < 1 || version < 1 {
        return None;
    }
    Some(Requisition {
        id: req_text(row, "id")?,
        title: req_text(row, "job_title")?,
        openings,
        starts: req_text(row, "target_start_date")?,
        state: req_text(row, "status")?,
        version,
        created_by: opt_text(row, "created_by").ok()?,
        can_approve: flag_of(row, "canApprove")?,
        can_reject: flag_of(row, "canReject")?,
        can_open: flag_of(row, "canOpen")?,
        can_close: flag_of(row, "canClose")?,
        can_cancel: flag_of(row, "canCancel")?,
    })
}

fn requisition_detail_of(data: &Value, id: &str) -> Result<RequisitionDetail, RecruitError> {
    let malformed = || RecruitError::Unavailable("malformed requisition detail".into());
    let raw = data.get("requisition").ok_or_else(malformed)?;
    let requisition = requisition_of(raw).ok_or_else(malformed)?;
    if requisition.id != id {
        return Err(RecruitError::Unavailable("requisition id mismatch".into()));
    }
    let rows = data
        .get("events")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if rows.len() > 500 {
        return Err(malformed());
    }
    let mut events = Vec::with_capacity(rows.len());
    let mut previous = 0;
    for row in rows {
        let version = req_int(row, "version")
            .filter(|seen| *seen >= 1 && *seen <= 1_000_000 && *seen > previous)
            .ok_or_else(malformed)?;
        previous = version;
        let action = req_text(row, "action").ok_or_else(malformed)?;
        if action.trim().is_empty() || action.chars().count() > 200 {
            return Err(malformed());
        }
        let actor_id = req_text(row, "actor_id").ok_or_else(malformed)?;
        let reason = req_text(row, "reason").ok_or_else(malformed)?;
        if reason.trim().is_empty() || reason.chars().count() > 3000 {
            return Err(malformed());
        }
        let status = req_text(row, "status").ok_or_else(malformed)?;
        if status.trim().is_empty() {
            return Err(malformed());
        }
        let created_at = req_int(row, "created_at")
            .filter(|seen| *seen >= 0)
            .ok_or_else(malformed)?;
        events.push(RequisitionEvent {
            version,
            action,
            actor_id,
            reason,
            status,
            created_at,
        });
    }
    Ok(RequisitionDetail {
        requisition,
        events,
    })
}

fn application_of(row: &Value) -> Option<Application> {
    let erased = req_text(row, "candidate_status").as_deref() == Some("erased");
    Some(Application {
        id: req_text(row, "id")?,
        title: req_text(row, "job_title")?,
        candidate: if erased {
            ERASED_CANDIDATE_LABEL.to_owned()
        } else {
            req_text(row, "candidate_name")?
        },
        state: req_text(row, "status")?,
    })
}

fn opt_text(row: &Value, key: &str) -> Result<Option<String>, RecruitError> {
    match row.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.is_empty() => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(RecruitError::Unavailable(
            "malformed application detail".into(),
        )),
    }
}

fn opt_candidate_status(row: &Value) -> Result<Option<String>, RecruitError> {
    match row.get("candidate_status") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text))
            if matches!(text.as_str(), "active" | "withdrawn" | "erased") =>
        {
            Ok(Some(text.clone()))
        }
        Some(_) => Err(RecruitError::Unavailable(
            "malformed application detail".into(),
        )),
    }
}

fn opt_owner_eligible(row: &Value) -> Result<Option<bool>, RecruitError> {
    match row.get("owner_eligible") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(flag)) => Ok(Some(*flag)),
        Some(Value::Number(number)) => match number.as_i64() {
            Some(1) => Ok(Some(true)),
            Some(0) => Ok(Some(false)),
            _ => Err(RecruitError::Unavailable(
                "malformed application detail".into(),
            )),
        },
        Some(_) => Err(RecruitError::Unavailable(
            "malformed application detail".into(),
        )),
    }
}

fn interview_window(row: &Value) -> Result<Option<(i64, i64)>, RecruitError> {
    let starts = row.get("interview_starts_at").filter(|value| !value.is_null());
    let ends = row.get("interview_ends_at").filter(|value| !value.is_null());
    match (starts, ends) {
        (None, None) => Ok(None),
        (Some(starts), Some(ends)) => {
            let starts = starts.as_i64().filter(|seen| *seen > 0);
            let ends = ends.as_i64().filter(|seen| *seen > 0);
            match (starts, ends) {
                (Some(starts), Some(ends)) if ends > starts => Ok(Some((starts, ends))),
                _ => Err(RecruitError::Unavailable(
                    "malformed application detail".into(),
                )),
            }
        }
        _ => Err(RecruitError::Unavailable(
            "malformed application detail".into(),
        )),
    }
}

fn opt_version(row: &Value) -> Result<Option<i64>, RecruitError> {
    match row.get("version") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => match value.as_i64() {
            Some(version) if version >= 1 => Ok(Some(version)),
            _ => Err(RecruitError::Unavailable(
                "malformed application detail".into(),
            )),
        },
    }
}

fn opt_flag(parent: &Value, key: &str) -> Result<Option<bool>, RecruitError> {
    match parent.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(flag)) => Ok(Some(*flag)),
        Some(_) => Err(RecruitError::Unavailable(
            "malformed application detail".into(),
        )),
    }
}

fn owners_of(data: &Value) -> Result<Vec<Owner>, RecruitError> {
    match data.get("owners") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(rows)) => rows
            .iter()
            .map(|row| {
                let id = req_text(row, "id")
                    .ok_or_else(|| RecruitError::Unavailable("malformed owner row".into()))?;
                Ok(Owner {
                    name: req_text(row, "name").unwrap_or_else(|| id.clone()),
                    id,
                })
            })
            .collect(),
        Some(_) => Err(RecruitError::Unavailable("malformed owners list".into())),
    }
}

fn proposal_of(data: &Value, application_id: &str) -> Result<Option<Proposal>, RecruitError> {
    match data.get("proposal") {
        None | Some(Value::Null) => Ok(None),
        Some(row @ Value::Object(_)) => {
            let application_id_of = opt_text(row, "application_id")?;
            if application_id_of.as_deref() != Some(application_id) {
                return Err(RecruitError::Unavailable("malformed proposal".into()));
            }
            let recommendation = req_text(row, "recommendation")
                .ok_or_else(|| RecruitError::Unavailable("malformed proposal".into()))?;
            if !matches!(recommendation.as_str(), "hire" | "hold" | "reject") {
                return Err(RecruitError::Unavailable("malformed proposal".into()));
            }
            let score_bps = req_int(row, "score_bps")
                .filter(|score| (0..=10_000).contains(score))
                .ok_or_else(|| RecruitError::Unavailable("malformed proposal".into()))?;
            let version = req_int(row, "version")
                .filter(|version| *version >= 1)
                .ok_or_else(|| RecruitError::Unavailable("malformed proposal".into()))?;
            Ok(Some(Proposal {
                id: req_text(row, "id")
                    .ok_or_else(|| RecruitError::Unavailable("malformed proposal".into()))?,
                recommendation,
                score_bps,
                evidence: req_text(row, "evidence")
                    .ok_or_else(|| RecruitError::Unavailable("malformed proposal".into()))?,
                status: req_text(row, "status")
                    .ok_or_else(|| RecruitError::Unavailable("malformed proposal".into()))?,
                submitted_by: opt_text(row, "submitted_by")?,
                application_id: application_id_of,
                version,
            }))
        }
        Some(_) => Err(RecruitError::Unavailable(
            "malformed application detail".into(),
        )),
    }
}

fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes[..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..].iter().all(u8::is_ascii_digit)
    {
        return false;
    }
    let Ok(year) = value[..4].parse::<u32>() else {
        return false;
    };
    let Ok(month) = value[5..7].parse::<u32>() else {
        return false;
    };
    let Ok(day) = value[8..].parse::<u32>() else {
        return false;
    };
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

fn offer_of(data: &Value, application_id: &str) -> Result<Option<Offer>, RecruitError> {
    match data.get("offer") {
        None | Some(Value::Null) => Ok(None),
        Some(row @ Value::Object(_)) => {
            let application_id_of = opt_text(row, "application_id")?;
            if application_id_of.as_deref() != Some(application_id) {
                return Err(RecruitError::Unavailable("malformed offer".into()));
            }
            let status = req_text(row, "status")
                .ok_or_else(|| RecruitError::Unavailable("malformed offer".into()))?;
            if !matches!(
                status.as_str(),
                "draft" | "approved" | "sent" | "accepted" | "declined" | "withdrawn"
            ) {
                return Err(RecruitError::Unavailable("malformed offer".into()));
            }
            let currency = req_text(row, "currency")
                .ok_or_else(|| RecruitError::Unavailable("malformed offer".into()))?;
            if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_alphabetic()) {
                return Err(RecruitError::Unavailable("malformed offer".into()));
            }
            let base_amount_minor = req_int(row, "base_amount_minor")
                .filter(|amount| (0..=9_000_000_000_000_000).contains(amount))
                .ok_or_else(|| RecruitError::Unavailable("malformed offer".into()))?;
            let application_version = req_int(row, "application_version")
                .filter(|version| *version >= 1)
                .ok_or_else(|| RecruitError::Unavailable("malformed offer".into()))?;
            let version = req_int(row, "version")
                .filter(|version| *version >= 1)
                .ok_or_else(|| RecruitError::Unavailable("malformed offer".into()))?;
            let start_date = req_text(row, "start_date")
                .ok_or_else(|| RecruitError::Unavailable("malformed offer".into()))?;
            let expires_on = req_text(row, "expires_on")
                .ok_or_else(|| RecruitError::Unavailable("malformed offer".into()))?;
            if !valid_date(&start_date) || !valid_date(&expires_on) || expires_on < start_date {
                return Err(RecruitError::Unavailable("malformed offer".into()));
            }
            let terms = req_text(row, "terms")
                .ok_or_else(|| RecruitError::Unavailable("malformed offer".into()))?;
            if terms.chars().count() > 3000 {
                return Err(RecruitError::Unavailable("malformed offer".into()));
            }
            Ok(Some(Offer {
                id: req_text(row, "id")
                    .ok_or_else(|| RecruitError::Unavailable("malformed offer".into()))?,
                application_id: application_id_of,
                application_version,
                currency,
                base_amount_minor,
                start_date,
                expires_on,
                terms,
                status,
                created_by: opt_text(row, "created_by")?,
                approved_by: opt_text(row, "approved_by")?,
                accepted_evidence: opt_text(row, "accepted_evidence")?,
                version,
            }))
        }
        Some(_) => Err(RecruitError::Unavailable(
            "malformed application detail".into(),
        )),
    }
}

fn history_of(data: &Value, application_id: &str) -> Result<Vec<ApplicationEvent>, RecruitError> {
    let malformed = || RecruitError::Unavailable("malformed application history".into());
    let rows = match data.get("history") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(rows)) => rows,
        Some(_) => return Err(malformed()),
    };
    if rows.len() > 500 {
        return Err(malformed());
    }
    let mut history = Vec::with_capacity(rows.len());
    let mut previous = 0;
    for row in rows {
        if !row.is_object() {
            return Err(malformed());
        }
        let event_application = opt_text(row, "application_id").map_err(|_| malformed())?;
        if event_application
            .as_deref()
            .is_some_and(|seen| seen != application_id)
        {
            return Err(malformed());
        }
        let version = req_int(row, "version")
            .filter(|version| *version >= 1)
            .ok_or_else(malformed)?;
        let action = req_text(row, "action").ok_or_else(malformed)?;
        if !matches!(
            action.as_str(),
            "apply" | "interview" | "select" | "reject" | "withdraw" | "reassign"
        ) {
            return Err(malformed());
        }
        let reason = req_text(row, "reason").ok_or_else(malformed)?;
        if !(3..=3000).contains(&reason.chars().count()) {
            return Err(malformed());
        }
        let status = req_text(row, "status").ok_or_else(malformed)?;
        if !matches!(
            status.as_str(),
            "applied" | "interview" | "selected" | "offered" | "accepted" | "rejected" | "withdrawn"
        ) {
            return Err(malformed());
        }
        let created_at = req_int(row, "created_at")
            .filter(|seen| *seen >= 0)
            .ok_or_else(malformed)?;
        if version <= previous {
            return Err(malformed());
        }
        previous = version;
        history.push(ApplicationEvent {
            id: req_text(row, "id").ok_or_else(malformed)?,
            application_id: event_application,
            version,
            action,
            actor_id: req_text(row, "actor_id").ok_or_else(malformed)?,
            reason,
            status,
            created_at,
        });
    }
    Ok(history)
}

fn handoff_of(data: &Value, offer: Option<&Offer>) -> Result<Option<HireHandoff>, RecruitError> {
    let malformed = || RecruitError::Unavailable("malformed hire handoff".into());
    match data.get("handoff") {
        None | Some(Value::Null) => Ok(None),
        Some(row @ Value::Object(_)) => {
            let offer_id = req_text(row, "offer_id").ok_or_else(malformed)?;
            let Some(offer) = offer else {
                return Err(malformed());
            };
            if offer_id != offer.id {
                return Err(malformed());
            }
            let status = req_text(row, "status").ok_or_else(malformed)?;
            if status != "open" {
                return Err(malformed());
            }
            Ok(Some(HireHandoff {
                id: req_text(row, "id").ok_or_else(malformed)?,
                offer_id,
                candidate_id: req_text(row, "candidate_id").ok_or_else(malformed)?,
                source_offer_version: req_int(row, "source_offer_version")
                    .filter(|version| *version >= 1)
                    .ok_or_else(malformed)?,
                status,
                created_at: req_int(row, "created_at")
                    .filter(|seen| *seen >= 0)
                    .ok_or_else(malformed)?,
            }))
        }
        Some(_) => Err(RecruitError::Unavailable(
            "malformed application detail".into(),
        )),
    }
}

fn hire_handoff_queue_row_of(row: &Value) -> Option<HireHandoffQueueRow> {
    let candidate_version = req_int(row, "candidate_version")?;
    let offer_version = req_int(row, "offer_version")?;
    let base_amount_minor = req_int(row, "base_amount_minor")?;
    let created_at = req_int(row, "created_at")?;
    let start_date = req_text(row, "start_date")?;
    if candidate_version < 1
        || offer_version < 1
        || base_amount_minor < 0
        || created_at < 0
        || !valid_date(&start_date)
    {
        return None;
    }
    Some(HireHandoffQueueRow {
        id: req_text(row, "id")?,
        offer_id: req_text(row, "offer_id")?,
        application_id: req_text(row, "application_id")?,
        candidate_id: req_text(row, "candidate_id")?,
        candidate_version,
        offer_version,
        currency: offer_currency(&req_text(row, "currency")?)?,
        base_amount_minor,
        start_date,
        job_title: req_text(row, "job_title")?,
        legal_name: {
            let status = req_text(row, "candidate_status")?;
            if status == "erased" {
                ERASED_CANDIDATE_LABEL.to_owned()
            } else {
                req_text(row, "legal_name")?
            }
        },
        candidate_status: req_text(row, "candidate_status")?,
        consumed: row.get("consumed").and_then(Value::as_bool)?,
        created_at,
    })
}

fn hire_handoff_detail_of(data: &Value, id: &str) -> Result<HireHandoffDetail, RecruitError> {
    let malformed = || RecruitError::Unavailable("malformed hire handoff".into());
    let row = data
        .get("handoff")
        .and_then(Value::as_object)
        .ok_or_else(malformed)?;
    let row = Value::Object(row.clone());
    let offer_version = req_int(&row, "offer_version").filter(|v| *v >= 1).ok_or_else(malformed)?;
    let source_offer_version = req_int(&row, "source_offer_version")
        .filter(|v| *v >= 1)
        .ok_or_else(malformed)?;
    let candidate_version = req_int(&row, "candidate_version")
        .filter(|v| *v >= 1)
        .ok_or_else(malformed)?;
    let base_amount_minor = req_int(&row, "base_amount_minor")
        .filter(|v| *v >= 0)
        .ok_or_else(malformed)?;
    let created_at = req_int(&row, "created_at").filter(|v| *v >= 0).ok_or_else(malformed)?;
    let status = req_text(&row, "status").ok_or_else(malformed)?;
    let offer_status = req_text(&row, "offer_status").ok_or_else(malformed)?;
    let email = req_text(&row, "email").ok_or_else(malformed)?;
    let start_date = req_text(&row, "start_date").ok_or_else(malformed)?;
    let retention_until = req_text(&row, "retention_until").ok_or_else(malformed)?;
    let consent_evidence = req_text(&row, "consent_evidence").ok_or_else(malformed)?;
    let accepted_evidence = opt_text(&row, "accepted_evidence").map_err(|_| malformed())?;
    let department_id = opt_text(&row, "department_id").map_err(|_| malformed())?;
    let phone = opt_text(&row, "phone").map_err(|_| malformed())?;
    let candidate_status = req_text(&row, "candidate_status").ok_or_else(malformed)?;
    let erased = candidate_status == "erased";
    let detail_id = req_text(&row, "id").ok_or_else(malformed)?;
    if detail_id != id
        || status != "open"
        || !matches!(candidate_status.as_str(), "active" | "withdrawn" | "erased")
        || (!erased && offer_status != "accepted")
        || (!erased && source_offer_version != offer_version)
        || (!erased && !email.contains('@'))
        || consent_evidence.trim().is_empty()
        || (!erased
            && accepted_evidence
                .as_deref()
                .is_none_or(|value| value.trim().is_empty()))
        || !valid_date(&start_date)
        || !valid_date(&retention_until)
    {
        return Err(malformed());
    }
    let (legal_name, email, phone) = if erased {
        (
            ERASED_CANDIDATE_LABEL.to_owned(),
            String::new(),
            None,
        )
    } else {
        (
            req_text(&row, "legal_name").ok_or_else(malformed)?,
            email,
            phone,
        )
    };
    Ok(HireHandoffDetail {
        id: detail_id,
        company_id: req_text(&row, "company_id").ok_or_else(malformed)?,
        branch_id: req_text(&row, "branch_id").ok_or_else(malformed)?,
        department_id,
        offer_id: req_text(&row, "offer_id").ok_or_else(malformed)?,
        offer_version,
        offer_status,
        source_offer_version,
        application_id: req_text(&row, "application_id").ok_or_else(malformed)?,
        candidate_id: req_text(&row, "candidate_id").ok_or_else(malformed)?,
        candidate_version,
        candidate_status,
        retention_until,
        legal_name,
        email,
        phone,
        consent_evidence,
        accepted_evidence,
        currency: offer_currency(&req_text(&row, "currency").ok_or_else(malformed)?)
            .ok_or_else(malformed)?,
        base_amount_minor,
        start_date,
        job_title: req_text(&row, "job_title").ok_or_else(malformed)?,
        status,
        created_at,
    })
}

fn hire_id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= 200
        && !value.chars().any(char::is_control)
        && value.trim() == value
}

fn hire_email_ok(value: &str) -> bool {
    if value.is_empty() || value.chars().count() > 320 || value.chars().any(char::is_whitespace) {
        return false;
    }
    let mut parts = value.split('@');
    let local = parts.next().unwrap_or_default();
    let domain = parts.next().unwrap_or_default();
    parts.next().is_none()
        && !local.is_empty()
        && !domain.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
}

fn hire_code_ok(value: &str, len: usize) -> bool {
    value.len() == len && value.bytes().all(|byte| byte.is_ascii_alphabetic())
}

fn hire_text_ok(value: &str, min: usize, max: usize) -> bool {
    let count = value.chars().count();
    (min..=max).contains(&count)
        && value.trim() == value
        && !value.chars().any(|character| character.is_control())
}

fn hire_upper(value: &str) -> String {
    value.trim().to_ascii_uppercase()
}

fn hire_opt_text(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(text)) if text.is_empty() => Some(None),
        Some(Value::String(text)) => Some(Some(text.clone())),
        Some(_) => None,
    }
}

fn hire_pay_group_option_of(row: &Value) -> Option<HirePayGroupOption> {
    let currency = req_text(row, "currency")?;
    let frequency = req_text(row, "frequency")?;
    let name = hire_opt_text(row, "name")??;
    if !hire_code_ok(&currency, 3)
        || !HIRE_PAY_GROUP_FREQUENCIES.contains(&frequency.as_str())
        || name.trim().is_empty()
    {
        return None;
    }
    Some(HirePayGroupOption {
        id: req_text(row, "id").filter(|id| hire_id_ok(id))?,
        name,
        currency,
        frequency,
    })
}

fn hire_person_match_of(row: &Value) -> Option<HirePersonMatch> {
    let version = req_int(row, "version")?;
    let status = hire_opt_text(row, "status")??;
    let legal_name = hire_opt_text(row, "legalName")??;
    if version < 1 || legal_name.trim().is_empty() {
        return None;
    }
    Some(HirePersonMatch {
        id: req_text(row, "id").filter(|id| hire_id_ok(id))?,
        legal_name,
        version,
        status,
        merged_into_id: hire_opt_text(row, "mergedIntoId")?,
    })
}

fn hire_receipt_of(row: &Value) -> Option<HireReceipt> {
    let source_offer_version = req_int(row, "sourceOfferVersion")?;
    let source_candidate_version = req_int(row, "sourceCandidateVersion")?;
    let created_at = req_int(row, "createdAt")?;
    if source_offer_version < 1 || source_candidate_version < 1 || created_at < 0 {
        return None;
    }
    Some(HireReceipt {
        id: req_text(row, "id").filter(|id| hire_id_ok(id))?,
        person_id: req_text(row, "personId").filter(|id| hire_id_ok(id))?,
        engagement_id: req_text(row, "engagementId").filter(|id| hire_id_ok(id))?,
        compensation_id: req_text(row, "compensationId").filter(|id| hire_id_ok(id))?,
        source_offer_version,
        source_candidate_version,
        created_at,
    })
}

fn hire_workspace_of(data: &Value, want_id: &str) -> Option<HireWorkspace> {
    let company_id = req_text(data, "companyId")?;
    if !hire_id_ok(&company_id) {
        return None;
    }
    let row = data.get("handoff")?;
    let currency = req_text(row, "currency")?;
    let start_date = req_text(row, "start_date").or_else(|| req_text(row, "startDate"))?;
    let offer_version = req_int(row, "offerVersion")?;
    let candidate_version = req_int(row, "candidateVersion")?;
    let base_amount_minor = req_int(row, "baseAmountMinor")?;
    let mut legal_name = hire_opt_text(row, "legalName")??;
    let mut email = hire_opt_text(row, "email")??;
    let job_title = hire_opt_text(row, "jobTitle")??;
    if req_text(row, "id")? != want_id
        || offer_version < 1
        || candidate_version < 1
        || base_amount_minor < 0
        || !hire_code_ok(&currency, 3)
        || !valid_date(&start_date)
        || legal_name.trim().is_empty()
        || !hire_email_ok(email.trim())
        || job_title.trim().is_empty()
    {
        return None;
    }
    let erased = req_text(row, "candidateStatus").as_deref() == Some("erased")
        || req_text(row, "candidate_status").as_deref() == Some("erased")
        || email.trim().ends_with("@erased.invalid");
    if erased {
        legal_name = ERASED_CANDIDATE_LABEL.to_owned();
        email = String::new();
    }
    let handoff = HireWorkspaceHandoff {
        id: want_id.to_owned(),
        application_id: hire_opt_text(row, "applicationId")?,
        offer_version,
        candidate_version,
        legal_name,
        email,
        job_title,
        currency: currency.clone(),
        base_amount_minor,
        start_date,
    };
    let receipt = match data.get("receipt")? {
        Value::Null => None,
        other => Some(hire_receipt_of(other)?),
    };
    let pay_groups = data
        .get("payGroups")?
        .as_array()?
        .iter()
        .map(hire_pay_group_option_of)
        .collect::<Option<Vec<HirePayGroupOption>>>()?;
    if pay_groups.iter().any(|group| group.currency != currency) {
        return None;
    }
    let people = data
        .get("people")?
        .as_array()?
        .iter()
        .map(hire_person_match_of)
        .collect::<Option<Vec<HirePersonMatch>>>()?;
    let can_consume = data.get("canConsume")?.as_bool()?;
    if receipt.is_some() && can_consume {
        return None;
    }
    let can_create_pay_group = flag_of(data, "canCreatePayGroup")?;
    let purchase = match data.get("purchase") {
        None | Some(Value::Null) => None,
        Some(value) if value.is_object() => Some(HirePurchase {
            new_work: value.get("newWork")?.as_bool()?,
            settle_existing: value.get("settleExisting")?.as_bool()?,
            history: value.get("history")?.as_bool()?,
            revision: req_text(value, "revision")?,
        }),
        Some(_) => return None,
    };
    Some(HireWorkspace {
        company_id,
        handoff,
        receipt,
        pay_groups,
        people,
        can_consume,
        can_create_pay_group,
        purchase,
    })
}

fn hire_country_of(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        "TH".to_owned()
    } else {
        hire_upper(trimmed)
    }
}

fn check_hire_pay_group_create(req: &HirePayGroupCreate) -> Result<(), RecruitError> {
    if !hire_id_ok(req.handoff_id.trim()) {
        return Err(RecruitError::Invalid("handoff id is required".into()));
    }
    if req.expected_offer_version < 1 || req.expected_candidate_version < 1 {
        return Err(RecruitError::Invalid(
            "Reload this handoff before creating a pay group.".into(),
        ));
    }
    if !hire_text_ok(req.name.trim(), 1, 120) {
        return Err(RecruitError::Invalid(
            "Enter a pay group name between 1 and 120 characters.".into(),
        ));
    }
    if !hire_code_ok(req.country_code.trim(), 2) {
        return Err(RecruitError::Invalid(
            "Enter a two-letter country code.".into(),
        ));
    }
    if !hire_code_ok(req.currency.trim(), 3) {
        return Err(RecruitError::Invalid(
            "Enter a three-letter currency code.".into(),
        ));
    }
    if !HIRE_PAY_GROUP_FREQUENCIES.contains(&req.frequency.trim()) {
        return Err(RecruitError::Invalid("Choose a valid pay frequency.".into()));
    }
    if let Some(timezone) = &req.timezone {
        if !hire_text_ok(timezone.trim(), 1, 80) {
            return Err(RecruitError::Invalid("Enter a valid timezone.".into()));
        }
    }
    if let Some(bps) = req.overtime_multiplier_bps {
        if !(10_000..=50_000).contains(&bps) {
            return Err(RecruitError::Invalid(
                "Enter an overtime multiplier between 10000 and 50000.".into(),
            ));
        }
    }
    if let Some(method) = &req.proration_method {
        if !HIRE_PRORATION_METHODS.contains(&method.trim()) {
            return Err(RecruitError::Invalid(
                "Choose a valid proration method.".into(),
            ));
        }
    }
    Ok(())
}

fn hire_pay_group_create_value(req: &HirePayGroupCreate) -> Value {
    let mut input = serde_json::json!({
        "name": req.name.trim(),
        "countryCode": hire_upper(&req.country_code),
        "currency": hire_upper(&req.currency),
        "frequency": req.frequency.trim(),
    });
    if let Some(timezone) = &req.timezone {
        input["timezone"] = Value::String(timezone.trim().to_owned());
    }
    if let Some(bps) = req.overtime_multiplier_bps {
        input["overtimeMultiplierBps"] = serde_json::json!(bps);
    }
    if let Some(method) = &req.proration_method {
        input["prorationMethod"] = Value::String(method.trim().to_owned());
    }
    serde_json::json!({
        "expectedOfferVersion": req.expected_offer_version,
        "expectedCandidateVersion": req.expected_candidate_version,
        "input": input,
    })
}

fn check_hire_consume(req: &HireConsume) -> Result<(), RecruitError> {
    if !hire_id_ok(req.handoff_id.trim()) {
        return Err(RecruitError::Invalid("handoff id is required".into()));
    }
    if req.expected_offer_version < 1 || req.expected_candidate_version < 1 {
        return Err(RecruitError::Invalid(
            "Reload this handoff before consuming it.".into(),
        ));
    }
    if !hire_code_ok(&hire_country_of(&req.country_code), 2) {
        return Err(RecruitError::Invalid(
            "Enter a two-letter country code.".into(),
        ));
    }
    if !hire_id_ok(req.pay_group_id.trim()) {
        return Err(RecruitError::Invalid("Choose a company pay group.".into()));
    }
    if let Some(person) = &req.reconcile_person_id {
        if !hire_id_ok(person.trim()) {
            return Err(RecruitError::Invalid(
                "Choose a valid HR identity to reconcile.".into(),
            ));
        }
        match req.expected_person_version {
            Some(version) if version >= 1 => {}
            _ => {
                return Err(RecruitError::Invalid(
                    "Reload the HR identity before reconciling it.".into(),
                ));
            }
        }
    } else if req.expected_person_version.is_some() {
        return Err(RecruitError::Invalid(
            "Choose the HR identity to reconcile or reload this handoff.".into(),
        ));
    }
    if !hire_text_ok(req.evidence_ref.trim(), 8, 2000) {
        return Err(RecruitError::Invalid(
            "Enter identity, acceptance and onboarding review evidence of at least 8 characters."
                .into(),
        ));
    }
    Ok(())
}

fn hire_consume_value(req: &HireConsume) -> Value {
    let mut value = serde_json::json!({
        "handoffId": req.handoff_id.trim(),
        "expectedOfferVersion": req.expected_offer_version,
        "expectedCandidateVersion": req.expected_candidate_version,
        "countryCode": hire_country_of(&req.country_code),
        "payGroupId": req.pay_group_id.trim(),
        "evidenceRef": req.evidence_ref.trim(),
    });
    if let Some(person) = &req.reconcile_person_id {
        value["reconcilePersonId"] = Value::String(person.trim().to_owned());
    }
    if let Some(version) = req.expected_person_version {
        value["expectedPersonVersion"] = serde_json::json!(version);
    }
    value
}

fn hire_pay_group_created_of(
    data: &Value,
    want_handoff: &str,
    want_currency: &str,
) -> Option<HirePayGroupCreated> {
    let status = req_text(data, "status")?;
    let currency = req_text(data, "currency")?;
    if status != "active" || currency != want_currency {
        return None;
    }
    Some(HirePayGroupCreated {
        id: req_text(data, "id").filter(|id| hire_id_ok(id))?,
        handoff_id: req_text(data, "handoffId")?,
        status,
        currency,
    })
    .filter(|created| created.handoff_id == want_handoff)
}

fn hire_consumed_of(data: &Value, want_handoff: &str) -> Option<HireConsumed> {
    let status = req_text(data, "status")?;
    let version = req_int(data, "version")?;
    let reconciled = data.get("reconciled")?.as_bool()?;
    if status != "consumed" || version != 1 {
        return None;
    }
    Some(HireConsumed {
        id: req_text(data, "id").filter(|id| hire_id_ok(id))?,
        handoff_id: req_text(data, "handoffId")?,
        person_id: req_text(data, "personId").filter(|id| hire_id_ok(id))?,
        engagement_id: req_text(data, "engagementId").filter(|id| hire_id_ok(id))?,
        compensation_id: req_text(data, "compensationId").filter(|id| hire_id_ok(id))?,
        status,
        version,
        reconciled,
    })
    .filter(|done| done.handoff_id == want_handoff)
}

fn detail_at(row: &Value, data: Option<&Value>) -> Result<ApplicationDetail, RecruitError> {
    let application = application_of(row)
        .ok_or_else(|| RecruitError::Unavailable("malformed application".into()))?;
    let proposal = match data {
        Some(parent) => proposal_of(parent, &application.id)?,
        None => None,
    };
    let offer = match data {
        Some(parent) => offer_of(parent, &application.id)?,
        None => None,
    };
    let proposal_status = proposal.as_ref().map(|seen| seen.status.clone());
    let history = match data {
        Some(parent) => history_of(parent, &application.id)?,
        None => Vec::new(),
    };
    let handoff = match data {
        Some(parent) => handoff_of(parent, offer.as_ref())?,
        None => None,
    };
    let erased = req_text(row, "candidate_status").as_deref() == Some("erased");
    let interview = interview_window(row)?;
    Ok(ApplicationDetail {
        application,
        requisition_id: opt_text(row, "requisition_id")?,
        candidate_email: if erased {
            None
        } else {
            opt_text(row, "candidate_email")?
        },
        retention_until: opt_text(row, "retention_until")?,
        candidate_status: opt_candidate_status(row)?,
        interview_starts_at: interview.map(|seen| seen.0),
        interview_ends_at: interview.map(|seen| seen.1),
        owner_eligible: opt_owner_eligible(row)?,
        version: opt_version(row)?,
        can_write: match data {
            Some(parent) => opt_flag(parent, "canWrite")?,
            None => None,
        },
        proposal_status,
        owners: match data {
            Some(parent) => owners_of(parent)?,
            None => Vec::new(),
        },
        proposal,
        offer,
        can_review: match data {
            Some(parent) => opt_flag(parent, "canReview")?,
            None => None,
        },
        actor_id: match data {
            Some(parent) => opt_text(parent, "actorId")?,
            None => None,
        },
        owner_id: opt_text(row, "owner_id")?,
        created_by: opt_text(row, "created_by")?,
        history,
        handoff,
        purchases: match data {
            Some(parent) => purchases_of(parent, "malformed application detail")?,
            None => None,
        },
    })
}

fn detail_full(data: &Value) -> Result<ApplicationDetail, RecruitError> {
    let raw = data
        .get("application")
        .ok_or_else(|| RecruitError::Unavailable("missing application".into()))?;
    detail_at(raw, Some(data))
}

fn change_body(
    action: ApplicationAction,
    expected_version: i64,
    reason: &str,
    owner_id: Option<&str>,
    schedule: Option<(i64, i64)>,
) -> Result<String, RecruitError> {
    if expected_version < 1 {
        return Err(RecruitError::Invalid(
            "Refresh the application before continuing.".into(),
        ));
    }
    let reason = reason.trim();
    if !(3..=3000).contains(&reason.chars().count()) {
        return Err(RecruitError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    }
    let owner = owner_id.map(str::trim).filter(|owner| !owner.is_empty());
    if action == ApplicationAction::Reassign {
        if owner.is_none() {
            return Err(RecruitError::Invalid("Choose an owner.".into()));
        }
    } else if owner_id.is_some() {
        return Err(RecruitError::Invalid(
            "An owner is only used when reassigning.".into(),
        ));
    }
    let scheduled = matches!(
        action,
        ApplicationAction::Interview | ApplicationAction::Reschedule
    );
    let window = match schedule {
        Some((starts, ends)) if starts > 0 && ends > starts => Some((starts, ends)),
        Some(_) => {
            return Err(RecruitError::Invalid(
                "Choose an interview window ending after it starts.".into(),
            ))
        }
        None => None,
    };
    if scheduled && window.is_none() {
        return Err(RecruitError::Invalid(
            "Choose an interview window for this change.".into(),
        ));
    }
    if !scheduled && schedule.is_some() {
        return Err(RecruitError::Invalid(
            "An interview window is only used when scheduling an interview.".into(),
        ));
    }
    let mut body = serde_json::json!({
        "action": action.wire(),
        "expectedVersion": expected_version,
        "reason": reason,
    });
    if let Some(owner) = owner {
        body["ownerId"] = Value::String(owner.to_owned());
    }
    if let Some((starts, ends)) = window {
        body["interviewStartsAt"] = Value::Number(starts.into());
        body["interviewEndsAt"] = Value::Number(ends.into());
    }
    Ok(body.to_string())
}

fn receipt_of(data: &Value, id: &str) -> Result<ApplicationReceipt, RecruitError> {
    let receipt = ApplicationReceipt {
        id: req_text(data, "id")
            .ok_or_else(|| RecruitError::Unavailable("malformed application receipt".into()))?,
        status: req_text(data, "status")
            .ok_or_else(|| RecruitError::Unavailable("malformed application receipt".into()))?,
        version: req_int(data, "version")
            .filter(|version| *version >= 1)
            .ok_or_else(|| RecruitError::Unavailable("malformed application receipt".into()))?,
    };
    if receipt.id != id {
        return Err(RecruitError::Unavailable("application id mismatch".into()));
    }
    if !known_application_status(&receipt.status) {
        return Err(RecruitError::Unavailable(
            "malformed application receipt".into(),
        ));
    }
    Ok(receipt)
}

fn application_change_receipt_of(
    data: &Value,
    id: &str,
    action: ApplicationAction,
    expected_version: i64,
    current_status: &str,
) -> Result<ApplicationReceipt, RecruitError> {
    let receipt = receipt_of(data, id)?;
    let Some(want) = action.target(current_status) else {
        return Err(RecruitError::Unavailable(
            "malformed application receipt".into(),
        ));
    };
    if receipt.status != want || receipt.version != expected_version.saturating_add(1) {
        return Err(RecruitError::Unavailable(
            "malformed application receipt".into(),
        ));
    }
    Ok(receipt)
}

fn proposal_body(
    application_id: &str,
    application_version: i64,
    recommendation: Recommendation,
    score_bps: i64,
    evidence: &str,
) -> Result<String, RecruitError> {
    if application_id.is_empty() || application_id.chars().count() > 200 {
        return Err(RecruitError::Invalid(
            "Refresh the application before continuing.".into(),
        ));
    }
    if application_version < 1 {
        return Err(RecruitError::Invalid(
            "Refresh the application before continuing.".into(),
        ));
    }
    if !(0..=10_000).contains(&score_bps) {
        return Err(RecruitError::Invalid(
            "Give a score between 0 and 10000.".into(),
        ));
    }
    let evidence = evidence.trim();
    if !(3..=3000).contains(&evidence.chars().count()) {
        return Err(RecruitError::Invalid(
            "Give interview evidence of at least 3 characters.".into(),
        ));
    }
    Ok(serde_json::json!({
        "applicationId": application_id,
        "applicationVersion": application_version,
        "recommendation": recommendation.wire(),
        "scoreBps": score_bps,
        "evidence": evidence,
    })
    .to_string())
}

fn proposal_change_body(
    action: ProposalAction,
    expected_version: i64,
    reason: &str,
) -> Result<String, RecruitError> {
    if expected_version < 1 {
        return Err(RecruitError::Invalid(
            "Refresh the application before continuing.".into(),
        ));
    }
    let reason = reason.trim();
    if !(3..=3000).contains(&reason.chars().count()) {
        return Err(RecruitError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    }
    Ok(serde_json::json!({
        "action": action.wire(),
        "expectedVersion": expected_version,
        "reason": reason,
    })
    .to_string())
}

fn proposal_receipt_of(data: &Value, id: &str) -> Result<ProposalReceipt, RecruitError> {
    let receipt = ProposalReceipt {
        id: req_text(data, "id")
            .ok_or_else(|| RecruitError::Unavailable("malformed proposal receipt".into()))?,
        status: req_text(data, "status")
            .ok_or_else(|| RecruitError::Unavailable("malformed proposal receipt".into()))?,
        version: req_int(data, "version")
            .filter(|version| *version >= 1)
            .ok_or_else(|| RecruitError::Unavailable("malformed proposal receipt".into()))?,
    };
    if receipt.id != id {
        return Err(RecruitError::Unavailable("proposal id mismatch".into()));
    }
    Ok(receipt)
}

fn proposal_create_receipt_of(data: &Value, key: &str) -> Result<ProposalReceipt, RecruitError> {
    let want = format!("talent-proposal-{key}");
    let receipt = proposal_receipt_of(data, &want)?;
    if receipt.status != "submitted" || receipt.version != 1 {
        return Err(RecruitError::Unavailable(
            "malformed proposal receipt".into(),
        ));
    }
    Ok(receipt)
}

fn proposal_review_receipt_of(
    data: &Value,
    proposal_id: &str,
    action: ProposalAction,
    expected_version: i64,
) -> Result<ProposalReceipt, RecruitError> {
    let receipt = proposal_receipt_of(data, proposal_id)?;
    if receipt.status != action.status() || receipt.version != expected_version.saturating_add(1) {
        return Err(RecruitError::Unavailable(
            "malformed proposal receipt".into(),
        ));
    }
    Ok(receipt)
}

fn offer_currency(text: &str) -> Option<String> {
    let text = text.trim();
    (text.len() == 3 && text.bytes().all(|byte| byte.is_ascii_alphabetic()))
        .then(|| text.to_ascii_uppercase())
}

fn offer_amount_minor(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() || text.len() > 32 {
        return None;
    }
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (text, None),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || whole.len() > 18
        || fraction.is_some_and(|seen| {
            seen.is_empty() || seen.len() > 2 || !seen.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return None;
    }
    let whole: i64 = whole.parse().ok()?;
    let fraction: i64 = match fraction {
        None => 0,
        Some(value) if value.len() == 1 => value.parse::<i64>().ok()? * 10,
        Some(value) => value.parse().ok()?,
    };
    let amount = whole.checked_mul(100)?.checked_add(fraction)?;
    (amount <= 9_000_000_000_000_000).then_some(amount)
}

#[allow(clippy::too_many_arguments)]
fn offer_body(
    application_id: &str,
    application_version: i64,
    currency: &str,
    base_amount: &str,
    start_date: &str,
    expires_on: &str,
    terms: &str,
) -> Result<String, RecruitError> {
    if application_id.is_empty() || application_id.chars().count() > 200 {
        return Err(RecruitError::Invalid(
            "Refresh the application before continuing.".into(),
        ));
    }
    if application_version < 1 {
        return Err(RecruitError::Invalid(
            "Refresh the application before continuing.".into(),
        ));
    }
    let currency = offer_currency(currency)
        .ok_or_else(|| RecruitError::Invalid("Give a three-letter currency code.".into()))?;
    let base_amount = base_amount.trim();
    if offer_amount_minor(base_amount).is_none() {
        return Err(RecruitError::Invalid(
            "Give the monthly amount as e.g. 45000.50.".into(),
        ));
    }
    let start_date = start_date.trim();
    let expires_on = expires_on.trim();
    if !valid_date(start_date) || !valid_date(expires_on) {
        return Err(RecruitError::Invalid(
            "Give valid start and expiry dates.".into(),
        ));
    }
    if expires_on < start_date {
        return Err(RecruitError::Invalid(
            "Offer expiry must not precede the start date.".into(),
        ));
    }
    let terms = terms.trim();
    if !(3..=3000).contains(&terms.chars().count()) {
        return Err(RecruitError::Invalid(
            "Give offer terms of at least 3 characters.".into(),
        ));
    }
    Ok(serde_json::json!({
        "applicationId": application_id,
        "applicationVersion": application_version,
        "currency": currency,
        "baseAmount": base_amount,
        "startDate": start_date,
        "expiresOn": expires_on,
        "terms": terms,
    })
    .to_string())
}

fn offer_change_body(
    action: OfferAction,
    expected_version: i64,
    reason: &str,
    acceptance_evidence: Option<&str>,
) -> Result<String, RecruitError> {
    if expected_version < 1 {
        return Err(RecruitError::Invalid(
            "Refresh the application before continuing.".into(),
        ));
    }
    let reason = reason.trim();
    if !(3..=3000).contains(&reason.chars().count()) {
        return Err(RecruitError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    }
    let evidence = acceptance_evidence
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if action == OfferAction::Accept {
        let Some(evidence) = evidence else {
            return Err(RecruitError::Invalid(
                "Record candidate acceptance evidence.".into(),
            ));
        };
        if !(3..=3000).contains(&evidence.chars().count()) {
            return Err(RecruitError::Invalid(
                "Record candidate acceptance evidence.".into(),
            ));
        }
        return Ok(serde_json::json!({
            "action": action.wire(),
            "expectedVersion": expected_version,
            "reason": reason,
            "acceptanceEvidence": evidence,
        })
        .to_string());
    }
    if evidence.is_some() {
        return Err(RecruitError::Invalid(
            "Acceptance evidence is only used when accepting an offer.".into(),
        ));
    }
    Ok(serde_json::json!({
        "action": action.wire(),
        "expectedVersion": expected_version,
        "reason": reason,
    })
    .to_string())
}

fn offer_receipt_of(data: &Value, id: &str) -> Result<OfferReceipt, RecruitError> {
    let handoff_id = opt_text(data, "handoffId")
        .map_err(|_| RecruitError::Unavailable("malformed offer receipt".into()))?;
    let receipt = OfferReceipt {
        id: req_text(data, "id")
            .ok_or_else(|| RecruitError::Unavailable("malformed offer receipt".into()))?,
        status: req_text(data, "status")
            .ok_or_else(|| RecruitError::Unavailable("malformed offer receipt".into()))?,
        version: req_int(data, "version")
            .filter(|version| *version >= 1)
            .ok_or_else(|| RecruitError::Unavailable("malformed offer receipt".into()))?,
        handoff_id,
    };
    if receipt.id != id {
        return Err(RecruitError::Unavailable("offer id mismatch".into()));
    }
    Ok(receipt)
}

fn offer_create_receipt_of(data: &Value, key: &str) -> Result<OfferReceipt, RecruitError> {
    let want = format!("talent-offer-{key}");
    let receipt = offer_receipt_of(data, &want)?;
    if receipt.status != "draft" || receipt.version != 1 || receipt.handoff_id.is_some() {
        return Err(RecruitError::Unavailable("malformed offer receipt".into()));
    }
    Ok(receipt)
}

fn offer_change_receipt_of(
    data: &Value,
    offer_id: &str,
    action: OfferAction,
    expected_version: i64,
) -> Result<OfferReceipt, RecruitError> {
    let receipt = offer_receipt_of(data, offer_id)?;
    let handoff_ok = match action {
        OfferAction::Accept => receipt.handoff_id.is_some(),
        _ => receipt.handoff_id.is_none(),
    };
    if receipt.status != action.status()
        || receipt.version != expected_version.saturating_add(1)
        || !handoff_ok
    {
        return Err(RecruitError::Unavailable("malformed offer receipt".into()));
    }
    Ok(receipt)
}

fn requisition_body(
    title: &str,
    openings: i64,
    starts: &str,
    description: &str,
) -> Result<String, RecruitError> {
    let title = title.trim();
    if !(2..=160).contains(&title.chars().count()) || title.chars().any(char::is_control) {
        return Err(RecruitError::Invalid(
            "Give a job title of at least 2 characters.".into(),
        ));
    }
    if !(1..=1000).contains(&openings) {
        return Err(RecruitError::Invalid(
            "Give between 1 and 1000 openings.".into(),
        ));
    }
    let starts = starts.trim();
    if !valid_date(starts) {
        return Err(RecruitError::Invalid(
            "Give a valid target start date.".into(),
        ));
    }
    let description = description.trim();
    if !(3..=3000).contains(&description.chars().count())
        || description.chars().any(char::is_control)
    {
        return Err(RecruitError::Invalid(
            "Give a description of at least 3 characters.".into(),
        ));
    }
    Ok(serde_json::json!({
        "jobTitle": title,
        "openings": openings,
        "targetStartDate": starts,
        "description": description,
    })
    .to_string())
}

fn requisition_receipt_of(data: &Value, id: &str) -> Result<RequisitionReceipt, RecruitError> {
    let receipt = RequisitionReceipt {
        id: req_text(data, "id")
            .ok_or_else(|| RecruitError::Unavailable("malformed requisition receipt".into()))?,
        status: req_text(data, "status")
            .ok_or_else(|| RecruitError::Unavailable("malformed requisition receipt".into()))?,
        version: req_int(data, "version")
            .filter(|version| *version >= 1)
            .ok_or_else(|| RecruitError::Unavailable("malformed requisition receipt".into()))?,
    };
    if receipt.id != id {
        return Err(RecruitError::Unavailable("requisition id mismatch".into()));
    }
    Ok(receipt)
}

fn requisition_create_receipt_of(
    data: &Value,
    key: &str,
) -> Result<RequisitionReceipt, RecruitError> {
    let want = format!("talent-req-{key}");
    let receipt = requisition_receipt_of(data, &want)?;
    if receipt.status != "draft" || receipt.version != 1 {
        return Err(RecruitError::Unavailable(
            "malformed requisition receipt".into(),
        ));
    }
    Ok(receipt)
}

fn requisition_change_body(
    action: RequisitionAction,
    expected_version: i64,
    reason: &str,
) -> Result<String, RecruitError> {
    if expected_version < 1 {
        return Err(RecruitError::Invalid(
            "Refresh the requisition before continuing.".into(),
        ));
    }
    let reason = reason.trim();
    if !(3..=3000).contains(&reason.chars().count()) {
        return Err(RecruitError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    }
    Ok(serde_json::json!({
        "action": action.wire(),
        "expectedVersion": expected_version,
        "reason": reason,
    })
    .to_string())
}

fn requisition_change_receipt_of(
    data: &Value,
    id: &str,
    action: RequisitionAction,
    expected_version: i64,
) -> Result<RequisitionReceipt, RecruitError> {
    let receipt = requisition_receipt_of(data, id)?;
    if receipt.status != action.status()
        || receipt.version != expected_version.saturating_add(1)
    {
        return Err(RecruitError::Unavailable(
            "malformed requisition receipt".into(),
        ));
    }
    Ok(receipt)
}

fn privacy_event_of(row: &Value) -> Option<PrivacyEvent> {
    let version = req_int(row, "candidateVersion").or_else(|| req_int(row, "candidate_version"))?;
    let created_at = req_int(row, "createdAt").or_else(|| req_int(row, "created_at"))?;
    Some(PrivacyEvent {
        id: req_text(row, "id")?,
        action: req_text(row, "action")?,
        candidate_version: version,
        created_at,
    })
}

fn privacy_purchase_of(data: &Value) -> Result<Option<PrivacyPurchase>, RecruitError> {
    match data.get("purchase") {
        None | Some(Value::Null) => Ok(None),
        Some(row @ Value::Object(_)) => {
            let flag = |key: &str| -> Result<bool, RecruitError> {
                row.get(key)
                    .and_then(Value::as_bool)
                    .ok_or_else(|| RecruitError::Unavailable("malformed candidate privacy".into()))
            };
            Ok(Some(PrivacyPurchase {
                new_work: flag("newWork")?,
                settle_existing: flag("settleExisting")?,
                history: flag("history")?,
                revision: req_text(row, "revision")
                    .ok_or_else(|| RecruitError::Unavailable("malformed candidate privacy".into()))?,
            }))
        }
        Some(_) => Err(RecruitError::Unavailable(
            "malformed candidate privacy".into(),
        )),
    }
}

fn privacy_of(data: &Value, id: &str) -> Result<CandidatePrivacy, RecruitError> {
    let malformed = || RecruitError::Unavailable("malformed candidate privacy".into());
    let raw = data
        .get("candidate")
        .ok_or_else(|| RecruitError::Unavailable("missing candidate privacy".into()))?;
    if !raw.is_object() {
        return Err(malformed());
    }
    let status = req_text(raw, "status").ok_or_else(malformed)?;
    if !matches!(status.as_str(), "active" | "withdrawn" | "erased") {
        return Err(malformed());
    }
    let version = req_int(raw, "version")
        .filter(|seen| *seen >= 1)
        .ok_or_else(malformed)?;
    let retention_until = req_text(raw, "retentionUntil").ok_or_else(malformed)?;
    if !valid_date(&retention_until) {
        return Err(malformed());
    }
    let privacy_hold = raw
        .get("privacyHold")
        .and_then(Value::as_bool)
        .ok_or_else(malformed)?;
    let candidate_id = req_text(raw, "id").ok_or_else(malformed)?;
    if candidate_id != id {
        return Err(RecruitError::Unavailable("candidate id mismatch".into()));
    }
    let (can_hold, can_release, can_withdraw, can_erase) = match data.get("actions") {
        None | Some(Value::Null) => (None, None, None, None),
        Some(acts @ Value::Object(_)) => (
            flag_of(acts, "hold").ok_or_else(malformed)?,
            flag_of(acts, "release").ok_or_else(malformed)?,
            flag_of(acts, "withdraw").ok_or_else(malformed)?,
            flag_of(acts, "erase").ok_or_else(malformed)?,
        ),
        Some(_) => return Err(malformed()),
    };
    let rows = match data.get("history") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(rows)) => rows.clone(),
        Some(_) => return Err(malformed()),
    };
    if rows.len() > 500 {
        return Err(malformed());
    }
    let mut history = Vec::with_capacity(rows.len());
    let mut previous = 0;
    for row in &rows {
        let event = privacy_event_of(row).ok_or_else(malformed)?;
        if event.candidate_version <= previous
            || event.created_at < 0
            || !matches!(
                event.action.as_str(),
                "hold" | "release" | "withdraw" | "erase"
            )
        {
            return Err(malformed());
        }
        previous = event.candidate_version;
        history.push(event);
    }
    Ok(CandidatePrivacy {
        id: candidate_id,
        status,
        version,
        retention_until,
        privacy_hold,
        can_hold,
        can_release,
        can_withdraw,
        can_erase,
        history,
        purchase: privacy_purchase_of(data)?,
    })
}

fn privacy_change_body(
    action: PrivacyAction,
    expected_version: i64,
    reason: &str,
) -> Result<String, RecruitError> {
    if expected_version < 1 {
        return Err(RecruitError::Invalid(
            "Refresh the candidate before continuing.".into(),
        ));
    }
    let reason = reason.trim();
    if !(8..=2000).contains(&reason.chars().count()) {
        return Err(RecruitError::Invalid(
            "Give a privacy decision reason of at least 8 characters.".into(),
        ));
    }
    Ok(serde_json::json!({
        "action": action.wire(),
        "expectedVersion": expected_version,
        "reason": reason,
    })
    .to_string())
}

fn privacy_receipt_of(
    data: &Value,
    id: &str,
    action: PrivacyAction,
    expected_version: i64,
) -> Result<PrivacyReceipt, RecruitError> {
    let malformed = || RecruitError::Unavailable("malformed candidate privacy receipt".into());
    let receipt = PrivacyReceipt {
        id: req_text(data, "id").ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_int(data, "version")
            .filter(|seen| *seen >= 1)
            .ok_or_else(malformed)?,
        privacy_hold: match data.get("privacyHold") {
            None | Some(Value::Null) => None,
            Some(Value::Bool(flag)) => Some(*flag),
            Some(_) => return Err(malformed()),
        },
    };
    let state_ok = match action {
        PrivacyAction::Withdraw => receipt.status == "withdrawn",
        PrivacyAction::Erase => receipt.status == "erased" && receipt.privacy_hold == Some(false),
        PrivacyAction::Hold => {
            receipt.privacy_hold == Some(true)
                && matches!(receipt.status.as_str(), "active" | "withdrawn")
        }
        PrivacyAction::Release => {
            receipt.privacy_hold == Some(false)
                && matches!(receipt.status.as_str(), "active" | "withdrawn")
        }
    };
    if receipt.id != id
        || receipt.version != expected_version.saturating_add(1)
        || receipt.privacy_hold.is_none()
        || !state_ok
    {
        return Err(RecruitError::Unavailable(
            "malformed candidate privacy receipt".into(),
        ));
    }
    Ok(receipt)
}

fn candidate_of(row: &Value) -> Option<Candidate> {
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "active" | "withdrawn" | "erased") {
        return None;
    }
    let version = req_int(row, "version")?;
    let updated_at = req_int(row, "updated_at")?;
    if version < 1 || updated_at < 0 {
        return None;
    }
    let retention_until = req_text(row, "retention_until")?;
    if !valid_date(&retention_until) {
        return None;
    }
    let phone = match row.get("phone") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        _ => return None,
    };
    let erased = status == "erased";
    Some(Candidate {
        id: req_text(row, "id")?,
        name: if erased {
            ERASED_CANDIDATE_LABEL.to_owned()
        } else {
            req_text(row, "legal_name")?
        },
        email: if erased {
            String::new()
        } else {
            req_text(row, "email")?
        },
        phone: if erased { None } else { phone },
        retention_until,
        status,
        version,
        updated_at,
    })
}

fn people_of(data: &Value) -> Result<Vec<Owner>, RecruitError> {
    match data.get("people") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(rows)) => rows
            .iter()
            .map(|row| {
                let id = req_text(row, "id")
                    .ok_or_else(|| RecruitError::Unavailable("malformed person row".into()))?;
                Ok(Owner {
                    name: req_text(row, "name").unwrap_or_else(|| id.clone()),
                    id,
                })
            })
            .collect(),
        Some(_) => Err(RecruitError::Unavailable("malformed people list".into())),
    }
}

const PURCHASE_CAPABILITIES: [&str; 4] = [
    "recruit.positions",
    "recruit.candidates",
    "recruit.applications",
    "recruit.offers",
];

fn workspace_of(data: &Value) -> Result<Workspace, RecruitError> {
    let requisitions = rows_of(data, "requisitions", "requisition")?
        .iter()
        .map(|row| {
            requisition_of(row)
                .ok_or_else(|| RecruitError::Unavailable("malformed requisition row".into()))
        })
        .collect::<Result<Vec<Requisition>, RecruitError>>()?;
    let candidates = rows_of(data, "candidates", "candidate")?
        .iter()
        .map(|row| {
            candidate_of(row)
                .ok_or_else(|| RecruitError::Unavailable("malformed candidate row".into()))
        })
        .collect::<Result<Vec<Candidate>, RecruitError>>()?;
    let people = people_of(data)?;
    let purchases = purchases_of(data, "malformed workspace")?;
    let new_work = |capability: &str| -> bool {
        purchases
            .as_ref()
            .and_then(|controls| controls.get(capability))
            .is_some_and(|row| row.new_work)
    };
    let purchases_present = purchases.is_some();
    let candidate_new_work = new_work("recruit.candidates");
    let application_new_work = new_work("recruit.applications");
    Ok(Workspace {
        requisitions,
        candidates,
        people,
        can_write: opt_flag(data, "canWrite")?,
        purchases_present,
        candidate_new_work,
        application_new_work,
    })
}

fn valid_email(value: &str) -> bool {
    if value.is_empty() || value.chars().count() > 320 || value.chars().any(char::is_control) {
        return false;
    }
    let mut parts = value.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    if local.is_empty()
        || local.chars().count() > 64
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
        || !local.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || b"!#$%&'*+-/=?^_`{|}~.".contains(&byte)
        })
    {
        return false;
    }
    let labels: Vec<&str> = domain.split('.').collect();
    labels.len() >= 2
        && labels.iter().all(|label| {
            !label.is_empty()
                && label.chars().count() <= 63
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
        && labels.last().is_some_and(|label| {
            label.chars().count() >= 2 && label.bytes().all(|byte| byte.is_ascii_alphabetic())
        })
}

#[allow(clippy::too_many_arguments)]
fn candidate_body(
    legal_name: &str,
    email: &str,
    phone: Option<&str>,
    consent_evidence: &str,
    retention_until: &str,
) -> Result<String, RecruitError> {
    let legal_name = legal_name.trim();
    if !(2..=200).contains(&legal_name.chars().count())
        || legal_name.chars().any(char::is_control)
    {
        return Err(RecruitError::Invalid(
            "Give the candidate legal name of at least 2 characters.".into(),
        ));
    }
    let email = email.trim();
    if !valid_email(email) {
        return Err(RecruitError::Invalid(
            "Give a valid candidate email address.".into(),
        ));
    }
    let phone = phone.map(str::trim).filter(|value| !value.is_empty());
    if phone.is_some_and(|value| value.chars().count() > 60) {
        return Err(RecruitError::Invalid(
            "Give a phone number of at most 60 characters.".into(),
        ));
    }
    let consent_evidence = consent_evidence.trim();
    if !(3..=2000).contains(&consent_evidence.chars().count())
        || consent_evidence.chars().any(char::is_control)
    {
        return Err(RecruitError::Invalid(
            "Give consent evidence of at least 3 characters.".into(),
        ));
    }
    let retention_until = retention_until.trim();
    if !valid_date(retention_until) {
        return Err(RecruitError::Invalid(
            "Give a valid retention date.".into(),
        ));
    }
    let mut body = serde_json::json!({
        "legalName": legal_name,
        "email": email,
        "consentEvidence": consent_evidence,
        "retentionUntil": retention_until,
    });
    if let Some(phone) = phone {
        body["phone"] = Value::String(phone.to_owned());
    }
    Ok(body.to_string())
}

fn candidate_receipt_of(data: &Value, key: &str) -> Result<CandidateReceipt, RecruitError> {
    let receipt = CandidateReceipt {
        id: req_text(data, "id")
            .ok_or_else(|| RecruitError::Unavailable("malformed candidate receipt".into()))?,
        status: req_text(data, "status")
            .ok_or_else(|| RecruitError::Unavailable("malformed candidate receipt".into()))?,
        version: req_int(data, "version")
            .filter(|version| *version >= 1)
            .ok_or_else(|| RecruitError::Unavailable("malformed candidate receipt".into()))?,
    };
    if receipt.id != format!("talent-candidate-{key}")
        || receipt.status != "active"
        || receipt.version != 1
    {
        return Err(RecruitError::Unavailable("malformed candidate receipt".into()));
    }
    Ok(receipt)
}

fn application_create_body(
    requisition_id: &str,
    requisition_version: i64,
    candidate_id: &str,
    owner_id: &str,
) -> Result<String, RecruitError> {
    for (value, message) in [
        (requisition_id, "Refresh the requisition before continuing."),
        (candidate_id, "Choose a candidate."),
        (owner_id, "Choose an owner."),
    ] {
        if value.is_empty() || value.chars().count() > 200 {
            return Err(RecruitError::Invalid(message.into()));
        }
    }
    if requisition_version < 1 {
        return Err(RecruitError::Invalid(
            "Refresh the requisition before continuing.".into(),
        ));
    }
    Ok(serde_json::json!({
        "requisitionId": requisition_id,
        "requisitionVersion": requisition_version,
        "candidateId": candidate_id,
        "ownerId": owner_id,
    })
    .to_string())
}

fn application_create_receipt_of(
    data: &Value,
    key: &str,
) -> Result<ApplicationReceipt, RecruitError> {
    let receipt = receipt_of(data, &format!("talent-application-{key}"))?;
    if receipt.status != "applied" || receipt.version != 1 {
        return Err(RecruitError::Unavailable(
            "malformed application receipt".into(),
        ));
    }
    Ok(receipt)
}

fn data_of(body: &str) -> Result<Value, RecruitError> {
    erpx_client::wire::data_envelope(body).map_err(RecruitError::Unavailable)
}

fn rows_of<'a>(data: &'a Value, key: &str, label: &str) -> Result<&'a Vec<Value>, RecruitError> {
    data.get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| RecruitError::Unavailable(format!("missing {label} list")))
}

impl<T: Transport + Send + Sync> RecruitPort for HttpRecruitPort<T> {
    fn scope_stamp(&self) -> String {
        let base = if self.context.is_none() && self.context_user.is_none() {
            self.slug.clone()
        } else {
            format!(
                "{}\u{1f}{}",
                self.slug,
                ContextIdentity::stamp_with_user(&self.context, self.context_user.as_deref())
            )
        };
        ContextIdentity::stamp_with_selector(&base, &self.send_headers())
    }

    fn list_requisitions<'a>(&'a self) -> Fut<'a, RequisitionPage> {
        Box::pin(async move {
            let reply = self.get("/requisitions")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "requisitions", "requisition")?
                .iter()
                .map(|row| {
                    requisition_of(row).ok_or_else(|| {
                        RecruitError::Unavailable("malformed requisition row".into())
                    })
                })
                .collect::<Result<Vec<Requisition>, RecruitError>>()?;
            Ok(RequisitionPage { items })
        })
    }

    fn get_requisition<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Requisition>> {
        Box::pin(async move {
            check_id(id, "requisition id is required")?;
            let suffix = format!("/requisitions/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["TALENT_REQUISITION_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("requisition")
                .ok_or_else(|| RecruitError::Unavailable("missing requisition".into()))?;
            let req = requisition_of(raw)
                .ok_or_else(|| RecruitError::Unavailable("malformed requisition".into()))?;
            if req.id != id {
                return Err(RecruitError::Unavailable("requisition id mismatch".into()));
            }
            Ok(Some(req))
        })
    }

    fn get_requisition_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<RequisitionDetail>> {
        Box::pin(async move {
            check_id(id, "requisition id is required")?;
            let suffix = format!("/requisitions/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["TALENT_REQUISITION_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(requisition_detail_of(&data, id)?))
        })
    }

    fn create_requisition<'a>(
        &'a self,
        title: &'a str,
        openings: i64,
        starts: &'a str,
        description: &'a str,
        key: &'a str,
    ) -> Fut<'a, RequisitionReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = requisition_body(title, openings, starts, description)?;
            let reply = self.post("/requisitions", &body, key)?;
            let data = data_of(&reply.body)?;
            requisition_create_receipt_of(&data, key)
        })
    }

    fn change_requisition<'a>(
        &'a self,
        id: &'a str,
        action: RequisitionAction,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, RequisitionReceipt> {
        Box::pin(async move {
            check_id(id, "requisition id is required")?;
            if !valid_command_key(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = requisition_change_body(action, expected_version, reason)?;
            let suffix = format!("/requisitions/{}", escape(id));
            let reply = self.post(&suffix, &body, key)?;
            let data = data_of(&reply.body)?;
            requisition_change_receipt_of(&data, id, action, expected_version)
        })
    }

    fn list_applications<'a>(&'a self) -> Fut<'a, ApplicationPage> {
        Box::pin(async move {
            let reply = self.get("/workspace")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "applications", "application")?
                .iter()
                .map(|row| {
                    application_of(row).ok_or_else(|| {
                        RecruitError::Unavailable("malformed application row".into())
                    })
                })
                .collect::<Result<Vec<Application>, RecruitError>>()?;
            Ok(ApplicationPage { items })
        })
    }

    fn get_application<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Application>> {
        Box::pin(async move {
            check_id(id, "application id is required")?;
            let suffix = format!("/applications/{}/detail", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["TALENT_APPLICATION_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("application")
                .ok_or_else(|| RecruitError::Unavailable("missing application".into()))?;
            let app = application_of(raw)
                .ok_or_else(|| RecruitError::Unavailable("malformed application".into()))?;
            if app.id != id {
                return Err(RecruitError::Unavailable("application id mismatch".into()));
            }
            Ok(Some(app))
        })
    }

    fn get_application_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<ApplicationDetail>> {
        Box::pin(async move {
            check_id(id, "application id is required")?;
            let suffix = format!("/applications/{}/detail", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["TALENT_APPLICATION_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let detail = detail_full(&data)?;
            if detail.application.id != id {
                return Err(RecruitError::Unavailable("application id mismatch".into()));
            }
            Ok(Some(detail))
        })
    }

    fn change_application<'a>(
        &'a self,
        id: &'a str,
        action: ApplicationAction,
        expected_version: i64,
        reason: &'a str,
        owner_id: Option<&'a str>,
        schedule: Option<(i64, i64)>,
        current_status: &'a str,
        key: &'a str,
    ) -> Fut<'a, ApplicationReceipt> {
        Box::pin(async move {
            check_id(id, "application id is required")?;
            if !valid_command_key(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = change_body(action, expected_version, reason, owner_id, schedule)?;
            let suffix = format!("/applications/{}", escape(id));
            let reply = self.post(&suffix, &body, key)?;
            let data = data_of(&reply.body)?;
            application_change_receipt_of(&data, id, action, expected_version, current_status)
        })
    }

    fn create_proposal<'a>(
        &'a self,
        application_id: &'a str,
        application_version: i64,
        recommendation: Recommendation,
        score_bps: i64,
        evidence: &'a str,
        key: &'a str,
    ) -> Fut<'a, ProposalReceipt> {
        Box::pin(async move {
            check_id(application_id, "application id is required")?;
            if !valid_command_key(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = proposal_body(
                application_id,
                application_version,
                recommendation,
                score_bps,
                evidence,
            )?;
            let reply = self.post("/proposals", &body, key)?;
            let data = data_of(&reply.body)?;
            proposal_create_receipt_of(&data, key)
        })
    }

    fn change_proposal<'a>(
        &'a self,
        proposal_id: &'a str,
        action: ProposalAction,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, ProposalReceipt> {
        Box::pin(async move {
            check_id(proposal_id, "proposal id is required")?;
            if !valid_command_key(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = proposal_change_body(action, expected_version, reason)?;
            let suffix = format!("/proposals/{}", escape(proposal_id));
            let reply = self.post(&suffix, &body, key)?;
            let data = data_of(&reply.body)?;
            proposal_review_receipt_of(&data, proposal_id, action, expected_version)
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_offer<'a>(
        &'a self,
        application_id: &'a str,
        application_version: i64,
        currency: &'a str,
        base_amount: &'a str,
        start_date: &'a str,
        expires_on: &'a str,
        terms: &'a str,
        key: &'a str,
    ) -> Fut<'a, OfferReceipt> {
        Box::pin(async move {
            check_id(application_id, "application id is required")?;
            if !valid_command_key(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = offer_body(
                application_id,
                application_version,
                currency,
                base_amount,
                start_date,
                expires_on,
                terms,
            )?;
            let reply = self.post("/offers", &body, key)?;
            let data = data_of(&reply.body)?;
            offer_create_receipt_of(&data, key)
        })
    }

    fn change_offer<'a>(
        &'a self,
        offer_id: &'a str,
        action: OfferAction,
        expected_version: i64,
        reason: &'a str,
        acceptance_evidence: Option<&'a str>,
        key: &'a str,
    ) -> Fut<'a, OfferReceipt> {
        Box::pin(async move {
            check_id(offer_id, "offer id is required")?;
            if !valid_command_key(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = offer_change_body(action, expected_version, reason, acceptance_evidence)?;
            let suffix = format!("/offers/{}", escape(offer_id));
            let reply = self.post(&suffix, &body, key)?;
            let data = data_of(&reply.body)?;
            offer_change_receipt_of(&data, offer_id, action, expected_version)
        })
    }

    fn get_candidate<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Candidate>> {
        Box::pin(async move {
            check_id(id, "candidate id is required")?;
            let workspace = self.get_workspace().await?;
            Ok(workspace
                .candidates
                .into_iter()
                .find(|candidate| candidate.id == id))
        })
    }

    fn get_candidate_privacy<'a>(&'a self, id: &'a str) -> Fut<'a, Option<CandidatePrivacy>> {
        Box::pin(async move {
            check_id(id, "candidate id is required")?;
            let suffix = format!("/candidates/{}/privacy", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["CANDIDATE_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(privacy_of(&data, id)?))
        })
    }

    fn change_candidate_privacy<'a>(
        &'a self,
        id: &'a str,
        action: PrivacyAction,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, PrivacyReceipt> {
        Box::pin(async move {
            check_id(id, "candidate id is required")?;
            if !valid_command_key(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = privacy_change_body(action, expected_version, reason)?;
            let suffix = format!("/candidates/{}/privacy", escape(id));
            let reply = self.post(&suffix, &body, key)?;
            let data = data_of(&reply.body)?;
            privacy_receipt_of(&data, id, action, expected_version)
        })
    }

    fn get_workspace<'a>(&'a self) -> Fut<'a, Workspace> {
        Box::pin(async move {
            let reply = self.get("/workspace")?;
            let data = data_of(&reply.body)?;
            workspace_of(&data)
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_candidate<'a>(
        &'a self,
        legal_name: &'a str,
        email: &'a str,
        phone: Option<&'a str>,
        consent_evidence: &'a str,
        retention_until: &'a str,
        key: &'a str,
    ) -> Fut<'a, CandidateReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body = candidate_body(
                legal_name,
                email,
                phone,
                consent_evidence,
                retention_until,
            )?;
            let reply = self.post("/candidates", &body, key)?;
            let data = data_of(&reply.body)?;
            candidate_receipt_of(&data, key)
        })
    }

    fn create_application<'a>(
        &'a self,
        requisition_id: &'a str,
        requisition_version: i64,
        candidate_id: &'a str,
        owner_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, ApplicationReceipt> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            let body =
                application_create_body(requisition_id, requisition_version, candidate_id, owner_id)?;
            let reply = self.post("/applications", &body, key)?;
            let data = data_of(&reply.body)?;
            application_create_receipt_of(&data, key)
        })
    }

    fn list_hire_handoffs<'a>(&'a self) -> Fut<'a, Vec<HireHandoffQueueRow>> {
        Box::pin(async move {
            self.require_hire_context()?;
            let reply = self.get("/hire-handoffs")?;
            let data = data_of(&reply.body)?;
            let rows = rows_of(&data, "handoffs", "hire handoff")?;
            rows.iter()
                .map(hire_handoff_queue_row_of)
                .collect::<Option<Vec<HireHandoffQueueRow>>>()
                .ok_or_else(|| {
                    RecruitError::Unavailable("malformed hire handoff queue".into())
                })
        })
    }

    fn get_hire_handoff<'a>(&'a self, id: &'a str) -> Fut<'a, Option<HireHandoffDetail>> {
        Box::pin(async move {
            if !hire_id_ok(id) {
                return Err(RecruitError::Invalid(
                    "hire handoff id is required".into(),
                ));
            }
            self.require_hire_context()?;
            let suffix = format!("/hire-handoffs/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["HIRE_HANDOFF_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let detail = hire_handoff_detail_of(&data, id)?;
            self.check_company_scope(&detail.company_id)?;
            Ok(Some(detail))
        })
    }

    fn get_hire_workspace<'a>(&'a self, id: &'a str) -> Fut<'a, Option<HireWorkspace>> {
        Box::pin(async move {
            check_id(id, "hire handoff id is required")?;
            self.require_hire_context()?;
            let suffix = format!("/people/hire-handoffs/{}/pay-groups", escape(id.trim()));
            let Some(reply) = self.get_files_opt(&suffix, &["HIRE_HANDOFF_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let workspace = hire_workspace_of(&data, id.trim()).ok_or_else(|| {
                RecruitError::Unavailable("malformed hire handoff workspace".into())
            })?;
            self.check_company_scope(&workspace.company_id)?;
            Ok(Some(workspace))
        })
    }

    fn create_hire_pay_group<'a>(
        &'a self,
        req: &'a HirePayGroupCreate,
        key: &'a str,
    ) -> Fut<'a, HirePayGroupCreated> {
        Box::pin(async move {
            self.require_hire_context()?;
            if !valid_command_key(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            check_hire_pay_group_create(req)?;
            let body = hire_pay_group_create_value(req).to_string();
            let suffix = format!(
                "/people/hire-handoffs/{}/pay-groups",
                escape(req.handoff_id.trim())
            );
            let reply = self.post_files(&suffix, &body, key)?;
            let data = data_of(&reply.body)?;
            hire_pay_group_created_of(&data, req.handoff_id.trim(), &hire_upper(&req.currency))
                .ok_or_else(|| {
                    RecruitError::Unavailable("malformed hire pay group result".into())
                })
        })
    }

    fn consume_hire_handoff<'a>(
        &'a self,
        req: &'a HireConsume,
        key: &'a str,
    ) -> Fut<'a, HireConsumed> {
        Box::pin(async move {
            self.require_hire_context()?;
            if !valid_command_key(key) {
                return Err(RecruitError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            check_hire_consume(req)?;
            let body = hire_consume_value(req).to_string();
            let reply = self.post_files("/people/hire-handoffs/consume", &body, key)?;
            let data = data_of(&reply.body)?;
            hire_consumed_of(&data, req.handoff_id.trim()).ok_or_else(|| {
                RecruitError::Unavailable("malformed hire consumption result".into())
            })
        })
    }

    fn get_application_document_context<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<ApplicationDocumentContext>> {
        Box::pin(async move {
            check_id(id, "application id is required")?;
            let suffix = format!("/applications/{}/detail", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["TALENT_APPLICATION_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let raw = data
                .get("application")
                .ok_or_else(|| RecruitError::Unavailable("missing application".into()))?;
            let app_id = req_text(raw, "id")
                .ok_or_else(|| RecruitError::Unavailable("malformed application".into()))?;
            if app_id != id {
                return Err(RecruitError::Unavailable("application id mismatch".into()));
            }
            Ok(Some(document_context_of(&data)?))
        })
    }

    fn list_candidate_documents<'a>(
        &'a self,
        candidate_id: &'a str,
        purpose: &'a str,
        expected_version: i64,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            check_id(candidate_id, "candidate id is required")?;
            if !CANDIDATE_DOCUMENT_PURPOSES.contains(&purpose) {
                return Err(RecruitError::Invalid("Choose a document type.".into()));
            }
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(RecruitError::Invalid(
                    "Refresh the candidate before viewing its documents.".into(),
                ));
            }
            self.list_documents(
                "talent_candidate",
                candidate_id.trim(),
                purpose,
                expected_version,
            )
        })
    }

    fn list_offer_documents<'a>(
        &'a self,
        offer_id: &'a str,
        expected_version: i64,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            check_id(offer_id, "offer id is required")?;
            if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
                return Err(RecruitError::Invalid(
                    "Refresh the offer before viewing its documents.".into(),
                ));
            }
            self.list_documents(
                "talent_offer",
                offer_id.trim(),
                OFFER_DOCUMENT_PURPOSE,
                expected_version,
            )
        })
    }

    fn document_upload_available<'a>(&'a self) -> Fut<'a, bool> {
        Box::pin(async move { Ok(self.documents.is_some()) })
    }

    fn document_href(&self, link_id: &str, preview: bool) -> Option<String> {
        let link_id = link_id.trim();
        if self.slug.is_empty() || !doc_id(link_id) {
            return None;
        }
        let variant = if preview { "preview" } else { "original" };
        Some(self.files_url(&format!(
            "/attachment-links/{}/content?variant={variant}",
            escape(link_id)
        )))
    }

    #[allow(clippy::too_many_arguments)]
    fn add_candidate_document<'a>(
        &'a self,
        file: &'a UploadFile,
        candidate_id: &'a str,
        purpose: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            if !CANDIDATE_DOCUMENT_PURPOSES.contains(&purpose) {
                return Err(RecruitError::Invalid("Choose a document type.".into()));
            }
            self.add_document(
                "talent_candidate",
                candidate_id,
                purpose,
                expected_version,
                file,
                key,
            )
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn add_offer_document<'a>(
        &'a self,
        file: &'a UploadFile,
        offer_id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            self.add_document(
                "talent_offer",
                offer_id,
                OFFER_DOCUMENT_PURPOSE,
                expected_version,
                file,
                key,
            )
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn bind_candidate_documents<'a>(
        &'a self,
        set_id: &'a str,
        candidate_id: &'a str,
        purpose: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            if !CANDIDATE_DOCUMENT_PURPOSES.contains(&purpose) {
                return Err(RecruitError::Invalid("Choose a document type.".into()));
            }
            self.bind_document(
                "talent_candidate",
                candidate_id,
                purpose,
                expected_version,
                set_id,
                key,
            )
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn bind_offer_documents<'a>(
        &'a self,
        set_id: &'a str,
        offer_id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, DocumentPage> {
        Box::pin(async move {
            self.bind_document(
                "talent_offer",
                offer_id,
                OFFER_DOCUMENT_PURPOSE,
                expected_version,
                set_id,
                key,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{
        ApplicationAction, ERASED_CANDIDATE_LABEL, OfferAction, PrivacyAction, ProposalAction,
        Recommendation,
        RecruitError, RequisitionAction, application_create_body, application_create_receipt_of,
        candidate_body, candidate_of, candidate_receipt_of, change_body, detail_full,
        hire_handoff_detail_of, hire_handoff_queue_row_of, offer_body,
        offer_change_body, offer_change_receipt_of, offer_create_receipt_of, privacy_change_body,
        privacy_of, privacy_receipt_of, proposal_body, proposal_change_body,
        proposal_create_receipt_of, proposal_review_receipt_of, application_change_receipt_of,
        receipt_of, requisition_body, requisition_change_body, requisition_change_receipt_of,
        requisition_create_receipt_of, requisition_detail_of, requisition_of, valid_command_key,
        workspace_of, document_context_of, document_page_of, upload_file_ok, upload_media_type,
        UploadFile, HireConsume, HirePayGroupCreate, HttpRecruitPort, RecruitPort,
        hire_workspace_of, hire_consumed_of, hire_pay_group_created_of, BytesTransport,
        DirectoryMode, LoginDirectory, login_entry,
    };
    use erpx_client::{Context, Transport, TransportResponse};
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

    #[derive(Clone)]
    struct Rec {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
        reply: Arc<Result<(u16, String), String>>,
    }

    impl Rec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                reply: Arc::new(Ok((status, body.to_owned()))),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for Rec {
        fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
            ));
            match self.reply.as_ref() {
                Ok((status, body)) => Ok(TransportResponse {
                    status: *status,
                    body: body.clone(),
                }),
                Err(message) => Err(message.clone()),
            }
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                format!("POST {body}"),
                url.to_owned(),
                headers.to_vec(),
            ));
            match self.reply.as_ref() {
                Ok((status, body)) => Ok(TransportResponse {
                    status: *status,
                    body: body.clone(),
                }),
                Err(message) => Err(message.clone()),
            }
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used".to_owned())
        }
    }

    #[test]
    fn http_scope_stamp_tracks_actor_company_branch_assignment() {
        let ctx = |company: &str, branch: Option<&str>, revision: u64| {
            Context::new(
                company,
                "asg1",
                revision,
                3,
                branch.map(str::to_owned),
                None,
            )
            .expect("context")
        };
        let build = |context: Context, user: Option<&str>| {
            let port = HttpRecruitPort::new(
                "https://example.test",
                "acme",
                Vec::new(),
                Rec::new(200, "{}"),
            )
            .with_context(context);
            match user {
                Some(user) => port.with_context_user(user),
                None => port,
            }
        };
        let plain =
            HttpRecruitPort::new("https://example.test", "acme", Vec::new(), Rec::new(200, "{}"));
        assert_eq!(plain.scope_stamp(), "4:acme|0|");
        let first = build(ctx("co1", Some("bkk"), 7), Some("u-1"));
        assert_eq!(first.scope_stamp(), build(ctx("co1", Some("bkk"), 7), Some("u-1")).scope_stamp());
        assert_ne!(first.scope_stamp(), build(ctx("co2", Some("bkk"), 7), Some("u-1")).scope_stamp());
        assert_ne!(first.scope_stamp(), build(ctx("co1", Some("cnx"), 7), Some("u-1")).scope_stamp());
        assert_ne!(first.scope_stamp(), build(ctx("co1", Some("bkk"), 8), Some("u-1")).scope_stamp());
        assert_ne!(first.scope_stamp(), build(ctx("co1", Some("bkk"), 7), Some("u-2")).scope_stamp());
        assert_ne!(first.scope_stamp(), build(ctx("co1", Some("bkk"), 7), None).scope_stamp());
        assert_ne!(first.scope_stamp(), plain.scope_stamp());
    }

    #[test]
    fn plain_requested_company_changes_scope_stamp() {
        fn plain(selector: Option<&str>) -> HttpRecruitPort<Rec> {
            let mut headers =
                vec![("authorization".to_owned(), "Bearer secret-token".to_owned())];
            if let Some(value) = selector {
                headers.push(("x-erpx-requested-company".to_owned(), value.to_owned()));
            }
            HttpRecruitPort::new("https://example.test", "acme", headers, Rec::new(200, "{}"))
        }
        let missing = plain(None).scope_stamp();
        let first = plain(Some("co-a")).scope_stamp();
        let second = plain(Some("co-b")).scope_stamp();
        assert_eq!(missing, "4:acme|0|");
        assert_eq!(first, "4:acme|1|4:co-a;");
        assert_ne!(missing, first);
        assert_ne!(first, second);
        assert_ne!(missing, plain(Some("")).scope_stamp());
        fn multi(values: &[&str]) -> String {
            let mut headers =
                vec![("authorization".to_owned(), "Bearer [REDACTED]".to_owned())];
            for value in values {
                headers.push(("x-erpx-requested-company".to_owned(), (*value).to_owned()));
            }
            HttpRecruitPort::new("https://example.test", "acme", headers, Rec::new(200, "{}"))
                .scope_stamp()
        }
        assert_eq!(multi(&[]), missing);
        assert_ne!(multi(&[]), multi(&[""]));
        assert_ne!(multi(&["ab", "c"]), multi(&["a", "bc"]));
        assert_ne!(multi(&["a;1:b"]), multi(&["a", "b"]));
        assert_ne!(multi(&["a|1:b;"]), multi(&["a"]));
        let colliding_base = HttpRecruitPort::new(
            "https://example.test",
            "x|1|1:a",
            vec![("authorization".to_owned(), "Bearer [REDACTED]".to_owned())],
            Rec::new(200, "{}"),
        )
        .scope_stamp();
        let colliding_selector = {
            let mut headers =
                vec![("authorization".to_owned(), "Bearer [REDACTED]".to_owned())];
            headers.push(("x-erpx-requested-company".to_owned(), "a".to_owned()));
            HttpRecruitPort::new("https://example.test", "x", headers, Rec::new(200, "{}"))
                .scope_stamp()
        };
        assert_eq!(colliding_base, "7:x|1|1:a|0|");
        assert_eq!(colliding_selector, "1:x|1|1:a;");
        assert_ne!(colliding_base, colliding_selector);
        assert!(!first.contains("secret-token"));
        let sent: Vec<String> = plain(Some("co-a"))
            .send_headers()
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-requested-company"))
            .map(|(_, value)| value.clone())
            .collect();
        assert_eq!(sent, ["co-a"]);
    }

    #[test]
    fn stale_window_identity_never_overrides_current_scope() {
        let stale: Vec<(String, String)> = [
            ("host", "acme.jesadakorn.com"),
            ("authorization", "Bearer current"),
            ("x-custom", "kept"),
            ("x-erpx-context-company", "stale-company"),
            ("x-erpx-context-assignment", "stale-assignment"),
            ("x-erpx-context-revision", "99"),
            ("x-erpx-context-assignment-version", "99"),
            ("x-erpx-workspace-branch", "stale-branch"),
            ("x-erpx-workspace-department", "stale-department"),
            ("X-ERPX-CONTEXT-USER", "stale-user"),
            ("x-erpx-context-user", "stale-user-2"),
            ("x-erpx-context-branch", "stale-branch"),
            ("x-erpx-context-department", "stale-department"),
            ("x-erpx-context-branch-id", "stale-branch-id"),
            ("x-erpx-context-department-id", "stale-department-id"),
            ("x-erpx-context-role", "stale-role"),
            ("x-erpx-context-roles", "stale-roles"),
            ("x-erpx-context-module", "stale-module"),
            ("x-erpx-context-destination", "stale-destination"),
            ("x-erpx-context-proof", "stale-proof"),
            ("x-erpx-context-permissions", "stale-permissions"),
            ("x-erpx-context-actor", "stale-actor"),
            ("x-erpx-talent-documents", "1"),
            ("x-erpx-talent-write", "1"),
        ]
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
        let values = |headers: &[(String, String)], name: &str| -> Vec<String> {
            headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
                .collect()
        };
        let absent = [
            "x-erpx-context-branch",
            "x-erpx-context-department",
            "x-erpx-context-branch-id",
            "x-erpx-context-department-id",
            "x-erpx-context-role",
            "x-erpx-context-roles",
            "x-erpx-context-module",
            "x-erpx-context-destination",
            "x-erpx-context-proof",
            "x-erpx-context-permissions",
            "x-erpx-context-actor",
            "x-erpx-talent-documents",
            "x-erpx-talent-write",
        ];
        let current = HttpRecruitPort::new(
            "http://127.0.0.1:4100",
            "acme",
            stale.clone(),
            Rec::new(200, "{}"),
        )
        .with_context(
            Context::new(
                "company-1",
                "assign-1",
                7,
                3,
                Some("main".to_owned()),
                Some("talent".to_owned()),
            )
            .expect("test context"),
        )
        .with_context_user("u-1");
        let headers = current.send_headers();
        assert_eq!(values(&headers, "x-erpx-context-company"), ["company-1"]);
        assert_eq!(values(&headers, "x-erpx-context-assignment"), ["assign-1"]);
        assert_eq!(values(&headers, "x-erpx-context-revision"), ["7"]);
        assert_eq!(
            values(&headers, "x-erpx-context-assignment-version"),
            ["3"]
        );
        assert_eq!(values(&headers, "x-erpx-workspace-branch"), ["main"]);
        assert_eq!(values(&headers, "x-erpx-workspace-department"), ["talent"]);
        assert_eq!(values(&headers, "x-erpx-context-user"), ["u-1"]);
        for name in absent {
            assert!(values(&headers, name).is_empty(), "{name}");
        }
        assert_eq!(values(&headers, "host"), ["acme.jesadakorn.com"]);
        assert_eq!(values(&headers, "authorization"), ["Bearer current"]);
        assert_eq!(values(&headers, "x-custom"), ["kept"]);
        let unscoped = HttpRecruitPort::new(
            "http://127.0.0.1:4100",
            "acme",
            stale,
            Rec::new(200, "{}"),
        )
        .with_context_user("");
        let headers = unscoped.send_headers();
        for name in [
            "x-erpx-context-company",
            "x-erpx-context-assignment",
            "x-erpx-context-revision",
            "x-erpx-context-assignment-version",
            "x-erpx-workspace-branch",
            "x-erpx-workspace-department",
            "x-erpx-context-user",
        ] {
            assert!(values(&headers, name).is_empty(), "{name}");
        }
        for name in absent {
            assert!(values(&headers, name).is_empty(), "{name}");
        }
        assert_eq!(values(&headers, "host"), ["acme.jesadakorn.com"]);
        assert_eq!(values(&headers, "authorization"), ["Bearer current"]);
        assert_eq!(values(&headers, "x-custom"), ["kept"]);
    }

    #[test]
    fn rejected_second_context_user_clears_prior_actor() {
        let headers = vec![
            ("authorization".to_owned(), "Bearer current".to_owned()),
            ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ("X-ERPX-CONTEXT-USER".to_owned(), "stale-user-2".to_owned()),
        ];
        let values = |seen: &[(String, String)], name: &str| -> Vec<String> {
            seen.iter()
                .filter(|(header, _)| header.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
                .collect()
        };
        let long = "x".repeat(257);
        for rejected in ["", "bad\nuser", long.as_str()] {
            let port = HttpRecruitPort::new(
                "http://127.0.0.1:4100",
                "acme",
                headers.clone(),
                Rec::new(200, "{}"),
            )
            .with_context(
                Context::new(
                    "company-1",
                    "assign-1",
                    7,
                    3,
                    Some("main".to_owned()),
                    Some("talent".to_owned()),
                )
                .expect("test context"),
            )
            .with_context_user("u-1");
            let before = port.scope_stamp();
            let port = port.with_context_user(rejected);
            assert_ne!(before, port.scope_stamp(), "{rejected:?}");
            let seen = port.send_headers();
            assert!(values(&seen, "x-erpx-context-user").is_empty(), "{rejected:?}");
            assert_eq!(values(&seen, "authorization"), ["Bearer current"]);
            assert_eq!(values(&seen, "x-erpx-context-company"), ["company-1"]);
            let cleared = port.scope_stamp();
            let port = port.with_context_user(rejected);
            assert_eq!(cleared, port.scope_stamp());
        }
        let port = HttpRecruitPort::new(
            "http://127.0.0.1:4100",
            "acme",
            headers.clone(),
            Rec::new(200, "{}"),
        )
        .with_context_user("u-1")
        .with_context(
            Context::new(
                "company-1",
                "assign-1",
                7,
                3,
                Some("main".to_owned()),
                Some("talent".to_owned()),
            )
            .expect("test context"),
        )
        .with_document_transport(Arc::new(PutRec::new(200, "{}")));
        let seen = port.send_headers();
        assert_eq!(values(&seen, "x-erpx-context-user"), ["u-1"]);
        assert_eq!(values(&seen, "x-erpx-context-company"), ["company-1"]);
        let port = HttpRecruitPort::new(
            "http://127.0.0.1:4100",
            "acme",
            headers,
            Rec::new(200, "{}"),
        )
        .with_context_user("u-1")
        .with_context_user("u-2");
        assert_eq!(values(&port.send_headers(), "x-erpx-context-user"), ["u-2"]);
    }

    #[test]
    fn http_stale_context_record_never_reaches_wire() {
        let transport = Rec::new(200, "{}");
        let port = HttpRecruitPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                (
                    "authorization".to_owned(),
                    "Bearer current".to_owned(),
                ),
                (
                    "x-erpx-context-record".to_owned(),
                    "stale-1".to_owned(),
                ),
                (
                    "X-ERPX-CONTEXT-RECORD".to_owned(),
                    "stale-2".to_owned(),
                ),
                (
                    "X-ErPx-Context-Record".to_owned(),
                    "stale-3".to_owned(),
                ),
                (
                    "x-erpx-context-record-extra".to_owned(),
                    "keep-1".to_owned(),
                ),
                (
                    "x-erpx-context-records".to_owned(),
                    "keep-2".to_owned(),
                ),
            ],
            transport.clone(),
        )
        .with_context(
            Context::new(
                "company-1",
                "assign-1",
                7,
                3,
                Some("main".to_owned()),
                Some("talent".to_owned()),
            )
            .expect("test context"),
        )
        .with_context_user("u-1");
        let values = |headers: &[(String, String)], name: &str| -> Vec<String> {
            headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
                .collect()
        };
        port.get("/requisitions").expect("get");
        port.post("/requisitions", "{}", "recruit-key-1")
            .expect("post");
        let calls = transport.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(calls[1].0, "POST {}");
        for call in &calls {
            let headers = &call.2;
            assert!(
                values(headers, "x-erpx-context-record").is_empty(),
                "{}",
                call.0
            );
            assert_eq!(
                values(headers, "x-erpx-context-record-extra"),
                ["keep-1"]
            );
            assert_eq!(values(headers, "x-erpx-context-records"), ["keep-2"]);
            assert_eq!(
                values(headers, "x-erpx-context-company"),
                ["company-1"]
            );
            assert_eq!(values(headers, "x-erpx-context-user"), ["u-1"]);
            assert_eq!(values(headers, "authorization"), ["Bearer current"]);
        }
        assert_eq!(
            values(&calls[1].2, "content-type"),
            ["application/json"]
        );
        assert_eq!(
            values(&calls[1].2, "idempotency-key"),
            ["recruit-key-1"]
        );
    }

    #[test]
    fn detail_parses_proven_aliases() {
        let row = json!({
            "id": "app1",
            "job_title": "Engineer",
            "candidate_name": "Jane Doe",
            "status": "interview",
            "requisition_id": "req1",
            "candidate_email": "jane@example.test",
            "retention_until": "2028-01-01",
            "owner_eligible": 1
        });
        let detail = detail_full(&json!({"application": row})).expect("detail");
        assert_eq!(detail.application.id, "app1");
        assert_eq!(detail.requisition_id.as_deref(), Some("req1"));
        assert_eq!(detail.candidate_email.as_deref(), Some("jane@example.test"));
        assert_eq!(detail.retention_until.as_deref(), Some("2028-01-01"));
        assert_eq!(detail.owner_eligible, Some(true));
    }

    #[test]
    fn detail_accepts_bool_and_missing_aliases() {
        let row = json!({
            "id": "app1",
            "job_title": "Engineer",
            "candidate_name": "Jane Doe",
            "status": "applied",
            "owner_eligible": false
        });
        let detail = detail_full(&json!({"application": row})).expect("detail");
        assert_eq!(detail.owner_eligible, Some(false));
        assert_eq!(detail.requisition_id, None);
    }

    #[test]
    fn detail_hides_erased_candidate_contact() {
        let row = json!({
            "id": "app1",
            "job_title": "Engineer",
            "candidate_name": "Jane Doe",
            "status": "interview",
            "candidate_email": "jane@example.test",
            "candidate_status": "erased"
        });
        let detail = detail_full(&json!({"application": row})).expect("detail");
        assert_eq!(detail.application.candidate, ERASED_CANDIDATE_LABEL);
        assert_eq!(detail.candidate_email, None);
    }

    #[test]
    fn detail_rejects_malformed_aliases() {
        for row in [
            json!({"id":"a1","job_title":"E","candidate_name":"J","status":"applied","owner_eligible":2}),
            json!({"id":"a1","job_title":"E","candidate_name":"J","status":"applied","candidate_email":7}),
        ] {
            assert!(
                detail_full(&json!({"application": row})).is_err(),
                "row: {row}"
            );
        }
    }

    #[test]
    fn detail_full_parses_write_facts() {
        let data = json!({
            "application": {
                "id": "app1",
                "job_title": "Engineer",
                "candidate_name": "Jane Doe",
                "status": "interview",
                "version": 4,
                "owner_eligible": 0,
                "candidate_status": "active",
                "retention_until": "2999-01-01"
            },
            "proposal": {
                "id": "talent-proposal-1",
                "application_id": "app1",
                "recommendation": "hire",
                "score_bps": 8750,
                "evidence": "Strong interview evidence",
                "status": "accepted",
                "submitted_by": "user-1",
                "version": 2
            },
            "owners": [{"id": "user-2", "name": "Recruiter"}],
            "canWrite": true
        });
        let detail = detail_full(&data).expect("full detail");
        assert_eq!(detail.version, Some(4));
        assert_eq!(detail.can_write, Some(true));
        assert_eq!(detail.proposal_status.as_deref(), Some("accepted"));
        assert_eq!(detail.owners.len(), 1);
        assert_eq!(detail.owners[0].id, "user-2");
        assert_eq!(detail.owner_eligible, Some(false));
        assert_eq!(detail.candidate_status.as_deref(), Some("active"));
        assert_eq!(detail.retention_until.as_deref(), Some("2999-01-01"));
        let proposal = detail.proposal.expect("proposal");
        assert_eq!(proposal.id, "talent-proposal-1");
        assert_eq!(proposal.recommendation, "hire");
        assert_eq!(proposal.score_bps, 8750);
        assert_eq!(proposal.submitted_by.as_deref(), Some("user-1"));
        assert_eq!(proposal.version, 2);
    }

    #[test]
    fn detail_full_fails_closed_on_malformed_write_facts() {
        for data in [
            json!({"application": {"id":"a1","job_title":"E","candidate_name":"J","status":"applied","version":0}}),
            json!({"application": {"id":"a1","job_title":"E","candidate_name":"J","status":"applied"}, "canWrite": "yes"}),
            json!({"application": {"id":"a1","job_title":"E","candidate_name":"J","status":"applied"}, "owners": [{"name": "No Id"}]}),
            json!({"application": {"id":"a1","job_title":"E","candidate_name":"J","status":"applied"}, "proposal": "accepted"}),
            json!({"application": {"id":"a1","job_title":"E","candidate_name":"J","status":"interview"}, "proposal": {"id":"p1","recommendation":"maybe","score_bps":1,"evidence":"Evidence","status":"submitted","version":1}}),
            json!({"application": {"id":"a1","job_title":"E","candidate_name":"J","status":"interview"}, "proposal": {"id":"p1","application_id":"other","recommendation":"hire","score_bps":1,"evidence":"Evidence","status":"submitted","version":1}}),
            json!({"application": {"id":"a1","job_title":"E","candidate_name":"J","status":"interview"}, "proposal": {"id":"p1","recommendation":"hire","score_bps":10001,"evidence":"Evidence","status":"submitted","version":1}}),
            json!({"application": {"id":"a1","job_title":"E","candidate_name":"J","status":"applied","candidate_status":"pending"}}),
            json!({"application": {"id":"a1","job_title":"E","candidate_name":"J","status":"applied","candidate_status":7}}),
        ] {
            assert!(detail_full(&data).is_err(), "data: {data}");
        }
    }

    #[test]
    fn detail_full_parses_interview_window_and_fails_closed() {
        let mut data = json!({"application": {"id":"a1","job_title":"E","candidate_name":"J","status":"interview","interview_starts_at":10,"interview_ends_at":20}});
        let seen = detail_full(&data).expect("window detail");
        assert_eq!(seen.interview_starts_at, Some(10));
        assert_eq!(seen.interview_ends_at, Some(20));
        data["application"]["interview_ends_at"] = json!(10);
        assert!(detail_full(&data).is_err());
        data["application"]["interview_ends_at"] = json!(20);
        data["application"]
            .as_object_mut()
            .expect("application object")
            .remove("interview_starts_at");
        assert!(detail_full(&data).is_err());
        data["application"]["interview_starts_at"] = json!("soon");
        assert!(detail_full(&data).is_err());
        data["application"]["interview_starts_at"] = json!(10);
        data["application"]["interview_ends_at"] = Value::Null;
        assert!(detail_full(&data).is_err());
    }

    #[test]
    fn change_body_reschedule_carries_window() {
        let body: Value = serde_json::from_str(
            &change_body(
                ApplicationAction::Reschedule,
                4,
                "Panel moved to Thursday",
                None,
                Some((1_800_003_600_000, 1_800_007_200_000)),
            )
            .expect("body"),
        )
        .expect("json");
        assert_eq!(body["action"], "reschedule");
        assert_eq!(body["interviewStartsAt"], 1_800_003_600_000_i64);
        assert_eq!(body["interviewEndsAt"], 1_800_007_200_000_i64);
    }

    #[test]
    fn change_body_matches_owner_contract() {
        let body: Value = serde_json::from_str(
            &change_body(
                ApplicationAction::Interview,
                3,
                "  Ready to talk  ",
                None,
                Some((1_800_003_600_000, 1_800_007_200_000)),
            )
            .expect("body"),
        )
        .expect("json");
        assert_eq!(body["action"], "interview");
        assert_eq!(body["expectedVersion"], 3);
        assert_eq!(body["reason"], "Ready to talk");
        assert_eq!(body["interviewStartsAt"], 1_800_003_600_000_i64);
        assert_eq!(body["interviewEndsAt"], 1_800_007_200_000_i64);
        assert!(body.get("ownerId").is_none());
        let body: Value = serde_json::from_str(
            &change_body(
                ApplicationAction::Reassign,
                3,
                "Owner left the company",
                Some("user-2"),
                None,
            )
            .expect("body"),
        )
        .expect("json");
        assert_eq!(body["action"], "reassign");
        assert_eq!(body["ownerId"], "user-2");
    }

    #[test]
    fn change_body_rejects_invalid_input() {
        assert!(change_body(ApplicationAction::Interview, 0, "Valid reason", None, None).is_err());
        assert!(change_body(ApplicationAction::Interview, 1, "no", None, None).is_err());
        assert!(change_body(ApplicationAction::Interview, 1, "Valid reason", None, None).is_err());
        assert!(change_body(
            ApplicationAction::Interview,
            1,
            "Valid reason",
            None,
            Some((20, 10))
        )
        .is_err());
        assert!(change_body(ApplicationAction::Reassign, 1, "Valid reason", None, None).is_err());
        assert!(change_body(
            ApplicationAction::Withdraw,
            1,
            "Valid reason",
            None,
            Some((10, 20))
        )
        .is_err());
        assert!(
            change_body(
                ApplicationAction::Withdraw,
                1,
                "Valid reason",
                Some("user-2"),
                None,
            )
            .is_err()
        );
    }

    #[test]
    fn receipt_parses_and_checks_id() {
        let data = json!({"id": "app1", "status": "interview", "version": 5});
        let receipt = receipt_of(&data, "app1").expect("receipt");
        assert_eq!(receipt.status, "interview");
        assert_eq!(receipt.version, 5);
        assert!(receipt_of(&data, "app2").is_err());
        assert!(
            receipt_of(
                &json!({"id": "app1", "status": "interview", "version": 0}),
                "app1"
            )
            .is_err()
        );
    }

    #[test]
    fn application_change_receipt_binds_version() {
        let data = json!({"id": "app1", "status": "interview", "version": 5});
        let receipt =
            application_change_receipt_of(&data, "app1", ApplicationAction::Interview, 4, "applied")
                .expect("receipt");
        assert_eq!(receipt.version, 5);
        for version in [3, 4, 6] {
            let seen = json!({"id": "app1", "status": "interview", "version": version});
            assert!(
                matches!(
                    application_change_receipt_of(
                        &seen,
                        "app1",
                        ApplicationAction::Interview,
                        4,
                        "applied"
                    ),
                    Err(RecruitError::Unavailable(_))
                ),
                "{version}"
            );
        }
        assert!(
            application_change_receipt_of(&data, "app2", ApplicationAction::Interview, 4, "applied")
                .is_err()
        );
    }

    #[test]
    fn application_change_receipt_binds_target_status() {
        for (action, current, want) in [
            (ApplicationAction::Interview, "applied", "interview"),
            (ApplicationAction::Select, "interview", "selected"),
            (ApplicationAction::Reject, "applied", "rejected"),
            (ApplicationAction::Withdraw, "selected", "withdrawn"),
            (ApplicationAction::Reassign, "applied", "applied"),
            (ApplicationAction::Reassign, "offered", "offered"),
            (ApplicationAction::Reschedule, "interview", "interview"),
        ] {
            let data = json!({"id": "app1", "status": want, "version": 5});
            let receipt =
                application_change_receipt_of(&data, "app1", action, 4, current).expect("receipt");
            assert_eq!(receipt.status, want, "{action:?} from {current}");
            for stale in ["applied", "interview", "selected", "offered", "accepted", "rejected", "withdrawn"] {
                if stale == want {
                    continue;
                }
                let seen = json!({"id": "app1", "status": stale, "version": 5});
                assert!(
                    application_change_receipt_of(&seen, "app1", action, 4, current).is_err(),
                    "{action:?} from {current} accepted {stale}"
                );
            }
        }
        let unknown_current = json!({"id": "app1", "status": "applied", "version": 5});
        assert!(
            application_change_receipt_of(
                &unknown_current,
                "app1",
                ApplicationAction::Reassign,
                4,
                "mystery"
            )
            .is_err()
        );
    }

    #[test]
    fn application_change_receipt_rejects_illegal_source_status() {
        for (action, current, want) in [
            (ApplicationAction::Interview, "interview", "interview"),
            (ApplicationAction::Interview, "selected", "interview"),
            (ApplicationAction::Reschedule, "applied", "interview"),
            (ApplicationAction::Reschedule, "selected", "interview"),
            (ApplicationAction::Interview, "offered", "interview"),
            (ApplicationAction::Select, "applied", "selected"),
            (ApplicationAction::Select, "selected", "selected"),
            (ApplicationAction::Reject, "interview", "rejected"),
            (ApplicationAction::Reject, "selected", "rejected"),
            (ApplicationAction::Withdraw, "offered", "withdrawn"),
            (ApplicationAction::Withdraw, "accepted", "withdrawn"),
            (ApplicationAction::Withdraw, "rejected", "withdrawn"),
            (ApplicationAction::Withdraw, "withdrawn", "withdrawn"),
        ] {
            let data = json!({"id": "app1", "status": want, "version": 5});
            assert!(
                application_change_receipt_of(&data, "app1", action, 4, current).is_err(),
                "{action:?} from {current} accepted {want}"
            );
        }
        for data in [
            json!({"status": "interview", "version": 5}),
            json!({"id": "app1", "version": 5}),
            json!({"id": "app1", "status": "interview"}),
            json!({"id": "app1", "status": "interview", "version": "5"}),
        ] {
            assert!(
                application_change_receipt_of(
                    &data,
                    "app1",
                    ApplicationAction::Interview,
                    4,
                    "applied"
                )
                .is_err(),
                "{data}"
            );
        }
    }

    #[test]
    fn receipt_rejects_unknown_status() {
        for status in ["mystery", "pending", "draft", "submitted", ""] {
            let data = json!({"id": "app1", "status": status, "version": 5});
            assert!(receipt_of(&data, "app1").is_err(), "status: {status}");
            assert!(
                application_change_receipt_of(
                    &data,
                    "app1",
                    ApplicationAction::Interview,
                    4,
                    "applied"
                )
                .is_err(),
                "status: {status}"
            );
        }
        for status in ["applied", "interview", "selected", "offered", "accepted", "rejected", "withdrawn"] {
            let data = json!({"id": "app1", "status": status, "version": 5});
            assert!(receipt_of(&data, "app1").is_ok(), "status: {status}");
        }
    }

    #[test]
    fn detail_rejects_proposal_and_offer_without_application_id() {
        assert!(
            detail_full(&json!({
                "application": {"id":"a1","job_title":"E","candidate_name":"J","status":"interview"},
                "proposal": {"id":"p1","recommendation":"hire","score_bps":1,"evidence":"Evidence","status":"submitted","version":1}
            }))
            .is_err()
        );
        assert!(
            detail_full(&json!({
                "application": {"id":"a1","job_title":"E","candidate_name":"J","status":"interview"},
                "proposal": {"id":"p1","application_id":null,"recommendation":"hire","score_bps":1,"evidence":"Evidence","status":"submitted","version":1}
            }))
            .is_err()
        );
        assert!(
            detail_full(&json!({
                "application": {"id":"a1","job_title":"E","candidate_name":"J","status":"selected"},
                "offer": {"id":"o1","application_version":1,"currency":"THB","base_amount_minor":100,"start_date":"2026-11-25","expires_on":"2026-12-01","terms":"Twelve-month contract","status":"draft","version":1}
            }))
            .is_err()
        );
        assert!(
            detail_full(&json!({
                "application": {"id":"a1","job_title":"E","candidate_name":"J","status":"selected"},
                "offer": {"id":"o1","application_id":null,"application_version":1,"currency":"THB","base_amount_minor":100,"start_date":"2026-11-25","expires_on":"2026-12-01","terms":"Twelve-month contract","status":"draft","version":1}
            }))
            .is_err()
        );
    }

    #[test]
    fn proposal_bodies_match_owner_contract() {
        let body: Value = serde_json::from_str(
            &proposal_body(
                "app1",
                4,
                Recommendation::Hire,
                8750,
                "  Strong interview evidence  ",
            )
            .expect("body"),
        )
        .expect("json");
        assert_eq!(body["applicationId"], "app1");
        assert_eq!(body["applicationVersion"], 4);
        assert_eq!(body["recommendation"], "hire");
        assert_eq!(body["scoreBps"], 8750);
        assert_eq!(body["evidence"], "Strong interview evidence");
        assert!(proposal_body("app1", 0, Recommendation::Hire, 1, "Valid evidence").is_err());
        assert!(proposal_body("app1", 1, Recommendation::Hire, 10001, "Valid evidence").is_err());
        assert!(proposal_body("app1", 1, Recommendation::Hold, 10, "no").is_err());
        let body: Value = serde_json::from_str(
            &proposal_change_body(ProposalAction::Accept, 2, "  Panel agrees  ").expect("body"),
        )
        .expect("json");
        assert_eq!(body["action"], "accept-proposal");
        assert_eq!(body["expectedVersion"], 2);
        assert_eq!(body["reason"], "Panel agrees");
        assert!(proposal_change_body(ProposalAction::Reject, 0, "Valid reason").is_err());
        assert!(proposal_change_body(ProposalAction::Reject, 1, "no").is_err());
    }

    #[test]
    fn proposal_receipts_are_id_checked() {
        let created = proposal_create_receipt_of(
            &json!({"id":"talent-proposal-k1","status":"submitted","version":1}),
            "k1",
        )
        .expect("create receipt");
        assert_eq!(created.version, 1);
        assert!(
            proposal_create_receipt_of(
                &json!({"id":"talent-proposal-other","status":"submitted","version":1}),
                "k1"
            )
            .is_err()
        );
        assert!(
            proposal_create_receipt_of(
                &json!({"id":"talent-proposal-k1","status":"accepted","version":1}),
                "k1"
            )
            .is_err()
        );
        let reviewed = proposal_review_receipt_of(
            &json!({"id":"p1","status":"accepted","version":3}),
            "p1",
            ProposalAction::Accept,
            2,
        )
        .expect("review receipt");
        assert_eq!(reviewed.status, "accepted");
        assert!(
            proposal_review_receipt_of(
                &json!({"id":"p1","status":"accepted","version":2}),
                "p1",
                ProposalAction::Accept,
                2,
            )
            .is_err()
        );
        assert!(
            proposal_review_receipt_of(
                &json!({"id":"p2","status":"accepted","version":3}),
                "p1",
                ProposalAction::Accept,
                2,
            )
            .is_err()
        );
    }

    #[test]
    fn requisition_body_matches_owner_contract() {
        let body = requisition_body(
            "  Service specialist  ",
            2,
            "2026-11-01",
            "  Serve customer cases.  ",
        )
        .expect("valid requisition body");
        let parsed: Value = serde_json::from_str(&body).expect("body json");
        assert_eq!(
            parsed,
            json!({
                "jobTitle": "Service specialist",
                "openings": 2,
                "targetStartDate": "2026-11-01",
                "description": "Serve customer cases."
            })
        );
    }

    #[test]
    fn requisition_body_rejects_invalid_input() {
        for (title, openings, starts, description) in [
            ("A", 1, "2026-11-01", "Serve customer cases."),
            (
                "Service specialist",
                0,
                "2026-11-01",
                "Serve customer cases.",
            ),
            (
                "Service specialist",
                1001,
                "2026-11-01",
                "Serve customer cases.",
            ),
            (
                "Service specialist",
                1,
                "2026-02-29",
                "Serve customer cases.",
            ),
            ("Service specialist", 1, "2026-11-01", "No"),
            ("Bad\ttitle", 1, "2026-11-01", "Serve customer cases."),
        ] {
            let error = requisition_body(title, openings, starts, description)
                .expect_err("invalid requisition body");
            assert!(matches!(error, RecruitError::Invalid(_)), "{error}");
        }
    }

    #[test]
    fn requisition_create_receipt_checks_key_status_and_version() {
        let good = json!({"id": "talent-req-k1", "status": "draft", "version": 1});
        let receipt = requisition_create_receipt_of(&good, "k1").expect("receipt");
        assert_eq!(receipt.id, "talent-req-k1");
        assert_eq!(receipt.status, "draft");
        assert_eq!(receipt.version, 1);
        for row in [
            json!({"id": "talent-req-other", "status": "draft", "version": 1}),
            json!({"id": "talent-req-k1", "status": "open", "version": 1}),
            json!({"id": "talent-req-k1", "status": "draft", "version": 2}),
            json!({"id": "talent-req-k1", "status": "draft", "version": 0}),
        ] {
            let error = requisition_create_receipt_of(&row, "k1").expect_err("bad receipt");
            assert!(matches!(error, RecruitError::Unavailable(_)), "{error}");
        }
    }

    #[test]
    fn requisition_change_body_matches_owner_contract() {
        for (action, wire) in [
            (RequisitionAction::Approve, "approve"),
            (RequisitionAction::Reject, "reject"),
            (RequisitionAction::Open, "open"),
            (RequisitionAction::Close, "close"),
            (RequisitionAction::Cancel, "cancel"),
        ] {
            let body: Value = serde_json::from_str(
                &requisition_change_body(action, 3, "  Independent review complete  ")
                    .expect("body"),
            )
            .expect("json");
            assert_eq!(body["action"], wire);
            assert_eq!(body["expectedVersion"], 3);
            assert_eq!(body["reason"], "Independent review complete");
        }
        assert!(requisition_change_body(RequisitionAction::Approve, 0, "Valid reason").is_err());
        assert!(requisition_change_body(RequisitionAction::Approve, 1, "no").is_err());
        assert!(requisition_change_body(RequisitionAction::Approve, 1, "   ").is_err());
    }

    #[test]
    fn requisition_change_receipt_checks_status_and_version() {
        let receipt = requisition_change_receipt_of(
            &json!({"id": "req1", "status": "approved", "version": 3}),
            "req1",
            RequisitionAction::Approve,
            2,
        )
        .expect("receipt");
        assert_eq!(receipt.status, "approved");
        assert_eq!(receipt.version, 3);
        for row in [
            json!({"id": "req2", "status": "approved", "version": 3}),
            json!({"id": "req1", "status": "open", "version": 3}),
            json!({"id": "req1", "status": "approved", "version": 2}),
            json!({"id": "req1", "status": "approved", "version": 4}),
            json!({"id": "req1", "status": "approved", "version": 0}),
        ] {
            let error = requisition_change_receipt_of(&row, "req1", RequisitionAction::Approve, 2)
                .expect_err("bad receipt");
            assert!(matches!(error, RecruitError::Unavailable(_)), "{error}");
        }
    }

    #[test]
    fn requisition_row_parses_gate_facts_and_fails_closed() {
        let row = json!({
            "id": "req1",
            "job_title": "Engineer",
            "openings": 2,
            "target_start_date": "2027-01-15",
            "status": "draft",
            "version": 1,
            "created_by": "user-1",
            "canApprove": true,
            "canReject": true,
            "canOpen": false,
            "canClose": false,
            "canCancel": true
        });
        let req = requisition_of(&row).expect("requisition");
        assert_eq!(req.created_by.as_deref(), Some("user-1"));
        assert_eq!(req.can_approve, Some(true));
        assert_eq!(req.can_reject, Some(true));
        assert_eq!(req.can_open, Some(false));
        assert_eq!(req.can_close, Some(false));
        assert_eq!(req.can_cancel, Some(true));
        let bare = requisition_of(
            &json!({"id":"req1","job_title":"Engineer","openings":2,"target_start_date":"2027-01-15","status":"draft","version":1}),
        )
        .expect("bare requisition");
        assert_eq!(bare.created_by, None);
        assert_eq!(bare.can_approve, None);
        assert_eq!(bare.can_cancel, None);
        for patch in [
            json!({"canApprove": "yes"}),
            json!({"canOpen": 1}),
            json!({"created_by": 7}),
        ] {
            let mut seen = row.clone();
            seen.as_object_mut().expect("object").extend(
                patch
                    .as_object()
                    .expect("object")
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone())),
            );
            assert!(requisition_of(&seen).is_none(), "row: {seen}");
        }
    }

    #[test]
    fn requisition_detail_parses_events_in_order() {
        let data = json!({
            "requisition": {
                "id": "req1",
                "job_title": "Engineer",
                "openings": 2,
                "target_start_date": "2027-01-15",
                "status": "approved",
                "version": 2,
                "created_by": "user-1"
            },
            "events": [
                {"version": 1, "action": "create", "actor_id": "user-1", "reason": "Headcount opened", "status": "draft", "created_at": 10},
                {"version": 2, "action": "approve", "actor_id": "user-2", "reason": "Independent review complete", "status": "approved", "created_at": 20}
            ]
        });
        let detail = requisition_detail_of(&data, "req1").expect("detail");
        assert_eq!(detail.requisition.id, "req1");
        assert_eq!(detail.requisition.version, 2);
        assert_eq!(detail.events.len(), 2);
        assert_eq!(detail.events[0].action, "create");
        assert_eq!(detail.events[0].actor_id, "user-1");
        assert_eq!(detail.events[1].action, "approve");
        assert_eq!(detail.events[1].status, "approved");
        assert_eq!(detail.events[1].created_at, 20);
        let empty = requisition_detail_of(
            &json!({"requisition": data["requisition"], "events": []}),
            "req1",
        )
        .expect("empty events detail");
        assert!(empty.events.is_empty());
    }

    #[test]
    fn requisition_detail_fails_closed_on_malformed_events() {
        let requisition = json!({
            "id": "req1",
            "job_title": "Engineer",
            "openings": 2,
            "target_start_date": "2027-01-15",
            "status": "approved",
            "version": 2
        });
        let event = |patch: Value| {
            let mut row = json!({
                "version": 1,
                "action": "create",
                "actor_id": "user-1",
                "reason": "Headcount opened",
                "status": "draft",
                "created_at": 10
            });
            row.as_object_mut()
                .expect("object")
                .extend(patch.as_object().expect("object").clone());
            row
        };
        let payloads = [
            json!({"requisition": requisition}),
            json!({"requisition": requisition, "events": {}}),
            json!({"requisition": requisition, "events": [event(json!({"version": 0}))]}),
            json!({"requisition": requisition, "events": [event(json!({"version": 1_000_001}))]}),
            json!({"requisition": requisition, "events": [event(json!({})), event(json!({"version": 1}))]}),
            json!({"requisition": requisition, "events": [event(json!({"action": "  "}))]}),
            json!({"requisition": requisition, "events": [event(json!({"action": "a".repeat(201)}))]}),
            json!({"requisition": requisition, "events": [event(json!({"actor_id": ""}))]}),
            json!({"requisition": requisition, "events": [event(json!({"reason": " "}))]}),
            json!({"requisition": requisition, "events": [event(json!({"reason": "a".repeat(3001)}))]}),
            json!({"requisition": requisition, "events": [event(json!({"status": ""}))]}),
            json!({"requisition": requisition, "events": [event(json!({"created_at": -1}))]}),
            json!({"requisition": requisition, "events": [event(json!({"version": "1"}))]}),
        ];
        for payload in payloads {
            let err = requisition_detail_of(&payload, "req1").expect_err("malformed detail");
            assert!(
                matches!(err, RecruitError::Unavailable(_)),
                "payload: {payload}"
            );
        }
        let other = json!({"requisition": requisition, "events": []});
        assert_eq!(
            requisition_detail_of(&other, "req-other").expect_err("id mismatch"),
            RecruitError::Unavailable("requisition id mismatch".into())
        );
    }

    #[test]
    fn key_bounds_match_owner_contract() {
        assert!(valid_command_key("rec:app1:3:1"));
        assert!(!valid_command_key("short"));
        assert!(!valid_command_key("bad key with spaces"));
        assert!(!valid_command_key(&"a".repeat(181)));
    }

    #[test]
    fn detail_full_parses_offer() {
        let data = json!({
            "application": {
                "id": "app1",
                "job_title": "Engineer",
                "candidate_name": "Jane Doe",
                "status": "selected",
                "version": 4,
                "owner_eligible": 1
            },
            "proposal": {
                "id": "talent-proposal-1",
                "application_id": "app1",
                "recommendation": "hire",
                "score_bps": 8750,
                "evidence": "Strong interview evidence",
                "status": "accepted",
                "submitted_by": "user-1",
                "version": 2
            },
            "offer": {
                "id": "talent-offer-1",
                "application_id": "app1",
                "application_version": 4,
                "currency": "THB",
                "base_amount_minor": 4500050,
                "start_date": "2026-11-25",
                "expires_on": "2026-12-01",
                "terms": "Twelve-month contract",
                "status": "draft",
                "created_by": "user-1",
                "approved_by": null,
                "accepted_evidence": null,
                "version": 1
            },
            "canWrite": true,
            "canReview": true,
            "actorId": "user-2"
        });
        let detail = detail_full(&data).expect("full detail");
        let offer = detail.offer.expect("offer");
        assert_eq!(offer.id, "talent-offer-1");
        assert_eq!(offer.application_id.as_deref(), Some("app1"));
        assert_eq!(offer.application_version, 4);
        assert_eq!(offer.currency, "THB");
        assert_eq!(offer.base_amount_minor, 4500050);
        assert_eq!(offer.start_date, "2026-11-25");
        assert_eq!(offer.expires_on, "2026-12-01");
        assert_eq!(offer.terms, "Twelve-month contract");
        assert_eq!(offer.status, "draft");
        assert_eq!(offer.created_by.as_deref(), Some("user-1"));
        assert_eq!(offer.approved_by, None);
        assert_eq!(offer.accepted_evidence, None);
        assert_eq!(offer.version, 1);
    }

    #[test]
    fn detail_full_fails_closed_on_malformed_offer() {
        let app =
            json!({"id":"a1","job_title":"E","candidate_name":"J","status":"selected","version":4});
        let base = json!({
            "id": "talent-offer-1",
            "application_id": "a1",
            "application_version": 4,
            "currency": "THB",
            "base_amount_minor": 100,
            "start_date": "2026-11-25",
            "expires_on": "2026-12-01",
            "terms": "Twelve-month contract",
            "status": "draft",
            "version": 1
        });
        for patch in [
            json!({"application_id": "other"}),
            json!({"status": "pending"}),
            json!({"currency": "TH"}),
            json!({"currency": "T1B"}),
            json!({"base_amount_minor": -1}),
            json!({"application_version": 0}),
            json!({"version": 0}),
            json!({"start_date": "2026-02-30"}),
            json!({"expires_on": "2026-11-01"}),
            json!({"terms": ""}),
        ] {
            let mut offer = base.clone();
            offer.as_object_mut().expect("object").extend(
                patch
                    .as_object()
                    .expect("object")
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone())),
            );
            let data = json!({"application": app, "offer": offer});
            assert!(detail_full(&data).is_err(), "data: {data}");
        }
        let data = json!({"application": app, "offer": "draft"});
        assert!(detail_full(&data).is_err(), "data: {data}");
    }

    #[test]
    fn offer_bodies_match_owner_contract() {
        let body: Value = serde_json::from_str(
            &offer_body(
                "app1",
                4,
                " thb ",
                " 45000.50 ",
                "2026-11-25",
                "2026-12-01",
                "  Twelve-month contract  ",
            )
            .expect("body"),
        )
        .expect("json");
        assert_eq!(body["applicationId"], "app1");
        assert_eq!(body["applicationVersion"], 4);
        assert_eq!(body["currency"], "THB");
        assert_eq!(body["baseAmount"], "45000.50");
        assert_eq!(body["startDate"], "2026-11-25");
        assert_eq!(body["expiresOn"], "2026-12-01");
        assert_eq!(body["terms"], "Twelve-month contract");
        assert!(
            offer_body(
                "app1",
                0,
                "THB",
                "1.00",
                "2026-11-25",
                "2026-12-01",
                "Valid terms"
            )
            .is_err()
        );
        assert!(
            offer_body(
                "app1",
                1,
                "TH",
                "1.00",
                "2026-11-25",
                "2026-12-01",
                "Valid terms"
            )
            .is_err()
        );
        assert!(
            offer_body(
                "app1",
                1,
                "T1B",
                "1.00",
                "2026-11-25",
                "2026-12-01",
                "Valid terms"
            )
            .is_err()
        );
        assert!(
            offer_body(
                "app1",
                1,
                "THB",
                "45.005",
                "2026-11-25",
                "2026-12-01",
                "Valid terms"
            )
            .is_err()
        );
        assert!(
            offer_body(
                "app1",
                1,
                "THB",
                "-5",
                "2026-11-25",
                "2026-12-01",
                "Valid terms"
            )
            .is_err()
        );
        assert!(
            offer_body(
                "app1",
                1,
                "THB",
                "90000000000000.01",
                "2026-11-25",
                "2026-12-01",
                "Valid terms"
            )
            .is_err()
        );
        assert!(
            offer_body(
                "app1",
                1,
                "THB",
                "1.00",
                "2026-02-30",
                "2026-12-01",
                "Valid terms"
            )
            .is_err()
        );
        assert!(
            offer_body(
                "app1",
                1,
                "THB",
                "1.00",
                "2026-12-01",
                "2026-11-25",
                "Valid terms"
            )
            .is_err()
        );
        assert!(offer_body("app1", 1, "THB", "1.00", "2026-11-25", "2026-12-01", "no").is_err());
        let body: Value = serde_json::from_str(
            &offer_change_body(OfferAction::Send, 2, "  Send the approved offer  ", None)
                .expect("body"),
        )
        .expect("json");
        assert_eq!(body["action"], "send");
        assert_eq!(body["expectedVersion"], 2);
        assert_eq!(body["reason"], "Send the approved offer");
        assert!(body.get("acceptanceEvidence").is_none());
        let body: Value = serde_json::from_str(
            &offer_change_body(
                OfferAction::Accept,
                3,
                "Candidate accepted by signed letter",
                Some("  Signed letter received  "),
            )
            .expect("body"),
        )
        .expect("json");
        assert_eq!(body["action"], "accept-offer");
        assert_eq!(body["acceptanceEvidence"], "Signed letter received");
        assert!(offer_change_body(OfferAction::Accept, 3, "Valid reason", None).is_err());
        assert!(offer_change_body(OfferAction::Accept, 3, "Valid reason", Some("no")).is_err());
        assert!(
            offer_change_body(
                OfferAction::Approve,
                1,
                "Valid reason",
                Some("Some evidence")
            )
            .is_err()
        );
        assert!(offer_change_body(OfferAction::Send, 0, "Valid reason", None).is_err());
        assert!(offer_change_body(OfferAction::Send, 1, "no", None).is_err());
    }

    #[test]
    fn offer_receipts_are_id_checked() {
        let created = offer_create_receipt_of(
            &json!({"id":"talent-offer-k1","status":"draft","version":1}),
            "k1",
        )
        .expect("create receipt");
        assert_eq!(created.version, 1);
        assert_eq!(created.handoff_id, None);
        assert!(
            offer_create_receipt_of(
                &json!({"id":"talent-offer-other","status":"draft","version":1}),
                "k1"
            )
            .is_err()
        );
        assert!(
            offer_create_receipt_of(
                &json!({"id":"talent-offer-k1","status":"approved","version":1}),
                "k1"
            )
            .is_err()
        );
        assert!(
            offer_create_receipt_of(
                &json!({"id":"talent-offer-k1","status":"draft","version":1,"handoffId":"talent-hire-k1"}),
                "k1"
            )
            .is_err()
        );
        let sent = offer_change_receipt_of(
            &json!({"id":"talent-offer-1","status":"sent","version":3}),
            "talent-offer-1",
            OfferAction::Send,
            2,
        )
        .expect("change receipt");
        assert_eq!(sent.status, "sent");
        let accepted = offer_change_receipt_of(
            &json!({"id":"talent-offer-1","status":"accepted","version":4,"handoffId":"talent-hire-k2"}),
            "talent-offer-1",
            OfferAction::Accept,
            3,
        )
        .expect("accept receipt");
        assert_eq!(accepted.handoff_id.as_deref(), Some("talent-hire-k2"));
        assert!(
            offer_change_receipt_of(
                &json!({"id":"talent-offer-1","status":"accepted","version":4}),
                "talent-offer-1",
                OfferAction::Accept,
                3
            )
            .is_err()
        );
        assert!(
            offer_change_receipt_of(
                &json!({"id":"talent-offer-1","status":"sent","version":2}),
                "talent-offer-1",
                OfferAction::Send,
                2
            )
            .is_err()
        );
        assert!(
            offer_change_receipt_of(
                &json!({"id":"talent-offer-2","status":"sent","version":3}),
                "talent-offer-1",
                OfferAction::Send,
                2
            )
            .is_err()
        );
    }

    #[test]
    fn privacy_view_parses_actions_history_and_purchase() {
        let data = json!({
            "candidate": {"id": "cand1", "status": "active", "version": 3, "retentionUntil": "2028-01-01", "privacyHold": true},
            "actions": {"hold": false, "release": true, "withdraw": true, "erase": false},
            "history": [
                {"id": "ev1", "action": "hold", "candidateVersion": 1, "createdAt": 100},
                {"id": "ev2", "action": "withdraw", "candidate_version": 2, "created_at": 200}
            ],
            "purchase": {"newWork": true, "settleExisting": false, "history": true, "revision": "r9"}
        });
        let view = privacy_of(&data, "cand1").expect("privacy view");
        assert_eq!(view.status, "active");
        assert_eq!(view.version, 3);
        assert_eq!(view.retention_until, "2028-01-01");
        assert!(view.privacy_hold);
        assert_eq!(view.can_hold, Some(false));
        assert_eq!(view.can_release, Some(true));
        assert_eq!(view.can_withdraw, Some(true));
        assert_eq!(view.can_erase, Some(false));
        assert_eq!(view.history.len(), 2);
        assert_eq!(view.history[1].action, "withdraw");
        assert_eq!(view.history[1].candidate_version, 2);
        let purchase = view.purchase.expect("purchase");
        assert!(purchase.new_work && purchase.history && !purchase.settle_existing);
        assert_eq!(purchase.revision, "r9");
        let bare = privacy_of(
            &json!({"candidate": {"id": "cand1", "status": "erased", "version": 5, "retentionUntil": "2028-01-01", "privacyHold": false}}),
            "cand1",
        )
        .expect("bare privacy view");
        assert_eq!(bare.can_hold, None);
        assert!(bare.history.is_empty());
        assert_eq!(bare.purchase, None);
    }

    #[test]
    fn privacy_view_fails_closed_on_malformed_payloads() {
        let base = json!({
            "candidate": {"id": "cand1", "status": "active", "version": 3, "retentionUntil": "2028-01-01", "privacyHold": false},
            "actions": {"hold": true, "release": false, "withdraw": true, "erase": false},
            "history": []
        });
        for data in [
            json!({"actions": {}}),
            json!({"candidate": null}),
            json!({"candidate": {"id": "cand1", "status": "pending", "version": 3, "retentionUntil": "2028-01-01", "privacyHold": false}}),
            json!({"candidate": {"id": "cand1", "status": "active", "version": 0, "retentionUntil": "2028-01-01", "privacyHold": false}}),
            json!({"candidate": {"id": "cand1", "status": "active", "version": 3, "retentionUntil": "2028-13-01", "privacyHold": false}}),
            json!({"candidate": {"id": "cand1", "status": "active", "version": 3, "retentionUntil": "2028-01-01", "privacyHold": "no"}}),
            json!({"candidate": {"id": "cand2", "status": "active", "version": 3, "retentionUntil": "2028-01-01", "privacyHold": false}}),
        ] {
            assert!(privacy_of(&data, "cand1").is_err(), "data: {data}");
        }
        let mut patched = base.clone();
        patched["actions"]["hold"] = json!("yes");
        assert!(privacy_of(&patched, "cand1").is_err());
        let mut patched = base.clone();
        patched["history"] = json!([{"id": "e1", "action": "hold", "candidateVersion": 2, "createdAt": 1}, {"id": "e2", "action": "release", "candidateVersion": 2, "createdAt": 2}]);
        assert!(privacy_of(&patched, "cand1").is_err());
        let mut patched = base.clone();
        patched["history"] = json!([{"id": "e1", "action": "freeze", "candidateVersion": 1, "createdAt": 1}]);
        assert!(privacy_of(&patched, "cand1").is_err());
        let mut patched = base.clone();
        patched["history"] = json!([{"id": "e1", "action": "hold", "candidateVersion": 1, "createdAt": -1}]);
        assert!(privacy_of(&patched, "cand1").is_err());
        let mut patched = base.clone();
        patched["purchase"] = json!({"newWork": true, "settleExisting": true, "history": true});
        assert!(privacy_of(&patched, "cand1").is_err());
        let mut patched = base.clone();
        patched["purchase"] = json!("full");
        assert!(privacy_of(&patched, "cand1").is_err());
    }

    #[test]
    fn privacy_change_body_matches_owner_contract() {
        for (action, wire) in [
            (PrivacyAction::Hold, "hold"),
            (PrivacyAction::Release, "release"),
            (PrivacyAction::Withdraw, "withdraw"),
            (PrivacyAction::Erase, "erase"),
        ] {
            let body: Value =
                serde_json::from_str(&privacy_change_body(action, 3, "  Independent privacy review  ").expect("body"))
                    .expect("json");
            assert_eq!(body["action"], wire);
            assert_eq!(body["expectedVersion"], 3);
            assert_eq!(body["reason"], "Independent privacy review");
        }
        assert!(privacy_change_body(PrivacyAction::Hold, 0, "Independent privacy review").is_err());
        assert!(privacy_change_body(PrivacyAction::Hold, 1, "short").is_err());
        assert!(privacy_change_body(PrivacyAction::Hold, 1, "1234567").is_err());
        assert!(privacy_change_body(PrivacyAction::Erase, 1, &"x".repeat(2001)).is_err());
        assert!(privacy_change_body(PrivacyAction::Erase, 1, &"x".repeat(2000)).is_ok());
    }

    #[test]
    fn privacy_receipt_checks_status_hold_and_version() {
        let held = privacy_receipt_of(
            &json!({"id": "cand1", "status": "withdrawn", "version": 4, "privacyHold": true}),
            "cand1",
            PrivacyAction::Hold,
            3,
        )
        .expect("hold receipt");
        assert_eq!(held.privacy_hold, Some(true));
        let erased = privacy_receipt_of(
            &json!({"id": "cand1", "status": "erased", "version": 4, "privacyHold": false}),
            "cand1",
            PrivacyAction::Erase,
            3,
        )
        .expect("erase receipt");
        assert_eq!(erased.status, "erased");
        for (row, action) in [
            (json!({"id": "cand1", "status": "active", "version": 4, "privacyHold": false}), PrivacyAction::Hold),
            (json!({"id": "cand1", "status": "erased", "version": 4, "privacyHold": true}), PrivacyAction::Release),
            (json!({"id": "cand1", "status": "active", "version": 4, "privacyHold": true}), PrivacyAction::Withdraw),
            (json!({"id": "cand1", "status": "erased", "version": 4, "privacyHold": true}), PrivacyAction::Erase),
            (json!({"id": "cand1", "status": "withdrawn", "version": 4}), PrivacyAction::Withdraw),
            (json!({"id": "cand1", "status": "withdrawn", "version": 3, "privacyHold": true}), PrivacyAction::Withdraw),
            (json!({"id": "cand2", "status": "withdrawn", "version": 4, "privacyHold": true}), PrivacyAction::Withdraw),
            (json!({"id": "cand1", "status": "withdrawn", "version": 4, "privacyHold": "yes"}), PrivacyAction::Withdraw),
        ] {
            assert!(
                matches!(
                    privacy_receipt_of(&row, "cand1", action, 3),
                    Err(RecruitError::Unavailable(_))
                ),
                "row: {row} action: {action:?}"
            );
        }
    }

    #[test]
    fn candidate_body_matches_create_contract() {
        let body = candidate_body(
            "  Jane Doe  ",
            " Jane@Example.Test ",
            Some(" 081-234-5678 "),
            "Consented at the careers fair.",
            "2028-01-01",
        )
        .expect("candidate body");
        let parsed: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(parsed["legalName"], "Jane Doe");
        assert_eq!(parsed["email"], "Jane@Example.Test");
        assert_eq!(parsed["phone"], "081-234-5678");
        assert_eq!(parsed["consentEvidence"], "Consented at the careers fair.");
        assert_eq!(parsed["retentionUntil"], "2028-01-01");
        let bare = candidate_body(
            "Jane Doe",
            "jane@example.test",
            Some("   "),
            "Consented at the careers fair.",
            "2028-01-01",
        )
        .expect("bare candidate body");
        let parsed: Value = serde_json::from_str(&bare).expect("json");
        assert!(parsed.get("phone").is_none());
        let long_phone = "x".repeat(61);
        for (name, email, phone, consent, retention) in [
            ("J", "jane@example.test", None, "Consented at the fair.", "2028-01-01"),
            ("Jane Doe", "jane@example", None, "Consented at the fair.", "2028-01-01"),
            ("Jane Doe", "jane@@example.test", None, "Consented at the fair.", "2028-01-01"),
            ("Jane Doe", ".jane@example.test", None, "Consented at the fair.", "2028-01-01"),
            ("Jane Doe", "jane@example.test", Some(long_phone.as_str()), "Consented at the fair.", "2028-01-01"),
            ("Jane Doe", "jane@example.test", None, "ab", "2028-01-01"),
            ("Jane Doe", "jane@example.test", None, "Consented at the fair.", "2028-02-30"),
        ] {
            assert!(
                matches!(
                    candidate_body(name, email, phone, consent, retention),
                    Err(RecruitError::Invalid(_))
                ),
                "{name} {email} {retention}"
            );
        }
        let receipt = candidate_receipt_of(
            &json!({"id": "talent-candidate-key1", "status": "active", "version": 1}),
            "key1",
        )
        .expect("candidate receipt");
        assert_eq!(receipt.status, "active");
        for row in [
            json!({"id": "talent-candidate-other", "status": "active", "version": 1}),
            json!({"id": "talent-candidate-key1", "status": "withdrawn", "version": 1}),
            json!({"id": "talent-candidate-key1", "status": "active", "version": 2}),
        ] {
            assert!(matches!(
                candidate_receipt_of(&row, "key1"),
                Err(RecruitError::Unavailable(_))
            ));
        }
    }

    #[test]
    fn application_create_body_and_receipt_match_contract() {
        let body = application_create_body("req1", 2, "cand1", "user-1").expect("body");
        let parsed: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(parsed["requisitionId"], "req1");
        assert_eq!(parsed["requisitionVersion"], 2);
        assert_eq!(parsed["candidateId"], "cand1");
        assert_eq!(parsed["ownerId"], "user-1");
        let long_id = "r".repeat(201);
        for (req, version, cand, owner) in [
            ("", 1, "cand1", "user-1"),
            ("req1", 0, "cand1", "user-1"),
            ("req1", 1, "", "user-1"),
            ("req1", 1, "cand1", ""),
            (long_id.as_str(), 1, "cand1", "user-1"),
        ] {
            assert!(
                matches!(
                    application_create_body(req, version, cand, owner),
                    Err(RecruitError::Invalid(_))
                ),
                "{req} {cand} {owner}"
            );
        }
        let receipt = application_create_receipt_of(
            &json!({"id": "talent-application-key1", "status": "applied", "version": 1}),
            "key1",
        )
        .expect("application receipt");
        assert_eq!(receipt.status, "applied");
        for row in [
            json!({"id": "talent-application-other", "status": "applied", "version": 1}),
            json!({"id": "talent-application-key1", "status": "interview", "version": 1}),
            json!({"id": "talent-application-key1", "status": "applied", "version": 2}),
        ] {
            assert!(matches!(
                application_create_receipt_of(&row, "key1"),
                Err(RecruitError::Unavailable(_))
            ));
        }
    }

    #[test]
    fn workspace_parses_lists_write_and_purchases() {
        let data = json!({
            "requisitions": [
                {"id": "req1", "job_title": "Engineer", "openings": 3, "target_start_date": "2027-01-15", "status": "open", "version": 2}
            ],
            "candidates": [
                {"id": "cand1", "legal_name": "Jane Doe", "email": "jane@example.test", "phone": null, "retention_until": "2028-01-01", "status": "active", "version": 1, "updated_at": 5},
                {"id": "cand2", "legal_name": "John Smith", "email": "john@example.test", "phone": "081", "retention_until": "2028-01-01", "status": "withdrawn", "version": 3, "updated_at": 6}
            ],
            "people": [{"id": "user-1", "name": "Recruiter One"}],
            "actorId": "user-1",
            "canReview": true,
            "canWrite": true,
            "purchases": {
                "recruit.candidates": {"newWork": true, "settleExisting": false, "history": true, "revision": "r1"},
                "recruit.applications": {"newWork": false, "settleExisting": true, "history": true, "revision": "r2"}
            }
        });
        let workspace = workspace_of(&data).expect("workspace");
        assert_eq!(workspace.requisitions.len(), 1);
        assert_eq!(workspace.candidates.len(), 2);
        assert_eq!(workspace.candidates[0].name, "Jane Doe");
        assert_eq!(workspace.candidates[0].email, "jane@example.test");
        assert_eq!(workspace.candidates[0].phone, None);
        assert_eq!(workspace.candidates[0].retention_until, "2028-01-01");
        assert_eq!(workspace.candidates[0].updated_at, 5);
        assert_eq!(workspace.candidates[1].status, "withdrawn");
        assert_eq!(workspace.candidates[1].phone.as_deref(), Some("081"));
        assert_eq!(workspace.people.len(), 1);
        assert_eq!(workspace.people[0].name, "Recruiter One");
        assert_eq!(workspace.can_write, Some(true));
        assert!(workspace.purchases_present);
        assert!(workspace.candidate_new_work);
        assert!(!workspace.application_new_work);
        let bare = json!({
            "requisitions": [],
            "candidates": [],
            "people": [],
            "canWrite": false
        });
        let workspace = workspace_of(&bare).expect("bare workspace");
        assert_eq!(workspace.can_write, Some(false));
        assert!(!workspace.purchases_present);
        for bad in [
            json!({"requisitions": [], "candidates": [{"id": "c1", "legal_name": "Jane", "status": "pending", "version": 1}], "people": []}),
            json!({"requisitions": [], "candidates": [], "people": [], "canWrite": "yes"}),
            json!({"requisitions": [], "candidates": [], "people": [], "purchases": {"recruit.unknown": {"newWork": true, "settleExisting": true, "history": true, "revision": "r"}}}),
            json!({"requisitions": [], "candidates": [], "people": [], "purchases": {"recruit.candidates": {"newWork": true}}}),
        ] {
            assert!(
                matches!(workspace_of(&bad), Err(RecruitError::Unavailable(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn http_workspace_entry_maps_denied_and_failure_closed() {
        let port = |status: u16, body: &str| {
            HttpRecruitPort::new("https://example.test", "acme", Vec::new(), Rec::new(status, body))
        };
        assert_eq!(
            run(port(401, r#"{"error":{"code":"UNAUTHENTICATED","message":"sign in"}}"#).get_workspace())
                .expect_err("signed-out workspace entry must fail"),
            RecruitError::Unauthorized
        );
        assert_eq!(
            run(port(403, r#"{"error":{"code":"TALENT_PRIVACY_FORBIDDEN","message":"denied"}}"#).get_workspace())
                .expect_err("non-reviewer workspace entry must fail"),
            RecruitError::Forbidden
        );
        assert_eq!(
            run(port(503, r#"{"error":{"code":"TALENT_WORKSPACE_SOURCE_INVALID","message":"down"}}"#).get_workspace())
                .expect_err("failed workspace entry must fail"),
            RecruitError::Unavailable("down".to_owned())
        );
        let bad = json!({"data": {"requisitions": [], "candidates": [{"id": "c1", "legal_name": "Jane", "status": "pending", "version": 1}], "people": []}});
        assert!(matches!(
            run(port(200, &bad.to_string()).get_workspace()),
            Err(RecruitError::Unavailable(_))
        ));
        let rec = Rec::new(
            200,
            r#"{"data":{"requisitions":[],"candidates":[],"applications":[],"people":[],"actorId":"u1","canReview":true,"canWrite":false}}"#,
        );
        let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), rec.clone());
        let workspace = run(port.get_workspace()).expect("workspace entry");
        assert!(workspace.candidates.is_empty());
        assert_eq!(workspace.can_write, Some(false));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "https://example.test/api/v1/holdings/acme/talent/workspace"
        );
    }

    #[test]
    fn hire_handoff_queue_row_parses_owner_facts() {
        let row = json!({
            "id": "hire1", "offer_id": "offer1", "application_id": "app1",
            "candidate_id": "cand1", "candidate_version": 3, "offer_version": 4,
            "currency": "thb", "base_amount_minor": 6500000,
            "start_date": "2027-03-01", "job_title": "Engineer",
            "legal_name": "Jane Doe", "candidate_status": "accepted",
            "consumed": false, "created_at": 42
        });
        let parsed = hire_handoff_queue_row_of(&row).expect("queue row");
        assert_eq!(parsed.id, "hire1");
        assert_eq!(parsed.currency, "THB");
        assert_eq!(parsed.base_amount_minor, 6500000);
        assert!(!parsed.consumed);
        for bad in [
            json!({"id": "hire1", "offer_id": "offer1", "application_id": "app1", "candidate_id": "cand1", "candidate_version": 0, "offer_version": 4, "currency": "THB", "base_amount_minor": 1, "start_date": "2027-03-01", "job_title": "Engineer", "legal_name": "Jane Doe", "candidate_status": "accepted", "consumed": false, "created_at": 42}),
            json!({"id": "hire1", "offer_id": "offer1", "application_id": "app1", "candidate_id": "cand1", "candidate_version": 3, "offer_version": 4, "currency": "THB", "base_amount_minor": -1, "start_date": "2027-03-01", "job_title": "Engineer", "legal_name": "Jane Doe", "candidate_status": "accepted", "consumed": false, "created_at": 42}),
            json!({"id": "hire1", "offer_id": "offer1", "application_id": "app1", "candidate_id": "cand1", "candidate_version": 3, "offer_version": 4, "currency": "THB", "base_amount_minor": 1, "start_date": "2027-13-01", "job_title": "Engineer", "legal_name": "Jane Doe", "candidate_status": "accepted", "consumed": false, "created_at": 42}),
            json!({"id": "hire1", "offer_id": "offer1", "application_id": "app1", "candidate_id": "cand1", "candidate_version": 3, "offer_version": 4, "currency": "THB", "base_amount_minor": 1, "start_date": "2027-03-01", "job_title": "Engineer", "legal_name": "Jane Doe", "candidate_status": "accepted", "consumed": "no", "created_at": 42}),
        ] {
            assert_eq!(hire_handoff_queue_row_of(&bad), None, "{bad}");
        }
    }

    #[test]
    fn hire_handoff_detail_parses_and_fails_closed() {
        let data = json!({"handoff": {
            "id": "hire1", "company_id": "co1", "branch_id": "br1",
            "department_id": null, "offer_id": "offer1", "offer_version": 4,
            "offer_status": "accepted", "source_offer_version": 4,
            "application_id": "app1", "candidate_id": "cand1",
            "candidate_version": 3, "candidate_status": "active",
            "retention_until": "2028-03-01", "legal_name": "Jane Doe",
            "email": "jane.doe@example.com", "phone": null,
            "consent_evidence": "consent-form-1",
            "accepted_evidence": "signed-offer-1", "currency": "THB",
            "base_amount_minor": 6500000, "start_date": "2027-03-01",
            "job_title": "Engineer", "status": "open", "created_at": 42
        }});
        let parsed = hire_handoff_detail_of(&data, "hire1").expect("handoff detail");
        assert_eq!(parsed.legal_name, "Jane Doe");
        assert_eq!(parsed.offer_version, 4);
        assert_eq!(parsed.department_id, None);
        let mut mismatch = data.clone();
        mismatch["handoff"]["source_offer_version"] = json!(3);
        assert!(matches!(
            hire_handoff_detail_of(&mismatch, "hire1"),
            Err(RecruitError::Unavailable(_))
        ));
        let mut wrong_id = data.clone();
        wrong_id["handoff"]["id"] = json!("hire2");
        assert!(matches!(
            hire_handoff_detail_of(&wrong_id, "hire1"),
            Err(RecruitError::Unavailable(_))
        ));
        let mut bad_status = data.clone();
        bad_status["handoff"]["candidate_status"] = json!("accepted");
        assert!(matches!(
            hire_handoff_detail_of(&bad_status, "hire1"),
            Err(RecruitError::Unavailable(_))
        ));
        let mut withdrawn = data.clone();
        withdrawn["handoff"]["candidate_status"] = json!("withdrawn");
        assert_eq!(
            hire_handoff_detail_of(&withdrawn, "hire1")
                .expect("withdrawn detail")
                .candidate_status,
            "withdrawn"
        );
        let mut unaccepted = data.clone();
        unaccepted["handoff"]["offer_status"] = json!("approved");
        assert!(matches!(
            hire_handoff_detail_of(&unaccepted, "hire1"),
            Err(RecruitError::Unavailable(_))
        ));
        assert!(matches!(
            hire_handoff_detail_of(&json!({}), "hire1"),
            Err(RecruitError::Unavailable(_))
        ));
    }

    #[test]
    fn erased_candidate_and_handoff_rows_do_not_retain_raw_contact() {
        let candidate = candidate_of(&json!({
            "id": "cand1", "legal_name": "Jane Doe",
            "email": "jane.doe@example.com", "phone": "081-555-0100",
            "retention_until": "2028-01-01", "status": "erased",
            "version": 3, "updated_at": 5
        }))
        .expect("erased candidate");
        assert_eq!(candidate.name, ERASED_CANDIDATE_LABEL);
        assert_eq!(candidate.email, "");
        assert_eq!(candidate.phone, None);

        let queue = hire_handoff_queue_row_of(&json!({
            "id": "hire1", "offer_id": "offer1", "application_id": "app1",
            "candidate_id": "cand1", "candidate_version": 3, "offer_version": 4,
            "currency": "THB", "base_amount_minor": 1,
            "start_date": "2027-03-01", "job_title": "Engineer",
            "legal_name": "Jane Doe", "candidate_status": "erased",
            "consumed": false, "created_at": 42
        }))
        .expect("erased queue row");
        assert_eq!(queue.legal_name, ERASED_CANDIDATE_LABEL);
        assert_eq!(queue.candidate_status, "erased");

        let mut data = json!({"handoff": {
            "id": "hire1", "company_id": "co1", "branch_id": "br1",
            "department_id": null, "offer_id": "offer1", "offer_version": 4,
            "offer_status": "approved", "source_offer_version": 3,
            "application_id": "app1", "candidate_id": "cand1",
            "candidate_version": 3, "candidate_status": "erased",
            "retention_until": "2028-03-01", "legal_name": "Jane Doe",
            "email": "jane.doe@example.com", "phone": "081-555-0100",
            "consent_evidence": "consent-form-1",
            "accepted_evidence": null, "currency": "THB",
            "base_amount_minor": 6500000, "start_date": "2027-03-01",
            "job_title": "Engineer", "status": "open", "created_at": 42
        }});
        let parsed = hire_handoff_detail_of(&data, "hire1").expect("erased detail");
        assert_eq!(parsed.legal_name, ERASED_CANDIDATE_LABEL);
        assert_eq!(parsed.email, "");
        assert_eq!(parsed.phone, None);
        assert_eq!(parsed.base_amount_minor, 6500000);

        data["handoff"]["candidate_status"] = json!("active");
        assert!(matches!(
            hire_handoff_detail_of(&data, "hire1"),
            Err(RecruitError::Unavailable(_))
        ));
    }

    #[test]
    fn document_context_parses_candidate_and_purchase_facts() {
        let data = json!({
            "application": {
                "id": "app1", "candidate_id": "cand1", "candidate_version": 3,
                "candidate_name": "Jane Doe", "job_title": "Engineer", "status": "selected"
            },
            "canManageDocuments": true,
            "canReadDocuments": true,
            "offerDocumentsEditable": false,
            "purchases": {
                "recruit.candidates": {"newWork": true, "settleExisting": false, "history": true, "revision": "r1"},
                "recruit.offers": {"newWork": false, "settleExisting": true, "history": true, "revision": "r2"}
            }
        });
        let ctx = document_context_of(&data).expect("document context");
        assert_eq!(ctx.candidate_id.as_deref(), Some("cand1"));
        assert_eq!(ctx.candidate_version, Some(3));
        assert_eq!(ctx.can_manage_documents, Some(true));
        assert_eq!(ctx.can_read_documents, Some(true));
        assert_eq!(ctx.offer_documents_editable, Some(false));
        assert_eq!(ctx.candidate_settle_existing, Some(false));
        assert_eq!(ctx.offer_settle_existing, Some(true));
        let bare = document_context_of(&json!({
            "application": {"id": "app1", "candidate_id": "cand1", "candidate_version": 3},
            "purchases": null
        }))
        .expect("bare context");
        assert_eq!(bare.can_manage_documents, None);
        assert_eq!(bare.can_read_documents, None);
        assert_eq!(bare.candidate_settle_existing, None);
        assert_eq!(bare.offer_settle_existing, None);
        let mut bad = data.clone();
        bad["purchases"]["recruit.unknown"] =
            json!({"newWork": true, "settleExisting": true, "history": true, "revision": "r"});
        assert!(matches!(
            document_context_of(&bad),
            Err(RecruitError::Unavailable(_))
        ));
        let mut bad_version = data.clone();
        bad_version["application"]["candidate_version"] = json!(0);
        assert!(matches!(
            document_context_of(&bad_version),
            Err(RecruitError::Unavailable(_))
        ));
        let mut bad_flag = data.clone();
        bad_flag["canManageDocuments"] = json!("yes");
        assert!(matches!(
            document_context_of(&bad_flag),
            Err(RecruitError::Unavailable(_))
        ));
    }

    #[test]
    fn detail_parses_purchases_and_rejects_malformed() {
        let data = json!({
            "application": {"id": "app1", "job_title": "Engineer", "candidate_name": "Jane Doe", "status": "interview", "version": 4},
            "canWrite": true,
            "canReview": true,
            "actorId": "user-1",
            "owners": [],
            "history": [],
            "purchases": {
                "recruit.applications": {"newWork": false, "settleExisting": true, "history": true, "revision": "r2"},
                "recruit.offers": {"newWork": true, "settleExisting": false, "history": false, "revision": "r3"}
            }
        });
        let detail = detail_full(&data).expect("detail");
        let buys = detail.purchases.expect("purchases");
        assert_eq!(buys.len(), 2);
        let apps = buys.get("recruit.applications").expect("applications");
        assert!(!apps.new_work && apps.settle_existing && apps.history);
        assert_eq!(apps.revision, "r2");
        let offers = buys.get("recruit.offers").expect("offers");
        assert!(offers.new_work && !offers.settle_existing);
        let mut bare = data.clone();
        bare["purchases"] = Value::Null;
        assert!(detail_full(&bare).expect("bare detail").purchases.is_none());
        let mut bad = data.clone();
        bad["purchases"]["recruit.unknown"] =
            json!({"newWork": true, "settleExisting": true, "history": true, "revision": "r"});
        assert!(matches!(
            detail_full(&bad),
            Err(RecruitError::Unavailable(_))
        ));
        let mut bad_flag = data.clone();
        bad_flag["purchases"]["recruit.offers"]["newWork"] = json!("yes");
        assert!(matches!(
            detail_full(&bad_flag),
            Err(RecruitError::Unavailable(_))
        ));
    }

    #[test]
    fn document_page_parses_sets_and_rejects_mismatch() {
        let data = json!([{
            "id": "set1", "state": "draft", "targetType": "talent_candidate",
            "targetId": "cand1", "componentKind": "record", "purposeKey": "cv",
            "expectedTargetVersion": 3, "requiredCount": 0,
            "links": [{
                "id": "link1", "filename": "cv.pdf", "mediaType": "application/pdf",
                "bytes": 2048, "sourceState": "available", "linkState": "draft",
                "previewAvailable": true, "createdAt": 1, "expiresAt": 2
            }]
        }]);
        let page = document_page_of(&data, "talent_candidate", "cand1", "cv", 3)
            .expect("document page");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "set1");
        assert_eq!(page.items[0].links[0].filename, "cv.pdf");
        assert!(matches!(
            document_page_of(&data, "talent_candidate", "cand1", "portfolio", 3),
            Err(RecruitError::Unavailable(_))
        ));
        assert!(matches!(
            document_page_of(&data, "talent_candidate", "cand2", "cv", 3),
            Err(RecruitError::Unavailable(_))
        ));
        assert!(matches!(
            document_page_of(&data, "talent_offer", "cand1", "cv", 3),
            Err(RecruitError::Unavailable(_))
        ));
        assert!(matches!(
            document_page_of(&json!({}), "talent_candidate", "cand1", "cv", 3),
            Err(RecruitError::Unavailable(_))
        ));
        let mut dup = data.clone();
        dup.as_array_mut().unwrap().push(data[0].clone());
        assert!(matches!(
            document_page_of(&dup, "talent_candidate", "cand1", "cv", 3),
            Err(RecruitError::Unavailable(_))
        ));
    }

    #[test]
    fn upload_validation_matches_server_document_policy() {
        assert_eq!(
            upload_media_type("CV.PDF", None).as_deref(),
            Some("application/pdf")
        );
        assert_eq!(
            upload_media_type("photo.heic", Some("image/heic")).as_deref(),
            Some("image/heic")
        );
        assert_eq!(upload_media_type("notes.txt", None), None);
        assert_eq!(upload_media_type("cv.pdf", Some("text/plain")).as_deref(), Some("application/pdf"));
        let file = UploadFile::new(
            "cv.pdf".to_owned(),
            "application/pdf".to_owned(),
            vec![1],
        )
        .expect("upload file");
        assert!(upload_file_ok(&file));
        let empty = UploadFile {
            bytes: std::sync::Arc::new(Vec::new()),
            ..file.clone()
        };
        assert!(!upload_file_ok(&empty));
        let wrong_type = UploadFile {
            media_type: "text/plain".to_owned(),
            ..file.clone()
        };
        assert!(!upload_file_ok(&wrong_type));
        assert_eq!(
            upload_media_type("photo.png", Some("application/pdf")).as_deref(),
            Some("application/pdf")
        );
    }

    fn hire_workspace_body() -> Value {
        json!({
            "companyId": "co1",
            "handoff": {
                "id": "hand-1", "applicationId": "app1", "offerVersion": 4,
                "candidateVersion": 3, "legalName": "Jane Doe",
                "email": "jane.doe@example.com", "jobTitle": "Engineer",
                "currency": "THB", "baseAmountMinor": 6500000, "startDate": "2027-03-01"
            },
            "receipt": null,
            "payGroups": [{"id": "pg-1", "name": "Monthly", "currency": "THB", "frequency": "monthly"}],
            "people": [{"id": "person-1", "legalName": "Jane Doe", "version": 2, "status": "active", "mergedIntoId": null}],
            "canConsume": true,
            "canCreatePayGroup": false,
            "purchase": {"newWork": true, "settleExisting": true, "history": true, "revision": "r1"}
        })
    }

    #[test]
    fn hire_workspace_parses_and_fails_closed() {
        let parsed = hire_workspace_of(&hire_workspace_body(), "hand-1").expect("workspace");
        assert_eq!(parsed.handoff.id, "hand-1");
        assert_eq!(parsed.handoff.offer_version, 4);
        assert_eq!(parsed.handoff.candidate_version, 3);
        assert_eq!(parsed.pay_groups.len(), 1);
        assert_eq!(parsed.people[0].id, "person-1");
        assert!(parsed.can_consume);
        assert_eq!(parsed.can_create_pay_group, Some(false));
        assert!(hire_workspace_of(&hire_workspace_body(), "hand-9").is_none());
        let mut bad = hire_workspace_body();
        bad["payGroups"][0]["currency"] = json!("USD");
        assert!(hire_workspace_of(&bad, "hand-1").is_none());
        let mut bad = hire_workspace_body();
        bad["receipt"] = json!({"id": "r1", "personId": "p1", "engagementId": "e1", "compensationId": "c1", "sourceOfferVersion": 4, "sourceCandidateVersion": 3, "createdAt": 1});
        assert!(hire_workspace_of(&bad, "hand-1").is_none());
        let mut bad = hire_workspace_body();
        bad["canConsume"] = json!("yes");
        assert!(hire_workspace_of(&bad, "hand-1").is_none());
    }

    #[test]
    fn hire_workspace_hides_erased_candidate_contact() {
        let mut body = hire_workspace_body();
        body["handoff"]["candidateStatus"] = json!("erased");
        let parsed = hire_workspace_of(&body, "hand-1").expect("workspace");
        assert_eq!(parsed.handoff.legal_name, ERASED_CANDIDATE_LABEL);
        assert_eq!(parsed.handoff.email, "");
    }

    #[test]
    fn hire_workspace_hides_erased_placeholder_without_status() {
        let mut body = hire_workspace_body();
        body["handoff"]["legalName"] = json!("Erased recruitment contact");
        body["handoff"]["email"] = json!("talent-candidate-1@erased.invalid");
        let parsed = hire_workspace_of(&body, "hand-1").expect("workspace");
        assert_eq!(parsed.handoff.legal_name, ERASED_CANDIDATE_LABEL);
        assert_eq!(parsed.handoff.email, "");
    }

    fn hire_consume_req() -> HireConsume {
        HireConsume {
            handoff_id: "hand-1".to_owned(),
            expected_offer_version: 4,
            expected_candidate_version: 3,
            country_code: "TH".to_owned(),
            pay_group_id: "pg-1".to_owned(),
            reconcile_person_id: Some("person-1".to_owned()),
            expected_person_version: Some(2),
            evidence_ref: "signed offer and HR review".to_owned(),
        }
    }

    fn hire_pay_group_req() -> HirePayGroupCreate {
        HirePayGroupCreate {
            handoff_id: "hand-1".to_owned(),
            expected_offer_version: 4,
            expected_candidate_version: 3,
            name: "Monthly salaries".to_owned(),
            country_code: "th".to_owned(),
            currency: "thb".to_owned(),
            frequency: "monthly".to_owned(),
            timezone: None,
            overtime_multiplier_bps: None,
            proration_method: None,
        }
    }

    #[test]
    fn hire_receipt_parsers_bind_handoff_and_currency() {
        let created = hire_pay_group_created_of(
            &json!({"id": "pg-1", "handoffId": "hand-1", "status": "active", "currency": "THB"}),
            "hand-1",
            "THB",
        )
        .expect("created");
        assert_eq!(created.id, "pg-1");
        assert!(hire_pay_group_created_of(
            &json!({"id": "pg-1", "handoffId": "hand-9", "status": "active", "currency": "THB"}),
            "hand-1",
            "THB",
        )
        .is_none());
        let consumed = hire_consumed_of(
            &json!({"id": "hire-consumption-k1", "handoffId": "hand-1", "personId": "person-1", "engagementId": "eng-1", "compensationId": "comp-1", "status": "consumed", "version": 1, "reconciled": true}),
            "hand-1",
        )
        .expect("consumed");
        assert_eq!(consumed.person_id, "person-1");
        assert!(hire_consumed_of(
            &json!({"id": "x", "handoffId": "hand-1", "personId": "person-1", "engagementId": "eng-1", "compensationId": "comp-1", "status": "consumed", "version": 2, "reconciled": true}),
            "hand-1",
        )
        .is_none());
    }

    #[test]
    fn http_hire_workspace_and_commands_use_people_routes_and_keys() {
        let workspace_rec = Rec::new(200, &json!({"data": hire_workspace_body()}).to_string());
        let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), workspace_rec.clone()).with_context(hire_ctx());
        let found = run(port.get_hire_workspace("hand-1"))
            .expect("workspace read")
            .expect("some workspace");
        assert_eq!(found.handoff.id, "hand-1");
        let calls = workspace_rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.ends_with("/api/v1/holdings/acme/people/hire-handoffs/hand-1/pay-groups"));

        let pay_rec = Rec::new(200, r#"{"data":{"id":"pg-1","handoffId":"hand-1","status":"active","currency":"THB"}}"#);
        let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), pay_rec.clone()).with_context(hire_ctx());
        let created = run(port.create_hire_pay_group(&hire_pay_group_req(), "rec-hire-pay-group-abc123"))
            .expect("pay group create");
        assert_eq!(created.id, "pg-1");
        let calls = pay_rec.calls();
        assert!(calls[0].1.ends_with("/people/hire-handoffs/hand-1/pay-groups"));
        assert!(calls[0].0.contains("\"expectedOfferVersion\":4"));
        assert!(calls[0].0.contains("\"countryCode\":\"TH\""));
        assert!(calls[0].0.contains("\"currency\":\"THB\""));
        assert!(calls[0].2.iter().any(|(name, value)| name.eq_ignore_ascii_case("idempotency-key") && value == "rec-hire-pay-group-abc123"));

        let bad = HirePayGroupCreate {
            frequency: "daily".to_owned(),
            ..hire_pay_group_req()
        };
        let err = run(port.create_hire_pay_group(&bad, "rec-hire-pay-group-abc123"))
            .expect_err("invalid frequency rejected before transport");
        assert!(matches!(err, RecruitError::Invalid(_)));

        let consume_rec = Rec::new(200, r#"{"data":{"id":"hire-consumption-k1","handoffId":"hand-1","personId":"person-1","engagementId":"eng-1","compensationId":"comp-1","status":"consumed","version":1,"reconciled":true}}"#);
        let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), consume_rec.clone()).with_context(hire_ctx());
        let consumed = run(port.consume_hire_handoff(&hire_consume_req(), "rec-hire-consume-abc123"))
            .expect("consume");
        assert_eq!(consumed.engagement_id, "eng-1");
        assert!(consumed.reconciled);
        let calls = consume_rec.calls();
        assert!(calls[0].1.ends_with("/people/hire-handoffs/consume"));
        assert!(calls[0].0.contains("\"reconcilePersonId\":\"person-1\""));
        assert!(calls[0].0.contains("\"expectedPersonVersion\":2"));
        assert!(calls[0].2.iter().any(|(name, value)| name.eq_ignore_ascii_case("idempotency-key") && value == "rec-hire-consume-abc123"));

        let mut bad = hire_consume_req();
        bad.evidence_ref = "short".to_owned();
        let err = run(port.consume_hire_handoff(&bad, "rec-hire-consume-abc123"))
            .expect_err("short evidence rejected before transport");
        assert!(matches!(err, RecruitError::Invalid(_)));
    }

    fn hire_ctx() -> Context {
        Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
    }

    fn hire_detail_body() -> Value {
        json!({"handoff": {
            "id": "hire1", "company_id": "co1", "branch_id": "br1",
            "department_id": null, "offer_id": "offer1", "offer_version": 4,
            "offer_status": "accepted", "source_offer_version": 4,
            "application_id": "app1", "candidate_id": "cand1",
            "candidate_version": 3, "candidate_status": "active",
            "retention_until": "2028-03-01", "legal_name": "Jane Doe",
            "email": "jane.doe@example.com", "phone": null,
            "consent_evidence": "consent-form-1",
            "accepted_evidence": "signed-offer-1", "currency": "THB",
            "base_amount_minor": 6500000, "start_date": "2027-03-01",
            "job_title": "Engineer", "status": "open", "created_at": 42
        }})
    }

    #[test]
    fn http_hire_detail_fails_closed_on_scope_mismatch_and_denial() {
        let mut foreign = hire_detail_body();
        foreign["handoff"]["company_id"] = json!("co2");
        let port = HttpRecruitPort::new(
            "https://example.test",
            "acme",
            Vec::new(),
            Rec::new(200, &json!({"data": foreign}).to_string()),
        )
        .with_context(hire_ctx());
        assert_eq!(
            run(port.get_hire_handoff("hire1")).expect_err("foreign company detail must fail"),
            RecruitError::Unavailable("hire handoff company mismatch".to_owned())
        );
        let port = HttpRecruitPort::new(
            "https://example.test",
            "acme",
            Vec::new(),
            Rec::new(200, &json!({"data": hire_detail_body()}).to_string()),
        )
        .with_context(hire_ctx());
        let detail = run(port.get_hire_handoff("hire1"))
            .expect("scoped detail read")
            .expect("detail present");
        assert_eq!(detail.company_id, "co1");
        let mut wrong_id = hire_detail_body();
        wrong_id["handoff"]["id"] = json!("hire2");
        let port = HttpRecruitPort::new(
            "https://example.test",
            "acme",
            Vec::new(),
            Rec::new(200, &json!({"data": wrong_id}).to_string()),
        )
        .with_context(hire_ctx());
        let err = run(port.get_hire_handoff("hire1")).expect_err("mismatched detail must fail");
        assert!(matches!(err, RecruitError::Unavailable(_)), "{err:?}");
        let port = HttpRecruitPort::new(
            "https://example.test",
            "acme",
            Vec::new(),
            Rec::new(403, r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#),
        )
        .with_context(hire_ctx());
        assert_eq!(
            run(port.get_hire_handoff("hire1")).expect_err("denied detail must fail"),
            RecruitError::Forbidden
        );
        let rec = Rec::new(
            200,
            &json!({"data": hire_detail_body()}).to_string(),
        );
        let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), rec.clone())
            .with_context(hire_ctx());
        for bad_id in ["", " hire1 ", "hire\n1"] {
            assert_eq!(
                run(port.get_hire_handoff(bad_id)).expect_err("invalid handoff id must fail"),
                RecruitError::Invalid("hire handoff id is required".to_owned()),
                "{bad_id:?}"
            );
        }
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_hire_workspace_fails_closed_on_company_mismatch() {
        let mut foreign = hire_workspace_body();
        foreign["companyId"] = json!("co2");
        let port = HttpRecruitPort::new(
            "https://example.test",
            "acme",
            Vec::new(),
            Rec::new(200, &json!({"data": foreign}).to_string()),
        )
        .with_context(hire_ctx());
        assert_eq!(
            run(port.get_hire_workspace("hand-1"))
                .expect_err("foreign company workspace must fail"),
            RecruitError::Unavailable("hire handoff company mismatch".to_owned())
        );
        let port = HttpRecruitPort::new(
            "https://example.test",
            "acme",
            Vec::new(),
            Rec::new(200, &json!({"data": hire_workspace_body()}).to_string()),
        )
        .with_context(hire_ctx());
        let found = run(port.get_hire_workspace("hand-1"))
            .expect("scoped workspace read")
            .expect("workspace present");
        assert_eq!(found.company_id, "co1");
    }

    #[test]
    fn http_hire_workspace_hides_stale_handoff_and_keeps_denial() {
        let port = HttpRecruitPort::new(
            "https://example.test",
            "acme",
            Vec::new(),
            Rec::new(
                404,
                r#"{"error":{"code":"HIRE_HANDOFF_NOT_FOUND","message":"Accepted hire handoff not found."}}"#,
            ),
        )
        .with_context(hire_ctx());
        assert_eq!(
            run(port.get_hire_workspace("hand-1")).expect("stale workspace read hides"),
            None
        );
        let port = HttpRecruitPort::new(
            "https://example.test",
            "acme",
            Vec::new(),
            Rec::new(404, r#"{"error":{"code":"OTHER_NOT_FOUND","message":"missing"}}"#),
        )
        .with_context(hire_ctx());
        assert_eq!(
            run(port.get_hire_workspace("hand-1")).expect_err("foreign 404 code must fail"),
            RecruitError::NotFound
        );
        let port = HttpRecruitPort::new(
            "https://example.test",
            "acme",
            Vec::new(),
            Rec::new(403, r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#),
        )
        .with_context(hire_ctx());
        assert_eq!(
            run(port.get_hire_workspace("hand-1")).expect_err("denied workspace must fail"),
            RecruitError::Forbidden
        );
    }

    #[test]
    fn http_hire_paths_fail_closed_without_context_and_legacy_reads_stay_open() {
        let want = RecruitError::Invalid(
            "Company context is required for hire handoffs.".to_owned(),
        );
        let rec = Rec::new(
            200,
            &json!({"data": hire_detail_body()}).to_string(),
        );
        let port =
            HttpRecruitPort::new("https://example.test", "acme", Vec::new(), rec.clone());
        assert_eq!(
            run(port.get_hire_handoff("hire1"))
                .expect_err("context-free hire detail must fail"),
            want
        );
        assert!(rec.calls().is_empty());
        let rec = Rec::new(
            200,
            &json!({"data": hire_workspace_body()}).to_string(),
        );
        let port =
            HttpRecruitPort::new("https://example.test", "acme", Vec::new(), rec.clone());
        assert_eq!(
            run(port.get_hire_workspace("hand-1"))
                .expect_err("context-free hire workspace must fail"),
            want
        );
        assert!(rec.calls().is_empty());
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"pg-1","handoffId":"hand-1","status":"active","currency":"THB"}}"#,
        );
        let port =
            HttpRecruitPort::new("https://example.test", "acme", Vec::new(), rec.clone());
        assert_eq!(
            run(port.create_hire_pay_group(
                &hire_pay_group_req(),
                "rec-hire-pay-group-abc123",
            ))
            .expect_err("context-free pay group create must fail"),
            want
        );
        assert!(rec.calls().is_empty());
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"hire-consumption-k1","handoffId":"hand-1","personId":"person-1","engagementId":"eng-1","compensationId":"comp-1","status":"consumed","version":1,"reconciled":true}}"#,
        );
        let port =
            HttpRecruitPort::new("https://example.test", "acme", Vec::new(), rec.clone());
        assert_eq!(
            run(port.consume_hire_handoff(
                &hire_consume_req(),
                "rec-hire-consume-abc123",
            ))
            .expect_err("context-free hire consume must fail"),
            want
        );
        assert!(rec.calls().is_empty());
        let rec = Rec::new(200, r#"{"data":{"requisitions":[]}}"#);
        let port =
            HttpRecruitPort::new("https://example.test", "acme", Vec::new(), rec.clone());
        let page = run(port.list_requisitions()).expect("legacy requisition read");
        assert!(page.items.is_empty());
        assert_eq!(rec.calls().len(), 1);
    }

    #[test]
    fn http_hire_queue_read_fails_closed_without_context_and_sends_once_with_it() {
        let want = RecruitError::Invalid(
            "Company context is required for hire handoffs.".to_owned(),
        );
        let rec = Rec::new(200, r#"{"data":{"handoffs":[]}}"#);
        let port =
            HttpRecruitPort::new("https://example.test", "acme", Vec::new(), rec.clone());
        assert_eq!(
            run(port.list_hire_handoffs()).expect_err("context-free hire queue must fail"),
            want
        );
        assert!(rec.calls().is_empty());
        let body = json!({"data": {"handoffs": [{
            "id": "hire1", "offer_id": "offer1", "application_id": "app1",
            "candidate_id": "cand1", "candidate_version": 3, "offer_version": 4,
            "currency": "THB", "base_amount_minor": 6500000,
            "start_date": "2027-03-01", "job_title": "Engineer",
            "legal_name": "Jane Doe", "candidate_status": "accepted",
            "consumed": false, "created_at": 5
        }]}});
        let rec = Rec::new(200, &body.to_string());
        let port =
            HttpRecruitPort::new("https://example.test", "acme", Vec::new(), rec.clone())
                .with_context(hire_ctx());
        let rows = run(port.list_hire_handoffs()).expect("hire queue with context");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "hire1");
        assert!(!rows[0].consumed);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.ends_with("/talent/hire-handoffs"));
        let companies: Vec<&str> = calls[0]
            .2
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
            .map(|(_, value)| value.as_str())
            .collect();
        assert_eq!(companies, ["co1"]);
    }

    #[derive(Clone)]
    struct Script {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
        replies: Arc<Mutex<std::collections::VecDeque<(u16, String)>>>,
    }

    impl Script {
        fn new(replies: Vec<(u16, &str)>) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                replies: Arc::new(Mutex::new(
                    replies
                        .into_iter()
                        .map(|(status, body)| (status, body.to_owned()))
                        .collect(),
                )),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
            self.log.lock().expect("log lock").clone()
        }

        fn next(&self) -> Result<TransportResponse, String> {
            let (status, body) = self
                .replies
                .lock()
                .expect("reply lock")
                .pop_front()
                .expect("scripted reply");
            Ok(TransportResponse { status, body })
        }
    }

    impl Transport for Script {
        fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
            ));
            self.next()
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                format!("POST {body}"),
                url.to_owned(),
                headers.to_vec(),
            ));
            self.next()
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used".to_owned())
        }
    }

    #[derive(Clone)]
    struct PutRec {
        log: Arc<Mutex<Vec<(String, Vec<(String, String)>, Vec<u8>)>>>,
        reply: Arc<(u16, String)>,
    }

    impl PutRec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                reply: Arc::new((status, body.to_owned())),
            }
        }

        fn calls(&self) -> Vec<(String, Vec<(String, String)>, Vec<u8>)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl BytesTransport for PutRec {
        fn put_bytes(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &[u8],
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                url.to_owned(),
                headers.to_vec(),
                body.to_vec(),
            ));
            Ok(TransportResponse {
                status: self.reply.0,
                body: self.reply.1.clone(),
            })
        }
    }

    fn doc_file() -> UploadFile {
        UploadFile::new(
            "cv.pdf".to_owned(),
            "application/pdf".to_owned(),
            vec![1, 2, 3],
        )
        .expect("document file")
    }

    fn doc_set_json(state: &str, link_state: &str, source_state: &str) -> String {
        json!({
            "data": [{
                "id": "set1", "state": state, "targetType": "talent_candidate",
                "targetId": "cand1", "componentKind": "record", "purposeKey": "cv",
                "expectedTargetVersion": 3, "requiredCount": 0,
                "links": [{
                    "id": "link1", "filename": "cv.pdf", "mediaType": "application/pdf",
                    "bytes": 3, "sourceState": source_state, "linkState": link_state,
                    "previewAvailable": true, "createdAt": 1, "expiresAt": 2
                }]
            }]
        })
        .to_string()
    }

    fn key_of(headers: &[(String, String)]) -> Option<String> {
        headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
            .map(|(_, value)| value.clone())
    }

    #[test]
    fn http_add_candidate_document_creates_set_reserves_uploads_and_verifies() {
        let created = json!({"data": {"id": "set1", "state": "draft", "targetType": "talent_candidate", "targetId": "cand1", "componentKind": "record", "purposeKey": "cv", "expectedTargetVersion": 3}}).to_string();
        let reserved = json!({"data": {"uploadIntentId": "intent1", "attachmentLinkId": "link1", "uploadUrl": "/api/v1/holdings/acme/uploads/intent1/content", "expiresAt": 99}}).to_string();
        let uploaded = json!({"data": {"uploadIntentId": "intent1", "attachmentLinkId": "link1", "sourceId": "src1", "state": "scan_pending", "status": "scan_pending"}}).to_string();
        let after = doc_set_json("draft", "draft", "available");
        let key = "rec-document-add-0123456789abcdef0123456789abcdef";
        let mut derived: Vec<(Option<String>, Option<String>)> = Vec::new();
        for _ in 0..2 {
            let script = Script::new(vec![
                (200, r#"{"data":[]}"#),
                (200, created.as_str()),
                (200, reserved.as_str()),
                (200, after.as_str()),
            ]);
            let put = PutRec::new(200, &uploaded);
            let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), script.clone())
                .with_document_transport(Arc::new(put.clone()));
            let page = run(port.add_candidate_document(&doc_file(), "cand1", "cv", 3, key))
                .expect("document add");
            assert_eq!(page.items.len(), 1);
            assert_eq!(page.items[0].links[0].id, "link1");
            let calls = script.calls();
            assert_eq!(calls.len(), 4);
            assert_eq!(calls[0].0, "GET");
            assert!(calls[0].1.contains("targetType=talent_candidate"));
            assert!(calls[0].1.contains("purposeKey=cv"));
            assert!(calls[0].1.contains("targetId=cand1"));
            assert!(calls[0].1.contains("expectedTargetVersion=3"));
            assert!(calls[1].1.ends_with("/api/v1/holdings/acme/attachment-sets"));
            assert!(calls[1].0.contains("\"targetType\":\"talent_candidate\""));
            assert!(calls[1].0.contains("\"purposeKey\":\"cv\""));
            assert!(calls[2].1.ends_with("/attachment-sets/set1/files"));
            assert!(calls[2].0.contains("\"filename\":\"cv.pdf\""));
            assert!(calls[2].0.contains("\"mediaType\":\"application/pdf\""));
            assert!(calls[2].0.contains("\"bytes\":3"));
            assert_eq!(calls[3].0, "GET");
            let puts = put.calls();
            assert_eq!(puts.len(), 1);
            assert_eq!(
                puts[0].0,
                "https://example.test/api/v1/holdings/acme/uploads/intent1/content"
            );
            assert_eq!(puts[0].2, vec![1u8, 2, 3]);
            assert!(puts[0].1.iter().any(|(name, value)| {
                name.eq_ignore_ascii_case("content-type") && value == "application/pdf"
            }));
            assert!(key_of(&puts[0].1).is_none());
            derived.push((key_of(&calls[1].2), key_of(&calls[2].2)));
        }
        assert_eq!(derived[0], derived[1]);
        assert!(derived[0].0.is_some() && derived[0].1.is_some());
        assert_ne!(derived[0].0, derived[0].1);
    }

    #[test]
    fn http_add_candidate_document_reuses_existing_draft_set() {
        let empty_draft = json!({"data": [{"id": "set1", "state": "draft", "targetType": "talent_candidate", "targetId": "cand1", "componentKind": "record", "purposeKey": "cv", "expectedTargetVersion": 3, "requiredCount": 0, "links": []}]}).to_string();
        let reserved = json!({"data": {"uploadIntentId": "intent1", "attachmentLinkId": "link1", "uploadUrl": "/api/v1/holdings/acme/uploads/intent1/content", "expiresAt": 99}}).to_string();
        let uploaded = json!({"data": {"uploadIntentId": "intent1", "attachmentLinkId": "link1", "sourceId": "src1", "state": "scan_pending", "status": "scan_pending"}}).to_string();
        let after = doc_set_json("draft", "draft", "available");
        let script = Script::new(vec![
            (200, empty_draft.as_str()),
            (200, reserved.as_str()),
            (200, after.as_str()),
        ]);
        let put = PutRec::new(200, &uploaded);
        let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), script.clone())
            .with_document_transport(Arc::new(put));
        let page = run(port.add_candidate_document(
            &doc_file(),
            "cand1",
            "cv",
            3,
            "rec-document-add-0123456789abcdef0123456789abcdef",
        ))
        .expect("document add into draft");
        assert_eq!(page.items[0].id, "set1");
        let calls = script.calls();
        assert_eq!(calls.len(), 3);
        assert!(calls[1].1.ends_with("/attachment-sets/set1/files"));
    }

    #[test]
    fn http_bind_candidate_documents_posts_version_and_verifies_bound_page() {
        let draft = doc_set_json("draft", "draft", "available");
        let bound = doc_set_json("bound", "bound", "available");
        let manifest = json!({"data": {"setId": "set1", "version": 2, "manifest": [{"linkId": "link1", "checksumSha256": "a".repeat(64), "sourceId": "src1", "purposeKey": "cv", "mediaType": "application/pdf", "bytes": 3}]}}).to_string();
        let script = Script::new(vec![
            (200, draft.as_str()),
            (200, manifest.as_str()),
            (200, bound.as_str()),
        ]);
        let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), script.clone());
        let page = run(port.bind_candidate_documents(
            "set1",
            "cand1",
            "cv",
            3,
            "rec-document-bind-0123456789abcdef0123456789",
        ))
        .expect("document bind");
        assert_eq!(page.items[0].state, "bound");
        assert!(page.items[0].links[0].ready());
        let calls = script.calls();
        assert_eq!(calls.len(), 3);
        assert!(calls[1].1.ends_with("/attachment-sets/set1/bind"));
        assert!(calls[1].0.contains("\"expectedTargetVersion\":3"));
        assert_eq!(
            key_of(&calls[1].2).as_deref(),
            Some("rec-document-bind-0123456789abcdef0123456789")
        );
    }

    #[test]
    fn http_bind_candidate_documents_replays_bound_set_without_posting() {
        let bound = doc_set_json("bound", "bound", "available");
        let script = Script::new(vec![(200, bound.as_str())]);
        let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), script.clone());
        let page = run(port.bind_candidate_documents(
            "set1",
            "cand1",
            "cv",
            3,
            "rec-document-bind-0123456789abcdef0123456789",
        ))
        .expect("bound bind replay");
        assert_eq!(page.items[0].state, "bound");
        assert!(page.items[0].links[0].ready());
        assert_eq!(script.calls().len(), 1);
    }

    #[test]
    fn http_add_candidate_document_readback_failure_after_ack_is_unknown() {
        let created = json!({"data": {"id": "set1", "state": "draft", "targetType": "talent_candidate", "targetId": "cand1", "componentKind": "record", "purposeKey": "cv", "expectedTargetVersion": 3}}).to_string();
        let reserved = json!({"data": {"uploadIntentId": "intent1", "attachmentLinkId": "link1", "uploadUrl": "/api/v1/holdings/acme/uploads/intent1/content", "expiresAt": 99}}).to_string();
        let uploaded = json!({"data": {"uploadIntentId": "intent1", "attachmentLinkId": "link1", "sourceId": "src1", "state": "scan_pending", "status": "scan_pending"}}).to_string();
        let after = doc_set_json("draft", "draft", "available");
        let key = "rec-document-add-0123456789abcdef0123456789abcdef";
        let script = Script::new(vec![
            (200, r#"{"data":[]}"#),
            (200, created.as_str()),
            (200, reserved.as_str()),
            (403, r#"{"error":{"message":"forbidden"}}"#),
        ]);
        let put = PutRec::new(200, &uploaded);
        let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), script.clone())
            .with_document_transport(Arc::new(put.clone()));
        let err = run(port.add_candidate_document(&doc_file(), "cand1", "cv", 3, key))
            .expect_err("readback failure after upload ack is unknown");
        assert!(
            matches!(&err, RecruitError::Unavailable(message) if message.contains("confirmation could not be read")),
            "{err:?}"
        );
        assert_eq!(put.calls().len(), 1);
        let first_calls = script.calls();
        assert_eq!(first_calls.len(), 4);
        let retry_script = Script::new(vec![
            (200, after.as_str()),
            (200, reserved.as_str()),
            (200, after.as_str()),
        ]);
        let retry_put = PutRec::new(200, &uploaded);
        let retry_port =
            HttpRecruitPort::new("https://example.test", "acme", Vec::new(), retry_script.clone())
                .with_document_transport(Arc::new(retry_put.clone()));
        let page = run(retry_port.add_candidate_document(&doc_file(), "cand1", "cv", 3, key))
            .expect("same-key retry converges");
        assert_eq!(page.items[0].links[0].id, "link1");
        assert_eq!(retry_put.calls().len(), 1);
        let retry_calls = retry_script.calls();
        assert_eq!(retry_calls.len(), 3);
        assert_eq!(key_of(&retry_calls[1].2), key_of(&first_calls[2].2));
    }

    #[test]
    fn http_bind_candidate_documents_readback_failure_after_ack_is_unknown() {
        let draft = doc_set_json("draft", "draft", "available");
        let manifest = json!({"data": {"setId": "set1", "version": 2, "manifest": [{"linkId": "link1", "checksumSha256": "a".repeat(64), "sourceId": "src1", "purposeKey": "cv", "mediaType": "application/pdf", "bytes": 3}]}}).to_string();
        let script = Script::new(vec![
            (200, draft.as_str()),
            (200, manifest.as_str()),
            (409, r#"{"error":{"message":"conflict"}}"#),
        ]);
        let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), script.clone());
        let err = run(port.bind_candidate_documents(
            "set1",
            "cand1",
            "cv",
            3,
            "rec-document-bind-0123456789abcdef0123456789",
        ))
        .expect_err("readback failure after bind ack is unknown");
        assert!(
            matches!(&err, RecruitError::Unavailable(message) if message.contains("confirmation could not be read")),
            "{err:?}"
        );
        assert_eq!(script.calls().len(), 3);
    }

    #[test]
    fn http_add_candidate_document_retry_first_list_failure_stays_unknown() {
        let key = "rec-document-add-0123456789abcdef0123456789abcdef";
        let script = Script::new(vec![(403, r#"{"error":{"message":"forbidden"}}"#)]);
        let put = PutRec::new(200, "{}");
        let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), script.clone())
            .with_document_transport(Arc::new(put.clone()));
        let err = run(port.add_candidate_document(&doc_file(), "cand1", "cv", 3, key))
            .expect_err("first-list forbidden passes through");
        assert!(matches!(err, RecruitError::Forbidden), "{err:?}");
        assert!(put.calls().is_empty());
        assert_eq!(script.calls().len(), 1);

        let script = Script::new(vec![(500, r#"{"error":{"message":"boom"}}"#)]);
        let put = PutRec::new(200, "{}");
        let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), script.clone())
            .with_document_transport(Arc::new(put.clone()));
        let err = run(port.add_candidate_document(&doc_file(), "cand1", "cv", 3, key))
            .expect_err("first-list unavailable stays unknown");
        assert!(
            matches!(&err, RecruitError::Unavailable(message) if message.contains("could not be confirmed") && !message.contains("was saved")),
            "{err:?}"
        );
        assert!(put.calls().is_empty());
        assert_eq!(script.calls().len(), 1);

        let script = Script::new(vec![(401, r#"{"error":{"message":"unauthorized"}}"#)]);
        let put = PutRec::new(200, "{}");
        let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), script.clone())
            .with_document_transport(Arc::new(put.clone()));
        let err = run(port.add_candidate_document(&doc_file(), "cand1", "cv", 3, key))
            .expect_err("first-list unauthorized passes through");
        assert!(matches!(err, RecruitError::Unauthorized), "{err:?}");
        assert!(put.calls().is_empty());
        assert_eq!(script.calls().len(), 1);
    }

    #[test]
    fn http_bind_candidate_documents_retry_first_list_failure_stays_unknown() {
        let script = Script::new(vec![(409, r#"{"error":{"message":"conflict"}}"#)]);
        let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), script.clone());
        let err = run(port.bind_candidate_documents(
            "set1",
            "cand1",
            "cv",
            3,
            "rec-document-bind-0123456789abcdef0123456789",
        ))
        .expect_err("first-list conflict passes through");
        assert!(
            matches!(&err, RecruitError::Conflict(message) if message == "conflict"),
            "{err:?}"
        );
        assert_eq!(script.calls().len(), 1);

        let script = Script::new(vec![(500, r#"{"error":{"message":"boom"}}"#)]);
        let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), script.clone());
        let err = run(port.bind_candidate_documents(
            "set1",
            "cand1",
            "cv",
            3,
            "rec-document-bind-0123456789abcdef0123456789",
        ))
        .expect_err("first-list unavailable stays unknown");
        assert!(
            matches!(&err, RecruitError::Unavailable(message) if message.contains("could not be confirmed") && !message.contains("were bound")),
            "{err:?}"
        );
        assert_eq!(script.calls().len(), 1);

        let script = Script::new(vec![(401, r#"{"error":{"message":"unauthorized"}}"#)]);
        let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), script.clone());
        let err = run(port.bind_candidate_documents(
            "set1",
            "cand1",
            "cv",
            3,
            "rec-document-bind-0123456789abcdef0123456789",
        ))
        .expect_err("first-list unauthorized passes through");
        assert!(matches!(err, RecruitError::Unauthorized), "{err:?}");
        assert_eq!(script.calls().len(), 1);
    }

    #[test]
    fn http_document_readback_unauthorized_passes_through() {
        let created = json!({"data": {"id": "set1", "state": "draft", "targetType": "talent_candidate", "targetId": "cand1", "componentKind": "record", "purposeKey": "cv", "expectedTargetVersion": 3}}).to_string();
        let reserved = json!({"data": {"uploadIntentId": "intent1", "attachmentLinkId": "link1", "uploadUrl": "/api/v1/holdings/acme/uploads/intent1/content", "expiresAt": 99}}).to_string();
        let uploaded = json!({"data": {"uploadIntentId": "intent1", "attachmentLinkId": "link1", "sourceId": "src1", "state": "scan_pending", "status": "scan_pending"}}).to_string();
        let script = Script::new(vec![
            (200, r#"{"data":[]}"#),
            (200, created.as_str()),
            (200, reserved.as_str()),
            (401, r#"{"error":{"message":"unauthorized"}}"#),
        ]);
        let put = PutRec::new(200, &uploaded);
        let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), script.clone())
            .with_document_transport(Arc::new(put.clone()));
        let err = run(port.add_candidate_document(
            &doc_file(),
            "cand1",
            "cv",
            3,
            "rec-document-add-0123456789abcdef0123456789abcdef",
        ))
        .expect_err("add readback unauthorized passes through");
        assert!(matches!(err, RecruitError::Unauthorized), "{err:?}");
        assert_eq!(put.calls().len(), 1);
        assert_eq!(script.calls().len(), 4);

        let draft = doc_set_json("draft", "draft", "available");
        let manifest = json!({"data": {"setId": "set1", "version": 2, "manifest": [{"linkId": "link1", "checksumSha256": "a".repeat(64), "sourceId": "src1", "purposeKey": "cv", "mediaType": "application/pdf", "bytes": 3}]}}).to_string();
        let script = Script::new(vec![
            (200, draft.as_str()),
            (200, manifest.as_str()),
            (401, r#"{"error":{"message":"unauthorized"}}"#),
        ]);
        let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), script.clone());
        let err = run(port.bind_candidate_documents(
            "set1",
            "cand1",
            "cv",
            3,
            "rec-document-bind-0123456789abcdef0123456789",
        ))
        .expect_err("bind readback unauthorized passes through");
        assert!(matches!(err, RecruitError::Unauthorized), "{err:?}");
        assert_eq!(script.calls().len(), 3);
    }

    #[test]
    fn http_add_candidate_document_refuses_link_outside_reserved_set() {
        let created = json!({"data": {"id": "set1", "state": "draft", "targetType": "talent_candidate", "targetId": "cand1", "componentKind": "record", "purposeKey": "cv", "expectedTargetVersion": 3}}).to_string();
        let reserved = json!({"data": {"uploadIntentId": "intent1", "attachmentLinkId": "link1", "uploadUrl": "/api/v1/holdings/acme/uploads/intent1/content", "expiresAt": 99}}).to_string();
        let uploaded = json!({"data": {"uploadIntentId": "intent1", "attachmentLinkId": "link1", "sourceId": "src1", "state": "scan_pending", "status": "scan_pending"}}).to_string();
        let after = json!({"data": [{"id": "other1", "state": "draft", "targetType": "talent_candidate", "targetId": "cand1", "componentKind": "record", "purposeKey": "cv", "expectedTargetVersion": 3, "requiredCount": 0, "links": [{"id": "link1", "filename": "cv.pdf", "mediaType": "application/pdf", "bytes": 3, "sourceState": "available", "linkState": "draft", "previewAvailable": true, "createdAt": 1, "expiresAt": 2}]}]}).to_string();
        let script = Script::new(vec![
            (200, r#"{"data":[]}"#),
            (200, created.as_str()),
            (200, reserved.as_str()),
            (200, after.as_str()),
        ]);
        let put = PutRec::new(200, &uploaded);
        let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), script.clone())
            .with_document_transport(Arc::new(put.clone()));
        let err = run(port.add_candidate_document(
            &doc_file(),
            "cand1",
            "cv",
            3,
            "rec-document-add-0123456789abcdef0123456789abcdef",
        ))
        .expect_err("link outside reserved set refused");
        assert!(matches!(err, RecruitError::Unavailable(_)));
        assert_eq!(put.calls().len(), 1);
    }

    #[test]
    fn http_document_writes_fail_closed_before_transport() {
        let key = "rec-document-add-0123456789abcdef0123456789abcdef";
        let quiet = Script::new(vec![]);
        let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), quiet.clone())
            .with_document_transport(Arc::new(PutRec::new(200, "{}")));
        let err = run(port.add_candidate_document(&doc_file(), "cand1", "diploma", 3, key))
            .expect_err("unknown purpose rejected");
        assert!(matches!(err, RecruitError::Invalid(_)));
        assert!(quiet.calls().is_empty());

        let no_bytes =
            HttpRecruitPort::new("https://example.test", "acme", Vec::new(), quiet.clone());
        let err = run(no_bytes.add_candidate_document(&doc_file(), "cand1", "cv", 3, key))
            .expect_err("missing byte transport rejected");
        assert!(matches!(err, RecruitError::Invalid(_)));
        assert!(quiet.calls().is_empty());

        let pending = doc_set_json("draft", "draft", "scan_pending");
        let script = Script::new(vec![(200, pending.as_str())]);
        let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), script.clone());
        let err = run(port.bind_candidate_documents(
            "set1",
            "cand1",
            "cv",
            3,
            "rec-document-bind-0123456789abcdef0123456789",
        ))
        .expect_err("unscanned link cannot bind");
        assert!(matches!(err, RecruitError::Invalid(_)));
        assert_eq!(script.calls().len(), 1);
    }

    #[test]
    fn http_add_candidate_document_rejects_foreign_upload_url_without_put() {
        let created = json!({"data": {"id": "set1", "state": "draft", "targetType": "talent_candidate", "targetId": "cand1", "componentKind": "record", "purposeKey": "cv", "expectedTargetVersion": 3}}).to_string();
        let reserved = json!({"data": {"uploadIntentId": "intent1", "attachmentLinkId": "link1", "uploadUrl": "https://evil.example.test/steal", "expiresAt": 99}}).to_string();
        let script = Script::new(vec![
            (200, r#"{"data":[]}"#),
            (200, created.as_str()),
            (200, reserved.as_str()),
        ]);
        let put = PutRec::new(200, "{}");
        let port = HttpRecruitPort::new("https://example.test", "acme", Vec::new(), script.clone())
            .with_document_transport(Arc::new(put.clone()));
        let err = run(port.add_candidate_document(
            &doc_file(),
            "cand1",
            "cv",
            3,
            "rec-document-add-0123456789abcdef0123456789abcdef",
        ))
        .expect_err("foreign upload url rejected");
        assert!(matches!(err, RecruitError::Unavailable(_)));
        assert!(put.calls().is_empty());
    }

    const LOGIN_CONNECTION: &str = "123e4567-e89b-12d3-a456-426614174000";

    fn login_row(id: &str, status: &str, mode: &str) -> Value {
        json!({
            "id": id,
            "company_id": "company-1",
            "name": "Acme Directory",
            "provider": "active_directory",
            "config": {"mode": mode, "secretProfile": "p1", "authority": "ad.acme.test"},
            "status": status,
            "version": 3,
            "tested_version": 2,
            "last_sync_at": 1700000000000i64,
            "health": "healthy",
            "last_error": null,
            "created_by": "actor-1",
            "created_at": 1690000000000i64,
        })
    }

    #[test]
    fn login_entry_shows_local_form_when_directory_lookup_fails() {
        let entry = login_entry(
            Some("/holdings/acme/people-organization/talent"),
            Some(LOGIN_CONNECTION),
            None,
            true,
            None,
        );
        assert_eq!(entry.next, "/holdings/acme/people-organization/talent");
        assert_eq!(entry.directory, None);
        assert!(!entry.session_expired);
        assert!(entry.show_registration);
    }

    #[test]
    fn login_entry_accepts_only_active_matching_directory() {
        let row = login_row(LOGIN_CONNECTION, "active", "oidc");
        let entry = login_entry(None, Some(LOGIN_CONNECTION), None, false, Some(&row));
        assert_eq!(
            entry.directory,
            Some(LoginDirectory {
                id: LOGIN_CONNECTION.to_owned(),
                name: "Acme Directory".to_owned(),
                mode: DirectoryMode::Oidc,
            })
        );
        let ldaps = login_row(LOGIN_CONNECTION, "active", "ldaps");
        assert_eq!(
            login_entry(None, Some(LOGIN_CONNECTION), None, false, Some(&ldaps))
                .directory
                .map(|seen| seen.mode),
            Some(DirectoryMode::Ldaps)
        );

        let other = login_row("223e4567-e89b-12d3-a456-426614174000", "active", "oidc");
        assert_eq!(
            login_entry(None, Some(LOGIN_CONNECTION), None, false, Some(&other)).directory,
            None
        );
        let inactive = login_row(LOGIN_CONNECTION, "disabled", "oidc");
        assert_eq!(
            login_entry(None, Some(LOGIN_CONNECTION), None, false, Some(&inactive)).directory,
            None
        );
        let bad_mode = login_row(LOGIN_CONNECTION, "active", "saml");
        assert_eq!(
            login_entry(None, Some(LOGIN_CONNECTION), None, false, Some(&bad_mode)).directory,
            None
        );
        let upper_row = login_row(LOGIN_CONNECTION, "active", "oidc");
        assert_eq!(
            login_entry(
                None,
                Some(&LOGIN_CONNECTION.to_ascii_uppercase()),
                None,
                false,
                Some(&upper_row),
            )
            .directory,
            None
        );
    }

    #[test]
    fn login_entry_rejects_malformed_connection_without_directory() {
        let row = login_row(LOGIN_CONNECTION, "active", "oidc");
        for connection in [
            None,
            Some(""),
            Some("not-a-uuid"),
            Some("123e4567-e89b-12d3-a456-42661417400"),
            Some("123e4567-e89b-12d3-a456-42661417400g"),
            Some("123e4567-e89b-12d3-a456-426614174000\n"),
        ] {
            assert_eq!(
                login_entry(None, connection, None, false, Some(&row)).directory,
                None,
                "{connection:?}"
            );
        }
    }

    #[test]
    fn login_entry_scopes_next_to_holding_and_platform_pages() {
        for next in [
            "/holdings/acme/people-organization/talent?tab=open#top",
            "/holdings/acme/work?next=%2f",
            "/platform/erpx-management/home",
        ] {
            assert_eq!(
                login_entry(Some(next), None, None, false, None).next,
                next,
                "{next}"
            );
        }
        for next in [
            None,
            Some(""),
            Some("/"),
            Some("/login?next=%2Fholdings%2Facme"),
            Some("https://evil.test/holdings/acme"),
            Some("//evil.test/holdings/acme"),
            Some("/holdings"),
            Some("/holdings/"),
            Some("/holdings//talent"),
            Some("/holdings/acme%2ftalent"),
            Some("/holdings/acme%5ctalent"),
            Some("/holdings/acme%00talent"),
            Some("/holdings/acme/../platform/home"),
            Some("/holdings/%2e%2e/platform/home"),
            Some("/holdings\\acme/talent"),
            Some("/holdings/acme/my work"),
        ] {
            assert_eq!(
                login_entry(next, None, None, false, None).next,
                "/",
                "{next:?}"
            );
        }
        let long = format!("/holdings/{}", "a".repeat(2000));
        assert_eq!(login_entry(Some(&long), None, None, false, None).next, "/");
    }

    #[test]
    fn login_entry_expires_notice_only_for_sign_in_reason() {
        assert!(login_entry(None, None, Some("sign_in"), false, None).session_expired);
        assert!(!login_entry(None, None, Some("sso_expired"), false, None).session_expired);
        assert!(!login_entry(None, None, Some("Sign_In"), false, None).session_expired);
        assert!(!login_entry(None, None, None, false, None).session_expired);
    }
}

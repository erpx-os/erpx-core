use std::collections::BTreeMap;
use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, Transport, TransportResponse, new_intent_nonce};
use erpx_client::wire::{
    command_key, error_code, error_fields, error_message, escape, valid_command_key,
};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegalRecord {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub description: String,
    pub classification: String,
    pub jurisdiction: String,
    pub priority: String,
    pub due_date: String,
    pub owner_id: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordPage {
    pub items: Vec<LegalRecord>,
    pub total: i64,
    pub page: i64,
    pub has_more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegalDetail {
    pub record: LegalRecord,
    pub doc_count: usize,
    pub event_count: usize,
    pub comment_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordFacts {
    pub id: String,
    pub version: i64,
    pub state: String,
    pub can_edit: bool,
    pub can_hold: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordDocument {
    pub id: String,
    pub name: String,
    pub version: i64,
    pub checksum: String,
    pub locked: bool,
    pub created_by: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordComment {
    pub id: String,
    pub body: String,
    pub visibility: String,
    pub created_by: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordLink {
    pub target_id: String,
    pub relation: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordHold {
    pub id: String,
    pub reason: String,
    pub state: String,
    pub direct: bool,
    pub acknowledged_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordMember {
    pub user_id: String,
    pub access: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordShare {
    pub id: String,
    pub email: String,
    pub document_id: String,
    pub user_id: Option<String>,
    pub expires_at: i64,
    pub revoked_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordEvent {
    pub id: String,
    pub action: String,
    pub actor_id: String,
    pub note: String,
    pub version: i64,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordActivity {
    pub id: String,
    pub version: i64,
    pub state: String,
    pub can_edit: bool,
    pub can_hold: bool,
    pub can_release_hold: bool,
    pub can_share: bool,
    pub documents: Vec<RecordDocument>,
    pub comments: Vec<RecordComment>,
    pub links: Vec<RecordLink>,
    pub holds: Vec<RecordHold>,
    pub members: Vec<RecordMember>,
    pub shares: Vec<RecordShare>,
    pub events: Vec<RecordEvent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitionReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureRow {
    pub id: String,
    pub title: String,
    pub owner_id: String,
    pub due_date: String,
    pub state: String,
    pub version: i64,
    pub data: BTreeMap<String, String>,
    pub created_by: String,
    pub updated_by: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureGroup {
    pub category: String,
    pub total: i64,
    pub page: i64,
    pub rows: Vec<FeatureRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssignReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
    pub owner_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RevisionReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateDetail {
    pub record: LegalRecord,
    pub version: i64,
    pub body: String,
    pub variables: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommentReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
    pub target_id: String,
    pub relation: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
    pub document_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegalCitation {
    pub kind: String,
    pub title: String,
    pub name: String,
    pub item_id: String,
    pub document_id: String,
    pub version: i64,
    pub checksum: String,
    pub page: Option<i64>,
    pub page_mapping: bool,
    pub section: String,
    pub text: String,
    pub notice: String,
    pub revision_label: String,
    pub published_on: String,
    pub effective_from: String,
    pub effective_until: Option<String>,
    pub source_url: String,
    pub original_url: String,
    pub as_of: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegalKnowledgeSource {
    pub id: String,
    pub source_id: String,
    pub kind: String,
    pub item_id: String,
    pub title: String,
    pub document_id: String,
    pub name: String,
    pub revision_label: String,
    pub version: i64,
    pub checksum: String,
    pub excerpt: String,
    pub page: Option<i64>,
    pub section: String,
    pub effective_from: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnowledgeResult {
    pub query: String,
    pub as_of: String,
    pub notice: String,
    pub conflicts: i64,
    pub sources: Vec<LegalKnowledgeSource>,
    pub authored_items: Vec<LegalKnowledgeSource>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LawSource {
    pub id: String,
    pub rule_id: String,
    pub title: String,
    pub source_url: String,
    pub state: String,
    pub version: i64,
    pub record_title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LawRevision {
    pub id: String,
    pub rule_id: String,
    pub source_id: String,
    pub document_id: String,
    pub revision_label: String,
    pub published_on: String,
    pub effective_from: String,
    pub effective_until: Option<String>,
    pub state: String,
    pub version: i64,
    pub record_title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LawApplicability {
    pub id: String,
    pub rule_id: String,
    pub revision_id: String,
    pub applies: bool,
    pub basis: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LawCheck {
    pub id: String,
    pub source_id: String,
    pub rule_id: String,
    pub check_date: String,
    pub state: String,
    pub attempts: i64,
    pub error: Option<String>,
    pub record_title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LawImpact {
    pub check_id: String,
    pub item_id: String,
    pub title: String,
    pub state: String,
    pub due_date: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LawCorpus {
    pub notice: String,
    pub sources: Vec<LawSource>,
    pub revisions: Vec<LawRevision>,
    pub applicability: Vec<LawApplicability>,
    pub checks: Vec<LawCheck>,
    pub impacts: Vec<LawImpact>,
    pub text_review_count: usize,
    pub chunk_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LawSourceReceipt {
    pub id: String,
    pub evidence_id: String,
    pub version: i64,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LawReceipt {
    pub id: String,
    pub evidence_id: String,
    pub version: i64,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LawChunk {
    pub page: i64,
    pub page_mapping: bool,
    pub section: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LawRevisionImport {
    pub source_id: String,
    pub document_id: String,
    pub extraction_method: String,
    pub inspection_id: Option<String>,
    pub revision_label: String,
    pub published_on: String,
    pub effective_from: String,
    pub effective_until: Option<String>,
    pub chunks: Vec<LawChunk>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnowledgeImport {
    pub document_id: String,
    pub extraction_method: String,
    pub inspection_id: Option<String>,
    pub chunks: Vec<LawChunk>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextReview {
    pub id: String,
    pub item_id: String,
    pub document_id: String,
    pub extraction_method: String,
    pub state: String,
    pub version: i64,
    pub record_title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThailandPreviewError {
    pub row: i64,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThailandPreview {
    pub rows: Value,
    pub errors: Vec<ThailandPreviewError>,
    pub digest: String,
    pub count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThailandCommitReceipt {
    pub ids: Vec<String>,
    pub digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseGate {
    pub id: String,
    pub label: String,
    pub owner: String,
    pub permission: String,
    pub state: String,
    pub reviewer_id: Option<String>,
    pub reason: Option<String>,
    pub reviewed_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInputs {
    pub scope_version: String,
    pub software_version: String,
    pub configuration_revision: i64,
    pub setup_version: i64,
    pub setup_accepted: bool,
    pub establishment_count: i64,
    pub currency_compatible: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseSubmission {
    pub id: String,
    pub version: i64,
    pub requested_by: String,
    pub reason: String,
    pub scope_version: String,
    pub software_version: String,
    pub configuration_revision: i64,
    pub setup_version: i64,
    pub evidence_sha256: String,
    pub evidence: Value,
    pub revoked_at: Option<i64>,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseStatus {
    pub state: String,
    pub inputs: ReleaseInputs,
    pub release: Option<ReleaseSubmission>,
    pub gates: Vec<ReleaseGate>,
    pub blockers: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeTask {
    pub task: String,
    pub stale: bool,
    pub failure_count: i64,
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeHealth {
    pub company_ready: bool,
    pub notice: String,
    pub tasks: Vec<RuntimeTask>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseEvidence {
    pub criterion_id: String,
    pub summary: String,
    pub reference: String,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseSubmitReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseReviewReceipt {
    pub id: String,
    pub version: i64,
    pub criterion_id: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseRevokeReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportRegister {
    pub kind: String,
    pub state: String,
    pub count: i64,
    pub overdue: i64,
    pub sla_breached: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportUpcoming {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub due_date: String,
    pub owner_id: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportWorkflowRow {
    pub state: String,
    pub count: i64,
    pub overdue: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportWorkflow {
    pub category: String,
    pub rows: Vec<ReportWorkflowRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportCost {
    pub currency: String,
    pub budget_minor: i64,
    pub fees_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportAccess {
    pub id: String,
    pub title: String,
    pub classification: String,
    pub members: i64,
    pub external_shares: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportJob {
    pub id: String,
    pub item_id: String,
    pub kind: String,
    pub state: String,
    pub error: Option<String>,
    pub attempts: i64,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportInvitation {
    pub id: String,
    pub item_id: String,
    pub state: String,
    pub error: Option<String>,
    pub attempts: i64,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegalReports {
    pub as_of: i64,
    pub registers: Vec<ReportRegister>,
    pub upcoming: Vec<ReportUpcoming>,
    pub workflows: Vec<ReportWorkflow>,
    pub costs: Vec<ReportCost>,
    pub access: Vec<ReportAccess>,
    pub jobs: Vec<ReportJob>,
    pub invitations: Vec<ReportInvitation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
    pub user_id: String,
    pub access: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoldReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
    pub hold_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetentionPolicy {
    pub id: String,
    pub name: String,
    pub days: i64,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetentionAssignment {
    pub policy_id: String,
    pub policy_version: i64,
    pub eligible_at: i64,
    pub assigned_by: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DestructionRequest {
    pub id: String,
    pub policy_id: String,
    pub policy_version: i64,
    pub requested_by: String,
    pub approved_by: Option<String>,
    pub state: String,
    pub reason: String,
    pub created_at: i64,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetentionState {
    pub policies: Vec<RetentionPolicy>,
    pub assignment: Option<RetentionAssignment>,
    pub requests: Vec<DestructionRequest>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetentionReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CreateValue {
    Text(String),
    Number(i64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateField {
    pub key: String,
    pub value: CreateValue,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegalCreate {
    pub kind: String,
    pub title: String,
    pub description: String,
    pub classification: String,
    pub country: String,
    pub jurisdiction: String,
    pub language: String,
    pub currency: String,
    pub timezone: String,
    pub priority: String,
    pub due_date: Option<String>,
    pub owner_id: String,
    pub data: Vec<CreateField>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CreateFieldSpec {
    pub key: &'static str,
    pub label: &'static str,
    pub number: bool,
    pub date: bool,
    pub required: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LegalError {
    Unauthorized,
    Forbidden,
    NotFound,
    Conflict(String),
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for LegalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LegalError::Unauthorized => write!(f, "unauthorized"),
            LegalError::Forbidden => write!(f, "access denied"),
            LegalError::NotFound => write!(f, "not found"),
            LegalError::Conflict(message) => write!(f, "conflict: {message}"),
            LegalError::Unavailable(message) => write!(f, "unavailable: {message}"),
            LegalError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for LegalError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, LegalError>> + Send + 'a>>;

pub const KINDS: [&str; 12] = [
    "request",
    "matter",
    "contract",
    "obligation",
    "compliance",
    "license",
    "corporate",
    "ip",
    "privacy",
    "counsel",
    "template",
    "rule",
];

pub fn valid_kind(kind: &str) -> bool {
    KINDS.contains(&kind)
}

pub const CONTRACT_FILTERS: [(&str, &str); 4] = [
    ("", "All contracts"),
    ("active", "Active — renewal watch"),
    ("expired", "Expired"),
    ("terminated", "Terminated"),
];

pub fn filter_state(filter: &str) -> Option<&'static str> {
    match filter {
        "" => Some(""),
        "active" => Some("active"),
        "expired" => Some("expired"),
        "terminated" => Some("terminated"),
        _ => None,
    }
}

const TRANSITIONS: [(&str, &[&str]); 11] = [
    ("draft", &["review", "cancelled"]),
    ("review", &["draft", "approval", "rejected"]),
    ("approval", &["draft", "approved", "rejected"]),
    ("approved", &["active", "draft"]),
    ("active", &["completed", "closed", "expired", "terminated"]),
    ("completed", &["active", "archived"]),
    ("closed", &["active", "archived"]),
    ("expired", &["draft", "archived"]),
    ("terminated", &["archived"]),
    ("rejected", &["draft", "archived"]),
    ("cancelled", &["draft", "archived"]),
];

pub fn next_states(kind: &str, state: &str) -> Vec<&'static str> {
    if kind == "contract" {
        match state {
            "approval" => return vec!["draft", "approved", "rejected"],
            "approved" => return vec!["draft"],
            "signing" => return vec!["cancelled"],
            "executed" => return vec!["active"],
            "active" => return vec!["expired", "terminated"],
            _ => {}
        }
    }
    TRANSITIONS
        .iter()
        .find(|(current, _)| *current == state)
        .map(|(_, states)| states.to_vec())
        .unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureField {
    pub key: &'static str,
    pub label: &'static str,
    pub number: bool,
    pub required: bool,
}

const fn ffield(key: &'static str, label: &'static str) -> FeatureField {
    FeatureField {
        key,
        label,
        number: false,
        required: true,
    }
}

const fn foptional(key: &'static str, label: &'static str) -> FeatureField {
    FeatureField {
        key,
        label,
        number: false,
        required: false,
    }
}

const fn fnumber(key: &'static str, label: &'static str) -> FeatureField {
    FeatureField {
        key,
        label,
        number: true,
        required: false,
    }
}

pub struct FeatureSpec {
    pub category: &'static str,
    pub label: &'static str,
    pub kinds: &'static [&'static str],
    pub fields: &'static [FeatureField],
    pub states: &'static [(&'static str, &'static [&'static str])],
    pub initial: &'static str,
    pub evidence_states: &'static [&'static str],
    pub independent_states: &'static [&'static str],
}

const CASE_EVENT_FIELDS: &[FeatureField] = &[
    ffield("eventType", "Hearing / filing / order / appeal / settlement / enforcement"),
    ffield("authority", "Court or authority"),
    ffield("details", "Action and requirements"),
    foptional("evidence", "Order, filing receipt or outcome"),
];
const COMPLIANCE_ACTION_FIELDS: &[FeatureField] = &[
    ffield("control", "Requirement and control"),
    ffield("assessment", "Applicability, assessment and finding"),
    foptional("remediation", "Corrective action"),
    foptional("evidence", "Audit or remediation evidence"),
];
const PRIVACY_CASE_FIELDS: &[FeatureField] = &[
    ffield("caseType", "subject_request / breach / processing"),
    ffield("basis", "Purpose, legal basis and applicable rule"),
    ffield("scope", "Data, subjects, systems and recipients"),
    foptional("assessment", "Identity verification or impact assessment"),
    foptional("response", "Response, notification and remediation"),
    foptional("evidence", "Response / notification receipt"),
    foptional("knownAt", "Known event time (ISO 8601 with timezone)"),
    foptional("riskLevel", "Risk: low / medium / high"),
    foptional("notificationDecision", "Notification: required / not_required / pending"),
    foptional("notificationBasis", "Notification decision basis"),
    foptional("identityVerification", "Identity: verified / missing_information / not_verified"),
    foptional("missingInformation", "Information still required"),
    foptional("thirdPartyData", "Third-party data: none / present / unknown"),
    foptional("thirdPartyHandling", "Third-party handling: redacted / separate_consent / restricted_review"),
    foptional("responseDecision", "Response: provide / partial / refuse / notify / no_notification"),
    foptional("refusalReason", "Reason for refusing or limiting the response"),
];
const CORPORATE_ACTION_FIELDS: &[FeatureField] = &[
    ffield("actionType", "Meeting / resolution / filing / renewal"),
    ffield("authority", "Authority and submission channel"),
    ffield("requirements", "Required documents and conditions"),
    foptional("evidence", "Minutes, resolution, receipt or renewed permit"),
];
const IP_ACTION_FIELDS: &[FeatureField] = &[
    ffield("actionType", "Application / response / renewal / infringement"),
    ffield("authority", "Jurisdiction and authority"),
    ffield("requirements", "Classes, required action and grounds"),
    foptional("evidence", "Filing, payment, decision or settlement evidence"),
];
const COUNSEL_ENTRY_FIELDS: &[FeatureField] = &[
    ffield("entryType", "conflict / time / fee / invoice"),
    ffield("description", "Work, related parties and conflict search"),
    fnumber("minutes", "Minutes"),
    fnumber("amount", "Amount in minor currency units"),
    foptional("evidence", "Timesheet, invoice or conflict review evidence"),
];
const SCHEDULE_FIELDS: &[FeatureField] = &[
    ffield("scheduleType", "Delivery / payment / notice / guarantee / insurance / renewal"),
    ffield("requirement", "Required action"),
    fnumber("amount", "Amount in minor currency units"),
    foptional("evidence", "Completion evidence"),
];
const CUSTODY_FIELDS: &[FeatureField] = &[
    ffield("documentId", "Document version ID"),
    ffield("from", "Transferor and location"),
    ffield("to", "Recipient and location"),
    ffield("purpose", "Purpose and condition"),
    foptional("evidence", "Receipt and integrity observation"),
];
const POLICY_ACK_FIELDS: &[FeatureField] = &[
    ffield("documentId", "Policy document version ID"),
    ffield("instruction", "Acknowledgement instruction"),
    foptional("evidence", "Acknowledgement statement"),
];
const INTAKE_FIELDS: &[FeatureField] = &[
    ffield("question", "Information required"),
    foptional("response", "Response"),
    foptional("evidence", "Response evidence"),
];

pub const FEATURE_SPECS: [FeatureSpec; 10] = [
    FeatureSpec {
        category: "case_event",
        label: "Hearings, filings and case actions",
        kinds: &["matter"],
        fields: CASE_EVENT_FIELDS,
        states: &[
            ("planned", &["in_progress", "cancelled"]),
            ("in_progress", &["review", "completed", "cancelled"]),
            ("review", &["approved", "in_progress", "rejected"]),
            ("approved", &["completed"]),
            ("completed", &[]),
            ("cancelled", &[]),
            ("rejected", &["planned"]),
        ],
        initial: "planned",
        evidence_states: &["review", "completed"],
        independent_states: &["approved"],
    },
    FeatureSpec {
        category: "compliance_action",
        label: "Controls, findings and remediation",
        kinds: &["compliance"],
        fields: COMPLIANCE_ACTION_FIELDS,
        states: &[
            ("open", &["remediation", "review", "not_applicable"]),
            ("remediation", &["review"]),
            ("review", &["verified", "remediation"]),
            ("verified", &["closed"]),
            ("not_applicable", &["open"]),
            ("closed", &["open"]),
        ],
        initial: "open",
        evidence_states: &["review", "verified", "not_applicable"],
        independent_states: &["verified"],
    },
    FeatureSpec {
        category: "privacy_case",
        label: "Data-subject requests and breaches",
        kinds: &["privacy"],
        fields: PRIVACY_CASE_FIELDS,
        states: &[
            ("received", &["awaiting_information", "assessed", "rejected"]),
            ("awaiting_information", &["assessed", "rejected"]),
            ("assessed", &["awaiting_information", "in_progress", "review"]),
            ("in_progress", &["review"]),
            ("review", &["approved", "in_progress", "awaiting_information"]),
            ("approved", &["responded"]),
            ("responded", &["closed"]),
            ("closed", &["received"]),
            ("rejected", &[]),
        ],
        initial: "received",
        evidence_states: &["awaiting_information", "assessed", "responded", "closed", "rejected"],
        independent_states: &["approved", "rejected"],
    },
    FeatureSpec {
        category: "corporate_action",
        label: "Corporate filings and permit renewals",
        kinds: &["corporate", "license"],
        fields: CORPORATE_ACTION_FIELDS,
        states: &[
            ("preparing", &["review", "cancelled"]),
            ("review", &["approved", "preparing", "rejected"]),
            ("approved", &["submitted"]),
            ("submitted", &["completed", "preparing"]),
            ("completed", &[]),
            ("cancelled", &[]),
            ("rejected", &["preparing"]),
        ],
        initial: "preparing",
        evidence_states: &["review", "submitted", "completed"],
        independent_states: &["approved"],
    },
    FeatureSpec {
        category: "ip_action",
        label: "IP prosecution, renewal and infringement",
        kinds: &["ip"],
        fields: IP_ACTION_FIELDS,
        states: &[
            ("preparing", &["review", "cancelled"]),
            ("review", &["approved", "preparing", "rejected"]),
            ("approved", &["filed"]),
            ("filed", &["examined", "completed", "rejected"]),
            ("examined", &["preparing", "completed", "rejected"]),
            ("completed", &[]),
            ("cancelled", &[]),
            ("rejected", &["preparing"]),
        ],
        initial: "preparing",
        evidence_states: &["filed", "completed"],
        independent_states: &["approved"],
    },
    FeatureSpec {
        category: "counsel_entry",
        label: "Conflict review, time and fees",
        kinds: &["counsel"],
        fields: COUNSEL_ENTRY_FIELDS,
        states: &[
            ("draft", &["submitted", "cancelled"]),
            ("submitted", &["approved", "rejected", "draft"]),
            ("approved", &["billed", "closed"]),
            ("billed", &["closed"]),
            ("rejected", &["draft"]),
            ("closed", &[]),
            ("cancelled", &[]),
        ],
        initial: "draft",
        evidence_states: &["submitted", "billed"],
        independent_states: &["approved"],
    },
    FeatureSpec {
        category: "schedule",
        label: "Commitments and scheduled deliverables",
        kinds: &["contract", "obligation", "license", "ip", "matter"],
        fields: SCHEDULE_FIELDS,
        states: &[
            ("pending", &["in_progress", "waiver_review"]),
            ("in_progress", &["completed", "waiver_review"]),
            ("waiver_review", &["waived", "pending"]),
            ("waived", &[]),
            ("completed", &["in_progress"]),
        ],
        initial: "pending",
        evidence_states: &["completed", "waiver_review"],
        independent_states: &["waived"],
    },
    FeatureSpec {
        category: "custody",
        label: "Evidence custody and transfers",
        kinds: &[
            "request", "matter", "contract", "compliance", "privacy", "corporate", "license", "ip",
            "counsel", "obligation",
        ],
        fields: CUSTODY_FIELDS,
        states: &[
            ("prepared", &["transferred", "cancelled"]),
            ("transferred", &["received", "disputed"]),
            ("received", &[]),
            ("disputed", &["received"]),
            ("cancelled", &[]),
        ],
        initial: "prepared",
        evidence_states: &["transferred", "received", "disputed"],
        independent_states: &["received"],
    },
    FeatureSpec {
        category: "policy_ack",
        label: "Policy acknowledgement",
        kinds: &["compliance", "privacy", "corporate"],
        fields: POLICY_ACK_FIELDS,
        states: &[("pending", &["acknowledged"]), ("acknowledged", &[])],
        initial: "pending",
        evidence_states: &["acknowledged"],
        independent_states: &[],
    },
    FeatureSpec {
        category: "intake",
        label: "Information requests and responses",
        kinds: &["request"],
        fields: INTAKE_FIELDS,
        states: &[
            ("requested", &["responded", "cancelled"]),
            ("responded", &["accepted", "requested"]),
            ("accepted", &[]),
            ("cancelled", &[]),
        ],
        initial: "requested",
        evidence_states: &["responded"],
        independent_states: &[],
    },
];

pub fn feature_spec(category: &str) -> Option<&'static FeatureSpec> {
    FEATURE_SPECS
        .iter()
        .find(|spec| spec.category == category)
}

pub fn feature_categories(kind: &str) -> Vec<&'static FeatureSpec> {
    FEATURE_SPECS
        .iter()
        .filter(|spec| spec.kinds.contains(&kind))
        .collect()
}

pub fn feature_next_states(category: &str, state: &str) -> &'static [&'static str] {
    feature_spec(category)
        .and_then(|spec| spec.states.iter().find(|(name, _)| *name == state))
        .map(|(_, next)| *next)
        .unwrap_or(&[])
}

pub fn feature_editable_state(state: &str) -> bool {
    matches!(
        state,
        "draft"
            | "planned"
            | "preparing"
            | "open"
            | "remediation"
            | "in_progress"
            | "received"
            | "awaiting_information"
            | "assessed"
            | "requested"
            | "pending"
    )
}

pub fn feature_field_choices(category: &str, field: &str) -> &'static [&'static str] {
    match (category, field) {
        ("case_event", "eventType") => &["hearing", "filing", "order", "appeal", "settlement", "enforcement"],
        ("corporate_action", "actionType") => &["meeting", "resolution", "filing", "renewal"],
        ("ip_action", "actionType") => &["application", "response", "renewal", "infringement"],
        ("schedule", "scheduleType") => &["delivery", "payment", "notice", "guarantee", "insurance", "renewal"],
        ("counsel_entry", "entryType") => &["conflict", "time", "fee", "invoice"],
        ("privacy_case", "caseType") => &["subject_request", "breach", "processing"],
        ("privacy_case", "riskLevel") => &["low", "medium", "high"],
        ("privacy_case", "notificationDecision") => &["required", "not_required", "pending"],
        ("privacy_case", "identityVerification") => &["verified", "missing_information", "not_verified"],
        ("privacy_case", "thirdPartyData") => &["none", "present", "unknown"],
        ("privacy_case", "thirdPartyHandling") => &["redacted", "separate_consent", "restricted_review"],
        ("privacy_case", "responseDecision") => &["provide", "partial", "refuse", "notify", "no_notification"],
        _ => &[],
    }
}

fn js_trim(value: &str) -> &str {
    value.trim_matches(|c: char| c == '\u{FEFF}' || (c.is_whitespace() && c != '\u{0085}'))
}

pub fn checked_reason(reason: &str) -> Option<String> {
    let reason = js_trim(reason);
    if (3..=4000).contains(&reason.chars().count()) {
        Some(reason.to_owned())
    } else {
        None
    }
}

pub fn checked_feature_title(title: &str) -> Option<String> {
    let title = js_trim(title);
    if (3..=200).contains(&title.chars().count()) {
        Some(title.to_owned())
    } else {
        None
    }
}

fn valid_feature_instant(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() < 19 || bytes.get(10) != Some(&b'T') || bytes.get(13) != Some(&b':') || bytes.get(16) != Some(&b':') {
        return false;
    }
    if !valid_citation_date(&value[..10]) {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| bytes[range].iter().all(|byte| byte.is_ascii_digit());
    if !digits(11..13) || !digits(14..16) || !digits(17..19) {
        return false;
    }
    let hour: u32 = value[11..13].parse().unwrap_or(99);
    let minute: u32 = value[14..16].parse().unwrap_or(99);
    let second: u32 = value[17..19].parse().unwrap_or(99);
    if hour > 23 || minute > 59 || second > 60 {
        return false;
    }
    let rest = &value[19..];
    let rest = rest.strip_prefix('.').map_or(rest, |tail| {
        let take = tail.bytes().take_while(|byte| byte.is_ascii_digit()).count();
        if !(1..=3).contains(&take) {
            return "";
        }
        &tail[take..]
    });
    if rest == "Z" {
        return true;
    }
    let Some(offset) = rest.strip_prefix('+').or_else(|| rest.strip_prefix('-')) else {
        return false;
    };
    offset.len() == 5
        && offset.as_bytes()[2] == b':'
        && offset[..2].bytes().all(|byte| byte.is_ascii_digit())
        && offset[3..].bytes().all(|byte| byte.is_ascii_digit())
}

pub fn checked_feature_data(
    category: &str,
    data: &BTreeMap<String, String>,
) -> Option<BTreeMap<String, String>> {
    let spec = feature_spec(category)?;
    if data.len() > spec.fields.len() {
        return None;
    }
    let mut checked = BTreeMap::new();
    for (key, value) in data {
        if !spec.fields.iter().any(|field| field.key == key.as_str()) {
            return None;
        }
        let value = js_trim(value);
        if value.chars().count() > 12_000 {
            return None;
        }
        checked.insert(key.clone(), value.to_owned());
    }
    for field in spec.fields {
        let value = checked.get(field.key).map(String::as_str).unwrap_or_default();
        if field.required && value.is_empty() {
            return None;
        }
        if field.number
            && !value.is_empty()
            && !(value.chars().count() <= 14 && value.bytes().all(|byte| byte.is_ascii_digit()))
        {
            return None;
        }
        let choices = feature_field_choices(category, field.key);
        if !choices.is_empty() && !value.is_empty() && !choices.contains(&value) {
            return None;
        }
    }
    if category == "privacy_case" {
        let known_at = checked.get("knownAt").map(String::as_str).unwrap_or_default();
        if !known_at.is_empty() && !valid_feature_instant(known_at) {
            return None;
        }
        if checked.get("caseType").map(String::as_str) == Some("breach") && known_at.is_empty() {
            return None;
        }
    }
    Some(checked)
}

pub fn privacy_decision_error(data: &BTreeMap<String, String>, state: &str) -> Option<&'static str> {
    let has = |key: &str| data.get(key).is_some_and(|value| !js_trim(value).is_empty());
    let get = |key: &str| data.get(key).map(String::as_str).unwrap_or_default();
    if state == "awaiting_information" && !has("missingInformation") {
        return Some("Record the information still required.");
    }
    if ["assessed", "review", "approved", "responded", "closed"].contains(&state) {
        if !has("assessment") {
            return Some("Record the identity or impact assessment.");
        }
        if get("caseType") == "subject_request" {
            if get("identityVerification").is_empty() || get("thirdPartyData").is_empty() {
                return Some("Record identity verification and whether third-party data is present.");
            }
            if state != "assessed" && get("identityVerification") != "verified" {
                return Some("Obtain the missing identity information before independent response review.");
            }
            if state != "assessed" && get("thirdPartyData") == "unknown" {
                return Some("Assess third-party data before independent response review.");
            }
            if state != "assessed" && get("thirdPartyData") == "present" && !has("thirdPartyHandling") {
                return Some("Record how third-party data will be protected.");
            }
            if state != "assessed" && !["provide", "partial", "refuse"].contains(&get("responseDecision")) {
                return Some("Choose the proposed data-subject response.");
            }
            if ["partial", "refuse"].contains(&get("responseDecision")) && !has("refusalReason") {
                return Some("Record the reason for limiting or refusing the response.");
            }
        }
        if get("caseType") == "breach" && state != "assessed" {
            if get("riskLevel").is_empty()
                || !["required", "not_required"].contains(&get("notificationDecision"))
                || !has("notificationBasis")
            {
                return Some("Review the risk and a reasoned notification decision before approval.");
            }
            let expected = if get("notificationDecision") == "required" {
                "notify"
            } else {
                "no_notification"
            };
            if get("responseDecision") != expected {
                return Some("The response must match the reviewed notification decision.");
            }
        }
    }
    if state == "rejected"
        && (get("responseDecision") != "refuse" || !has("refusalReason") || !has("response"))
    {
        return Some("A refused request requires a reason and the response to be independently reviewed.");
    }
    if ["responded", "closed"].contains(&state) && !has("response") {
        return Some("Retain the response or notification evidence.");
    }
    None
}

fn feature_data_parts<'a>(
    parts: &mut Vec<&'a str>,
    data: &'a BTreeMap<String, String>,
) {
    for (key, value) in data {
        parts.push(key);
        parts.push(value);
    }
}

pub fn feature_create_key(
    id: &str,
    expected_version: i64,
    category: &str,
    title: &str,
    owner_id: &str,
    due_date: &str,
    data: &BTreeMap<String, String>,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let title = js_trim(title);
    let owner_id = js_trim(owner_id);
    let due_date = js_trim(due_date);
    let mut parts: Vec<&str> = vec!["feature.create", nonce, id, &version, category, title, owner_id, due_date];
    feature_data_parts(&mut parts, data);
    Some(command_key("legal-feature-create", &parts))
}

pub fn feature_update_key(
    id: &str,
    expected_version: i64,
    category: &str,
    feature_id: &str,
    feature_version: i64,
    data: &BTreeMap<String, String>,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let feature_version = feature_version.to_string();
    let reason = js_trim(reason);
    let mut parts: Vec<&str> = vec![
        "feature.update",
        nonce,
        id,
        &version,
        category,
        feature_id,
        &feature_version,
        reason,
    ];
    feature_data_parts(&mut parts, data);
    Some(command_key("legal-feature-update", &parts))
}

pub fn feature_transition_key(
    id: &str,
    expected_version: i64,
    category: &str,
    feature_id: &str,
    feature_version: i64,
    state: &str,
    data: &BTreeMap<String, String>,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let feature_version = feature_version.to_string();
    let reason = js_trim(reason);
    let mut parts: Vec<&str> = vec![
        "feature.transition",
        nonce,
        id,
        &version,
        category,
        feature_id,
        &feature_version,
        state,
        reason,
    ];
    feature_data_parts(&mut parts, data);
    Some(command_key("legal-feature-transition", &parts))
}

const KEY_UNAVAILABLE: &str =
    "secure request key is unavailable; reload the page, then try again";

fn nonce_valid(nonce: &str) -> bool {
    nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub fn transition_key(
    id: &str,
    expected_version: i64,
    state: &str,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let reason = js_trim(reason);
    Some(command_key(
        "legal-transition",
        &[nonce, id, &version, state, reason],
    ))
}

pub fn checked_owner(owner: &str) -> Option<String> {
    let owner = js_trim(owner);
    if !owner.is_empty() && owner.chars().count() <= 200 && !owner.chars().any(char::is_control) {
        Some(owner.to_owned())
    } else {
        None
    }
}

pub fn assignable_state(state: &str) -> bool {
    !matches!(
        state,
        "archived" | "cancelled" | "closed" | "completed" | "terminated" | "expired"
    )
}

pub fn assign_key(
    id: &str,
    expected_version: i64,
    owner: &str,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let owner = js_trim(owner);
    let reason = js_trim(reason);
    Some(command_key(
        "legal-assign",
        &[nonce, id, &version, owner, reason],
    ))
}

pub fn revisionable_kind(kind: &str) -> bool {
    matches!(kind, "contract" | "rule" | "template")
}

pub fn checked_revision_title(title: &str) -> Option<String> {
    let title = js_trim(title);
    if (3..=240).contains(&title.chars().count()) {
        Some(title.to_owned())
    } else {
        None
    }
}

pub fn revision_key(
    id: &str,
    expected_version: i64,
    title: &str,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let title = js_trim(title);
    let reason = js_trim(reason);
    Some(command_key(
        "legal-revision",
        &[nonce, id, &version, title, reason],
    ))
}

pub fn template_variables(body: &str) -> Vec<String> {
    let bytes = body.as_bytes();
    let mut names: Vec<String> = Vec::new();
    let mut index = 0_usize;
    while index < bytes.len() {
        if bytes[index] == b'{' && bytes.get(index + 1) == Some(&b'{') {
            let start = index + 2;
            if bytes.get(start).is_some_and(|byte| byte.is_ascii_alphabetic()) {
                let mut end = start + 1;
                while bytes
                    .get(end)
                    .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
                {
                    end += 1;
                }
                if bytes.get(end) == Some(&b'}') && bytes.get(end + 1) == Some(&b'}') {
                    let name = &body[start..end];
                    if !names.iter().any(|seen| seen == name) {
                        names.push(name.to_owned());
                    }
                    index = end + 2;
                    continue;
                }
            }
        }
        index += body[index..]
            .chars()
            .next()
            .map_or(1, char::len_utf8);
    }
    names
}

pub fn checked_template_values(
    values: &BTreeMap<String, String>,
) -> Option<BTreeMap<String, String>> {
    if values.len() > 100 {
        return None;
    }
    let mut checked = BTreeMap::new();
    for (name, value) in values {
        let name_len = name.chars().count();
        if !(1..=100).contains(&name_len)
            || name.chars().any(|c| c.is_control())
            || value.chars().count() > 10_000
        {
            return None;
        }
        checked.insert(name.clone(), value.clone());
    }
    Some(checked)
}

pub fn template_apply_key(
    id: &str,
    expected_version: i64,
    template_id: &str,
    values: &BTreeMap<String, String>,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let mut parts: Vec<&str> = vec![nonce, id, &version, template_id];
    for (name, value) in values {
        parts.push(name);
        parts.push(value);
    }
    Some(command_key("legal-template-apply", &parts))
}

pub fn checked_comment(body: &str) -> Option<String> {
    let body = js_trim(body);
    if !body.is_empty()
        && body.chars().count() <= 20_000
        && !body.chars().any(char::is_control)
    {
        Some(body.to_owned())
    } else {
        None
    }
}

pub fn comment_key(
    id: &str,
    expected_version: i64,
    body: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let body = js_trim(body);
    Some(command_key(
        "legal-comment",
        &[nonce, id, &version, "internal", body],
    ))
}

pub const RELATIONS: [&str; 5] = ["related", "evidence", "amends", "obligation", "derived"];

pub fn valid_relation(relation: &str) -> bool {
    RELATIONS.contains(&relation)
}

pub fn checked_target(target: &str) -> Option<String> {
    let target = js_trim(target);
    if !target.is_empty() && target.chars().count() <= 200 && !target.chars().any(char::is_control) {
        Some(target.to_owned())
    } else {
        None
    }
}

pub fn link_key(
    id: &str,
    expected_version: i64,
    target: &str,
    relation: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let target = js_trim(target);
    let relation = js_trim(relation);
    Some(command_key(
        "legal-link",
        &[nonce, id, &version, target, relation],
    ))
}

pub fn checked_name(name: &str) -> Option<String> {
    let name = js_trim(name);
    if !name.is_empty() && name.chars().count() <= 200 && !name.chars().any(char::is_control) {
        Some(name.to_owned())
    } else {
        None
    }
}

pub fn checked_text(body: &str) -> Option<String> {
    let body = js_trim(body);
    if !body.is_empty() && body.chars().count() <= 200_000 {
        Some(body.to_owned())
    } else {
        None
    }
}

pub fn doc_key(
    id: &str,
    expected_version: i64,
    name: &str,
    body: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let name = js_trim(name);
    let body = js_trim(body);
    Some(command_key(
        "legal-document",
        &[nonce, id, &version, name, body],
    ))
}

pub fn hold_key(
    id: &str,
    expected_version: i64,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let reason = js_trim(reason);
    Some(command_key(
        "legal-hold",
        &[nonce, id, &version, reason],
    ))
}

pub fn checked_hold_id(hold_id: &str) -> Option<String> {
    let hold_id = js_trim(hold_id);
    if !hold_id.is_empty()
        && hold_id.chars().count() <= 200
        && !hold_id.chars().any(char::is_control)
    {
        Some(hold_id.to_owned())
    } else {
        None
    }
}

pub fn hold_request_key(
    id: &str,
    expected_version: i64,
    hold_id: &str,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let hold_id = js_trim(hold_id);
    let reason = js_trim(reason);
    Some(command_key(
        "legal-hold-request-release",
        &[nonce, id, &version, hold_id, reason],
    ))
}

pub fn hold_release_key(
    id: &str,
    expected_version: i64,
    hold_id: &str,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let hold_id = js_trim(hold_id);
    let reason = js_trim(reason);
    Some(command_key(
        "legal-hold-release",
        &[nonce, id, &version, hold_id, reason],
    ))
}

pub fn checked_access(access: &str) -> Option<String> {
    match access {
        "read" | "edit" | "remove" => Some(access.to_owned()),
        _ => None,
    }
}

pub fn checked_email(email: &str) -> Option<String> {
    let email = js_trim(email);
    let len = email.chars().count();
    if (3..=320).contains(&len)
        && email.contains('@')
        && !email.chars().any(char::is_control)
    {
        Some(email.to_lowercase())
    } else {
        None
    }
}

pub fn checked_document(document_id: &str) -> Option<String> {
    let document_id = js_trim(document_id);
    if !document_id.is_empty()
        && document_id.chars().count() <= 200
        && !document_id.chars().any(char::is_control)
    {
        Some(document_id.to_owned())
    } else {
        None
    }
}

pub fn checked_ack_note(note: &str) -> Option<String> {
    let note = js_trim(note);
    if (10..=4000).contains(&note.chars().count())
        && !note.chars().any(char::is_control)
    {
        Some(note.to_owned())
    } else {
        None
    }
}

pub fn checked_share_expiry(date: &str) -> Option<i64> {
    if !valid_citation_date(date) {
        return None;
    }
    let parse = |range: std::ops::Range<usize>| -> i64 {
        date[range].parse().unwrap_or(0)
    };
    let (year, month, day) = (parse(0..4), parse(5..7), parse(8..10));
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = if shifted >= 0 {
        shifted / 400
    } else {
        (shifted - 399) / 400
    };
    let yoe = shifted - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    let millis = days.checked_mul(86_400_000)?;
    if millis > 0 { Some(millis) } else { None }
}

pub fn member_key(
    id: &str,
    expected_version: i64,
    user_id: &str,
    access: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let user_id = js_trim(user_id);
    Some(command_key(
        "legal-member",
        &[nonce, id, &version, user_id, access],
    ))
}

pub fn share_key(
    id: &str,
    expected_version: i64,
    document_id: &str,
    email: &str,
    expires_at: i64,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let expiry = expires_at.to_string();
    Some(command_key(
        "legal-share",
        &[nonce, id, &version, document_id, email, &expiry],
    ))
}

pub fn share_revoke_key(
    id: &str,
    expected_version: i64,
    share_id: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let share_id = js_trim(share_id);
    Some(command_key(
        "legal-share-revoke",
        &[nonce, id, &version, share_id],
    ))
}

pub fn hold_ack_key(
    id: &str,
    expected_version: i64,
    hold_id: &str,
    note: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let hold_id = js_trim(hold_id);
    let note = js_trim(note);
    Some(command_key(
        "legal-hold-acknowledge",
        &[nonce, id, &version, hold_id, note],
    ))
}

pub fn checked_retention_id(value: &str) -> Option<String> {
    let value = js_trim(value);
    if !value.is_empty()
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
    {
        Some(value.to_owned())
    } else {
        None
    }
}

pub fn retention_assignable(state: &str) -> bool {
    matches!(state, "archived" | "closed" | "completed" | "expired" | "terminated")
}

pub fn valid_decide_action(action: &str) -> bool {
    matches!(action, "approve" | "cancel" | "retry")
}

pub fn destruction_actionable(action: &str, state: &str) -> bool {
    match action {
        "approve" => state == "requested",
        "cancel" => matches!(state, "requested" | "approved" | "blocked" | "failed"),
        "retry" => matches!(state, "blocked" | "failed" | "executing"),
        _ => false,
    }
}

pub fn retention_assign_key(
    id: &str,
    expected_version: i64,
    policy_id: &str,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let policy_id = js_trim(policy_id);
    let reason = js_trim(reason);
    Some(command_key(
        "legal-retention-assign",
        &[nonce, id, &version, policy_id, reason],
    ))
}

pub fn retention_request_key(
    id: &str,
    expected_version: i64,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let reason = js_trim(reason);
    Some(command_key(
        "legal-retention-request",
        &[nonce, id, &version, reason],
    ))
}

pub fn retention_decide_key(
    id: &str,
    expected_version: i64,
    request_id: &str,
    action: &str,
    confirmation: &str,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) || !valid_decide_action(action) {
        return None;
    }
    let version = expected_version.to_string();
    let request_id = js_trim(request_id);
    let confirmation = js_trim(confirmation);
    let reason = js_trim(reason);
    let scope = match action {
        "approve" => "legal-retention-approve",
        "cancel" => "legal-retention-cancel",
        _ => "legal-retention-retry",
    };
    Some(command_key(
        scope,
        &[nonce, id, &version, request_id, action, confirmation, reason],
    ))
}

pub fn checked_knowledge_query(query: &str) -> Option<String> {
    let query = js_trim(query);
    let len = query.chars().count();
    if (2..=200).contains(&len) && !query.chars().any(char::is_control) {
        Some(query.to_owned())
    } else {
        None
    }
}

pub fn checked_rule_id(rule_id: &str) -> Option<String> {
    let rule_id = js_trim(rule_id);
    if !rule_id.is_empty()
        && rule_id.chars().count() <= 200
        && !rule_id.chars().any(char::is_control)
    {
        Some(rule_id.to_owned())
    } else {
        None
    }
}

pub fn checked_source_title(title: &str) -> Option<String> {
    let title = js_trim(title);
    if (3..=300).contains(&title.chars().count()) && !title.chars().any(char::is_control) {
        Some(title.to_owned())
    } else {
        None
    }
}

pub fn checked_official_url(value: &str) -> Option<String> {
    let value = js_trim(value);
    if value.is_empty()
        || value.contains('#')
        || value.chars().any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return None;
    }
    let rest = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("HTTPS://"))?;
    let authority_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let tail = &rest[authority_end..];
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let host = match authority.split_once(':') {
        Some((host, port)) => {
            if port.contains(':') || (!port.is_empty() && port.parse::<u16>().ok() != Some(443)) {
                return None;
            }
            host
        }
        None => authority,
    };
    let host = host.to_ascii_lowercase();
    if host.is_empty()
        || host.ends_with('.')
        || !host.ends_with(".go.th")
        || host.bytes().any(|byte| {
            !(byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || matches!(byte, b'.' | b'-' | b'_'))
        })
        || host.split('.').any(|label| label.is_empty())
    {
        return None;
    }
    let (path, query) = match tail.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (tail, None),
    };
    let path = if path.is_empty() { "/" } else { path };
    Some(match query {
        Some(query) => format!("https://{host}{path}?{query}"),
        None => format!("https://{host}{path}"),
    })
}

pub fn law_source_key(
    id: &str,
    expected_version: i64,
    title: &str,
    source_url: &str,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let title = js_trim(title);
    let source_url = js_trim(source_url);
    let reason = js_trim(reason);
    Some(command_key(
        "legal-law-source-register",
        &[nonce, id, &version, title, source_url, reason],
    ))
}

pub fn checked_revision_label(label: &str) -> Option<String> {
    let label = js_trim(label);
    if (1..=200).contains(&label.chars().count()) && !label.chars().any(char::is_control) {
        Some(label.to_owned())
    } else {
        None
    }
}

pub fn checked_basis(basis: &str) -> Option<String> {
    let basis = js_trim(basis);
    if (10..=12_000).contains(&basis.chars().count()) && !basis.chars().any(char::is_control) {
        Some(basis.to_owned())
    } else {
        None
    }
}

pub fn checked_law_chunks(chunks: &[LawChunk]) -> Option<Vec<LawChunk>> {
    if !(1..=300).contains(&chunks.len()) {
        return None;
    }
    let mut total = 0usize;
    let mut out = Vec::with_capacity(chunks.len());
    for chunk in chunks {
        let section = js_trim(&chunk.section);
        let text = js_trim(&chunk.text);
        if !(1..=10_000).contains(&chunk.page)
            || section.chars().count() > 200
            || section.chars().any(char::is_control)
            || !(1..=12_000).contains(&text.chars().count())
            || text.chars().any(char::is_control)
        {
            return None;
        }
        total += text.chars().count();
        if total > 200_000 {
            return None;
        }
        out.push(LawChunk {
            page: chunk.page,
            page_mapping: chunk.page_mapping,
            section: section.to_owned(),
            text: text.to_owned(),
        });
    }
    Some(out)
}

pub fn checked_law_import(import: &LawRevisionImport) -> Option<LawRevisionImport> {
    let source_id = checked_rule_id(&import.source_id)?;
    let document_id = checked_rule_id(&import.document_id)?;
    let method = js_trim(&import.extraction_method);
    if method != "manual" && method != "ocr" {
        return None;
    }
    let inspection_id = match &import.inspection_id {
        Some(value) => Some(checked_rule_id(value)?),
        None => None,
    };
    if method == "ocr" && inspection_id.is_none() {
        return None;
    }
    let revision_label = checked_revision_label(&import.revision_label)?;
    let published_on = js_trim(&import.published_on);
    let effective_from = js_trim(&import.effective_from);
    if !valid_citation_date(published_on) || !valid_citation_date(effective_from) {
        return None;
    }
    let effective_until = match &import.effective_until {
        Some(value) => {
            let value = js_trim(value);
            if value.is_empty() {
                None
            } else if valid_citation_date(value) && value > effective_from {
                Some(value.to_owned())
            } else {
                return None;
            }
        }
        None => None,
    };
    let chunks = checked_law_chunks(&import.chunks)?;
    let reason = checked_reason(&import.reason)?;
    Some(LawRevisionImport {
        source_id,
        document_id,
        extraction_method: method.to_owned(),
        inspection_id,
        revision_label,
        published_on: published_on.to_owned(),
        effective_from: effective_from.to_owned(),
        effective_until,
        chunks,
        reason,
    })
}

fn law_chunks_text(chunks: &[LawChunk]) -> String {
    chunks
        .iter()
        .map(|chunk| {
            format!(
                "{}|{}|{}|{}",
                chunk.page, chunk.page_mapping, chunk.section, chunk.text
            )
        })
        .collect::<Vec<String>>()
        .join("\n")
}

pub fn law_revision_import_key(
    id: &str,
    expected_version: i64,
    import: &LawRevisionImport,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let chunks = law_chunks_text(&import.chunks);
    let until = import.effective_until.as_deref().unwrap_or_default();
    let inspection = import.inspection_id.as_deref().unwrap_or_default();
    Some(command_key(
        "legal-law-revision-import",
        &[
            nonce,
            id,
            &version,
            js_trim(&import.source_id),
            js_trim(&import.document_id),
            js_trim(&import.extraction_method),
            inspection,
            js_trim(&import.revision_label),
            js_trim(&import.published_on),
            js_trim(&import.effective_from),
            until,
            &chunks,
            js_trim(&import.reason),
        ],
    ))
}

pub fn law_revision_approve_key(
    id: &str,
    expected_version: i64,
    revision_id: &str,
    revision_version: i64,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) || revision_version < 1 {
        return None;
    }
    let version = expected_version.to_string();
    let seen = revision_version.to_string();
    Some(command_key(
        "legal-law-revision-approve",
        &[
            nonce,
            id,
            &version,
            js_trim(revision_id),
            &seen,
            js_trim(reason),
        ],
    ))
}

pub fn law_revision_retire_key(
    id: &str,
    expected_version: i64,
    revision_id: &str,
    revision_version: i64,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) || revision_version < 1 {
        return None;
    }
    let version = expected_version.to_string();
    let seen = revision_version.to_string();
    Some(command_key(
        "legal-law-revision-retire",
        &[
            nonce,
            id,
            &version,
            js_trim(revision_id),
            &seen,
            js_trim(reason),
        ],
    ))
}

pub fn law_applicability_propose_key(
    id: &str,
    expected_version: i64,
    revision_id: &str,
    applies: bool,
    basis: &str,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let applies_text = if applies { "true" } else { "false" };
    Some(command_key(
        "legal-law-applicability-propose",
        &[
            nonce,
            id,
            &version,
            js_trim(revision_id),
            applies_text,
            js_trim(basis),
            js_trim(reason),
        ],
    ))
}

pub fn law_applicability_approve_key(
    id: &str,
    expected_version: i64,
    applicability_id: &str,
    applicability_version: i64,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) || applicability_version < 1 {
        return None;
    }
    let version = expected_version.to_string();
    let seen = applicability_version.to_string();
    Some(command_key(
        "legal-law-applicability-approve",
        &[
            nonce,
            id,
            &version,
            js_trim(applicability_id),
            &seen,
            js_trim(reason),
        ],
    ))
}

pub fn checked_knowledge_import(import: &KnowledgeImport) -> Option<KnowledgeImport> {
    let document_id = checked_rule_id(&import.document_id)?;
    let method = js_trim(&import.extraction_method);
    if method != "manual" && method != "ocr" {
        return None;
    }
    let inspection_id = match &import.inspection_id {
        Some(value) => Some(checked_rule_id(value)?),
        None => None,
    };
    if method == "ocr" && inspection_id.is_none() {
        return None;
    }
    let chunks = checked_law_chunks(&import.chunks)?;
    let reason = checked_reason(&import.reason)?;
    Some(KnowledgeImport {
        document_id,
        extraction_method: method.to_owned(),
        inspection_id,
        chunks,
        reason,
    })
}

pub fn knowledge_import_key(
    id: &str,
    expected_version: i64,
    import: &KnowledgeImport,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let chunks = law_chunks_text(&import.chunks);
    let inspection = import.inspection_id.as_deref().unwrap_or_default();
    Some(command_key(
        "legal-knowledge-import",
        &[
            nonce,
            id,
            &version,
            js_trim(&import.document_id),
            js_trim(&import.extraction_method),
            inspection,
            &chunks,
            js_trim(&import.reason),
        ],
    ))
}

pub fn text_review_approve_key(
    id: &str,
    expected_version: i64,
    text_review_id: &str,
    text_review_version: i64,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) || text_review_version < 1 {
        return None;
    }
    let version = expected_version.to_string();
    let seen = text_review_version.to_string();
    Some(command_key(
        "legal-knowledge-approve",
        &[
            nonce,
            id,
            &version,
            js_trim(text_review_id),
            &seen,
            js_trim(reason),
        ],
    ))
}

pub fn checked_source(source: &str) -> Option<String> {
    let source = js_trim(source);
    if !source.is_empty() && source.chars().count() <= 200 && !source.chars().any(char::is_control) {
        Some(source.to_owned())
    } else {
        None
    }
}

pub fn valid_citation_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| -> Option<i64> {
        let mut number = 0_i64;
        for byte in &bytes[range] {
            if !byte.is_ascii_digit() {
                return None;
            }
            number = number * 10 + i64::from(*byte - b'0');
        }
        Some(number)
    };
    let (Some(year), Some(month), Some(day)) = (digits(0..4), digits(5..7), digits(8..10)) else {
        return false;
    };
    if !(1..=12).contains(&month) || day < 1 {
        return false;
    }
    let leap = year % 4 == 0 && year % 100 != 0 || year % 400 == 0;
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        _ => 28,
    };
    day <= days
}

type CreateSpec = (&'static str, &'static str, u8, bool);

const CREATE_SPECS: [(&str, &[CreateSpec]); 12] = [
    (
        "request",
        &[
            ("requestType", "Request type", 0, true),
            ("question", "Question / advice requested", 0, true),
            ("advice", "Legal advice", 0, false),
        ],
    ),
    (
        "matter",
        &[
            ("caseNumber", "Case number", 0, false),
            ("authority", "Court / authority", 0, false),
            ("parties", "Parties", 0, true),
            ("claim", "Claim and relief", 0, false),
            ("exposure", "Exposure (minor currency units)", 1, false),
            ("strategy", "Strategy / orders / appeal", 0, false),
            ("counsel", "Counsel", 0, false),
            ("outcome", "Settlement / enforcement", 0, false),
        ],
    ),
    (
        "contract",
        &[
            ("contractType", "Contract type", 0, true),
            ("parties", "Parties and signatory authority", 0, true),
            ("value", "Value (minor currency units)", 1, false),
            ("effectiveDate", "Effective date", 2, false),
            ("endDate", "Expiry date", 2, false),
            ("renewalTerms", "Renewal / termination terms", 0, false),
        ],
    ),
    (
        "obligation",
        &[
            ("obligationType", "Delivery / payment / guarantee / insurance", 0, true),
            ("requirement", "Requirement", 0, true),
            ("completionEvidence", "Completion evidence", 0, false),
            ("escalationOwner", "Escalation owner user ID", 0, false),
        ],
    ),
    (
        "compliance",
        &[
            ("source", "Official source URL", 0, true),
            ("applicability", "Applicability assessment", 0, true),
            ("control", "Control and evidence", 0, false),
            ("finding", "Finding / corrective action", 0, false),
        ],
    ),
    (
        "license",
        &[
            ("licenseNumber", "License number", 0, false),
            ("issuer", "Issuing authority", 0, true),
            ("conditions", "Conditions", 0, false),
            ("issuedDate", "Issued date", 2, false),
            ("renewalEvidence", "Renewal evidence", 0, false),
        ],
    ),
    (
        "corporate",
        &[
            ("recordType", "Resolution / minutes / power of attorney", 0, true),
            ("authority", "Authorized person and limits", 0, false),
            ("meetingDate", "Meeting date", 2, false),
            ("resolution", "Resolution", 0, false),
        ],
    ),
    (
        "ip",
        &[
            ("assetType", "Trademark / copyright / patent / domain", 0, true),
            ("rightsOwner", "Rights owner", 0, true),
            ("applicationNumber", "Application / registration number", 0, false),
            ("classes", "Goods / services classes", 0, false),
            ("licenseTerms", "Licensing / infringement", 0, false),
        ],
    ),
    (
        "privacy",
        &[
            ("recordType", "Processing / subject request / breach", 0, true),
            ("purpose", "Purpose and lawful basis", 0, true),
            ("dataCategories", "Data categories / subjects", 0, false),
            ("recipients", "Recipients / transfers", 0, false),
            ("response", "Assessment / response evidence", 0, false),
        ],
    ),
    (
        "counsel",
        &[
            ("firm", "Firm / lawyer", 0, true),
            ("conflicts", "Conflict check and outcome", 0, true),
            ("budget", "Budget (minor currency units)", 1, false),
            ("minutes", "Time worked (minutes)", 1, false),
            ("fees", "Fees (minor currency units)", 1, false),
            ("financeReference", "Finance request reference", 0, false),
        ],
    ),
    (
        "template",
        &[
            ("templateType", "Template / clause", 0, true),
            ("variables", "Variables (one per line)", 0, false),
            ("body", "Document / clause text", 0, true),
            ("alternative", "Alternative wording", 0, false),
        ],
    ),
    (
        "rule",
        &[
            ("source", "Official source URL", 0, true),
            ("effectiveDate", "Effective date (required before activation)", 2, false),
            ("applicability", "Applicability", 0, true),
            ("procedure", "Procedure / calculation specification", 0, true),
            ("reviewNote", "Review evidence", 0, false),
        ],
    ),
];

fn create_specs(kind: &str) -> &'static [CreateSpec] {
    CREATE_SPECS
        .iter()
        .find(|(name, _)| *name == kind)
        .map(|(_, specs)| *specs)
        .unwrap_or(&[])
}

pub fn create_fields(kind: &str) -> Vec<CreateFieldSpec> {
    create_specs(kind)
        .iter()
        .map(|(key, label, ty, required)| CreateFieldSpec {
            key,
            label,
            number: *ty == 1,
            date: *ty == 2,
            required: *required,
        })
        .collect()
}

fn valid_timezone(value: &str) -> bool {
    if value == "UTC" || value == "GMT" {
        return true;
    }
    let mut segments = value.split('/');
    let first = segments.next().unwrap_or_default();
    !first.is_empty()
        && first.bytes().all(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        && segments.all(|segment| {
            !segment.is_empty()
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'+' | b'-'))
        })
        && value.contains('/')
}

fn https_source(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    !host.is_empty()
        && !value.chars().any(|ch| ch.is_control() || ch.is_whitespace())
        && !host.contains('@')
        && host.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b':'))
}

fn code_or<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    let value = js_trim(value);
    if value.is_empty() { fallback } else { value }
}

pub fn checked_create_item(create: &LegalCreate) -> Option<Value> {
    if !valid_kind(&create.kind) {
        return None;
    }
    let title = js_trim(&create.title);
    if !(2..=240).contains(&title.chars().count()) {
        return None;
    }
    if create.description.chars().count() > 20_000 {
        return None;
    }
    let classification = code_or(&create.classification, "confidential");
    if !matches!(classification, "internal" | "confidential" | "restricted") {
        return None;
    }
    let country = code_or(&create.country, "TH");
    if country.chars().count() != 2 || !country.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return None;
    }
    let jurisdiction = code_or(&create.jurisdiction, "Thailand");
    if jurisdiction.chars().count() > 200 {
        return None;
    }
    let language = code_or(&create.language, "th");
    if !(2..=40).contains(&language.chars().count()) {
        return None;
    }
    let currency = code_or(&create.currency, "THB");
    if currency.chars().count() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return None;
    }
    let timezone = code_or(&create.timezone, "Asia/Bangkok");
    if !valid_timezone(timezone) {
        return None;
    }
    let priority = code_or(&create.priority, "normal");
    if !matches!(priority, "normal" | "high" | "urgent") {
        return None;
    }
    let due_date = match &create.due_date {
        None => None,
        Some(value) if js_trim(value).is_empty() => None,
        Some(value) if valid_citation_date(js_trim(value)) => Some(js_trim(value).to_owned()),
        Some(_) => return None,
    };
    let owner_id = checked_owner(&create.owner_id)?;
    let specs = create_specs(&create.kind);
    let mut data = serde_json::Map::new();
    for field in &create.data {
        let key = js_trim(&field.key);
        let Some(spec) = specs.iter().find(|(name, _, _, _)| *name == key) else {
            return None;
        };
        if data.contains_key(key) {
            return None;
        }
        match &field.value {
            CreateValue::Text(text) => {
                if text.chars().count() > 50_000 || spec.2 == 1 {
                    return None;
                }
                if spec.2 == 2 && !js_trim(text).is_empty() && !valid_citation_date(js_trim(text)) {
                    return None;
                }
                if key == "escalationOwner"
                    && !js_trim(text).is_empty()
                    && checked_owner(text).is_none()
                {
                    return None;
                }
                data.insert(key.to_owned(), Value::String(text.clone()));
            }
            CreateValue::Number(number) => {
                if spec.2 != 1 || !(0..=9_007_199_254_740_991).contains(number) {
                    return None;
                }
                data.insert(key.to_owned(), Value::Number((*number).into()));
            }
        }
    }
    for (key, _, _, required) in specs {
        if !required {
            continue;
        }
        let blank = match data.get(*key) {
            None => true,
            Some(Value::String(text)) => js_trim(text).is_empty(),
            Some(Value::Number(number)) => number.to_string().trim().is_empty(),
            Some(_) => false,
        };
        if blank {
            return None;
        }
    }
    let text_of = |key: &str| data.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
    if create.kind == "contract" {
        let start = text_of("effectiveDate");
        let end = text_of("endDate");
        if !start.is_empty() && !end.is_empty() && end < start {
            return None;
        }
    }
    if matches!(create.kind.as_str(), "rule" | "compliance") && !https_source(&text_of("source")) {
        return None;
    }
    Some(serde_json::json!({
        "kind": create.kind,
        "title": title,
        "description": create.description,
        "classification": classification,
        "country": country,
        "jurisdiction": jurisdiction,
        "language": language,
        "currency": currency,
        "timezone": timezone,
        "priority": priority,
        "dueDate": due_date,
        "ownerId": owner_id,
        "data": Value::Object(data),
    }))
}

pub fn create_key(item: &Value, nonce: &str) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let body = item.to_string();
    Some(command_key("legal-create", &[nonce, &body]))
}

pub fn convert_key(id: &str, expected_version: i64, item: &Value, nonce: &str) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let body = item.to_string();
    Some(command_key(
        "legal-convert",
        &[nonce, id, &version, &body],
    ))
}

pub const THAILAND_PACK_VERSION: &str = "TH-2026-09-19.1";

pub const THAILAND_REVIEW_PACK: [(&str, &str, &str, &str); 6] = [
    (
        "ไทย · ตรวจอากรแสตมป์",
        "https://www.rd.go.th/2593.html",
        "ตรวจประเภทตราสาร คู่สัญญา ประเทศที่ทำตราสาร และข้อยกเว้นตามข้อเท็จจริง",
        "ระบุประเภทตราสารและฐานคำนวณจากฉบับที่จะลงนาม ตรวจอัตราและกำหนดชำระจากแหล่งทางการ บันทึกผู้มีหน้าที่ชำระ ยื่นผ่านช่องทางที่ได้รับอนุญาต แนบใบเสร็จและรหัสรับรอง ห้ามใช้กำหนดวันที่คาดเดา",
    ),
    (
        "ไทย · อำนาจนิติบุคคลและมติ",
        "https://ebiz.dbd.go.th/eservice-web/index.xhtml",
        "นิติบุคคลไทยที่เป็นคู่สัญญาหรือ Company ของเรื่อง",
        "ใช้ Company เดิม ตรวจหนังสือรับรองล่าสุด เงื่อนไขกรรมการและตราประทับ เชื่อมมติหรือหนังสือมอบอำนาจฉบับที่ตรวจแล้ว บันทึกวงเงิน วันเริ่มและวันสิ้นสุด ให้ผู้ตรวจอิสระรับรองก่อนลงนาม",
    ),
    (
        "ไทย · ใบอนุญาตโรงแรม",
        "https://multi.dopa.go.th/omd3/assets/modules/work_manual/uploads/2466e86bf2e71dc019d68c84fb681bcf67aec3acf17da2188687223106266222.pdf",
        "สถานประกอบการที่ฝ่ายกฎหมายประเมินว่าอยู่ในขอบเขตกฎหมายโรงแรม",
        "ตรวจประเภทและข้อยกเว้นของสถานประกอบการ ระบุผู้รับใบอนุญาต สถานที่ หน่วยงาน และเงื่อนไขจากใบอนุญาตจริง บันทึกวันหมดอายุและกำหนดยื่นที่ผู้ตรวจยืนยัน แนบคำขอและผลรับเรื่อง ติดตามการต่ออายุและเงื่อนไขที่ต้องแก้ไข",
    ),
    (
        "ไทย · ใบอนุญาตค้าปลีกสินค้าเฉพาะ",
        "https://www.excise.go.th/excise2017/SERVICE/E-SERVICE/index.htm",
        "ร้านที่จำหน่ายสินค้าซึ่งต้องขออนุญาต เช่น สุราหรือยาสูบ ตามผลประเมินของฝ่ายกฎหมาย",
        "ตรวจชนิดสินค้า ประเภทใบอนุญาต สถานที่ ผู้รับอนุญาต และข้อกำหนดที่ใช้จริง ลงทะเบียนใบอนุญาตและหลักฐานการชำระค่าธรรมเนียม ตั้งงานต่ออายุจากวันที่ที่ตรวจรับแล้ว ตรวจเงื่อนไขระดับท้องถิ่นเพิ่มเติม",
    ),
    (
        "ไทย · ความเป็นส่วนตัว",
        "https://www.ocs.go.th/searchlaw/law-index/item/224",
        "กิจกรรมข้อมูลที่ผู้ตรวจยืนยันว่าอยู่ภายใต้กฎหมายคุ้มครองข้อมูลส่วนบุคคลและกฎหมายเฉพาะที่เกี่ยวข้อง",
        "ระบุบทบาทผู้ควบคุมหรือผู้ประมวลผล วัตถุประสงค์ ฐานกฎหมาย กลุ่มข้อมูล ผู้รับ ระยะเก็บ และมาตรการ แยกงานคำขอเจ้าของข้อมูลและเหตุละเมิด ตรวจตัวตนหรือผลกระทบ ให้ผู้ตรวจยืนยันกำหนดแจ้งก่อนตั้งงาน และเก็บหลักฐานการตอบหรือแจ้ง",
    ),
    (
        "ไทย · การลงนามอิเล็กทรอนิกส์",
        "https://erc.etda.or.th/th/article/law-e-contract?category=digital-business",
        "เอกสารที่ฝ่ายกฎหมายยืนยันว่าสามารถใช้วิธีลงนามอิเล็กทรอนิกส์ที่เลือกได้",
        "ตรวจประเภทเอกสาร ความเหมาะสมของวิธีพิสูจน์ตัวตน อำนาจผู้ลงนาม และความยินยอม ล็อกฉบับที่อนุมัติ เก็บ hash และหลักฐานเหตุการณ์ หากตรวจ PDF ให้แยกความสมบูรณ์ chain การเพิกถอน วันหมดอายุและ timestamp ผลทางเทคนิคไม่แทนข้อวินิจฉัยผลทางกฎหมาย",
    ),
];

pub const THAILAND_TEMPLATES: [(&str, &str, &str); 4] = [
    (
        "ร่างสัญญาบริการธุรกิจ",
        "company\ncounterparty\nservices\nfee\nterm\nnotice",
        "สัญญาบริการระหว่าง {{company}} และ {{counterparty}}\n\n1. ขอบเขตบริการ\n{{services}}\n\n2. ค่าบริการและเงื่อนไขการชำระ\n{{fee}}\n\n3. ระยะเวลาและการส่งมอบ\n{{term}}\n\n4. การแจ้งและการเลิกสัญญา\n{{notice}}\n\nฉบับร่างนี้ต้องให้ฝ่ายกฎหมายตรวจข้อกำหนดด้านความรับผิด ข้อมูล ทรัพย์สินทางปัญญา ข้อพิพาท และกฎหมายที่ใช้ก่อนอนุมัติ",
    ),
    (
        "ร่างข้อกำหนดรักษาความลับ",
        "purpose\ninformation\nrecipients\nduration\nreturn",
        "วัตถุประสงค์ที่อนุญาต: {{purpose}}\nขอบเขตข้อมูล: {{information}}\nผู้รับข้อมูลที่ได้รับอนุญาต: {{recipients}}\nระยะเวลาผูกพัน: {{duration}}\nการคืนหรือทำลายข้อมูล: {{return}}\nผู้ตรวจต้องกำหนดข้อยกเว้น การเปิดเผยตามกฎหมาย และความสัมพันธ์กับ legal hold ก่อนใช้",
    ),
    (
        "ร่างบริการโรงแรมและจัดงาน",
        "hotel\ncustomer\nevent\nprice\ncancellation",
        "ผู้ให้บริการ {{hotel}}\nลูกค้า {{customer}}\nรายละเอียดห้องพักหรือการจัดงาน {{event}}\nราคาและการชำระ {{price}}\nการเปลี่ยนแปลง ยกเลิก และคืนเงิน {{cancellation}}\nฝ่ายกฎหมายต้องตรวจนโยบายข้อมูลผู้เข้าพัก ข้อจำกัดความรับผิด และใบอนุญาตที่เกี่ยวข้อง",
    ),
    (
        "ร่างจัดซื้อสินค้าค้าปลีก",
        "buyer\nsupplier\ngoods\ndelivery\nacceptance\npayment",
        "ผู้ซื้อ {{buyer}}\nผู้ขาย {{supplier}}\nรายการและคุณสมบัติสินค้า {{goods}}\nกำหนดและสถานที่ส่งมอบ {{delivery}}\nการตรวจรับ คืนสินค้า และรับประกัน {{acceptance}}\nราคาและการชำระ {{payment}}\nฝ่ายกฎหมายต้องตรวจสิทธิในเครื่องหมาย การเรียกคืนสินค้า ความปลอดภัย และความรับผิดก่อนใช้",
    ),
];

pub fn checked_digest(digest: &str) -> Option<String> {
    let digest = js_trim(digest);
    if digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(digest.to_owned())
    } else {
        None
    }
}

pub fn thailand_rows(owner_id: &str) -> Option<Value> {
    let owner = checked_owner(owner_id)?;
    let description = format!("{THAILAND_PACK_VERSION} · รอตรวจรับ");
    let mut rows = Vec::with_capacity(
        THAILAND_REVIEW_PACK.len() + THAILAND_TEMPLATES.len(),
    );
    for (title, source, applicability, procedure) in THAILAND_REVIEW_PACK {
        rows.push(serde_json::json!({
            "kind": "rule",
            "title": title,
            "ownerId": owner,
            "description": description,
            "data": {
                "source": source,
                "applicability": applicability,
                "procedure": procedure,
                "effectiveDate": "",
                "reviewNote": "",
            },
        }));
    }
    for (title, variables, body) in THAILAND_TEMPLATES {
        rows.push(serde_json::json!({
            "kind": "template",
            "title": title,
            "ownerId": owner,
            "description": description,
            "data": {
                "templateType": "template",
                "variables": variables,
                "body": body,
            },
        }));
    }
    Some(Value::Array(rows))
}

pub fn thailand_preview_key(owner: &str, nonce: &str) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let owner = js_trim(owner);
    Some(command_key("legal-thailand-preview", &[nonce, owner]))
}

pub fn thailand_commit_key(owner: &str, digest: &str, nonce: &str) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let owner = js_trim(owner);
    let digest = js_trim(digest);
    Some(command_key(
        "legal-thailand-commit",
        &[nonce, owner, digest],
    ))
}

pub const LEGAL_RELEASE_SCOPE: &str = "legal-th-operations-v1";

pub const LEGAL_RELEASE_CRITERIA: [&str; 7] = [
    "legal_workflows",
    "legal_content",
    "legal_access",
    "legal_documents",
    "legal_ai",
    "legal_release",
    "legal_operations",
];

pub fn valid_release_criterion(criterion_id: &str) -> bool {
    LEGAL_RELEASE_CRITERIA.contains(&criterion_id)
}

pub fn checked_release_reason(reason: &str) -> Option<String> {
    let reason = js_trim(reason);
    let len = reason.chars().count();
    if (3..=2000).contains(&len) && !reason.chars().any(char::is_control) {
        Some(reason.to_owned())
    } else {
        None
    }
}

pub fn checked_release_id(id: &str) -> Option<String> {
    let id = js_trim(id);
    if !id.is_empty()
        && id.chars().count() <= 200
        && !id.chars().any(char::is_control)
        && !id.chars().any(char::is_whitespace)
    {
        Some(id.to_owned())
    } else {
        None
    }
}

fn checked_evidence_entry(entry: &ReleaseEvidence) -> Option<ReleaseEvidence> {
    if !valid_release_criterion(&entry.criterion_id) {
        return None;
    }
    let summary = checked_release_reason(&entry.summary)?;
    let reference = js_trim(&entry.reference);
    if reference.is_empty() || reference.chars().count() > 1000 {
        return None;
    }
    let sha256 = js_trim(&entry.sha256);
    if sha256.len() != 64
        || !sha256
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
    {
        return None;
    }
    Some(ReleaseEvidence {
        criterion_id: entry.criterion_id.clone(),
        summary,
        reference: reference.to_owned(),
        sha256: sha256.to_owned(),
    })
}

pub fn checked_release_evidence(entries: &[ReleaseEvidence]) -> Option<Vec<ReleaseEvidence>> {
    if entries.len() != LEGAL_RELEASE_CRITERIA.len() {
        return None;
    }
    let mut checked = Vec::with_capacity(entries.len());
    for entry in entries {
        let entry = checked_evidence_entry(entry)?;
        if checked
            .iter()
            .any(|prior: &ReleaseEvidence| prior.criterion_id == entry.criterion_id)
        {
            return None;
        }
        checked.push(entry);
    }
    if LEGAL_RELEASE_CRITERIA
        .iter()
        .any(|criterion| !checked.iter().any(|entry| entry.criterion_id == *criterion))
    {
        return None;
    }
    Some(checked)
}

pub fn release_submit_key(
    scope_version: &str,
    software_version: &str,
    configuration_revision: i64,
    setup_version: i64,
    reason: &str,
    evidence: &[ReleaseEvidence],
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let configuration = configuration_revision.to_string();
    let setup = setup_version.to_string();
    let reason = js_trim(reason);
    let mut parts: Vec<&str> = vec![
        nonce,
        scope_version,
        software_version,
        &configuration,
        &setup,
        reason,
    ];
    for entry in evidence {
        parts.push(&entry.criterion_id);
        parts.push(&entry.summary);
        parts.push(&entry.reference);
        parts.push(&entry.sha256);
    }
    Some(command_key("legal-release-submit", &parts))
}

pub fn release_review_key(
    id: &str,
    expected_version: i64,
    criterion_id: &str,
    state: &str,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let reason = js_trim(reason);
    Some(command_key(
        "legal-release-review",
        &[nonce, id, &version, criterion_id, state, reason],
    ))
}

pub fn release_revoke_key(
    id: &str,
    expected_version: i64,
    reason: &str,
    nonce: &str,
) -> Option<String> {
    if !nonce_valid(nonce) {
        return None;
    }
    let version = expected_version.to_string();
    let reason = js_trim(reason);
    Some(command_key(
        "legal-release-revoke",
        &[nonce, id, &version, reason],
    ))
}

pub trait LegalPort: Send + Sync {
    fn list_kind<'a>(&'a self, kind: &'a str, page: i64) -> Fut<'a, RecordPage>;

    fn list_filtered<'a>(
        &'a self,
        kind: &'a str,
        page: i64,
        state: &'a str,
    ) -> Fut<'a, RecordPage> {
        if state.is_empty() {
            return self.list_kind(kind, page);
        }
        let _ = (kind, page);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "filtered contract lists are unavailable".into(),
            ))
        })
    }

    fn list_mine<'a>(&'a self, kind: &'a str, page: i64) -> Fut<'a, RecordPage> {
        let _ = (kind, page);
        Box::pin(async move {
            Err(LegalError::Invalid("my legal work is unavailable".into()))
        })
    }

    fn get_citation<'a>(
        &'a self,
        source_id: &'a str,
        as_of: &'a str,
    ) -> Fut<'a, Option<LegalCitation>> {
        let _ = (source_id, as_of);
        Box::pin(async move {
            Err(LegalError::Invalid("legal citations are unavailable".into()))
        })
    }

    fn search_knowledge<'a>(
        &'a self,
        query: &'a str,
        as_of: &'a str,
    ) -> Fut<'a, KnowledgeResult> {
        let _ = (query, as_of);
        Box::pin(async move {
            Err(LegalError::Invalid("legal knowledge is unavailable".into()))
        })
    }

    fn list_laws<'a>(&'a self, rule_id: &'a str) -> Fut<'a, LawCorpus> {
        let _ = rule_id;
        Box::pin(async move {
            Err(LegalError::Invalid("legal laws are unavailable".into()))
        })
    }

    fn register_law_source_kind<'a>(
        &'a self,
        rule_id: &'a str,
        title: &'a str,
        source_url: &'a str,
        reason: &'a str,
    ) -> Fut<'a, LawSourceReceipt> {
        let _ = (rule_id, title, source_url, reason);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "legal law source registration is unavailable".into(),
            ))
        })
    }

    fn register_law_source_exact<'a>(
        &'a self,
        rule_id: &'a str,
        title: &'a str,
        source_url: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, LawSourceReceipt> {
        let _ = (expected_version, expected_state, key);
        self.register_law_source_kind(rule_id, title, source_url, reason)
    }

    fn import_law_revision_kind<'a>(
        &'a self,
        rule_id: &'a str,
        import: &'a LawRevisionImport,
    ) -> Fut<'a, LawReceipt> {
        let _ = (rule_id, import);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "legal law revision import is unavailable".into(),
            ))
        })
    }

    fn import_law_revision_exact<'a>(
        &'a self,
        rule_id: &'a str,
        import: &'a LawRevisionImport,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, LawReceipt> {
        let _ = (expected_version, expected_state, key);
        self.import_law_revision_kind(rule_id, import)
    }

    fn approve_law_revision_kind<'a>(
        &'a self,
        rule_id: &'a str,
        revision_id: &'a str,
        revision_version: i64,
        reason: &'a str,
    ) -> Fut<'a, LawReceipt> {
        let _ = (rule_id, revision_id, revision_version, reason);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "legal law revision approval is unavailable".into(),
            ))
        })
    }

    fn approve_law_revision_exact<'a>(
        &'a self,
        rule_id: &'a str,
        revision_id: &'a str,
        revision_version: i64,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, LawReceipt> {
        let _ = (expected_version, expected_state, key);
        self.approve_law_revision_kind(rule_id, revision_id, revision_version, reason)
    }

    fn retire_law_revision_kind<'a>(
        &'a self,
        rule_id: &'a str,
        revision_id: &'a str,
        revision_version: i64,
        reason: &'a str,
    ) -> Fut<'a, LawReceipt> {
        let _ = (rule_id, revision_id, revision_version, reason);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "legal law revision retirement is unavailable".into(),
            ))
        })
    }

    fn retire_law_revision_exact<'a>(
        &'a self,
        rule_id: &'a str,
        revision_id: &'a str,
        revision_version: i64,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, LawReceipt> {
        let _ = (expected_version, expected_state, key);
        self.retire_law_revision_kind(rule_id, revision_id, revision_version, reason)
    }

    fn propose_applicability_kind<'a>(
        &'a self,
        rule_id: &'a str,
        revision_id: &'a str,
        applies: bool,
        basis: &'a str,
        reason: &'a str,
    ) -> Fut<'a, LawReceipt> {
        let _ = (rule_id, revision_id, applies, basis, reason);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "legal law applicability proposals are unavailable".into(),
            ))
        })
    }

    fn propose_applicability_exact<'a>(
        &'a self,
        rule_id: &'a str,
        revision_id: &'a str,
        applies: bool,
        basis: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, LawReceipt> {
        let _ = (expected_version, expected_state, key);
        self.propose_applicability_kind(rule_id, revision_id, applies, basis, reason)
    }

    fn approve_applicability_kind<'a>(
        &'a self,
        rule_id: &'a str,
        applicability_id: &'a str,
        applicability_version: i64,
        reason: &'a str,
    ) -> Fut<'a, LawReceipt> {
        let _ = (rule_id, applicability_id, applicability_version, reason);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "legal law applicability approval is unavailable".into(),
            ))
        })
    }

    fn approve_applicability_exact<'a>(
        &'a self,
        rule_id: &'a str,
        applicability_id: &'a str,
        applicability_version: i64,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, LawReceipt> {
        let _ = (expected_version, expected_state, key);
        self.approve_applicability_kind(rule_id, applicability_id, applicability_version, reason)
    }

    fn reviews_kind<'a>(&'a self, _kind: &'a str, _id: &'a str) -> Fut<'a, Vec<TextReview>> {
        Box::pin(async move {
            Err(LegalError::Invalid(
                "legal document text reviews are unavailable".into(),
            ))
        })
    }

    fn import_knowledge_kind<'a>(
        &'a self,
        _kind: &'a str,
        _id: &'a str,
        _import: &'a KnowledgeImport,
    ) -> Fut<'a, LawReceipt> {
        Box::pin(async move {
            Err(LegalError::Invalid(
                "legal knowledge document import is unavailable".into(),
            ))
        })
    }

    fn import_knowledge_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        import: &'a KnowledgeImport,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, LawReceipt> {
        let _ = (expected_version, expected_state, key);
        self.import_knowledge_kind(kind, id, import)
    }

    fn approve_text_review_kind<'a>(
        &'a self,
        _kind: &'a str,
        _id: &'a str,
        _text_review_id: &'a str,
        _text_review_version: i64,
        _reason: &'a str,
    ) -> Fut<'a, LawReceipt> {
        Box::pin(async move {
            Err(LegalError::Invalid(
                "legal document text review approval is unavailable".into(),
            ))
        })
    }

    fn approve_text_review_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        text_review_id: &'a str,
        text_review_version: i64,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, LawReceipt> {
        let _ = (expected_version, expected_state, key);
        self.approve_text_review_kind(kind, id, text_review_id, text_review_version, reason)
    }

    fn list_reports<'a>(&'a self) -> Fut<'a, LegalReports> {
        Box::pin(async move {
            Err(LegalError::Invalid("legal reports are unavailable".into()))
        })
    }

    fn preview_thailand<'a>(&'a self, owner_id: &'a str) -> Fut<'a, ThailandPreview> {
        let _ = owner_id;
        Box::pin(async move {
            Err(LegalError::Invalid(
                "thailand import previews are unavailable".into(),
            ))
        })
    }

    fn commit_thailand<'a>(
        &'a self,
        owner_id: &'a str,
        digest: &'a str,
    ) -> Fut<'a, ThailandCommitReceipt> {
        let _ = (owner_id, digest);
        Box::pin(async move {
            Err(LegalError::Invalid("thailand imports are unavailable".into()))
        })
    }

    fn commit_thailand_exact<'a>(
        &'a self,
        owner_id: &'a str,
        rows: &'a Value,
        digest: &'a str,
        key: &'a str,
    ) -> Fut<'a, ThailandCommitReceipt> {
        let _ = (owner_id, rows, digest, key);
        Box::pin(async move {
            Err(LegalError::Invalid("thailand imports are unavailable".into()))
        })
    }

    fn release_status<'a>(&'a self) -> Fut<'a, ReleaseStatus> {
        Box::pin(async move {
            Err(LegalError::Invalid(
                "legal release status is unavailable".into(),
            ))
        })
    }

    fn runtime_health<'a>(&'a self) -> Fut<'a, RuntimeHealth> {
        Box::pin(async move {
            Err(LegalError::Invalid(
                "legal worker health is unavailable".into(),
            ))
        })
    }

    fn submit_release<'a>(
        &'a self,
        reason: &'a str,
        evidence: &'a [ReleaseEvidence],
    ) -> Fut<'a, ReleaseSubmitReceipt> {
        let _ = (reason, evidence);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "release submissions are unavailable".into(),
            ))
        })
    }

    fn submit_release_exact<'a>(
        &'a self,
        scope_version: &'a str,
        software_version: &'a str,
        expected_configuration_revision: i64,
        expected_setup_version: i64,
        reason: &'a str,
        evidence: &'a [ReleaseEvidence],
        key: &'a str,
    ) -> Fut<'a, ReleaseSubmitReceipt> {
        let _ = (
            scope_version,
            software_version,
            expected_configuration_revision,
            expected_setup_version,
            key,
        );
        self.submit_release(reason, evidence)
    }

    fn review_release<'a>(
        &'a self,
        id: &'a str,
        criterion_id: &'a str,
        state: &'a str,
        reason: &'a str,
    ) -> Fut<'a, ReleaseReviewReceipt> {
        let _ = (id, criterion_id, state, reason);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "release reviews are unavailable".into(),
            ))
        })
    }

    fn review_release_exact<'a>(
        &'a self,
        id: &'a str,
        criterion_id: &'a str,
        state: &'a str,
        reason: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, ReleaseReviewReceipt> {
        let _ = (expected_version, key);
        self.review_release(id, criterion_id, state, reason)
    }

    fn revoke_release<'a>(
        &'a self,
        id: &'a str,
        reason: &'a str,
    ) -> Fut<'a, ReleaseRevokeReceipt> {
        let _ = (id, reason);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "release revocations are unavailable".into(),
            ))
        })
    }

    fn revoke_release_exact<'a>(
        &'a self,
        id: &'a str,
        reason: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, ReleaseRevokeReceipt> {
        let _ = (expected_version, key);
        self.revoke_release(id, reason)
    }

    fn get_kind<'a>(&'a self, kind: &'a str, id: &'a str) -> Fut<'a, Option<LegalDetail>>;

    fn list_requests<'a>(&'a self, page: i64) -> Fut<'a, RecordPage> {
        self.list_kind("request", page)
    }

    fn get_request<'a>(&'a self, id: &'a str) -> Fut<'a, Option<LegalDetail>> {
        self.get_kind("request", id)
    }

    fn list_contracts<'a>(&'a self, page: i64) -> Fut<'a, RecordPage> {
        self.list_kind("contract", page)
    }

    fn get_contract<'a>(&'a self, id: &'a str) -> Fut<'a, Option<LegalDetail>> {
        self.get_kind("contract", id)
    }

    fn facts_kind<'a>(&'a self, kind: &'a str, id: &'a str) -> Fut<'a, Option<RecordFacts>> {
        let _ = (kind, id);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "record state checks are unavailable".into(),
            ))
        })
    }

    fn activity_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
    ) -> Fut<'a, Option<RecordActivity>> {
        let _ = (kind, id);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "record activity is unavailable".into(),
            ))
        })
    }

    fn transition_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        state: &'a str,
        reason: &'a str,
    ) -> Fut<'a, TransitionReceipt> {
        let _ = (kind, id, state, reason);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "record state changes are unavailable".into(),
            ))
        })
    }

    fn transition_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        state: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, TransitionReceipt> {
        let _ = (expected_version, expected_state, key);
        self.transition_kind(kind, id, state, reason)
    }

    fn assign_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        owner_id: &'a str,
        reason: &'a str,
    ) -> Fut<'a, AssignReceipt> {
        let _ = (kind, id, owner_id, reason);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "record owner changes are unavailable".into(),
            ))
        })
    }

    fn assign_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        owner_id: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, AssignReceipt> {
        let _ = (expected_version, expected_state, key);
        self.assign_kind(kind, id, owner_id, reason)
    }

    fn comment_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        body: &'a str,
    ) -> Fut<'a, CommentReceipt> {
        let _ = (kind, id, body);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "record comments are unavailable".into(),
            ))
        })
    }

    fn comment_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        body: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, CommentReceipt> {
        let _ = (expected_version, expected_state, key);
        self.comment_kind(kind, id, body)
    }

    fn link_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        target_id: &'a str,
        relation: &'a str,
    ) -> Fut<'a, LinkReceipt> {
        let _ = (kind, id, target_id, relation);
        Box::pin(async move {
            Err(LegalError::Invalid("record links are unavailable".into()))
        })
    }

    fn link_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        target_id: &'a str,
        relation: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, LinkReceipt> {
        let _ = (expected_version, expected_state, key);
        self.link_kind(kind, id, target_id, relation)
    }

    fn doc_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        name: &'a str,
        body: &'a str,
    ) -> Fut<'a, DocumentReceipt> {
        let _ = (kind, id, name, body);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "record documents are unavailable".into(),
            ))
        })
    }

    fn doc_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        name: &'a str,
        body: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, DocumentReceipt> {
        let _ = (expected_version, expected_state, key);
        self.doc_kind(kind, id, name, body)
    }

    fn hold_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        reason: &'a str,
    ) -> Fut<'a, HoldReceipt> {
        let _ = (kind, id, reason);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "record holds are unavailable".into(),
            ))
        })
    }

    fn hold_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, HoldReceipt> {
        let _ = (expected_version, expected_state, key);
        self.hold_kind(kind, id, reason)
    }

    fn hold_request_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        hold_id: &'a str,
        reason: &'a str,
    ) -> Fut<'a, HoldReceipt> {
        let _ = (kind, id, hold_id, reason);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "hold release requests are unavailable".into(),
            ))
        })
    }

    fn hold_request_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        hold_id: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, HoldReceipt> {
        let _ = (expected_version, expected_state, key);
        self.hold_request_kind(kind, id, hold_id, reason)
    }

    fn hold_release_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        hold_id: &'a str,
        reason: &'a str,
    ) -> Fut<'a, HoldReceipt> {
        let _ = (kind, id, hold_id, reason);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "hold releases are unavailable".into(),
            ))
        })
    }

    fn hold_release_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        hold_id: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, HoldReceipt> {
        let _ = (expected_version, expected_state, key);
        self.hold_release_kind(kind, id, hold_id, reason)
    }

    fn member_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        user_id: &'a str,
        access: &'a str,
    ) -> Fut<'a, MemberReceipt> {
        let _ = (kind, id, user_id, access);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "record member access is unavailable".into(),
            ))
        })
    }

    fn member_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        user_id: &'a str,
        access: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, MemberReceipt> {
        let _ = (expected_version, expected_state, key);
        self.member_kind(kind, id, user_id, access)
    }

    fn share_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        document_id: &'a str,
        email: &'a str,
        expires_at: i64,
    ) -> Fut<'a, ShareReceipt> {
        let _ = (kind, id, document_id, email, expires_at);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "external record shares are unavailable".into(),
            ))
        })
    }

    fn share_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        document_id: &'a str,
        email: &'a str,
        expires_at: i64,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, ShareReceipt> {
        let _ = (expected_version, expected_state, key);
        self.share_kind(kind, id, document_id, email, expires_at)
    }

    fn share_revoke_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        share_id: &'a str,
    ) -> Fut<'a, ShareReceipt> {
        let _ = (kind, id, share_id);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "external share revocation is unavailable".into(),
            ))
        })
    }

    fn share_revoke_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        share_id: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, ShareReceipt> {
        let _ = (expected_version, expected_state, key);
        self.share_revoke_kind(kind, id, share_id)
    }

    fn hold_ack_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        hold_id: &'a str,
        note: &'a str,
    ) -> Fut<'a, HoldReceipt> {
        let _ = (kind, id, hold_id, note);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "hold acknowledgements are unavailable".into(),
            ))
        })
    }

    fn hold_ack_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        hold_id: &'a str,
        note: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, HoldReceipt> {
        let _ = (expected_version, expected_state, key);
        self.hold_ack_kind(kind, id, hold_id, note)
    }

    fn retention_state<'a>(&'a self, id: &'a str) -> Fut<'a, RetentionState> {
        let _ = id;
        Box::pin(async move {
            Err(LegalError::Invalid("retention state is unavailable".into()))
        })
    }

    fn retention_assign_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        policy_id: &'a str,
        reason: &'a str,
    ) -> Fut<'a, RetentionReceipt> {
        let _ = (kind, id, policy_id, reason);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "retention assignments are unavailable".into(),
            ))
        })
    }

    fn retention_assign_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        policy_id: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, RetentionReceipt> {
        let _ = (expected_version, expected_state, key);
        self.retention_assign_kind(kind, id, policy_id, reason)
    }

    fn retention_request_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        reason: &'a str,
    ) -> Fut<'a, RetentionReceipt> {
        let _ = (kind, id, reason);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "destruction requests are unavailable".into(),
            ))
        })
    }

    fn retention_request_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, RetentionReceipt> {
        let _ = (expected_version, expected_state, key);
        self.retention_request_kind(kind, id, reason)
    }

    fn retention_decide_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        request_id: &'a str,
        action: &'a str,
        confirmation: &'a str,
        reason: &'a str,
    ) -> Fut<'a, RetentionReceipt> {
        let _ = (kind, id, request_id, action, confirmation, reason);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "destruction decisions are unavailable".into(),
            ))
        })
    }

    fn retention_decide_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        request_id: &'a str,
        action: &'a str,
        confirmation: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, RetentionReceipt> {
        let _ = (expected_version, expected_state, key);
        self.retention_decide_kind(kind, id, request_id, action, confirmation, reason)
    }

    fn feature_groups_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        category: &'a str,
        page: i64,
        search: &'a str,
    ) -> Fut<'a, Vec<FeatureGroup>> {
        let _ = (kind, id, category, page, search);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "workflow items are unavailable".into(),
            ))
        })
    }

    fn feature_create_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        category: &'a str,
        title: &'a str,
        owner_id: &'a str,
        due_date: &'a str,
        data: &'a BTreeMap<String, String>,
    ) -> Fut<'a, FeatureReceipt> {
        let _ = (kind, id, category, title, owner_id, due_date, data);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "workflow item creation is unavailable".into(),
            ))
        })
    }

    fn feature_create_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        category: &'a str,
        title: &'a str,
        owner_id: &'a str,
        due_date: &'a str,
        data: &'a BTreeMap<String, String>,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, FeatureReceipt> {
        let _ = (expected_version, expected_state, key);
        self.feature_create_kind(kind, id, category, title, owner_id, due_date, data)
    }

    fn feature_update_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        category: &'a str,
        feature_id: &'a str,
        feature_version: i64,
        data: &'a BTreeMap<String, String>,
        reason: &'a str,
    ) -> Fut<'a, FeatureReceipt> {
        let _ = (kind, id, category, feature_id, feature_version, data, reason);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "workflow item updates are unavailable".into(),
            ))
        })
    }

    fn feature_update_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        category: &'a str,
        feature_id: &'a str,
        feature_version: i64,
        data: &'a BTreeMap<String, String>,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, FeatureReceipt> {
        let _ = (expected_version, expected_state, key);
        self.feature_update_kind(kind, id, category, feature_id, feature_version, data, reason)
    }

    fn feature_transition_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        category: &'a str,
        feature_id: &'a str,
        feature_version: i64,
        state: &'a str,
        data: &'a BTreeMap<String, String>,
        reason: &'a str,
    ) -> Fut<'a, FeatureReceipt> {
        let _ = (kind, id, category, feature_id, feature_version, state, data, reason);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "workflow decisions are unavailable".into(),
            ))
        })
    }

    fn feature_transition_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        category: &'a str,
        feature_id: &'a str,
        feature_version: i64,
        state: &'a str,
        data: &'a BTreeMap<String, String>,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, FeatureReceipt> {
        let _ = (expected_version, expected_state, key);
        self.feature_transition_kind(
            kind,
            id,
            category,
            feature_id,
            feature_version,
            state,
            data,
            reason,
        )
    }

    fn revision_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        title: &'a str,
        reason: &'a str,
    ) -> Fut<'a, RevisionReceipt> {
        let _ = (kind, id, title, reason);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "record revisions are unavailable".into(),
            ))
        })
    }

    fn revision_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        title: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, RevisionReceipt> {
        let _ = (expected_version, expected_state, key);
        self.revision_kind(kind, id, title, reason)
    }

    fn template_detail<'a>(
        &'a self,
        template_id: &'a str,
    ) -> Fut<'a, Option<TemplateDetail>> {
        let _ = template_id;
        Box::pin(async move {
            Err(LegalError::Invalid(
                "approved templates are unavailable".into(),
            ))
        })
    }

    fn template_apply_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        template_id: &'a str,
        values: &'a BTreeMap<String, String>,
    ) -> Fut<'a, DocumentReceipt> {
        let _ = (kind, id, template_id, values);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "template applications are unavailable".into(),
            ))
        })
    }

    fn template_apply_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        template_id: &'a str,
        values: &'a BTreeMap<String, String>,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, DocumentReceipt> {
        let _ = (expected_version, expected_state, key);
        self.template_apply_kind(kind, id, template_id, values)
    }

    fn create_kind<'a>(&'a self, create: &'a LegalCreate) -> Fut<'a, CreateReceipt> {
        let _ = create;
        Box::pin(async move {
            Err(LegalError::Invalid("record creation is unavailable".into()))
        })
    }

    fn create_exact<'a>(
        &'a self,
        create: &'a LegalCreate,
        key: &'a str,
    ) -> Fut<'a, CreateReceipt> {
        let _ = key;
        self.create_kind(create)
    }

    fn convert_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        create: &'a LegalCreate,
    ) -> Fut<'a, CreateReceipt> {
        let _ = (kind, id, create);
        Box::pin(async move {
            Err(LegalError::Invalid(
                "request conversions are unavailable".into(),
            ))
        })
    }

    fn convert_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        create: &'a LegalCreate,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, CreateReceipt> {
        let _ = (expected_version, expected_state, key);
        self.convert_kind(kind, id, create)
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

const PAGE_SIZE: i64 = 30;
const MAX_PAGE: i64 = 100_000;

pub struct HttpLegalPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpLegalPort<T> {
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
            "{}/api/v1/holdings/{}/legal{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn release_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/business-readiness/releases{}",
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

    fn get(&self, suffix: &str) -> Result<TransportResponse, LegalError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, LegalError> {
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

    fn fetch_list(&self, kind: &str, page: i64) -> Result<RecordPage, LegalError> {
        self.fetch_list_state(kind, page, "", false)
    }

    fn fetch_list_mine(&self, kind: &str, page: i64) -> Result<RecordPage, LegalError> {
        self.fetch_list_state(kind, page, "", true)
    }

    fn fetch_list_state(
        &self,
        kind: &str,
        page: i64,
        state: &str,
        mine: bool,
    ) -> Result<RecordPage, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if page < 1 {
            return Err(LegalError::Invalid("page must be at least 1".into()));
        }
        if page > MAX_PAGE {
            return Err(LegalError::Invalid(
                "choose a current Legal page".into(),
            ));
        }
        if state.chars().count() > 40 || state.chars().any(char::is_control) {
            return Err(LegalError::Invalid(
                "choose a current contract filter".into(),
            ));
        }
        let mut suffix = format!("/records?kind={}&page={page}", escape(kind));
        if !state.is_empty() {
            suffix.push_str(&format!("&state={}", escape(state)));
        }
        if mine {
            suffix.push_str("&mine=true");
        }
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        let rows = data
            .get("records")
            .and_then(Value::as_array)
            .ok_or_else(|| LegalError::Unavailable("missing records in Legal response".into()))?;
        let mut items = Vec::with_capacity(rows.len());
        for row in rows {
            let record = record_of(row).ok_or_else(|| {
                LegalError::Unavailable("malformed record row in Legal response".into())
            })?;
            if record.kind != kind || (!state.is_empty() && record.state != state) {
                return Err(LegalError::Unavailable(
                    "malformed record row in Legal response".into(),
                ));
            }
            items.push(record);
        }
        let total = data
            .get("total")
            .and_then(Value::as_i64)
            .ok_or_else(|| LegalError::Unavailable("missing total in Legal response".into()))?;
        let shown = data
            .get("page")
            .and_then(Value::as_i64)
            .ok_or_else(|| LegalError::Unavailable("missing page in Legal response".into()))?;
        if total < 0 || shown < 1 || items.len() as i64 > PAGE_SIZE {
            return Err(LegalError::Unavailable(
                "malformed page in Legal response".into(),
            ));
        }
        Ok(RecordPage {
            has_more: total > shown.saturating_mul(PAGE_SIZE),
            items,
            total,
            page: shown,
        })
    }

    fn fetch_get(&self, kind: &str, id: &str) -> Result<Option<LegalDetail>, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        detail_id(id)?;
        let suffix = format!("/records/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["LEGAL_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        let item = data
            .get("item")
            .filter(|value| value.is_object())
            .ok_or_else(|| LegalError::Unavailable("missing item in Legal response".into()))?;
        let record = record_of(item).ok_or_else(|| {
            LegalError::Unavailable("malformed record row in Legal response".into())
        })?;
        if record.kind != kind {
            return Ok(None);
        }
        if record.id != id {
            return Err(LegalError::Unavailable(
                "record id mismatch in Legal response".into(),
            ));
        }
        Ok(Some(LegalDetail {
            doc_count: count_of(&data, "documents")?,
            event_count: count_of(&data, "events")?,
            comment_count: count_of(&data, "comments")?,
            record,
        }))
    }

    fn fetch_facts(&self, kind: &str, id: &str) -> Result<Option<RecordFacts>, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        detail_id(id)?;
        let suffix = format!("/records/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["LEGAL_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        let item = data
            .get("item")
            .filter(|value| value.is_object())
            .ok_or_else(|| LegalError::Unavailable("missing item in Legal response".into()))?;
        let record = record_of(item).ok_or_else(|| {
            LegalError::Unavailable("malformed record row in Legal response".into())
        })?;
        if record.kind != kind {
            return Ok(None);
        }
        if record.id != id {
            return Err(LegalError::Unavailable(
                "record id mismatch in Legal response".into(),
            ));
        }
        let version = item
            .get("version")
            .and_then(Value::as_i64)
            .filter(|version| *version > 0)
            .ok_or_else(|| {
                LegalError::Unavailable("missing version in Legal response".into())
            })?;
        let can_edit = data
            .get("can_edit")
            .and_then(Value::as_bool)
            .ok_or_else(|| {
                LegalError::Unavailable("missing can_edit in Legal response".into())
            })?;
        let can_hold = data
            .get("can_hold")
            .and_then(Value::as_bool)
            .ok_or_else(|| {
                LegalError::Unavailable("missing can_hold in Legal response".into())
            })?;
        Ok(Some(RecordFacts {
            id: record.id,
            version,
            state: record.state,
            can_edit,
            can_hold,
        }))
    }

    fn fetch_activity(
        &self,
        kind: &str,
        id: &str,
    ) -> Result<Option<RecordActivity>, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        detail_id(id)?;
        let suffix = format!("/records/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["LEGAL_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        let item = data
            .get("item")
            .filter(|value| value.is_object())
            .ok_or_else(|| LegalError::Unavailable("missing item in Legal response".into()))?;
        let record = record_of(item).ok_or_else(|| {
            LegalError::Unavailable("malformed record row in Legal response".into())
        })?;
        if record.kind != kind {
            return Ok(None);
        }
        if record.id != id {
            return Err(LegalError::Unavailable(
                "record id mismatch in Legal response".into(),
            ));
        }
        let version = version_of(item).ok_or_else(|| {
            LegalError::Unavailable("missing version in Legal response".into())
        })?;
        let flag = |key: &str| -> Result<bool, LegalError> {
            data.get(key).and_then(Value::as_bool).ok_or_else(|| {
                LegalError::Unavailable(format!("missing {key} in Legal response"))
            })
        };
        Ok(Some(RecordActivity {
            id: record.id,
            version,
            state: record.state,
            can_edit: flag("can_edit")?,
            can_hold: flag("can_hold")?,
            can_release_hold: flag("can_release_hold")?,
            can_share: flag("can_share")?,
            documents: parsed_rows(&data, "documents", document_of)?,
            comments: parsed_rows(&data, "comments", comment_of)?,
            links: parsed_rows(&data, "links", link_of)?,
            holds: parsed_rows(&data, "holds", hold_of)?,
            members: parsed_rows(&data, "members", member_of)?,
            shares: match data.get("shares") {
                None => Vec::new(),
                Some(_) => parsed_rows(&data, "shares", share_of)?,
            },
            events: parsed_rows(&data, "events", event_of)?,
        }))
    }

    fn fetch_citation(
        &self,
        source_id: &str,
        as_of: &str,
    ) -> Result<Option<LegalCitation>, LegalError> {
        let source = checked_source(source_id).ok_or_else(|| {
            LegalError::Invalid("choose a current Legal citation source".into())
        })?;
        let as_of = js_trim(as_of);
        if !as_of.is_empty() && !valid_citation_date(as_of) {
            return Err(LegalError::Invalid(
                "use a Gregorian date in YYYY-MM-DD form".into(),
            ));
        }
        let mut suffix = format!("/citations?sourceId={}", escape(&source));
        if !as_of.is_empty() {
            suffix.push_str(&format!("&asOf={}", escape(as_of)));
        }
        let Some(reply) = self.get_opt(
            &suffix,
            &["LEGAL_CITATION_UNAVAILABLE", "LEGAL_NOT_FOUND"],
        )? else {
            return Ok(None);
        };
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| LegalError::Unavailable(error.to_string()))?;
        if !root.is_object() {
            return Err(LegalError::Unavailable(
                "malformed citation in Legal response".into(),
            ));
        }
        citation_of(&root, &source, as_of).map(Some).ok_or_else(|| {
            LegalError::Unavailable("malformed citation in Legal response".into())
        })
    }

    fn fetch_knowledge(
        &self,
        query: &str,
        as_of: &str,
    ) -> Result<KnowledgeResult, LegalError> {
        let query = checked_knowledge_query(query).ok_or_else(|| {
            LegalError::Invalid(
                "search for Legal knowledge with 2 to 200 characters".into(),
            )
        })?;
        let as_of = js_trim(as_of);
        if !as_of.is_empty() && !valid_citation_date(as_of) {
            return Err(LegalError::Invalid(
                "use a Gregorian date in YYYY-MM-DD form".into(),
            ));
        }
        let mut suffix = format!("/knowledge?q={}", escape(&query));
        if !as_of.is_empty() {
            suffix.push_str(&format!("&asOf={}", escape(as_of)));
        }
        let reply = self.get(&suffix)?;
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| LegalError::Unavailable(error.to_string()))?;
        knowledge_result_of(&root, &query, as_of).ok_or_else(|| {
            LegalError::Unavailable("malformed knowledge in Legal response".into())
        })
    }

    fn fetch_laws(&self, rule_id: &str) -> Result<LawCorpus, LegalError> {
        let rule_id = js_trim(rule_id);
        let rule_id = if rule_id.is_empty() {
            String::new()
        } else {
            checked_rule_id(rule_id).ok_or_else(|| {
                LegalError::Invalid("choose a current Legal law rule".into())
            })?
        };
        let mut suffix = "/laws".to_owned();
        if !rule_id.is_empty() {
            suffix.push_str(&format!("?ruleId={}", escape(&rule_id)));
        }
        let reply = self.get(&suffix)?;
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| LegalError::Unavailable(error.to_string()))?;
        law_corpus_of(&root, &rule_id).ok_or_else(|| {
            LegalError::Unavailable("malformed laws in Legal response".into())
        })
    }

    fn law_source_inputs(
        &self,
        rule_id: &str,
        title: &str,
        source_url: &str,
        reason: &str,
    ) -> Result<(String, String, String, String), LegalError> {
        let rule_id = checked_rule_id(rule_id).ok_or_else(|| {
            LegalError::Invalid("choose a current Legal law rule".into())
        })?;
        let title = checked_source_title(title).ok_or_else(|| {
            LegalError::Invalid("name the official source in 3 to 300 characters".into())
        })?;
        let source_url = checked_official_url(source_url).ok_or_else(|| {
            LegalError::Invalid(
                "use an official Thai government HTTPS source without credentials, a port or a fragment"
                    .into(),
            )
        })?;
        let reason = checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        })?;
        Ok((rule_id, title, source_url, reason))
    }

    fn fetch_law_source_register(
        &self,
        rule_id: &str,
        title: &str,
        source_url: &str,
        reason: &str,
    ) -> Result<LawSourceReceipt, LegalError> {
        let (rule_id, title, source_url, reason) =
            self.law_source_inputs(rule_id, title, source_url, reason)?;
        let facts = self.fetch_facts("rule", &rule_id)?.ok_or(LegalError::NotFound)?;
        if !facts.can_edit {
            return Err(LegalError::Invalid(
                "your role cannot register a law source for this rule".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| {
                law_source_key(&rule_id, facts.version, &title, &source_url, &reason, &nonce)
            })
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_law_source_register(
            &rule_id,
            &title,
            &source_url,
            &reason,
            facts.version,
            &facts.state,
            &key,
        )
    }

    fn fetch_law_source_register_exact(
        &self,
        rule_id: &str,
        title: &str,
        source_url: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<LawSourceReceipt, LegalError> {
        let (rule_id, title, source_url, reason) =
            self.law_source_inputs(rule_id, title, source_url, reason)?;
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        self.post_law_source_register(
            &rule_id,
            &title,
            &source_url,
            &reason,
            expected_version,
            expected_state,
            key,
        )
    }

    fn post_law_source_register(
        &self,
        rule_id: &str,
        title: &str,
        source_url: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<LawSourceReceipt, LegalError> {
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid(
                "check this record before trying again".into(),
            ));
        }
        let Some(next_version) = expected_version.checked_add(1) else {
            return Err(LegalError::Unavailable(
                "record version overflow in Legal response".into(),
            ));
        };
        let payload = serde_json::json!({
            "action": "law.source.register",
            "id": rule_id,
            "expectedVersion": expected_version,
            "reason": reason,
            "sourceUrl": source_url,
            "title": title,
        })
        .to_string();
        let reply = self.post_law_corpus(&payload, key)?;
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        let seen_state = data.get("state").and_then(Value::as_str);
        let seen_evidence = data.get("evidenceId").and_then(Value::as_str);
        if seen_id != Some(rule_id)
            || seen_version != Some(next_version)
            || seen_state != Some("pending")
            || seen_evidence != Some(key)
        {
            return Err(LegalError::Unavailable(
                "unexpected Legal law source response".into(),
            ));
        }
        Ok(LawSourceReceipt {
            id: rule_id.to_owned(),
            evidence_id: key.to_owned(),
            version: next_version,
            state: "pending".to_owned(),
        })
    }

    fn post_law_corpus(&self, body: &str, key: &str) -> Result<TransportResponse, LegalError> {
        self.post_to(&self.url("/law-corpus/commands"), body, key)
    }

    fn law_expected(
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<i64, LegalError> {
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid(
                "check this record before trying again".into(),
            ));
        }
        expected_version.checked_add(1).ok_or_else(|| {
            LegalError::Unavailable("record version overflow in Legal response".into())
        })
    }

    fn post_law_receipt(
        &self,
        payload: Value,
        rule_id: &str,
        next_version: i64,
        want_state: &str,
        want_evidence: &str,
        key: &str,
    ) -> Result<LawReceipt, LegalError> {
        let reply = self.post_law_corpus(&payload.to_string(), key)?;
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        let seen_state = data.get("state").and_then(Value::as_str);
        let seen_evidence = data.get("evidenceId").and_then(Value::as_str);
        if seen_id != Some(rule_id)
            || seen_version != Some(next_version)
            || seen_state != Some(want_state)
            || seen_evidence != Some(want_evidence)
        {
            return Err(LegalError::Unavailable(
                "unexpected Legal law response".into(),
            ));
        }
        Ok(LawReceipt {
            id: rule_id.to_owned(),
            evidence_id: want_evidence.to_owned(),
            version: next_version,
            state: want_state.to_owned(),
        })
    }

    fn law_decide_inputs(
        &self,
        rule_id: &str,
        entry_id: &str,
        entry_version: i64,
        reason: &str,
        label: &str,
    ) -> Result<(String, String, String), LegalError> {
        let rule_id = checked_rule_id(rule_id).ok_or_else(|| {
            LegalError::Invalid("choose a current Legal law rule".into())
        })?;
        let entry_id = checked_rule_id(entry_id).ok_or_else(|| {
            LegalError::Invalid(format!("choose a current Legal {label}"))
        })?;
        if entry_version < 1 {
            return Err(LegalError::Invalid(format!(
                "check this Legal {label} before trying again"
            )));
        }
        let reason = checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        })?;
        Ok((rule_id, entry_id, reason))
    }

    fn fetch_law_import(
        &self,
        rule_id: &str,
        import: &LawRevisionImport,
    ) -> Result<LawReceipt, LegalError> {
        let rule_id = checked_rule_id(rule_id).ok_or_else(|| {
            LegalError::Invalid("choose a current Legal law rule".into())
        })?;
        let import = checked_law_import(import).ok_or_else(|| {
            LegalError::Invalid("check the official source, original and passages".into())
        })?;
        let facts = self.fetch_facts("rule", &rule_id)?.ok_or(LegalError::NotFound)?;
        if !facts.can_edit {
            return Err(LegalError::Invalid(
                "your role cannot import a law revision for this rule".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| law_revision_import_key(&rule_id, facts.version, &import, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_law_import(
            &rule_id,
            &import,
            facts.version,
            &facts.state,
            &key,
        )
    }

    fn fetch_law_import_exact(
        &self,
        rule_id: &str,
        import: &LawRevisionImport,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<LawReceipt, LegalError> {
        let rule_id = checked_rule_id(rule_id).ok_or_else(|| {
            LegalError::Invalid("choose a current Legal law rule".into())
        })?;
        let import = checked_law_import(import).ok_or_else(|| {
            LegalError::Invalid("check the official source, original and passages".into())
        })?;
        let _ = Self::law_expected(expected_version, expected_state, key)?;
        self.post_law_import(&rule_id, &import, expected_version, expected_state, key)
    }

    fn post_law_import(
        &self,
        rule_id: &str,
        import: &LawRevisionImport,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<LawReceipt, LegalError> {
        let next_version = Self::law_expected(expected_version, expected_state, key)?;
        let chunks: Vec<Value> = import
            .chunks
            .iter()
            .map(|chunk| {
                serde_json::json!({
                    "page": chunk.page,
                    "pageMapping": chunk.page_mapping,
                    "section": chunk.section,
                    "text": chunk.text,
                })
            })
            .collect();
        let mut payload = serde_json::json!({
            "action": "law.revision.import",
            "id": rule_id,
            "expectedVersion": expected_version,
            "reason": import.reason,
            "sourceId": import.source_id,
            "documentId": import.document_id,
            "extractionMethod": import.extraction_method,
            "revisionLabel": import.revision_label,
            "publishedOn": import.published_on,
            "effectiveFrom": import.effective_from,
            "chunks": chunks,
        });
        if let Some(until) = &import.effective_until {
            payload["effectiveUntil"] = Value::String(until.clone());
        }
        if let Some(inspection) = &import.inspection_id {
            payload["inspectionId"] = Value::String(inspection.clone());
        }
        self.post_law_receipt(payload, rule_id, next_version, "pending", key, key)
    }

    fn fetch_law_approve(
        &self,
        rule_id: &str,
        revision_id: &str,
        revision_version: i64,
        reason: &str,
    ) -> Result<LawReceipt, LegalError> {
        let (rule_id, revision_id, reason) =
            self.law_decide_inputs(rule_id, revision_id, revision_version, reason, "revision")?;
        let facts = self.fetch_facts("rule", &rule_id)?.ok_or(LegalError::NotFound)?;
        let key = new_intent_nonce()
            .and_then(|nonce| {
                law_revision_approve_key(
                    &rule_id,
                    facts.version,
                    &revision_id,
                    revision_version,
                    &reason,
                    &nonce,
                )
            })
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_law_approve(
            &rule_id,
            &revision_id,
            revision_version,
            &reason,
            facts.version,
            &facts.state,
            &key,
        )
    }

    fn fetch_law_approve_exact(
        &self,
        rule_id: &str,
        revision_id: &str,
        revision_version: i64,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<LawReceipt, LegalError> {
        let (rule_id, revision_id, reason) =
            self.law_decide_inputs(rule_id, revision_id, revision_version, reason, "revision")?;
        let _ = Self::law_expected(expected_version, expected_state, key)?;
        self.post_law_approve(
            &rule_id,
            &revision_id,
            revision_version,
            &reason,
            expected_version,
            expected_state,
            key,
        )
    }

    fn post_law_approve(
        &self,
        rule_id: &str,
        revision_id: &str,
        revision_version: i64,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<LawReceipt, LegalError> {
        let next_version = Self::law_expected(expected_version, expected_state, key)?;
        let payload = serde_json::json!({
            "action": "law.revision.approve",
            "id": rule_id,
            "expectedVersion": expected_version,
            "reason": reason,
            "revisionId": revision_id,
            "revisionVersion": revision_version,
            "originalVerified": true,
            "datesVerified": true,
            "textVerified": true,
        });
        self.post_law_receipt(payload, rule_id, next_version, "approved", revision_id, key)
    }

    fn fetch_law_retire(
        &self,
        rule_id: &str,
        revision_id: &str,
        revision_version: i64,
        reason: &str,
    ) -> Result<LawReceipt, LegalError> {
        let (rule_id, revision_id, reason) =
            self.law_decide_inputs(rule_id, revision_id, revision_version, reason, "revision")?;
        let facts = self.fetch_facts("rule", &rule_id)?.ok_or(LegalError::NotFound)?;
        let key = new_intent_nonce()
            .and_then(|nonce| {
                law_revision_retire_key(
                    &rule_id,
                    facts.version,
                    &revision_id,
                    revision_version,
                    &reason,
                    &nonce,
                )
            })
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_law_retire(
            &rule_id,
            &revision_id,
            revision_version,
            &reason,
            facts.version,
            &facts.state,
            &key,
        )
    }

    fn fetch_law_retire_exact(
        &self,
        rule_id: &str,
        revision_id: &str,
        revision_version: i64,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<LawReceipt, LegalError> {
        let (rule_id, revision_id, reason) =
            self.law_decide_inputs(rule_id, revision_id, revision_version, reason, "revision")?;
        let _ = Self::law_expected(expected_version, expected_state, key)?;
        self.post_law_retire(
            &rule_id,
            &revision_id,
            revision_version,
            &reason,
            expected_version,
            expected_state,
            key,
        )
    }

    fn post_law_retire(
        &self,
        rule_id: &str,
        revision_id: &str,
        revision_version: i64,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<LawReceipt, LegalError> {
        let next_version = Self::law_expected(expected_version, expected_state, key)?;
        let payload = serde_json::json!({
            "action": "law.revision.retire",
            "id": rule_id,
            "expectedVersion": expected_version,
            "reason": reason,
            "revisionId": revision_id,
            "revisionVersion": revision_version,
        });
        self.post_law_receipt(payload, rule_id, next_version, "retired", revision_id, key)
    }

    fn fetch_law_propose(
        &self,
        rule_id: &str,
        revision_id: &str,
        applies: bool,
        basis: &str,
        reason: &str,
    ) -> Result<LawReceipt, LegalError> {
        let rule_id = checked_rule_id(rule_id).ok_or_else(|| {
            LegalError::Invalid("choose a current Legal law rule".into())
        })?;
        let revision_id = checked_rule_id(revision_id).ok_or_else(|| {
            LegalError::Invalid("choose a current Legal revision".into())
        })?;
        let basis = checked_basis(basis).ok_or_else(|| {
            LegalError::Invalid("explain applicability in 10 to 12000 characters".into())
        })?;
        let reason = checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        })?;
        let facts = self.fetch_facts("rule", &rule_id)?.ok_or(LegalError::NotFound)?;
        if !facts.can_edit {
            return Err(LegalError::Invalid(
                "your role cannot propose applicability for this rule".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| {
                law_applicability_propose_key(
                    &rule_id,
                    facts.version,
                    &revision_id,
                    applies,
                    &basis,
                    &reason,
                    &nonce,
                )
            })
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_law_propose(
            &rule_id,
            &revision_id,
            applies,
            &basis,
            &reason,
            facts.version,
            &facts.state,
            &key,
        )
    }

    fn fetch_law_propose_exact(
        &self,
        rule_id: &str,
        revision_id: &str,
        applies: bool,
        basis: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<LawReceipt, LegalError> {
        let rule_id = checked_rule_id(rule_id).ok_or_else(|| {
            LegalError::Invalid("choose a current Legal law rule".into())
        })?;
        let revision_id = checked_rule_id(revision_id).ok_or_else(|| {
            LegalError::Invalid("choose a current Legal revision".into())
        })?;
        let basis = checked_basis(basis).ok_or_else(|| {
            LegalError::Invalid("explain applicability in 10 to 12000 characters".into())
        })?;
        let reason = checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        })?;
        let _ = Self::law_expected(expected_version, expected_state, key)?;
        self.post_law_propose(
            &rule_id,
            &revision_id,
            applies,
            &basis,
            &reason,
            expected_version,
            expected_state,
            key,
        )
    }

    fn post_law_propose(
        &self,
        rule_id: &str,
        revision_id: &str,
        applies: bool,
        basis: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<LawReceipt, LegalError> {
        let next_version = Self::law_expected(expected_version, expected_state, key)?;
        let payload = serde_json::json!({
            "action": "law.applicability.propose",
            "id": rule_id,
            "expectedVersion": expected_version,
            "reason": reason,
            "revisionId": revision_id,
            "applies": applies,
            "basis": basis,
        });
        self.post_law_receipt(payload, rule_id, next_version, "pending", key, key)
    }

    fn fetch_law_applicability_approve(
        &self,
        rule_id: &str,
        applicability_id: &str,
        applicability_version: i64,
        reason: &str,
    ) -> Result<LawReceipt, LegalError> {
        let (rule_id, applicability_id, reason) = self.law_decide_inputs(
            rule_id,
            applicability_id,
            applicability_version,
            reason,
            "applicability",
        )?;
        let facts = self.fetch_facts("rule", &rule_id)?.ok_or(LegalError::NotFound)?;
        let key = new_intent_nonce()
            .and_then(|nonce| {
                law_applicability_approve_key(
                    &rule_id,
                    facts.version,
                    &applicability_id,
                    applicability_version,
                    &reason,
                    &nonce,
                )
            })
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_law_applicability_approve(
            &rule_id,
            &applicability_id,
            applicability_version,
            &reason,
            facts.version,
            &facts.state,
            &key,
        )
    }

    fn fetch_law_applicability_approve_exact(
        &self,
        rule_id: &str,
        applicability_id: &str,
        applicability_version: i64,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<LawReceipt, LegalError> {
        let (rule_id, applicability_id, reason) = self.law_decide_inputs(
            rule_id,
            applicability_id,
            applicability_version,
            reason,
            "applicability",
        )?;
        let _ = Self::law_expected(expected_version, expected_state, key)?;
        self.post_law_applicability_approve(
            &rule_id,
            &applicability_id,
            applicability_version,
            &reason,
            expected_version,
            expected_state,
            key,
        )
    }

    fn post_law_applicability_approve(
        &self,
        rule_id: &str,
        applicability_id: &str,
        applicability_version: i64,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<LawReceipt, LegalError> {
        let next_version = Self::law_expected(expected_version, expected_state, key)?;
        let payload = serde_json::json!({
            "action": "law.applicability.approve",
            "id": rule_id,
            "expectedVersion": expected_version,
            "reason": reason,
            "applicabilityId": applicability_id,
            "applicabilityVersion": applicability_version,
        });
        self.post_law_receipt(
            payload,
            rule_id,
            next_version,
            "approved",
            applicability_id,
            key,
        )
    }

    fn fetch_text_reviews(&self, kind: &str, id: &str) -> Result<Vec<TextReview>, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        detail_id(id)?;
        let id = checked_rule_id(id).ok_or_else(|| {
            LegalError::Invalid("choose a current Legal record".into())
        })?;
        let suffix = format!("/laws?ruleId={}", escape(&id));
        let reply = self.get(&suffix)?;
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| LegalError::Unavailable(error.to_string()))?;
        let rows = root
            .get("textReviews")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                LegalError::Unavailable("malformed text reviews in Legal response".into())
            })?;
        let mut reviews = Vec::with_capacity(rows.len());
        for row in rows {
            let review = text_review_of(row).ok_or_else(|| {
                LegalError::Unavailable("malformed text reviews in Legal response".into())
            })?;
            if review.item_id != id {
                return Err(LegalError::Unavailable(
                    "malformed text reviews in Legal response".into(),
                ));
            }
            reviews.push(review);
        }
        Ok(reviews)
    }

    fn knowledge_item(
        &self,
        kind: &str,
        id: &str,
    ) -> Result<(String, String), LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if kind == "rule" {
            return Err(LegalError::Invalid(
                "use the law corpus for a jurisdiction rule".into(),
            ));
        }
        let id = checked_rule_id(id).ok_or_else(|| {
            LegalError::Invalid("choose a current Legal record".into())
        })?;
        Ok((kind.to_owned(), id))
    }

    fn fetch_knowledge_import(
        &self,
        kind: &str,
        id: &str,
        import: &KnowledgeImport,
    ) -> Result<LawReceipt, LegalError> {
        let (kind, id) = self.knowledge_item(kind, id)?;
        let import = checked_knowledge_import(import).ok_or_else(|| {
            LegalError::Invalid("check the original, extraction and passages".into())
        })?;
        let facts = self.fetch_facts(&kind, &id)?.ok_or(LegalError::NotFound)?;
        if !facts.can_edit {
            return Err(LegalError::Invalid(
                "your role cannot import document text for this record".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| knowledge_import_key(&id, facts.version, &import, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_knowledge_import(&id, &import, facts.version, &facts.state, &key)
    }

    fn fetch_knowledge_import_exact(
        &self,
        kind: &str,
        id: &str,
        import: &KnowledgeImport,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<LawReceipt, LegalError> {
        let (_, id) = self.knowledge_item(kind, id)?;
        let import = checked_knowledge_import(import).ok_or_else(|| {
            LegalError::Invalid("check the original, extraction and passages".into())
        })?;
        let _ = Self::law_expected(expected_version, expected_state, key)?;
        self.post_knowledge_import(&id, &import, expected_version, expected_state, key)
    }

    fn post_knowledge_import(
        &self,
        id: &str,
        import: &KnowledgeImport,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<LawReceipt, LegalError> {
        let next_version = Self::law_expected(expected_version, expected_state, key)?;
        let chunks: Vec<Value> = import
            .chunks
            .iter()
            .map(|chunk| {
                serde_json::json!({
                    "page": chunk.page,
                    "pageMapping": chunk.page_mapping,
                    "section": chunk.section,
                    "text": chunk.text,
                })
            })
            .collect();
        let mut payload = serde_json::json!({
            "action": "knowledge.document.import",
            "id": id,
            "expectedVersion": expected_version,
            "reason": import.reason,
            "documentId": import.document_id,
            "extractionMethod": import.extraction_method,
            "chunks": chunks,
        });
        if let Some(inspection) = &import.inspection_id {
            payload["inspectionId"] = Value::String(inspection.clone());
        }
        self.post_law_receipt(payload, id, next_version, "pending", key, key)
    }

    fn fetch_text_review_approve(
        &self,
        kind: &str,
        id: &str,
        text_review_id: &str,
        text_review_version: i64,
        reason: &str,
    ) -> Result<LawReceipt, LegalError> {
        let (_, id) = self.knowledge_item(kind, id)?;
        let (id, text_review_id, reason) = self.law_decide_inputs(
            &id,
            text_review_id,
            text_review_version,
            reason,
            "text review",
        )?;
        let facts = self.fetch_facts(kind, &id)?.ok_or(LegalError::NotFound)?;
        let key = new_intent_nonce()
            .and_then(|nonce| {
                text_review_approve_key(
                    &id,
                    facts.version,
                    &text_review_id,
                    text_review_version,
                    &reason,
                    &nonce,
                )
            })
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_text_review_approve(
            &id,
            &text_review_id,
            text_review_version,
            &reason,
            facts.version,
            &facts.state,
            &key,
        )
    }

    fn fetch_text_review_approve_exact(
        &self,
        kind: &str,
        id: &str,
        text_review_id: &str,
        text_review_version: i64,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<LawReceipt, LegalError> {
        let (_, id) = self.knowledge_item(kind, id)?;
        let (id, text_review_id, reason) = self.law_decide_inputs(
            &id,
            text_review_id,
            text_review_version,
            reason,
            "text review",
        )?;
        let _ = Self::law_expected(expected_version, expected_state, key)?;
        self.post_text_review_approve(
            &id,
            &text_review_id,
            text_review_version,
            &reason,
            expected_version,
            expected_state,
            key,
        )
    }

    fn post_text_review_approve(
        &self,
        id: &str,
        text_review_id: &str,
        text_review_version: i64,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<LawReceipt, LegalError> {
        let next_version = Self::law_expected(expected_version, expected_state, key)?;
        let payload = serde_json::json!({
            "action": "knowledge.document.approve",
            "id": id,
            "expectedVersion": expected_version,
            "reason": reason,
            "textReviewId": text_review_id,
            "textReviewVersion": text_review_version,
            "textVerified": true,
        });
        self.post_law_receipt(payload, id, next_version, "approved", text_review_id, key)
    }

    fn fetch_reports(&self) -> Result<LegalReports, LegalError> {
        let reply = self.get("/reports")?;
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| LegalError::Unavailable(error.to_string()))?;
        reports_of(&root).ok_or_else(|| {
            LegalError::Unavailable("malformed reports in Legal response".into())
        })
    }

    fn fetch_thailand_preview(&self, owner_id: &str) -> Result<ThailandPreview, LegalError> {
        let owner = checked_owner(owner_id).ok_or_else(|| {
            LegalError::Invalid(
                "choose the reviewer who will verify these Thailand drafts".into(),
            )
        })?;
        let rows = thailand_rows(&owner).ok_or_else(|| {
            LegalError::Invalid(
                "choose the reviewer who will verify these Thailand drafts".into(),
            )
        })?;
        let sent = rows.as_array().map(Vec::len).unwrap_or(0);
        let key = new_intent_nonce()
            .and_then(|nonce| thailand_preview_key(&owner, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_thailand_preview(&rows, &key, sent)
    }

    fn post_thailand_preview(
        &self,
        rows: &Value,
        key: &str,
        sent: usize,
    ) -> Result<ThailandPreview, LegalError> {
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        let body = serde_json::json!({
            "action": "import.preview",
            "rows": rows,
        })
        .to_string();
        let reply = self.post_operations(&body, key)?;
        let data = data_of(&reply.body)?;
        thailand_preview_of(&data, sent).ok_or_else(|| {
            LegalError::Unavailable("malformed thailand preview in Legal response".into())
        })
    }

    fn fetch_thailand_commit(
        &self,
        owner_id: &str,
        digest: &str,
    ) -> Result<ThailandCommitReceipt, LegalError> {
        let owner = checked_owner(owner_id).ok_or_else(|| {
            LegalError::Invalid(
                "choose the reviewer who will verify these Thailand drafts".into(),
            )
        })?;
        let digest = checked_digest(digest).ok_or_else(|| {
            LegalError::Invalid("preview the Thailand drafts before importing them".into())
        })?;
        let preview = self.fetch_thailand_preview(&owner)?;
        if !preview.errors.is_empty() {
            return Err(LegalError::Invalid(
                "thailand import preview has errors; fix them, then preview again".into(),
            ));
        }
        if preview.digest != digest {
            return Err(LegalError::Invalid(
                "thailand drafts changed since the preview; preview them again".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| thailand_commit_key(&owner, &digest, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_thailand_commit(&preview.rows, &digest, &key)
    }

    fn fetch_thailand_commit_exact(
        &self,
        owner_id: &str,
        rows: &Value,
        digest: &str,
        key: &str,
    ) -> Result<ThailandCommitReceipt, LegalError> {
        let owner = checked_owner(owner_id).ok_or_else(|| {
            LegalError::Invalid(
                "choose the reviewer who will verify these Thailand drafts".into(),
            )
        })?;
        let digest = checked_digest(digest).ok_or_else(|| {
            LegalError::Invalid("preview the Thailand drafts before importing them".into())
        })?;
        let count = rows.as_array().map(Vec::len);
        if !matches!(count, Some(1..=100)) {
            return Err(LegalError::Invalid(
                "import between 1 and 100 Thailand drafts".into(),
            ));
        }
        for row in rows.as_array().expect("count checked rows") {
            let row_owner = row.get("ownerId").and_then(Value::as_str);
            let row_kind = row.get("kind").and_then(Value::as_str);
            if !row.is_object()
                || row_owner != Some(owner.as_str())
                || !row_kind.is_some_and(valid_kind)
            {
                return Err(LegalError::Invalid(
                    "preview the Thailand drafts before importing them".into(),
                ));
            }
        }
        self.post_thailand_commit(rows, &digest, key)
    }

    fn post_thailand_commit(
        &self,
        rows: &Value,
        digest: &str,
        key: &str,
    ) -> Result<ThailandCommitReceipt, LegalError> {
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        let want = rows.as_array().map(Vec::len).unwrap_or(0);
        let body = serde_json::json!({
            "action": "import.commit",
            "rows": rows,
            "digest": digest,
        })
        .to_string();
        let reply = self.post_operations(&body, key)?;
        let data = data_of(&reply.body)?;
        let unexpected = || {
            LegalError::Unavailable("unexpected thailand import response".into())
        };
        let seen_digest = data.get("digest").and_then(Value::as_str);
        if seen_digest != Some(digest) {
            return Err(unexpected());
        }
        let items = data
            .get("items")
            .and_then(Value::as_array)
            .ok_or_else(unexpected)?;
        if items.is_empty() || items.len() != want {
            return Err(unexpected());
        }
        let mut ids = Vec::with_capacity(items.len());
        for item in items {
            let id = item.get("id").and_then(Value::as_str);
            let version = item.get("version").and_then(Value::as_i64);
            match (id, version) {
                (Some(id), Some(1))
                    if !id.is_empty() && !id.chars().any(char::is_control) =>
                {
                    ids.push(id.to_owned());
                }
                _ => return Err(unexpected()),
            }
        }
        Ok(ThailandCommitReceipt {
            ids,
            digest: digest.to_owned(),
        })
    }

    fn fetch_release_status(&self) -> Result<ReleaseStatus, LegalError> {
        let reply = self.get("/release-acceptance")?;
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| LegalError::Unavailable(error.to_string()))?;
        let data = root
            .get("data")
            .cloned()
            .ok_or_else(|| LegalError::Unavailable("missing data envelope".into()))?;
        release_status_of(&data).ok_or_else(|| {
            LegalError::Unavailable("malformed release status in Legal response".into())
        })
    }

    fn fetch_runtime_health(&self) -> Result<RuntimeHealth, LegalError> {
        let reply = self.get("/runtime-health")?;
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| LegalError::Unavailable(error.to_string()))?;
        let data = root
            .get("data")
            .cloned()
            .ok_or_else(|| LegalError::Unavailable("missing data envelope".into()))?;
        runtime_health_of(&data).ok_or_else(|| {
            LegalError::Unavailable("malformed worker health in Legal response".into())
        })
    }

    fn fetch_submit_release(
        &self,
        reason: &str,
        evidence: &[ReleaseEvidence],
    ) -> Result<ReleaseSubmitReceipt, LegalError> {
        let reason = checked_release_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 2000 characters".into())
        })?;
        let evidence = checked_release_evidence(evidence).ok_or_else(|| {
            LegalError::Invalid("supply evidence for every acceptance criterion".into())
        })?;
        let status = self.fetch_release_status()?;
        if status.inputs.software_version == "unbuilt" {
            return Err(LegalError::Invalid(
                "Use an isolated production release build for release acceptance.".into(),
            ));
        }
        if !status.inputs.setup_accepted {
            return Err(LegalError::Invalid(
                "Company setup needs current independent acceptance.".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| {
                release_submit_key(
                    &status.inputs.scope_version,
                    &status.inputs.software_version,
                    status.inputs.configuration_revision,
                    status.inputs.setup_version,
                    &reason,
                    &evidence,
                    &nonce,
                )
            })
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_submit_release(
            &status.inputs.scope_version,
            &status.inputs.software_version,
            status.inputs.configuration_revision,
            status.inputs.setup_version,
            &reason,
            &evidence,
            &key,
        )
    }

    fn fetch_submit_release_exact(
        &self,
        scope_version: &str,
        software_version: &str,
        expected_configuration_revision: i64,
        expected_setup_version: i64,
        reason: &str,
        evidence: &[ReleaseEvidence],
        key: &str,
    ) -> Result<ReleaseSubmitReceipt, LegalError> {
        if scope_version != LEGAL_RELEASE_SCOPE {
            return Err(LegalError::Invalid(
                "choose the legal release scope".into(),
            ));
        }
        let software_version = js_trim(software_version);
        if software_version.is_empty()
            || software_version.chars().count() > 100
            || software_version.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid(
                "review the current build before submitting".into(),
            ));
        }
        if expected_configuration_revision < 0 || expected_setup_version < 1 {
            return Err(LegalError::Invalid(
                "review the current Company setup before submitting".into(),
            ));
        }
        let reason = checked_release_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 2000 characters".into())
        })?;
        let evidence = checked_release_evidence(evidence).ok_or_else(|| {
            LegalError::Invalid("supply evidence for every acceptance criterion".into())
        })?;
        self.post_submit_release(
            scope_version,
            software_version,
            expected_configuration_revision,
            expected_setup_version,
            &reason,
            &evidence,
            key,
        )
    }

    fn post_submit_release(
        &self,
        scope_version: &str,
        software_version: &str,
        expected_configuration_revision: i64,
        expected_setup_version: i64,
        reason: &str,
        evidence: &[ReleaseEvidence],
        key: &str,
    ) -> Result<ReleaseSubmitReceipt, LegalError> {
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        let body = serde_json::json!({
            "scopeVersion": scope_version,
            "softwareVersion": software_version,
            "expectedConfigurationRevision": expected_configuration_revision,
            "expectedSetupVersion": expected_setup_version,
            "reason": reason,
            "evidence": evidence
                .iter()
                .map(|entry| serde_json::json!({
                    "criterionId": entry.criterion_id,
                    "summary": entry.summary,
                    "files": [{"reference": entry.reference, "sha256": entry.sha256}],
                }))
                .collect::<Vec<Value>>(),
        })
        .to_string();
        let reply = self.post_to(&self.release_url(""), &body, key)?;
        let data = data_of(&reply.body)?;
        let unexpected = || {
            LegalError::Unavailable("unexpected release submission response".into())
        };
        let id = data.get("id").and_then(Value::as_str);
        let version = data.get("version").and_then(Value::as_i64);
        let state = data.get("state").and_then(Value::as_str);
        match (id, version, state) {
            (Some(id), Some(1), Some("pending"))
                if !id.is_empty()
                    && id.chars().count() <= 200
                    && !id.chars().any(char::is_control) =>
            {
                Ok(ReleaseSubmitReceipt {
                    id: id.to_owned(),
                    version: 1,
                    state: "pending".to_owned(),
                })
            }
            _ => Err(unexpected()),
        }
    }

    fn fetch_review_release(
        &self,
        id: &str,
        criterion_id: &str,
        state: &str,
        reason: &str,
    ) -> Result<ReleaseReviewReceipt, LegalError> {
        let id = checked_release_id(id).ok_or_else(|| {
            LegalError::Invalid("choose a current Legal release".into())
        })?;
        if !valid_release_criterion(criterion_id) {
            return Err(LegalError::Invalid(
                "choose a current acceptance criterion".into(),
            ));
        }
        if state != "pending" && state != "passed" {
            return Err(LegalError::Invalid("choose an acceptance decision".into()));
        }
        let reason = checked_release_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a review reason between 3 and 2000 characters".into())
        })?;
        let status = self.fetch_release_status()?;
        let release = status.release.as_ref().ok_or_else(|| {
            LegalError::Invalid("choose a current Legal release".into())
        })?;
        if release.id != id || release.revoked_at.is_some() {
            return Err(LegalError::Invalid(
                "reload the release before reviewing it".into(),
            ));
        }
        if !status.gates.iter().any(|gate| gate.id == criterion_id) {
            return Err(LegalError::Invalid(
                "choose a current acceptance criterion".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| {
                release_review_key(&id, release.version, criterion_id, state, &reason, &nonce)
            })
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_review_release(&id, criterion_id, state, &reason, release.version, &key)
    }

    fn fetch_review_release_exact(
        &self,
        id: &str,
        criterion_id: &str,
        state: &str,
        reason: &str,
        expected_version: i64,
        key: &str,
    ) -> Result<ReleaseReviewReceipt, LegalError> {
        let id = checked_release_id(id).ok_or_else(|| {
            LegalError::Invalid("choose a current Legal release".into())
        })?;
        if !valid_release_criterion(criterion_id) {
            return Err(LegalError::Invalid(
                "choose a current acceptance criterion".into(),
            ));
        }
        if state != "pending" && state != "passed" {
            return Err(LegalError::Invalid("choose an acceptance decision".into()));
        }
        let reason = checked_release_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a review reason between 3 and 2000 characters".into())
        })?;
        if expected_version < 1 {
            return Err(LegalError::Invalid(
                "reload the release before reviewing it".into(),
            ));
        }
        self.post_review_release(&id, criterion_id, state, &reason, expected_version, key)
    }

    fn post_review_release(
        &self,
        id: &str,
        criterion_id: &str,
        state: &str,
        reason: &str,
        expected_version: i64,
        key: &str,
    ) -> Result<ReleaseReviewReceipt, LegalError> {
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        let body = serde_json::json!({
            "expectedVersion": expected_version,
            "criterionId": criterion_id,
            "state": state,
            "reason": reason,
        })
        .to_string();
        let reply = self.post_to(
            &self.release_url(&format!("/{}/review", escape(id))),
            &body,
            key,
        )?;
        let data = data_of(&reply.body)?;
        let unexpected =
            || LegalError::Unavailable("unexpected release review response".into());
        let got_id = data.get("id").and_then(Value::as_str);
        let version = data.get("version").and_then(Value::as_i64);
        let got_criterion = data.get("criterionId").and_then(Value::as_str);
        let got_state = data.get("state").and_then(Value::as_str);
        let Some(next_version) = expected_version.checked_add(1) else {
            return Err(LegalError::Unavailable(
                "release version overflow in Legal response".into(),
            ));
        };
        match (got_id, version, got_criterion, got_state) {
            (Some(got_id), Some(version), Some(got_criterion), Some(got_state))
                if got_id == id
                    && version == next_version
                    && got_criterion == criterion_id
                    && got_state == state =>
            {
                Ok(ReleaseReviewReceipt {
                    id: id.to_owned(),
                    version,
                    criterion_id: criterion_id.to_owned(),
                    state: state.to_owned(),
                })
            }
            _ => Err(unexpected()),
        }
    }

    fn fetch_revoke_release(
        &self,
        id: &str,
        reason: &str,
    ) -> Result<ReleaseRevokeReceipt, LegalError> {
        let id = checked_release_id(id).ok_or_else(|| {
            LegalError::Invalid("choose a current Legal release".into())
        })?;
        let reason = checked_release_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 2000 characters".into())
        })?;
        let status = self.fetch_release_status()?;
        let release = status.release.as_ref().ok_or_else(|| {
            LegalError::Invalid("choose a current Legal release".into())
        })?;
        if release.id != id || release.revoked_at.is_some() {
            return Err(LegalError::Invalid(
                "reload the release before revoking it".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| release_revoke_key(&id, release.version, &reason, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_revoke_release(&id, &reason, release.version, &key)
    }

    fn fetch_revoke_release_exact(
        &self,
        id: &str,
        reason: &str,
        expected_version: i64,
        key: &str,
    ) -> Result<ReleaseRevokeReceipt, LegalError> {
        let id = checked_release_id(id).ok_or_else(|| {
            LegalError::Invalid("choose a current Legal release".into())
        })?;
        let reason = checked_release_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 2000 characters".into())
        })?;
        if expected_version < 1 {
            return Err(LegalError::Invalid(
                "reload the release before revoking it".into(),
            ));
        }
        self.post_revoke_release(&id, &reason, expected_version, key)
    }

    fn post_revoke_release(
        &self,
        id: &str,
        reason: &str,
        expected_version: i64,
        key: &str,
    ) -> Result<ReleaseRevokeReceipt, LegalError> {
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        let body = serde_json::json!({
            "expectedVersion": expected_version,
            "reason": reason,
        })
        .to_string();
        let reply = self.post_to(
            &self.release_url(&format!("/{}/revoke", escape(id))),
            &body,
            key,
        )?;
        let data = data_of(&reply.body)?;
        let unexpected =
            || LegalError::Unavailable("unexpected release revocation response".into());
        let got_id = data.get("id").and_then(Value::as_str);
        let version = data.get("version").and_then(Value::as_i64);
        let state = data.get("state").and_then(Value::as_str);
        let Some(next_version) = expected_version.checked_add(1) else {
            return Err(LegalError::Unavailable(
                "release version overflow in Legal response".into(),
            ));
        };
        match (got_id, version, state) {
            (Some(got_id), Some(version), Some("pending"))
                if got_id == id && version == next_version =>
            {
                Ok(ReleaseRevokeReceipt {
                    id: id.to_owned(),
                    version,
                    state: "pending".to_owned(),
                })
            }
            _ => Err(unexpected()),
        }
    }

    fn post_command(&self, body: &str, key: &str) -> Result<TransportResponse, LegalError> {
        self.post_to(&self.url("/commands"), body, key)
    }

    fn post_feature_command(&self, body: &str, key: &str) -> Result<TransportResponse, LegalError> {
        self.post_to(&self.url("/feature/commands"), body, key)
    }

    fn post_operations(&self, body: &str, key: &str) -> Result<TransportResponse, LegalError> {
        self.post_to(&self.url(""), body, key)
    }

    fn post_records_write(
        &self,
        body: &str,
        key: &str,
    ) -> Result<TransportResponse, LegalError> {
        self.post_to(&self.url("/records-write/commands"), body, key)
    }

    fn post_to(
        &self,
        target: &str,
        body: &str,
        key: &str,
    ) -> Result<TransportResponse, LegalError> {
        if self.slug.is_empty() {
            return Err(LegalError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(target, &headers, body)
            .map_err(|message| LegalError::Unavailable(message))?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        let (code, message) = error_fields(&reply.body);
        let message = message.unwrap_or_else(|| format!("http {status}"));
        if status == 409 {
            return Err(LegalError::Conflict(message));
        }
        if matches!(
            code.as_deref(),
            Some("PERMISSION_REQUIRED" | "ORIGIN_FORBIDDEN")
        ) {
            return Err(LegalError::Invalid(message));
        }
        Err(FetchError::Http {
            status,
            code,
            message,
        }
        .into_error())
    }

    fn fetch_transition(
        &self,
        kind: &str,
        id: &str,
        state: &str,
        reason: &str,
    ) -> Result<TransitionReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        if state.is_empty() || state.chars().count() > 40 || state.chars().any(char::is_control) {
            return Err(LegalError::Invalid("choose the next state".into()));
        }
        let reason = checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        })?;
        let facts = self.fetch_facts(kind, id)?.ok_or(LegalError::NotFound)?;
        if !facts.can_edit {
            return Err(LegalError::Invalid(
                "your role cannot change this record's state".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| transition_key(id, facts.version, state, &reason, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_transition(
            kind,
            id,
            state,
            &reason,
            facts.version,
            &facts.state,
            &key,
        )
    }

    fn post_transition(
        &self,
        kind: &str,
        id: &str,
        state: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<TransitionReceipt, LegalError> {
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid("check this record before trying again".into()));
        }
        if !next_states(kind, expected_state).contains(&state) {
            return Err(LegalError::Invalid(format!(
                "this record cannot move to {state} from {expected_state}"
            )));
        }
        let Some(next_version) = expected_version.checked_add(1) else {
            return Err(LegalError::Unavailable(
                "record version overflow in Legal response".into(),
            ));
        };
        let body = serde_json::json!({
            "action": "transition",
            "id": id,
            "expectedVersion": expected_version,
            "state": state,
            "reason": reason,
        })
        .to_string();
        let reply = self.post_command(&body, key)?;
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        let seen_state = data.get("state").and_then(Value::as_str);
        if seen_id != Some(id) || seen_version != Some(next_version) || seen_state != Some(state) {
            return Err(LegalError::Unavailable(
                "unexpected Legal transition response".into(),
            ));
        }
        Ok(TransitionReceipt {
            id: id.to_owned(),
            version: next_version,
            state: state.to_owned(),
        })
    }

    fn fetch_transition_exact(
        &self,
        kind: &str,
        id: &str,
        state: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<TransitionReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        if state.is_empty() || state.chars().count() > 40 || state.chars().any(char::is_control) {
            return Err(LegalError::Invalid("choose the next state".into()));
        }
        let reason = checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        })?;
        self.post_transition(
            kind,
            id,
            state,
            &reason,
            expected_version,
            expected_state,
            key,
        )
    }

    fn fetch_assign(
        &self,
        kind: &str,
        id: &str,
        owner_id: &str,
        reason: &str,
    ) -> Result<AssignReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let owner = checked_owner(owner_id).ok_or_else(|| {
            LegalError::Invalid("choose an active person to own this record".into())
        })?;
        let reason = checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        })?;
        let facts = self.fetch_facts(kind, id)?.ok_or(LegalError::NotFound)?;
        if !facts.can_edit {
            return Err(LegalError::Invalid(
                "your role cannot change this record's owner".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| assign_key(id, facts.version, &owner, &reason, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_assign(
            kind,
            id,
            &owner,
            &reason,
            facts.version,
            &facts.state,
            &key,
        )
    }

    fn post_assign(
        &self,
        kind: &str,
        id: &str,
        owner: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<AssignReceipt, LegalError> {
        let _ = kind;
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid("check this record before trying again".into()));
        }
        if !assignable_state(expected_state) {
            return Err(LegalError::Invalid(
                "reopen this record before changing its owner".into(),
            ));
        }
        let Some(next_version) = expected_version.checked_add(1) else {
            return Err(LegalError::Unavailable(
                "record version overflow in Legal response".into(),
            ));
        };
        let body = serde_json::json!({
            "action": "assign",
            "id": id,
            "expectedVersion": expected_version,
            "ownerId": owner,
            "reason": reason,
        })
        .to_string();
        let reply = self.post_command(&body, key)?;
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        let seen_state = data.get("state").and_then(Value::as_str);
        let seen_owner = data
            .get("ownerId")
            .and_then(Value::as_str)
            .or_else(|| data.get("owner_id").and_then(Value::as_str));
        if seen_id != Some(id)
            || seen_version != Some(next_version)
            || seen_state != Some(expected_state)
            || seen_owner != Some(owner)
        {
            return Err(LegalError::Unavailable(
                "unexpected Legal owner change response".into(),
            ));
        }
        Ok(AssignReceipt {
            id: id.to_owned(),
            version: next_version,
            state: expected_state.to_owned(),
            owner_id: owner.to_owned(),
        })
    }

    fn fetch_assign_exact(
        &self,
        kind: &str,
        id: &str,
        owner_id: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<AssignReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let owner = checked_owner(owner_id).ok_or_else(|| {
            LegalError::Invalid("choose an active person to own this record".into())
        })?;
        let reason = checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        })?;
        self.post_assign(
            kind,
            id,
            &owner,
            &reason,
            expected_version,
            expected_state,
            key,
        )
    }

    fn fetch_comment(
        &self,
        kind: &str,
        id: &str,
        body: &str,
    ) -> Result<CommentReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let body = checked_comment(body).ok_or_else(|| {
            LegalError::Invalid(
                "Write a comment of at most 20000 characters".into(),
            )
        })?;
        let facts = self.fetch_facts(kind, id)?.ok_or(LegalError::NotFound)?;
        if !facts.can_edit {
            return Err(LegalError::Invalid(
                "your role cannot comment on this record".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| comment_key(id, facts.version, &body, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_comment(kind, id, &body, facts.version, &facts.state, &key)
    }

    fn post_comment(
        &self,
        kind: &str,
        id: &str,
        body: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<CommentReceipt, LegalError> {
        let _ = kind;
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid("check this record before trying again".into()));
        }
        let Some(next_version) = expected_version.checked_add(1) else {
            return Err(LegalError::Unavailable(
                "record version overflow in Legal response".into(),
            ));
        };
        let payload = serde_json::json!({
            "action": "comment",
            "id": id,
            "expectedVersion": expected_version,
            "body": body,
            "visibility": "internal",
        })
        .to_string();
        let reply = self.post_command(&payload, key)?;
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        let seen_state = data.get("state").and_then(Value::as_str);
        if seen_id != Some(id)
            || seen_version != Some(next_version)
            || seen_state != Some(expected_state)
        {
            return Err(LegalError::Unavailable(
                "unexpected Legal comment response".into(),
            ));
        }
        Ok(CommentReceipt {
            id: id.to_owned(),
            version: next_version,
            state: expected_state.to_owned(),
        })
    }

    fn fetch_comment_exact(
        &self,
        kind: &str,
        id: &str,
        body: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<CommentReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let body = checked_comment(body).ok_or_else(|| {
            LegalError::Invalid("Write a comment of at most 20000 characters".into())
        })?;
        self.post_comment(kind, id, &body, expected_version, expected_state, key)
    }

    fn fetch_link(
        &self,
        kind: &str,
        id: &str,
        target_id: &str,
        relation: &str,
    ) -> Result<LinkReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let target = checked_target(target_id).ok_or_else(|| {
            LegalError::Invalid("choose a record to link".into())
        })?;
        if !valid_relation(relation) {
            return Err(LegalError::Invalid(
                "choose how the records relate".into(),
            ));
        }
        if target == id {
            return Err(LegalError::Invalid("choose another record".into()));
        }
        let facts = self.fetch_facts(kind, id)?.ok_or(LegalError::NotFound)?;
        if !facts.can_edit {
            return Err(LegalError::Invalid(
                "your role cannot link this record".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| link_key(id, facts.version, &target, relation, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_link(
            kind,
            id,
            &target,
            relation,
            facts.version,
            &facts.state,
            &key,
        )
    }

    fn post_link(
        &self,
        kind: &str,
        id: &str,
        target: &str,
        relation: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<LinkReceipt, LegalError> {
        let _ = kind;
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid("check this record before trying again".into()));
        }
        if target == id {
            return Err(LegalError::Invalid("choose another record".into()));
        }
        let Some(next_version) = expected_version.checked_add(1) else {
            return Err(LegalError::Unavailable(
                "record version overflow in Legal response".into(),
            ));
        };
        let body = serde_json::json!({
            "action": "link",
            "id": id,
            "expectedVersion": expected_version,
            "targetId": target,
            "relation": relation,
        })
        .to_string();
        let reply = self.post_command(&body, key)?;
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        let seen_state = data.get("state").and_then(Value::as_str);
        let seen_target = data
            .get("targetId")
            .and_then(Value::as_str)
            .or_else(|| data.get("target_id").and_then(Value::as_str));
        let seen_relation = data.get("relation").and_then(Value::as_str);
        if seen_id != Some(id)
            || seen_version != Some(next_version)
            || seen_state != Some(expected_state)
            || seen_target != Some(target)
            || seen_relation != Some(relation)
        {
            return Err(LegalError::Unavailable(
                "unexpected Legal link response".into(),
            ));
        }
        Ok(LinkReceipt {
            id: id.to_owned(),
            version: next_version,
            state: expected_state.to_owned(),
            target_id: target.to_owned(),
            relation: relation.to_owned(),
        })
    }

    fn fetch_link_exact(
        &self,
        kind: &str,
        id: &str,
        target_id: &str,
        relation: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<LinkReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let target = checked_target(target_id).ok_or_else(|| {
            LegalError::Invalid("choose a record to link".into())
        })?;
        if !valid_relation(relation) {
            return Err(LegalError::Invalid(
                "choose how the records relate".into(),
            ));
        }
        self.post_link(
            kind,
            id,
            &target,
            relation,
            expected_version,
            expected_state,
            key,
        )
    }

    fn fetch_doc(
        &self,
        kind: &str,
        id: &str,
        name: &str,
        body: &str,
    ) -> Result<DocumentReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let name = checked_name(name).ok_or_else(|| {
            LegalError::Invalid(
                "Name the document version, at most 200 characters".into(),
            )
        })?;
        let body = checked_text(body).ok_or_else(|| {
            LegalError::Invalid(
                "Write document text of at most 200000 characters".into(),
            )
        })?;
        let facts = self.fetch_facts(kind, id)?.ok_or(LegalError::NotFound)?;
        if !facts.can_edit {
            return Err(LegalError::Invalid(
                "your role cannot add a document to this record".into(),
            ));
        }
        if facts.state != "draft" {
            return Err(LegalError::Invalid(
                "new content requires a draft record".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| doc_key(id, facts.version, &name, &body, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_doc(kind, id, &name, &body, facts.version, &facts.state, &key)
    }

    fn post_doc(
        &self,
        kind: &str,
        id: &str,
        name: &str,
        body: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<DocumentReceipt, LegalError> {
        let _ = kind;
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid("check this record before trying again".into()));
        }
        if expected_state != "draft" {
            return Err(LegalError::Invalid(
                "new content requires a draft record".into(),
            ));
        }
        let Some(next_version) = expected_version.checked_add(1) else {
            return Err(LegalError::Unavailable(
                "record version overflow in Legal response".into(),
            ));
        };
        let payload = serde_json::json!({
            "action": "document",
            "id": id,
            "expectedVersion": expected_version,
            "name": name,
            "body": body,
        })
        .to_string();
        let reply = self.post_command(&payload, key)?;
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        let seen_state = data.get("state").and_then(Value::as_str);
        let seen_doc = data.get("documentId").and_then(Value::as_str);
        if seen_id != Some(id)
            || seen_version != Some(next_version)
            || seen_state != Some(expected_state)
            || seen_doc.is_none_or(|doc| doc.is_empty())
        {
            return Err(LegalError::Unavailable(
                "unexpected Legal document response".into(),
            ));
        }
        Ok(DocumentReceipt {
            id: id.to_owned(),
            version: next_version,
            state: expected_state.to_owned(),
            document_id: seen_doc.expect("checked document id").to_owned(),
        })
    }

    fn fetch_doc_exact(
        &self,
        kind: &str,
        id: &str,
        name: &str,
        body: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<DocumentReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let name = checked_name(name).ok_or_else(|| {
            LegalError::Invalid(
                "Name the document version, at most 200 characters".into(),
            )
        })?;
        let body = checked_text(body).ok_or_else(|| {
            LegalError::Invalid(
                "Write document text of at most 200000 characters".into(),
            )
        })?;
        self.post_doc(kind, id, &name, &body, expected_version, expected_state, key)
    }

    fn fetch_hold(
        &self,
        kind: &str,
        id: &str,
        reason: &str,
    ) -> Result<HoldReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let reason = checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        })?;
        let facts = self.fetch_facts(kind, id)?.ok_or(LegalError::NotFound)?;
        if !facts.can_hold {
            return Err(LegalError::Invalid(
                "your role cannot place this record on hold".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| hold_key(id, facts.version, &reason, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_hold(kind, id, &reason, facts.version, &facts.state, &key)
    }

    fn post_hold(
        &self,
        kind: &str,
        id: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<HoldReceipt, LegalError> {
        let _ = kind;
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid("check this record before trying again".into()));
        }
        let Some(next_version) = expected_version.checked_add(1) else {
            return Err(LegalError::Unavailable(
                "record version overflow in Legal response".into(),
            ));
        };
        let payload = serde_json::json!({
            "action": "hold.create",
            "id": id,
            "expectedVersion": expected_version,
            "reason": reason,
        })
        .to_string();
        let reply = self.post_command(&payload, key)?;
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        let seen_state = data.get("state").and_then(Value::as_str);
        let seen_hold = data.get("holdId").and_then(Value::as_str);
        if seen_id != Some(id)
            || seen_version != Some(next_version)
            || seen_state != Some(expected_state)
            || seen_hold.is_none_or(|hold| hold.is_empty())
        {
            return Err(LegalError::Unavailable(
                "unexpected Legal hold response".into(),
            ));
        }
        Ok(HoldReceipt {
            id: id.to_owned(),
            version: next_version,
            state: expected_state.to_owned(),
            hold_id: seen_hold.expect("checked hold id").to_owned(),
        })
    }

    fn fetch_hold_exact(
        &self,
        kind: &str,
        id: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<HoldReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let reason = checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        })?;
        self.post_hold(kind, id, &reason, expected_version, expected_state, key)
    }

    fn hold_move_inputs(
        &self,
        kind: &str,
        id: &str,
        hold_id: &str,
        reason: &str,
    ) -> Result<(String, String), LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let hold_id = checked_hold_id(hold_id).ok_or_else(|| {
            LegalError::Invalid("choose a current Legal hold".into())
        })?;
        let reason = checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        })?;
        Ok((hold_id, reason))
    }

    fn post_hold_move(
        &self,
        action: &str,
        id: &str,
        hold_id: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<HoldReceipt, LegalError> {
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid(
                "check this record before trying again".into(),
            ));
        }
        let Some(next_version) = expected_version.checked_add(1) else {
            return Err(LegalError::Unavailable(
                "record version overflow in Legal response".into(),
            ));
        };
        let payload = serde_json::json!({
            "action": action,
            "id": id,
            "expectedVersion": expected_version,
            "holdId": hold_id,
            "reason": reason,
        })
        .to_string();
        let reply = self.post_command(&payload, key)?;
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        let seen_state = data.get("state").and_then(Value::as_str);
        let seen_hold = data.get("holdId").and_then(Value::as_str);
        if seen_id != Some(id)
            || seen_version != Some(next_version)
            || seen_state != Some(expected_state)
            || seen_hold != Some(hold_id)
        {
            return Err(LegalError::Unavailable(
                "unexpected Legal hold response".into(),
            ));
        }
        Ok(HoldReceipt {
            id: id.to_owned(),
            version: next_version,
            state: expected_state.to_owned(),
            hold_id: hold_id.to_owned(),
        })
    }

    fn fetch_hold_request(
        &self,
        kind: &str,
        id: &str,
        hold_id: &str,
        reason: &str,
    ) -> Result<HoldReceipt, LegalError> {
        let (hold_id, reason) = self.hold_move_inputs(kind, id, hold_id, reason)?;
        let activity = self.fetch_activity(kind, id)?.ok_or(LegalError::NotFound)?;
        let hold = activity
            .holds
            .iter()
            .find(|seen| seen.id == hold_id)
            .ok_or_else(|| LegalError::Invalid("choose a current Legal hold".into()))?;
        if hold.state != "active" {
            return Err(LegalError::Invalid(
                "this Legal hold is not active".into(),
            ));
        }
        if !activity.can_hold {
            return Err(LegalError::Invalid(
                "your role cannot request release of this hold".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| {
                hold_request_key(id, activity.version, &hold_id, &reason, &nonce)
            })
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_hold_move(
            "hold.request-release",
            id,
            &hold_id,
            &reason,
            activity.version,
            &activity.state,
            &key,
        )
    }

    fn fetch_hold_release(
        &self,
        kind: &str,
        id: &str,
        hold_id: &str,
        reason: &str,
    ) -> Result<HoldReceipt, LegalError> {
        let (hold_id, reason) = self.hold_move_inputs(kind, id, hold_id, reason)?;
        let activity = self.fetch_activity(kind, id)?.ok_or(LegalError::NotFound)?;
        let hold = activity
            .holds
            .iter()
            .find(|seen| seen.id == hold_id)
            .ok_or_else(|| LegalError::Invalid("choose a current Legal hold".into()))?;
        if hold.state != "release_requested" {
            return Err(LegalError::Invalid(
                "this Legal hold is not awaiting release".into(),
            ));
        }
        if !activity.can_release_hold {
            return Err(LegalError::Invalid(
                "your role cannot release this Legal hold".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| {
                hold_release_key(id, activity.version, &hold_id, &reason, &nonce)
            })
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_hold_move(
            "hold.release",
            id,
            &hold_id,
            &reason,
            activity.version,
            &activity.state,
            &key,
        )
    }

    fn fetch_hold_request_exact(
        &self,
        kind: &str,
        id: &str,
        hold_id: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<HoldReceipt, LegalError> {
        let (hold_id, reason) = self.hold_move_inputs(kind, id, hold_id, reason)?;
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        let activity = self.fetch_activity(kind, id)?.ok_or(LegalError::NotFound)?;
        if activity.version != expected_version || activity.state != expected_state {
            return Err(LegalError::Invalid(
                "check this record before trying again".into(),
            ));
        }
        let hold = activity
            .holds
            .iter()
            .find(|seen| seen.id == hold_id)
            .ok_or_else(|| LegalError::Invalid("choose a current Legal hold".into()))?;
        if hold.state != "active" {
            return Err(LegalError::Invalid(
                "this Legal hold is not active".into(),
            ));
        }
        if !activity.can_hold {
            return Err(LegalError::Invalid(
                "your role cannot request release of this hold".into(),
            ));
        }
        self.post_hold_move(
            "hold.request-release",
            id,
            &hold_id,
            &reason,
            expected_version,
            expected_state,
            key,
        )
    }

    fn fetch_hold_release_exact(
        &self,
        kind: &str,
        id: &str,
        hold_id: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<HoldReceipt, LegalError> {
        let (hold_id, reason) = self.hold_move_inputs(kind, id, hold_id, reason)?;
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        let activity = self.fetch_activity(kind, id)?.ok_or(LegalError::NotFound)?;
        if activity.version != expected_version || activity.state != expected_state {
            return Err(LegalError::Invalid(
                "check this record before trying again".into(),
            ));
        }
        let hold = activity
            .holds
            .iter()
            .find(|seen| seen.id == hold_id)
            .ok_or_else(|| LegalError::Invalid("choose a current Legal hold".into()))?;
        if hold.state != "release_requested" {
            return Err(LegalError::Invalid(
                "this Legal hold is not awaiting release".into(),
            ));
        }
        if !activity.can_release_hold {
            return Err(LegalError::Invalid(
                "your role cannot release this Legal hold".into(),
            ));
        }
        self.post_hold_move(
            "hold.release",
            id,
            &hold_id,
            &reason,
            expected_version,
            expected_state,
            key,
        )
    }

    fn member_inputs(
        &self,
        kind: &str,
        id: &str,
        user_id: &str,
        access: &str,
    ) -> Result<(String, String), LegalError> {
        let _ = self;
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let user_id = checked_owner(user_id).ok_or_else(|| {
            LegalError::Invalid("choose an active person with access to this record".into())
        })?;
        let access = checked_access(access)
            .ok_or_else(|| LegalError::Invalid("choose read, edit or remove".into()))?;
        Ok((user_id, access))
    }

    fn fetch_member(
        &self,
        kind: &str,
        id: &str,
        user_id: &str,
        access: &str,
    ) -> Result<MemberReceipt, LegalError> {
        let (user_id, access) = self.member_inputs(kind, id, user_id, access)?;
        let activity = self.fetch_activity(kind, id)?.ok_or(LegalError::NotFound)?;
        if !activity.can_share {
            return Err(LegalError::Invalid(
                "your role cannot change who can access this record".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| member_key(id, activity.version, &user_id, &access, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_member(
            kind,
            id,
            &user_id,
            &access,
            activity.version,
            &activity.state,
            &key,
        )
    }

    fn fetch_member_exact(
        &self,
        kind: &str,
        id: &str,
        user_id: &str,
        access: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<MemberReceipt, LegalError> {
        let (user_id, access) = self.member_inputs(kind, id, user_id, access)?;
        self.post_member(
            kind,
            id,
            &user_id,
            &access,
            expected_version,
            expected_state,
            key,
        )
    }

    fn post_member(
        &self,
        kind: &str,
        id: &str,
        user_id: &str,
        access: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<MemberReceipt, LegalError> {
        let _ = kind;
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid(
                "check this record before trying again".into(),
            ));
        }
        let Some(next_version) = expected_version.checked_add(1) else {
            return Err(LegalError::Unavailable(
                "record version overflow in Legal response".into(),
            ));
        };
        let body = serde_json::json!({
            "action": "member",
            "id": id,
            "expectedVersion": expected_version,
            "userId": user_id,
            "access": access,
        })
        .to_string();
        let reply = self.post_command(&body, key)?;
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        let seen_state = data.get("state").and_then(Value::as_str);
        if seen_id != Some(id)
            || seen_version != Some(next_version)
            || seen_state != Some(expected_state)
        {
            return Err(LegalError::Unavailable(
                "unexpected Legal member response".into(),
            ));
        }
        Ok(MemberReceipt {
            id: id.to_owned(),
            version: next_version,
            state: expected_state.to_owned(),
            user_id: user_id.to_owned(),
            access: access.to_owned(),
        })
    }

    fn share_inputs(
        &self,
        kind: &str,
        id: &str,
        document_id: &str,
        email: &str,
        expires_at: i64,
    ) -> Result<(String, String), LegalError> {
        let _ = self;
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let document_id = checked_document(document_id).ok_or_else(|| {
            LegalError::Invalid("select a document from this record".into())
        })?;
        let email = checked_email(email).ok_or_else(|| {
            LegalError::Invalid("enter the verified account email".into())
        })?;
        if expires_at < 1 {
            return Err(LegalError::Invalid(
                "choose a bounded external access expiry".into(),
            ));
        }
        Ok((document_id, email))
    }

    fn fetch_share(
        &self,
        kind: &str,
        id: &str,
        document_id: &str,
        email: &str,
        expires_at: i64,
    ) -> Result<ShareReceipt, LegalError> {
        let (document_id, email) =
            self.share_inputs(kind, id, document_id, email, expires_at)?;
        let activity = self.fetch_activity(kind, id)?.ok_or(LegalError::NotFound)?;
        if !activity.can_share {
            return Err(LegalError::Invalid(
                "your role cannot share this record externally".into(),
            ));
        }
        if !activity
            .documents
            .iter()
            .any(|document| document.id == document_id)
        {
            return Err(LegalError::Invalid(
                "select a document from this record".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| {
                share_key(
                    id,
                    activity.version,
                    &document_id,
                    &email,
                    expires_at,
                    &nonce,
                )
            })
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_share(
            kind,
            id,
            &document_id,
            &email,
            expires_at,
            activity.version,
            &activity.state,
            &key,
        )
    }

    fn fetch_share_exact(
        &self,
        kind: &str,
        id: &str,
        document_id: &str,
        email: &str,
        expires_at: i64,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<ShareReceipt, LegalError> {
        let (document_id, email) =
            self.share_inputs(kind, id, document_id, email, expires_at)?;
        self.post_share(
            kind,
            id,
            &document_id,
            &email,
            expires_at,
            expected_version,
            expected_state,
            key,
        )
    }

    fn post_share(
        &self,
        kind: &str,
        id: &str,
        document_id: &str,
        email: &str,
        expires_at: i64,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<ShareReceipt, LegalError> {
        let _ = kind;
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid(
                "check this record before trying again".into(),
            ));
        }
        let Some(next_version) = expected_version.checked_add(1) else {
            return Err(LegalError::Unavailable(
                "record version overflow in Legal response".into(),
            ));
        };
        let body = serde_json::json!({
            "action": "share",
            "id": id,
            "expectedVersion": expected_version,
            "documentId": document_id,
            "email": email,
            "expiresAt": expires_at,
        })
        .to_string();
        let reply = self.post_command(&body, key)?;
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        let seen_state = data.get("state").and_then(Value::as_str);
        if seen_id != Some(id)
            || seen_version != Some(next_version)
            || seen_state != Some(expected_state)
        {
            return Err(LegalError::Unavailable(
                "unexpected Legal share response".into(),
            ));
        }
        Ok(ShareReceipt {
            id: id.to_owned(),
            version: next_version,
            state: expected_state.to_owned(),
        })
    }

    fn fetch_share_revoke(
        &self,
        kind: &str,
        id: &str,
        share_id: &str,
    ) -> Result<ShareReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let share_id = checked_document(share_id).ok_or_else(|| {
            LegalError::Invalid("choose a current external share".into())
        })?;
        let activity = self.fetch_activity(kind, id)?.ok_or(LegalError::NotFound)?;
        if !activity.can_share {
            return Err(LegalError::Invalid(
                "your role cannot revoke external shares on this record".into(),
            ));
        }
        if !activity
            .shares
            .iter()
            .any(|share| share.id == share_id && share.revoked_at.is_none())
        {
            return Err(LegalError::Invalid(
                "choose a current external share".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| share_revoke_key(id, activity.version, &share_id, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_share_revoke(
            kind,
            id,
            &share_id,
            activity.version,
            &activity.state,
            &key,
        )
    }

    fn fetch_share_revoke_exact(
        &self,
        kind: &str,
        id: &str,
        share_id: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<ShareReceipt, LegalError> {
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let share_id = checked_document(share_id).ok_or_else(|| {
            LegalError::Invalid("choose a current external share".into())
        })?;
        self.post_share_revoke(
            kind,
            id,
            &share_id,
            expected_version,
            expected_state,
            key,
        )
    }

    fn post_share_revoke(
        &self,
        kind: &str,
        id: &str,
        share_id: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<ShareReceipt, LegalError> {
        let _ = kind;
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid(
                "check this record before trying again".into(),
            ));
        }
        let Some(next_version) = expected_version.checked_add(1) else {
            return Err(LegalError::Unavailable(
                "record version overflow in Legal response".into(),
            ));
        };
        let body = serde_json::json!({
            "action": "share.revoke",
            "id": id,
            "expectedVersion": expected_version,
            "shareId": share_id,
        })
        .to_string();
        let reply = self.post_command(&body, key)?;
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        let seen_state = data.get("state").and_then(Value::as_str);
        if seen_id != Some(id)
            || seen_version != Some(next_version)
            || seen_state != Some(expected_state)
        {
            return Err(LegalError::Unavailable(
                "unexpected Legal share revocation response".into(),
            ));
        }
        Ok(ShareReceipt {
            id: id.to_owned(),
            version: next_version,
            state: expected_state.to_owned(),
        })
    }

    fn ack_inputs(
        &self,
        kind: &str,
        id: &str,
        hold_id: &str,
        note: &str,
    ) -> Result<(String, String), LegalError> {
        let _ = self;
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let hold_id = checked_hold_id(hold_id).ok_or_else(|| {
            LegalError::Invalid("choose a current Legal hold".into())
        })?;
        let note = checked_ack_note(note).ok_or_else(|| {
            LegalError::Invalid(
                "record a preservation acknowledgement between 10 and 4000 characters".into(),
            )
        })?;
        Ok((hold_id, note))
    }

    fn fetch_hold_ack(
        &self,
        kind: &str,
        id: &str,
        hold_id: &str,
        note: &str,
    ) -> Result<HoldReceipt, LegalError> {
        let (hold_id, note) = self.ack_inputs(kind, id, hold_id, note)?;
        let activity = self.fetch_activity(kind, id)?.ok_or(LegalError::NotFound)?;
        let hold = activity
            .holds
            .iter()
            .find(|seen| seen.id == hold_id)
            .ok_or_else(|| LegalError::Invalid("choose a current Legal hold".into()))?;
        if hold.state != "active" {
            return Err(LegalError::Invalid(
                "this Legal hold is not active".into(),
            ));
        }
        if hold.acknowledged_at.is_some() {
            return Err(LegalError::Invalid(
                "this Legal hold is already acknowledged".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| hold_ack_key(id, activity.version, &hold_id, &note, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_hold_move(
            "hold.acknowledge",
            id,
            &hold_id,
            &note,
            activity.version,
            &activity.state,
            &key,
        )
    }

    fn fetch_hold_ack_exact(
        &self,
        kind: &str,
        id: &str,
        hold_id: &str,
        note: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<HoldReceipt, LegalError> {
        let (hold_id, note) = self.ack_inputs(kind, id, hold_id, note)?;
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        let activity = self.fetch_activity(kind, id)?.ok_or(LegalError::NotFound)?;
        if activity.version != expected_version || activity.state != expected_state {
            return Err(LegalError::Invalid(
                "check this record before trying again".into(),
            ));
        }
        let hold = activity
            .holds
            .iter()
            .find(|seen| seen.id == hold_id)
            .ok_or_else(|| LegalError::Invalid("choose a current Legal hold".into()))?;
        if hold.state != "active" {
            return Err(LegalError::Invalid(
                "this Legal hold is not active".into(),
            ));
        }
        if hold.acknowledged_at.is_some() {
            return Err(LegalError::Invalid(
                "this Legal hold is already acknowledged".into(),
            ));
        }
        self.post_hold_move(
            "hold.acknowledge",
            id,
            &hold_id,
            &note,
            expected_version,
            expected_state,
            key,
        )
    }

    fn fetch_retention(&self, id: &str) -> Result<RetentionState, LegalError> {
        detail_id(id)?;
        let suffix = format!("/retention/{}", escape(id));
        let reply = self.get(&suffix)?;
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| LegalError::Unavailable(error.to_string()))?;
        retention_state_of(&root).ok_or_else(|| {
            LegalError::Unavailable("malformed retention in Legal response".into())
        })
    }

    fn retention_reason(
        &self,
        kind: &str,
        id: &str,
        reason: &str,
    ) -> Result<String, LegalError> {
        let _ = self;
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("explain the decision in 3 to 4000 characters".into())
        })
    }

    fn approved_policy(
        &self,
        id: &str,
        policy_id: &str,
    ) -> Result<RetentionPolicy, LegalError> {
        let state = self.fetch_retention(id)?;
        state
            .policies
            .iter()
            .find(|policy| policy.id == policy_id && policy.state == "approved")
            .cloned()
            .ok_or_else(|| {
                LegalError::Invalid("choose an approved Company retention policy".into())
            })
    }

    fn pin_activity(
        &self,
        kind: &str,
        id: &str,
        expected_version: i64,
        expected_state: &str,
    ) -> Result<RecordActivity, LegalError> {
        let activity = self.fetch_activity(kind, id)?.ok_or(LegalError::NotFound)?;
        if activity.version != expected_version || activity.state != expected_state {
            return Err(LegalError::Invalid(
                "check this record before trying again".into(),
            ));
        }
        Ok(activity)
    }

    fn fetch_retention_assign(
        &self,
        kind: &str,
        id: &str,
        policy_id: &str,
        reason: &str,
    ) -> Result<RetentionReceipt, LegalError> {
        let reason = self.retention_reason(kind, id, reason)?;
        let policy_id = checked_retention_id(policy_id).ok_or_else(|| {
            LegalError::Invalid("choose an approved Company retention policy".into())
        })?;
        let activity = self.fetch_activity(kind, id)?.ok_or(LegalError::NotFound)?;
        if !retention_assignable(&activity.state) {
            return Err(LegalError::Invalid(
                "close or archive the record before assigning retention".into(),
            ));
        }
        self.approved_policy(id, &policy_id)?;
        let key = new_intent_nonce()
            .and_then(|nonce| retention_assign_key(id, activity.version, &policy_id, &reason, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_retention_assign(
            id,
            &policy_id,
            &reason,
            activity.version,
            &activity.state,
            &key,
        )
    }

    fn fetch_retention_assign_exact(
        &self,
        kind: &str,
        id: &str,
        policy_id: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<RetentionReceipt, LegalError> {
        let reason = self.retention_reason(kind, id, reason)?;
        let policy_id = checked_retention_id(policy_id).ok_or_else(|| {
            LegalError::Invalid("choose an approved Company retention policy".into())
        })?;
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        let activity = self.pin_activity(kind, id, expected_version, expected_state)?;
        if !retention_assignable(&activity.state) {
            return Err(LegalError::Invalid(
                "close or archive the record before assigning retention".into(),
            ));
        }
        self.approved_policy(id, &policy_id)?;
        self.post_retention_assign(
            id,
            &policy_id,
            &reason,
            expected_version,
            expected_state,
            key,
        )
    }

    fn fetch_retention_request(
        &self,
        kind: &str,
        id: &str,
        reason: &str,
    ) -> Result<RetentionReceipt, LegalError> {
        let reason = self.retention_reason(kind, id, reason)?;
        let activity = self.fetch_activity(kind, id)?.ok_or(LegalError::NotFound)?;
        self.request_gate(id, &activity)?;
        let key = new_intent_nonce()
            .and_then(|nonce| retention_request_key(id, activity.version, &reason, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_retention_request(
            id,
            &reason,
            activity.version,
            &activity.state,
            &key,
        )
    }

    fn fetch_retention_request_exact(
        &self,
        kind: &str,
        id: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<RetentionReceipt, LegalError> {
        let reason = self.retention_reason(kind, id, reason)?;
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        let activity = self.pin_activity(kind, id, expected_version, expected_state)?;
        self.request_gate(id, &activity)?;
        self.post_retention_request(id, &reason, expected_version, expected_state, key)
    }

    fn request_gate(&self, id: &str, activity: &RecordActivity) -> Result<(), LegalError> {
        if !retention_assignable(&activity.state) {
            return Err(LegalError::Invalid(
                "close or archive the record before requesting destruction".into(),
            ));
        }
        if self.fetch_retention(id)?.assignment.is_none() {
            return Err(LegalError::Invalid(
                "assign an approved retention policy before requesting destruction".into(),
            ));
        }
        Ok(())
    }

    fn decide_target(
        &self,
        id: &str,
        request_id: &str,
        action: &str,
        confirmation: &str,
    ) -> Result<(), LegalError> {
        if !valid_decide_action(action) {
            return Err(LegalError::Invalid(
                "choose a current retention decision".into(),
            ));
        }
        let request_id = checked_retention_id(request_id).ok_or_else(|| {
            LegalError::Invalid("choose a current destruction request".into())
        })?;
        if action == "approve" && js_trim(confirmation) != request_id {
            return Err(LegalError::Invalid(
                "confirm the exact destruction request ID".into(),
            ));
        }
        let state = self.fetch_retention(id)?;
        let request = state
            .requests
            .iter()
            .find(|seen| seen.id == request_id)
            .ok_or_else(|| {
                LegalError::Invalid("choose a current destruction request".into())
            })?;
        if !destruction_actionable(action, &request.state) {
            return Err(LegalError::Invalid(
                "this destruction request is no longer actionable".into(),
            ));
        }
        Ok(())
    }

    fn fetch_retention_decide(
        &self,
        kind: &str,
        id: &str,
        request_id: &str,
        action: &str,
        confirmation: &str,
        reason: &str,
    ) -> Result<RetentionReceipt, LegalError> {
        let reason = self.retention_reason(kind, id, reason)?;
        let request_id = checked_retention_id(request_id).ok_or_else(|| {
            LegalError::Invalid("choose a current destruction request".into())
        })?;
        let activity = self.fetch_activity(kind, id)?.ok_or(LegalError::NotFound)?;
        self.decide_target(id, &request_id, action, confirmation)?;
        let key = new_intent_nonce()
            .and_then(|nonce| {
                retention_decide_key(
                    id,
                    activity.version,
                    &request_id,
                    action,
                    confirmation,
                    &reason,
                    &nonce,
                )
            })
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_retention_decide(
            id,
            &request_id,
            action,
            confirmation,
            &reason,
            activity.version,
            &activity.state,
            &key,
        )
    }

    fn fetch_retention_decide_exact(
        &self,
        kind: &str,
        id: &str,
        request_id: &str,
        action: &str,
        confirmation: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<RetentionReceipt, LegalError> {
        let reason = self.retention_reason(kind, id, reason)?;
        let request_id = checked_retention_id(request_id).ok_or_else(|| {
            LegalError::Invalid("choose a current destruction request".into())
        })?;
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        let _ = self.pin_activity(kind, id, expected_version, expected_state)?;
        self.decide_target(id, &request_id, action, confirmation)?;
        self.post_retention_decide(
            id,
            &request_id,
            action,
            confirmation,
            &reason,
            expected_version,
            expected_state,
            key,
        )
    }

    fn post_retention(&self, body: &str, key: &str) -> Result<TransportResponse, LegalError> {
        self.post_to(&self.url("/retention/commands"), body, key)
    }

    fn retention_receipt(
        &self,
        reply: &TransportResponse,
        id: &str,
        expected_version: i64,
    ) -> Result<RetentionReceipt, LegalError> {
        let Some(next_version) = expected_version.checked_add(1) else {
            return Err(LegalError::Unavailable(
                "record version overflow in Legal response".into(),
            ));
        };
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        if seen_id != Some(id) || seen_version != Some(next_version) {
            return Err(LegalError::Unavailable(
                "unexpected Legal retention response".into(),
            ));
        }
        Ok(RetentionReceipt {
            id: id.to_owned(),
            version: next_version,
        })
    }

    fn post_retention_assign(
        &self,
        id: &str,
        policy_id: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<RetentionReceipt, LegalError> {
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid(
                "check this record before trying again".into(),
            ));
        }
        let payload = serde_json::json!({
            "action": "retention.assign",
            "id": id,
            "expectedVersion": expected_version,
            "policyId": policy_id,
            "reason": reason,
        })
        .to_string();
        let reply = self.post_retention(&payload, key)?;
        self.retention_receipt(&reply, id, expected_version)
    }

    fn post_retention_request(
        &self,
        id: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<RetentionReceipt, LegalError> {
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid(
                "check this record before trying again".into(),
            ));
        }
        let payload = serde_json::json!({
            "action": "retention.request",
            "id": id,
            "expectedVersion": expected_version,
            "reason": reason,
        })
        .to_string();
        let reply = self.post_retention(&payload, key)?;
        self.retention_receipt(&reply, id, expected_version)
    }

    fn post_retention_decide(
        &self,
        id: &str,
        request_id: &str,
        action: &str,
        confirmation: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<RetentionReceipt, LegalError> {
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid(
                "check this record before trying again".into(),
            ));
        }
        let mut payload = serde_json::json!({
            "action": format!("retention.{action}"),
            "id": id,
            "expectedVersion": expected_version,
            "requestId": request_id,
            "reason": reason,
        });
        if action == "approve" {
            payload["confirmation"] = Value::String(js_trim(confirmation).to_owned());
        }
        let body = payload.to_string();
        let reply = self.post_retention(&body, key)?;
        self.retention_receipt(&reply, id, expected_version)
    }

    fn feature_inputs(
        &self,
        kind: &str,
        id: &str,
        category: &str,
    ) -> Result<&'static FeatureSpec, LegalError> {
        let _ = self;
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let spec = feature_spec(category)
            .filter(|spec| spec.kinds.contains(&kind))
            .ok_or_else(|| {
                LegalError::Invalid("choose a workflow for this record type".into())
            })?;
        Ok(spec)
    }

    fn fetch_feature_groups(
        &self,
        kind: &str,
        id: &str,
        category: &str,
        page: i64,
        search: &str,
    ) -> Result<Vec<FeatureGroup>, LegalError> {
        self.feature_inputs(kind, id, category)?;
        detail_id(id)?;
        if !(1..=10_000).contains(&page) {
            return Err(LegalError::Invalid("choose a current workflow page".into()));
        }
        let search = js_trim(search);
        if search.chars().count() > 200 {
            return Err(LegalError::Invalid(
                "use a workflow filter of at most 200 characters".into(),
            ));
        }
        let suffix = format!(
            "/features/{}?category={}&page={page}&search={}",
            escape(id),
            escape(category),
            escape(search)
        );
        let reply = self.get(&suffix)?;
        let root: Value = serde_json::from_str(&reply.body)
            .map_err(|error| LegalError::Unavailable(error.to_string()))?;
        feature_groups_of(&root, category)
            .ok_or_else(|| LegalError::Unavailable("malformed workflow items in Legal response".into()))
    }

    fn feature_receipt(
        &self,
        reply: &TransportResponse,
        id: &str,
        expected_version: i64,
    ) -> Result<FeatureReceipt, LegalError> {
        let _ = self;
        let Some(next_version) = expected_version.checked_add(1) else {
            return Err(LegalError::Unavailable(
                "record version overflow in Legal response".into(),
            ));
        };
        let data = data_of(&reply.body)?;
        if data.get("id").and_then(Value::as_str) != Some(id)
            || data.get("version").and_then(Value::as_i64) != Some(next_version)
        {
            return Err(LegalError::Unavailable(
                "unexpected Legal workflow response".into(),
            ));
        }
        Ok(FeatureReceipt {
            id: id.to_owned(),
            version: next_version,
        })
    }

    fn feature_expected(
        &self,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<(), LegalError> {
        let _ = self;
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid("check this record before trying again".into()));
        }
        Ok(())
    }

    fn fetch_feature_create(
        &self,
        kind: &str,
        id: &str,
        category: &str,
        title: &str,
        owner_id: &str,
        due_date: &str,
        data: &BTreeMap<String, String>,
    ) -> Result<FeatureReceipt, LegalError> {
        self.feature_inputs(kind, id, category)?;
        let title = checked_feature_title(title).ok_or_else(|| {
            LegalError::Invalid("name the workflow with 3 to 200 characters".into())
        })?;
        let owner_id = checked_owner(owner_id)
            .ok_or_else(|| LegalError::Invalid("choose the workflow owner".into()))?;
        let due_date = js_trim(due_date);
        if !due_date.is_empty() && !valid_citation_date(due_date) {
            return Err(LegalError::Invalid("use a valid calendar due date".into()));
        }
        let data = checked_feature_data(category, data)
            .ok_or_else(|| LegalError::Invalid("complete the required workflow fields".into()))?;
        let facts = self.fetch_facts(kind, id)?.ok_or(LegalError::NotFound)?;
        if !facts.can_edit {
            return Err(LegalError::Invalid(
                "your role cannot add workflow items to this record".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| {
                feature_create_key(id, facts.version, category, &title, &owner_id, due_date, &data, &nonce)
            })
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_feature_create(
            kind,
            id,
            category,
            &title,
            &owner_id,
            due_date,
            &data,
            facts.version,
            &facts.state,
            &key,
        )
    }

    fn fetch_feature_create_exact(
        &self,
        kind: &str,
        id: &str,
        category: &str,
        title: &str,
        owner_id: &str,
        due_date: &str,
        data: &BTreeMap<String, String>,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<FeatureReceipt, LegalError> {
        self.feature_inputs(kind, id, category)?;
        let title = checked_feature_title(title).ok_or_else(|| {
            LegalError::Invalid("name the workflow with 3 to 200 characters".into())
        })?;
        let owner_id = checked_owner(owner_id)
            .ok_or_else(|| LegalError::Invalid("choose the workflow owner".into()))?;
        let due_date = js_trim(due_date);
        if !due_date.is_empty() && !valid_citation_date(due_date) {
            return Err(LegalError::Invalid("use a valid calendar due date".into()));
        }
        let data = checked_feature_data(category, data)
            .ok_or_else(|| LegalError::Invalid("complete the required workflow fields".into()))?;
        self.post_feature_create(
            kind,
            id,
            category,
            &title,
            &owner_id,
            due_date,
            &data,
            expected_version,
            expected_state,
            key,
        )
    }

    fn post_feature_create(
        &self,
        kind: &str,
        id: &str,
        category: &str,
        title: &str,
        owner_id: &str,
        due_date: &str,
        data: &BTreeMap<String, String>,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<FeatureReceipt, LegalError> {
        let _ = kind;
        self.feature_expected(expected_version, expected_state, key)?;
        let due_date = if due_date.is_empty() {
            Value::Null
        } else {
            Value::String(due_date.to_owned())
        };
        let body = serde_json::json!({
            "action": "feature.create",
            "id": id,
            "expectedVersion": expected_version,
            "category": category,
            "title": title,
            "ownerId": owner_id,
            "dueDate": due_date,
            "data": data,
        })
        .to_string();
        let reply = self.post_feature_command(&body, key)?;
        self.feature_receipt(&reply, id, expected_version)
    }

    fn feature_row_inputs(
        &self,
        kind: &str,
        id: &str,
        category: &str,
        feature_id: &str,
        feature_version: i64,
    ) -> Result<&'static FeatureSpec, LegalError> {
        let spec = self.feature_inputs(kind, id, category)?;
        if feature_id.is_empty() || feature_version < 1 {
            return Err(LegalError::Invalid("choose a current workflow item".into()));
        }
        Ok(spec)
    }

    fn fetch_feature_update(
        &self,
        kind: &str,
        id: &str,
        category: &str,
        feature_id: &str,
        feature_version: i64,
        data: &BTreeMap<String, String>,
        reason: &str,
    ) -> Result<FeatureReceipt, LegalError> {
        self.feature_row_inputs(kind, id, category, feature_id, feature_version)?;
        let data = checked_feature_data(category, data)
            .ok_or_else(|| LegalError::Invalid("complete the required workflow fields".into()))?;
        let reason = checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        })?;
        let facts = self.fetch_facts(kind, id)?.ok_or(LegalError::NotFound)?;
        if !facts.can_edit {
            return Err(LegalError::Invalid(
                "your role cannot edit workflow items on this record".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| {
                feature_update_key(id, facts.version, category, feature_id, feature_version, &data, &reason, &nonce)
            })
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_feature_update(
            kind,
            id,
            category,
            feature_id,
            feature_version,
            &data,
            &reason,
            facts.version,
            &facts.state,
            &key,
        )
    }

    fn fetch_feature_update_exact(
        &self,
        kind: &str,
        id: &str,
        category: &str,
        feature_id: &str,
        feature_version: i64,
        data: &BTreeMap<String, String>,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<FeatureReceipt, LegalError> {
        self.feature_row_inputs(kind, id, category, feature_id, feature_version)?;
        let data = checked_feature_data(category, data)
            .ok_or_else(|| LegalError::Invalid("complete the required workflow fields".into()))?;
        let reason = checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        })?;
        self.post_feature_update(
            kind,
            id,
            category,
            feature_id,
            feature_version,
            &data,
            &reason,
            expected_version,
            expected_state,
            key,
        )
    }

    fn post_feature_update(
        &self,
        kind: &str,
        id: &str,
        category: &str,
        feature_id: &str,
        feature_version: i64,
        data: &BTreeMap<String, String>,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<FeatureReceipt, LegalError> {
        let _ = kind;
        self.feature_expected(expected_version, expected_state, key)?;
        let body = serde_json::json!({
            "action": "feature.update",
            "id": id,
            "expectedVersion": expected_version,
            "category": category,
            "featureId": feature_id,
            "featureVersion": feature_version,
            "data": data,
            "reason": reason,
        })
        .to_string();
        let reply = self.post_feature_command(&body, key)?;
        self.feature_receipt(&reply, id, expected_version)
    }

    fn feature_transition_inputs(
        &self,
        kind: &str,
        id: &str,
        category: &str,
        feature_id: &str,
        feature_version: i64,
        state: &str,
        data: &BTreeMap<String, String>,
    ) -> Result<(BTreeMap<String, String>, String), LegalError> {
        let spec = self.feature_row_inputs(kind, id, category, feature_id, feature_version)?;
        if !spec.states.iter().any(|(name, _)| *name == state) {
            return Err(LegalError::Invalid("choose the next workflow state".into()));
        }
        let data = checked_feature_data(category, data)
            .ok_or_else(|| LegalError::Invalid("complete the required workflow fields".into()))?;
        if spec.evidence_states.contains(&state)
            && data.get("evidence").is_none_or(|value| value.is_empty())
        {
            return Err(LegalError::Invalid("evidence is required for this decision".into()));
        }
        if category == "intake"
            && state == "responded"
            && data.get("response").is_none_or(|value| value.is_empty())
        {
            return Err(LegalError::Invalid("a response is required".into()));
        }
        if category == "privacy_case"
            && let Some(message) = privacy_decision_error(&data, state)
        {
            return Err(LegalError::Invalid(message.into()));
        }
        Ok((data, state.to_owned()))
    }

    fn fetch_feature_transition(
        &self,
        kind: &str,
        id: &str,
        category: &str,
        feature_id: &str,
        feature_version: i64,
        state: &str,
        data: &BTreeMap<String, String>,
        reason: &str,
    ) -> Result<FeatureReceipt, LegalError> {
        let (data, state) =
            self.feature_transition_inputs(kind, id, category, feature_id, feature_version, state, data)?;
        let reason = checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        })?;
        let facts = self.fetch_facts(kind, id)?.ok_or(LegalError::NotFound)?;
        if !facts.can_edit && !matches!(category, "intake" | "policy_ack") {
            return Err(LegalError::Invalid(
                "your role cannot decide workflow items on this record".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| {
                feature_transition_key(
                    id,
                    facts.version,
                    category,
                    feature_id,
                    feature_version,
                    &state,
                    &data,
                    &reason,
                    &nonce,
                )
            })
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_feature_transition(
            kind,
            id,
            category,
            feature_id,
            feature_version,
            &state,
            &data,
            &reason,
            facts.version,
            &facts.state,
            &key,
        )
    }

    fn fetch_feature_transition_exact(
        &self,
        kind: &str,
        id: &str,
        category: &str,
        feature_id: &str,
        feature_version: i64,
        state: &str,
        data: &BTreeMap<String, String>,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<FeatureReceipt, LegalError> {
        let (data, state) =
            self.feature_transition_inputs(kind, id, category, feature_id, feature_version, state, data)?;
        let reason = checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        })?;
        self.post_feature_transition(
            kind,
            id,
            category,
            feature_id,
            feature_version,
            &state,
            &data,
            &reason,
            expected_version,
            expected_state,
            key,
        )
    }

    fn post_feature_transition(
        &self,
        kind: &str,
        id: &str,
        category: &str,
        feature_id: &str,
        feature_version: i64,
        state: &str,
        data: &BTreeMap<String, String>,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<FeatureReceipt, LegalError> {
        let _ = kind;
        self.feature_expected(expected_version, expected_state, key)?;
        let body = serde_json::json!({
            "action": "feature.transition",
            "id": id,
            "expectedVersion": expected_version,
            "category": category,
            "featureId": feature_id,
            "featureVersion": feature_version,
            "state": state,
            "data": data,
            "reason": reason,
        })
        .to_string();
        let reply = self.post_feature_command(&body, key)?;
        self.feature_receipt(&reply, id, expected_version)
    }

    fn revision_inputs(
        &self,
        kind: &str,
        id: &str,
        title: &str,
        reason: &str,
    ) -> Result<(String, String), LegalError> {
        let _ = self;
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if !revisionable_kind(kind) {
            return Err(LegalError::Invalid(
                "revisions are available for contracts, rules and templates".into(),
            ));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let title = checked_revision_title(title).ok_or_else(|| {
            LegalError::Invalid("name the revision with 3 to 240 characters".into())
        })?;
        let reason = checked_reason(reason).ok_or_else(|| {
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        })?;
        Ok((title, reason))
    }

    fn fetch_revision(
        &self,
        kind: &str,
        id: &str,
        title: &str,
        reason: &str,
    ) -> Result<RevisionReceipt, LegalError> {
        let (title, reason) = self.revision_inputs(kind, id, title, reason)?;
        let facts = self.fetch_facts(kind, id)?.ok_or(LegalError::NotFound)?;
        if !facts.can_edit {
            return Err(LegalError::Invalid(
                "your role cannot create a revision of this record".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| revision_key(id, facts.version, &title, &reason, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_revision(
            kind,
            id,
            &title,
            &reason,
            facts.version,
            &facts.state,
            &key,
        )
    }

    fn fetch_revision_exact(
        &self,
        kind: &str,
        id: &str,
        title: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<RevisionReceipt, LegalError> {
        let (title, reason) = self.revision_inputs(kind, id, title, reason)?;
        self.post_revision(
            kind,
            id,
            &title,
            &reason,
            expected_version,
            expected_state,
            key,
        )
    }

    fn post_revision(
        &self,
        kind: &str,
        id: &str,
        title: &str,
        reason: &str,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<RevisionReceipt, LegalError> {
        let _ = kind;
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid("check this record before trying again".into()));
        }
        let body = serde_json::json!({
            "action": "revision.create",
            "id": id,
            "expectedVersion": expected_version,
            "title": title,
            "reason": reason,
        })
        .to_string();
        let reply = self.post_operations(&body, key)?;
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        let made_id = format!("{key}:create");
        if seen_id != Some(made_id.as_str()) || seen_version != Some(1) {
            return Err(LegalError::Unavailable(
                "unexpected Legal revision response".into(),
            ));
        }
        Ok(RevisionReceipt {
            id: made_id,
            version: 1,
        })
    }

    fn template_apply_inputs(
        &self,
        kind: &str,
        id: &str,
        template_id: &str,
        values: &BTreeMap<String, String>,
    ) -> Result<(String, String, BTreeMap<String, String>), LegalError> {
        let _ = self;
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        let template_id = checked_release_id(template_id).ok_or_else(|| {
            LegalError::Invalid("choose an approved template".into())
        })?;
        let values = checked_template_values(values).ok_or_else(|| {
            LegalError::Invalid("supply template values of at most 10000 characters".into())
        })?;
        Ok((id.to_owned(), template_id, values))
    }

    fn fetch_template_detail(
        &self,
        template_id: &str,
    ) -> Result<Option<TemplateDetail>, LegalError> {
        detail_id(template_id)?;
        let suffix = format!("/records/{}", escape(template_id));
        let Some(reply) = self.get_opt(&suffix, &["LEGAL_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        let item = data
            .get("item")
            .filter(|value| value.is_object())
            .ok_or_else(|| LegalError::Unavailable("missing item in Legal response".into()))?;
        let record = record_of(item).ok_or_else(|| {
            LegalError::Unavailable("malformed record row in Legal response".into())
        })?;
        if record.kind != "template" {
            return Ok(None);
        }
        if record.id != template_id {
            return Err(LegalError::Unavailable(
                "record id mismatch in Legal response".into(),
            ));
        }
        let version = item
            .get("version")
            .and_then(Value::as_i64)
            .filter(|version| *version > 0)
            .ok_or_else(|| {
                LegalError::Unavailable("missing version in Legal response".into())
            })?;
        let body = js_string(item.get("data").and_then(|data| data.get("body")));
        let variables = template_variables(&body);
        Ok(Some(TemplateDetail {
            record,
            version,
            body,
            variables,
        }))
    }

    fn fetch_template_apply(
        &self,
        kind: &str,
        id: &str,
        template_id: &str,
        values: &BTreeMap<String, String>,
    ) -> Result<DocumentReceipt, LegalError> {
        let (id, template_id, values) =
            self.template_apply_inputs(kind, id, template_id, values)?;
        let facts = self.fetch_facts(kind, &id)?.ok_or(LegalError::NotFound)?;
        if !facts.can_edit {
            return Err(LegalError::Invalid(
                "your role cannot apply a template to this record".into(),
            ));
        }
        if facts.state != "draft" {
            return Err(LegalError::Invalid(
                "templates apply only to drafts".into(),
            ));
        }
        let template = self
            .fetch_facts("template", &template_id)?
            .ok_or(LegalError::NotFound)?;
        if !matches!(template.state.as_str(), "approved" | "active") {
            return Err(LegalError::Invalid("use an approved template".into()));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| {
                template_apply_key(&id, facts.version, &template_id, &values, &nonce)
            })
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_template_apply(
            &id,
            &template_id,
            &values,
            facts.version,
            &facts.state,
            &key,
        )
    }

    fn fetch_template_apply_exact(
        &self,
        kind: &str,
        id: &str,
        template_id: &str,
        values: &BTreeMap<String, String>,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<DocumentReceipt, LegalError> {
        let (id, template_id, values) =
            self.template_apply_inputs(kind, id, template_id, values)?;
        self.post_template_apply(
            &id,
            &template_id,
            &values,
            expected_version,
            expected_state,
            key,
        )
    }

    fn post_template_apply(
        &self,
        id: &str,
        template_id: &str,
        values: &BTreeMap<String, String>,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<DocumentReceipt, LegalError> {
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid("check this record before trying again".into()));
        }
        if expected_state != "draft" {
            return Err(LegalError::Invalid(
                "templates apply only to drafts".into(),
            ));
        }
        let Some(next_version) = expected_version.checked_add(1) else {
            return Err(LegalError::Unavailable(
                "record version overflow in Legal response".into(),
            ));
        };
        let body = serde_json::json!({
            "action": "template.apply",
            "id": id,
            "expectedVersion": expected_version,
            "templateId": template_id,
            "values": values,
        })
        .to_string();
        let reply = self.post_operations(&body, key)?;
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        let seen_state = data.get("state").and_then(Value::as_str);
        let seen_doc = data.get("documentId").and_then(Value::as_str);
        if seen_id != Some(id)
            || seen_version != Some(next_version)
            || seen_state != Some(expected_state)
            || seen_doc.is_none_or(|doc| doc.is_empty())
        {
            return Err(LegalError::Unavailable(
                "unexpected Legal template response".into(),
            ));
        }
        Ok(DocumentReceipt {
            id: id.to_owned(),
            version: next_version,
            state: expected_state.to_owned(),
            document_id: seen_doc.expect("checked document id").to_owned(),
        })
    }

    fn fetch_create(&self, create: &LegalCreate) -> Result<CreateReceipt, LegalError> {
        let item = checked_create_item(create)
            .ok_or_else(|| LegalError::Invalid("complete the required Legal record fields".into()))?;
        let key = new_intent_nonce()
            .and_then(|nonce| create_key(&item, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_create(&item, &key)
    }

    fn fetch_create_exact(
        &self,
        create: &LegalCreate,
        key: &str,
    ) -> Result<CreateReceipt, LegalError> {
        let item = checked_create_item(create)
            .ok_or_else(|| LegalError::Invalid("complete the required Legal record fields".into()))?;
        self.post_create(&item, key)
    }

    fn post_create(&self, item: &Value, key: &str) -> Result<CreateReceipt, LegalError> {
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        let body = serde_json::json!({ "action": "create", "item": item }).to_string();
        let reply = self.post_records_write(&body, key)?;
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        if seen_id != Some(key) || seen_version != Some(1) {
            return Err(LegalError::Unavailable(
                "unexpected Legal create response".into(),
            ));
        }
        Ok(CreateReceipt {
            id: key.to_owned(),
            version: 1,
        })
    }

    fn convert_inputs(
        &self,
        kind: &str,
        id: &str,
        create: &LegalCreate,
    ) -> Result<Value, LegalError> {
        let _ = self;
        if !valid_kind(kind) {
            return Err(LegalError::Invalid(format!(
                "unsupported legal kind: {kind}"
            )));
        }
        if kind != "request" {
            return Err(LegalError::Invalid(
                "only a request converts into a contract or matter".into(),
            ));
        }
        if id.is_empty() {
            return Err(LegalError::Invalid("record id is required".into()));
        }
        if !matches!(create.kind.as_str(), "contract" | "matter") {
            return Err(LegalError::Invalid(
                "convert a request into a contract or matter".into(),
            ));
        }
        checked_create_item(create)
            .ok_or_else(|| LegalError::Invalid("complete the required Legal record fields".into()))
    }

    fn fetch_convert(
        &self,
        kind: &str,
        id: &str,
        create: &LegalCreate,
    ) -> Result<CreateReceipt, LegalError> {
        let item = self.convert_inputs(kind, id, create)?;
        let facts = self.fetch_facts(kind, id)?.ok_or(LegalError::NotFound)?;
        if !facts.can_edit {
            return Err(LegalError::Invalid(
                "your role cannot convert this request".into(),
            ));
        }
        let key = new_intent_nonce()
            .and_then(|nonce| convert_key(id, facts.version, &item, &nonce))
            .ok_or_else(|| LegalError::Unavailable(KEY_UNAVAILABLE.into()))?;
        self.post_convert(id, &item, facts.version, &facts.state, &key)
    }

    fn fetch_convert_exact(
        &self,
        kind: &str,
        id: &str,
        create: &LegalCreate,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<CreateReceipt, LegalError> {
        let item = self.convert_inputs(kind, id, create)?;
        self.post_convert(id, &item, expected_version, expected_state, key)
    }

    fn post_convert(
        &self,
        id: &str,
        item: &Value,
        expected_version: i64,
        expected_state: &str,
        key: &str,
    ) -> Result<CreateReceipt, LegalError> {
        if !valid_command_key(key) {
            return Err(LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        }
        if expected_version < 1
            || expected_state.is_empty()
            || expected_state.chars().count() > 40
            || expected_state.chars().any(char::is_control)
        {
            return Err(LegalError::Invalid("check this record before trying again".into()));
        }
        let body = serde_json::json!({
            "action": "request.convert",
            "id": id,
            "expectedVersion": expected_version,
            "item": item,
        })
        .to_string();
        let reply = self.post_operations(&body, key)?;
        let data = data_of(&reply.body)?;
        let seen_id = data.get("id").and_then(Value::as_str);
        let seen_version = data.get("version").and_then(Value::as_i64);
        if seen_id.is_none_or(|seen| seen.is_empty()) || seen_version != Some(1) {
            return Err(LegalError::Unavailable(
                "unexpected Legal convert response".into(),
            ));
        }
        Ok(CreateReceipt {
            id: seen_id.expect("checked converted id").to_owned(),
            version: 1,
        })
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
    fn into_error(self) -> LegalError {
        match self {
            FetchError::Transport(message) => LegalError::Unavailable(message),
            FetchError::Invalid(message) => LegalError::Invalid(message),
            FetchError::Http {
                status, message, ..
            } => match status {
                401 => LegalError::Unauthorized,
                403 => LegalError::Forbidden,
                404 => LegalError::NotFound,
                409 => LegalError::Conflict(message),
                400 | 422 => LegalError::Invalid(message),
                _ => LegalError::Unavailable(message),
            },
        }
    }
}

fn text_of(row: &Value, key: &str) -> Option<String> {
    row.get(key)?.as_str().map(str::to_owned)
}

fn js_string(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(Value::Number(number)) => number.to_string(),
        Some(_) => "[object Object]".to_owned(),
    }
}

fn due_of(row: &Value) -> Option<String> {
    match row.get("due_date")? {
        Value::Null => Some(String::new()),
        value => value.as_str().map(str::to_owned),
    }
}

fn record_of(row: &Value) -> Option<LegalRecord> {
    let id = row.get("id")?.as_str()?;
    if id.is_empty() {
        return None;
    }
    let kind = nonempty_text(row, "kind")?;
    if !valid_kind(&kind) {
        return None;
    }
    Some(LegalRecord {
        id: id.to_owned(),
        kind,
        title: text_of(row, "title")?,
        description: text_of(row, "description")?,
        classification: text_of(row, "classification")?,
        jurisdiction: text_of(row, "jurisdiction")?,
        priority: text_of(row, "priority")?,
        due_date: due_of(row)?,
        owner_id: nonempty_text(row, "owner_id")?,
        state: nonempty_text(row, "state")?,
    })
}

fn detail_id(id: &str) -> Result<(), LegalError> {
    if id.is_empty() {
        return Err(LegalError::Invalid("record id is required".into()));
    }
    if id.chars().count() > 200 || id.chars().any(char::is_control) {
        return Err(LegalError::Invalid(
            "choose a current Legal record".into(),
        ));
    }
    Ok(())
}

fn count_of(data: &Value, key: &str) -> Result<usize, LegalError> {
    data.get(key)
        .and_then(Value::as_array)
        .map(Vec::len)
        .ok_or_else(|| LegalError::Unavailable(format!("missing {key} in Legal response")))
}

fn array_of<'a>(data: &'a Value, key: &str) -> Result<&'a [Value], LegalError> {
    data.get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| LegalError::Unavailable(format!("missing {key} in Legal response")))
}

fn parsed_rows<T>(
    data: &Value,
    key: &str,
    parse: fn(&Value) -> Option<T>,
) -> Result<Vec<T>, LegalError> {
    array_of(data, key)?
        .iter()
        .map(parse)
        .collect::<Option<Vec<T>>>()
        .ok_or_else(|| LegalError::Unavailable(format!("malformed {key} in Legal response")))
}

fn stamp_of(row: &Value, key: &str) -> Option<i64> {
    row.get(key)?.as_i64()
}

fn opt_stamp_of(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(value) => value.as_i64().map(Some),
    }
}

fn document_of(row: &Value) -> Option<RecordDocument> {
    if !row.is_object() {
        return None;
    }
    Some(RecordDocument {
        id: nonempty_text(row, "id")?,
        name: text_of(row, "name")?,
        version: version_of(row)?,
        checksum: text_of(row, "checksum")?,
        locked: row.get("locked")?.as_bool()?,
        created_by: nonempty_text(row, "created_by")?,
        created_at: stamp_of(row, "created_at")?,
    })
}

fn comment_of(row: &Value) -> Option<RecordComment> {
    if !row.is_object() {
        return None;
    }
    Some(RecordComment {
        id: nonempty_text(row, "id")?,
        body: text_of(row, "body")?,
        visibility: text_of(row, "visibility")?,
        created_by: nonempty_text(row, "created_by")?,
        created_at: stamp_of(row, "created_at")?,
    })
}

fn link_of(row: &Value) -> Option<RecordLink> {
    if !row.is_object() {
        return None;
    }
    Some(RecordLink {
        target_id: nonempty_text(row, "target_id")?,
        relation: text_of(row, "relation")?,
        title: text_of(row, "title")?,
    })
}

fn hold_of(row: &Value) -> Option<RecordHold> {
    if !row.is_object() {
        return None;
    }
    Some(RecordHold {
        id: nonempty_text(row, "id")?,
        reason: text_of(row, "reason")?,
        state: nonempty_text(row, "state")?,
        direct: row.get("direct")?.as_bool()?,
        acknowledged_at: opt_stamp_of(row, "acknowledged_at")?,
    })
}

fn share_of(row: &Value) -> Option<RecordShare> {
    if !row.is_object() {
        return None;
    }
    Some(RecordShare {
        id: nonempty_text(row, "id")?,
        email: text_of(row, "email")?,
        document_id: text_of(row, "document_id")?,
        user_id: opt_text_of(row, "user_id")?,
        expires_at: stamp_of(row, "expires_at")?,
        revoked_at: opt_stamp_of(row, "revoked_at")?,
    })
}

fn member_of(row: &Value) -> Option<RecordMember> {
    if !row.is_object() {
        return None;
    }
    Some(RecordMember {
        user_id: nonempty_text(row, "user_id")?,
        access: text_of(row, "access")?,
    })
}

fn event_of(row: &Value) -> Option<RecordEvent> {
    if !row.is_object() {
        return None;
    }
    Some(RecordEvent {
        id: nonempty_text(row, "id")?,
        action: nonempty_text(row, "action")?,
        actor_id: nonempty_text(row, "actor_id")?,
        note: text_of(row, "note")?,
        version: version_of(row)?,
        created_at: stamp_of(row, "created_at")?,
    })
}

fn opt_text_of(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(value) => value.as_str().map(|text| Some(text.to_owned())),
    }
}

fn citation_of(row: &Value, source: &str, as_of: &str) -> Option<LegalCitation> {
    let kind = text_of(row, "kind")?;
    let law = source.starts_with("law:");
    if kind != if law { "law" } else { "document" } {
        return None;
    }
    let title = text_of(row, "title")?;
    let item_id = text_of(row, "item_id")?;
    let document_id = text_of(row, "document_id")?;
    let checksum = text_of(row, "checksum")?;
    let notice = text_of(row, "notice")?;
    if title.is_empty() || item_id.is_empty() || document_id.is_empty() || checksum.is_empty() || notice.is_empty() {
        return None;
    }
    let version = row.get("version")?.as_i64().filter(|version| *version > 0)?;
    let page = match row.get("page") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_i64().filter(|page| *page >= 0)?),
    };
    let page_mapping = row.get("page_mapping")?.as_bool()?;
    let citation = LegalCitation {
        kind,
        title,
        name: opt_text_of(row, "name")?.unwrap_or_default(),
        item_id,
        document_id,
        version,
        checksum,
        page,
        page_mapping,
        section: text_of(row, "section")?,
        text: text_of(row, "text")?,
        notice,
        revision_label: opt_text_of(row, "revision_label")?.unwrap_or_default(),
        published_on: opt_text_of(row, "published_on")?.unwrap_or_default(),
        effective_from: opt_text_of(row, "effective_from")?.unwrap_or_default(),
        effective_until: opt_text_of(row, "effective_until")?,
        source_url: opt_text_of(row, "source_url")?.unwrap_or_default(),
        original_url: opt_text_of(row, "originalUrl")?.unwrap_or_default(),
        as_of: opt_text_of(row, "asOf")?.unwrap_or_default(),
    };
    if law {
        if text_of(row, "sourceId").as_deref() != Some(source) {
            return None;
        }
        if !as_of.is_empty() && citation.as_of != as_of {
            return None;
        }
    } else if !source.starts_with("document:") && citation.document_id != source {
        return None;
    }
    Some(citation)
}

fn knowledge_source_of(row: &Value) -> Option<LegalKnowledgeSource> {
    if !row.is_object() {
        return None;
    }
    let id = text_of(row, "id")?;
    let source_id = text_of(row, "sourceId")?;
    let kind = text_of(row, "kind")?;
    if kind != "law" && kind != "document" {
        return None;
    }
    let item_id = text_of(row, "item_id")?;
    let title = text_of(row, "title")?;
    let document_id = text_of(row, "document_id")?;
    let checksum = text_of(row, "checksum")?;
    if id.is_empty()
        || source_id.is_empty()
        || item_id.is_empty()
        || title.is_empty()
        || document_id.is_empty()
        || checksum.is_empty()
    {
        return None;
    }
    let law = kind == "law";
    let expected = if law {
        format!("law:{id}")
    } else {
        format!("document:{id}")
    };
    if source_id != expected && (law || source_id != id) {
        return None;
    }
    let version = row.get("version")?.as_i64().filter(|version| *version > 0)?;
    let page = match row.get("page") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_i64().filter(|page| *page >= 0)?),
    };
    Some(LegalKnowledgeSource {
        id,
        source_id,
        kind,
        item_id,
        title,
        document_id,
        name: opt_text_of(row, "name")?.unwrap_or_default(),
        revision_label: opt_text_of(row, "revision_label")?.unwrap_or_default(),
        version,
        checksum,
        excerpt: text_of(row, "excerpt")?,
        page,
        section: text_of(row, "section")?,
        effective_from: opt_text_of(row, "effective_from")?.unwrap_or_default(),
    })
}

fn knowledge_result_of(root: &Value, query: &str, as_of: &str) -> Option<KnowledgeResult> {
    if !root.is_object() {
        return None;
    }
    if text_of(root, "query").as_deref() != Some(query) {
        return None;
    }
    let served_as_of = text_of(root, "asOf")?;
    if !valid_citation_date(&served_as_of) {
        return None;
    }
    if !as_of.is_empty() && served_as_of != as_of {
        return None;
    }
    let notice = text_of(root, "notice")?;
    if notice.is_empty() {
        return None;
    }
    let conflicts = root
        .get("conflicts")?
        .as_i64()
        .filter(|conflicts| *conflicts >= 0)?;
    let mut sources = Vec::new();
    for row in root.get("sources")?.as_array()? {
        sources.push(knowledge_source_of(row)?);
    }
    let mut authored_items = Vec::new();
    for row in root.get("authoredItems")?.as_array()? {
        authored_items.push(knowledge_source_of(row)?);
    }
    Some(KnowledgeResult {
        query: query.to_owned(),
        as_of: served_as_of,
        notice,
        conflicts,
        sources,
        authored_items,
    })
}

fn nonempty_text(row: &Value, key: &str) -> Option<String> {
    text_of(row, key).filter(|text| !text.is_empty())
}

fn date_text(row: &Value, key: &str) -> Option<String> {
    text_of(row, key).filter(|text| valid_citation_date(text))
}

fn opt_date_of(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(value) => value
            .as_str()
            .filter(|text| valid_citation_date(text))
            .map(|text| Some(text.to_owned())),
    }
}

fn version_of(row: &Value) -> Option<i64> {
    row.get("version")?.as_i64().filter(|version| *version > 0)
}

fn law_source_of(row: &Value) -> Option<LawSource> {
    if !row.is_object() {
        return None;
    }
    let state = text_of(row, "state")?;
    if state != "active" && state != "disabled" {
        return None;
    }
    Some(LawSource {
        id: nonempty_text(row, "id")?,
        rule_id: nonempty_text(row, "rule_id")?,
        title: nonempty_text(row, "title")?,
        source_url: nonempty_text(row, "source_url")?,
        state,
        version: version_of(row)?,
        record_title: text_of(row, "record_title")?,
    })
}

fn law_revision_of(row: &Value) -> Option<LawRevision> {
    if !row.is_object() {
        return None;
    }
    let state = text_of(row, "state")?;
    if state != "pending" && state != "approved" && state != "retired" {
        return None;
    }
    let effective_from = date_text(row, "effective_from")?;
    let effective_until = opt_date_of(row, "effective_until")?;
    if let Some(until) = &effective_until {
        if until.as_str() <= effective_from.as_str() {
            return None;
        }
    }
    Some(LawRevision {
        id: nonempty_text(row, "id")?,
        rule_id: nonempty_text(row, "rule_id")?,
        source_id: nonempty_text(row, "source_id")?,
        document_id: nonempty_text(row, "document_id")?,
        revision_label: text_of(row, "revision_label")?,
        published_on: date_text(row, "published_on")?,
        effective_from,
        effective_until,
        state,
        version: version_of(row)?,
        record_title: text_of(row, "record_title")?,
    })
}

fn law_applicability_of(row: &Value) -> Option<LawApplicability> {
    if !row.is_object() {
        return None;
    }
    let state = text_of(row, "state")?;
    if state != "pending" && state != "approved" {
        return None;
    }
    Some(LawApplicability {
        id: nonempty_text(row, "id")?,
        rule_id: nonempty_text(row, "rule_id")?,
        revision_id: nonempty_text(row, "revision_id")?,
        applies: row.get("applies")?.as_bool()?,
        basis: text_of(row, "basis")?,
        state,
        version: version_of(row)?,
    })
}

fn text_review_of(row: &Value) -> Option<TextReview> {
    if !row.is_object() {
        return None;
    }
    let state = text_of(row, "state")?;
    if state != "pending" && state != "approved" {
        return None;
    }
    let method = text_of(row, "extraction_method")?;
    if method != "manual" && method != "ocr" {
        return None;
    }
    Some(TextReview {
        id: nonempty_text(row, "id")?,
        item_id: nonempty_text(row, "item_id")?,
        document_id: nonempty_text(row, "document_id")?,
        extraction_method: method,
        state,
        version: version_of(row)?,
        record_title: text_of(row, "record_title")?,
    })
}

fn law_check_of(row: &Value) -> Option<LawCheck> {
    if !row.is_object() {
        return None;
    }
    let state = text_of(row, "state")?;
    if !matches!(
        state.as_str(),
        "queued" | "running" | "unchanged" | "pending_review" | "reviewed" | "failed"
    ) {
        return None;
    }
    let attempts = row.get("attempts")?.as_i64().filter(|attempts| *attempts >= 0)?;
    let error = opt_text_of(row, "error")?;
    let checksum = opt_text_of(row, "checksum")?;
    if checksum.as_deref() == Some("") {
        return None;
    }
    let checked_at = match row.get("checked_at") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_i64().filter(|at| *at >= 0)?),
    };
    let _ = checked_at;
    Some(LawCheck {
        id: nonempty_text(row, "id")?,
        source_id: nonempty_text(row, "source_id")?,
        rule_id: nonempty_text(row, "rule_id")?,
        check_date: date_text(row, "check_date")?,
        state,
        attempts,
        error,
        record_title: text_of(row, "record_title")?,
    })
}

fn law_impact_of(row: &Value) -> Option<LawImpact> {
    if !row.is_object() {
        return None;
    }
    let due_date = match row.get("due_date") {
        None | Some(Value::Null) => String::new(),
        Some(value) => {
            let text = value.as_str()?;
            if !text.is_empty() && !valid_citation_date(text) {
                return None;
            }
            text.to_owned()
        }
    };
    Some(LawImpact {
        check_id: nonempty_text(row, "check_id")?,
        item_id: nonempty_text(row, "item_id")?,
        title: text_of(row, "title")?,
        state: nonempty_text(row, "state")?,
        due_date,
        version: version_of(row)?,
    })
}

fn law_count_of(rows: &[Value], rule_id: &str, item_key: &str, chunk: bool) -> Option<usize> {
    let mut count = 0_usize;
    for row in rows {
        if !row.is_object() || nonempty_text(row, "id").is_none() {
            return None;
        }
        let item_id = nonempty_text(row, item_key)?;
        if !rule_id.is_empty() && item_id != rule_id {
            return None;
        }
        let version_ok = if chunk {
            row.get("page")?.as_i64().is_some_and(|page| page > 0)
        } else {
            let state = text_of(row, "state")?;
            (state == "pending" || state == "approved") && version_of(row).is_some()
        };
        if !version_ok {
            return None;
        }
        count += 1;
    }
    Some(count)
}

fn law_corpus_of(root: &Value, rule_id: &str) -> Option<LawCorpus> {
    if !root.is_object() {
        return None;
    }
    let notice = nonempty_text(root, "notice")?;
    let mut sources = Vec::new();
    for row in root.get("sources")?.as_array()? {
        let source = law_source_of(row)?;
        if !rule_id.is_empty() && source.rule_id != rule_id {
            return None;
        }
        sources.push(source);
    }
    let mut revisions = Vec::new();
    for row in root.get("revisions")?.as_array()? {
        let revision = law_revision_of(row)?;
        if !rule_id.is_empty() && revision.rule_id != rule_id {
            return None;
        }
        revisions.push(revision);
    }
    let mut applicability = Vec::new();
    for row in root.get("applicability")?.as_array()? {
        let entry = law_applicability_of(row)?;
        if !rule_id.is_empty() && entry.rule_id != rule_id {
            return None;
        }
        applicability.push(entry);
    }
    let text_review_count = law_count_of(root.get("textReviews")?.as_array()?, rule_id, "item_id", false)?;
    let chunk_count = law_count_of(root.get("chunks")?.as_array()?, rule_id, "item_id", true)?;
    let mut checks = Vec::new();
    for row in root.get("checks")?.as_array()? {
        let check = law_check_of(row)?;
        if !rule_id.is_empty() && check.rule_id != rule_id {
            return None;
        }
        checks.push(check);
    }
    let mut impacts = Vec::new();
    for row in root.get("impacts")?.as_array()? {
        impacts.push(law_impact_of(row)?);
    }
    Some(LawCorpus {
        notice,
        sources,
        revisions,
        applicability,
        checks,
        impacts,
        text_review_count,
        chunk_count,
    })
}

fn report_count_of(row: &Value, key: &str) -> Option<i64> {
    row.get(key)?.as_i64().filter(|count| *count >= 0)
}

fn report_minor_of(row: &Value, key: &str) -> Option<i64> {
    let value = row.get(key)?;
    if let Some(count) = value.as_i64() {
        return if count >= 0 { Some(count) } else { None };
    }
    let amount = value.as_f64()?;
    if amount.is_finite() && amount.fract() == 0.0 && amount >= 0.0 && amount <= i64::MAX as f64 {
        return Some(amount as i64);
    }
    None
}

fn report_stamp_of(row: &Value, key: &str) -> Option<String> {
    match row.get(key)? {
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        value => value
            .as_i64()
            .filter(|stamp| *stamp >= 0)
            .map(|stamp| stamp.to_string()),
    }
}

fn report_register_of(row: &Value) -> Option<ReportRegister> {
    if !row.is_object() {
        return None;
    }
    let kind = nonempty_text(row, "kind")?;
    if !valid_kind(&kind) {
        return None;
    }
    Some(ReportRegister {
        kind,
        state: nonempty_text(row, "state")?,
        count: report_count_of(row, "count")?,
        overdue: report_count_of(row, "overdue")?,
        sla_breached: report_count_of(row, "sla_breached")?,
    })
}

fn report_upcoming_of(row: &Value) -> Option<ReportUpcoming> {
    if !row.is_object() {
        return None;
    }
    let kind = nonempty_text(row, "kind")?;
    if !valid_kind(&kind) {
        return None;
    }
    Some(ReportUpcoming {
        id: nonempty_text(row, "id")?,
        title: text_of(row, "title")?,
        kind,
        due_date: date_text(row, "due_date")?,
        owner_id: nonempty_text(row, "owner_id")?,
        state: nonempty_text(row, "state")?,
    })
}

fn report_workflow_of(row: &Value) -> Option<ReportWorkflow> {
    if !row.is_object() {
        return None;
    }
    let category = nonempty_text(row, "category")?;
    if !matches!(
        category.as_str(),
        "case_event"
            | "compliance_action"
            | "privacy_case"
            | "corporate_action"
            | "ip_action"
            | "counsel_entry"
            | "schedule"
            | "custody"
            | "policy_ack"
            | "intake"
    ) {
        return None;
    }
    let mut rows = Vec::new();
    for entry in row.get("rows")?.as_array()? {
        if !entry.is_object() {
            return None;
        }
        rows.push(ReportWorkflowRow {
            state: nonempty_text(entry, "state")?,
            count: report_count_of(entry, "count")?,
            overdue: report_count_of(entry, "overdue")?,
        });
    }
    Some(ReportWorkflow { category, rows })
}

fn report_cost_of(row: &Value) -> Option<ReportCost> {
    if !row.is_object() {
        return None;
    }
    Some(ReportCost {
        currency: nonempty_text(row, "currency")?,
        budget_minor: report_minor_of(row, "budget_minor")?,
        fees_minor: report_minor_of(row, "fees_minor")?,
    })
}

fn report_access_of(row: &Value) -> Option<ReportAccess> {
    if !row.is_object() {
        return None;
    }
    Some(ReportAccess {
        id: nonempty_text(row, "id")?,
        title: text_of(row, "title")?,
        classification: text_of(row, "classification")?,
        members: report_count_of(row, "members")?,
        external_shares: report_count_of(row, "external_shares")?,
    })
}

fn report_job_of(row: &Value) -> Option<ReportJob> {
    if !row.is_object() {
        return None;
    }
    let kind = nonempty_text(row, "kind")?;
    Some(ReportJob {
        id: nonempty_text(row, "id")?,
        item_id: nonempty_text(row, "item_id")?,
        kind,
        state: nonempty_text(row, "state")?,
        error: opt_text_of(row, "error")?,
        attempts: report_count_of(row, "attempts")?,
        created_at: report_stamp_of(row, "created_at")?,
    })
}

fn report_invitation_of(row: &Value) -> Option<ReportInvitation> {
    if !row.is_object() {
        return None;
    }
    Some(ReportInvitation {
        id: nonempty_text(row, "id")?,
        item_id: nonempty_text(row, "item_id")?,
        state: nonempty_text(row, "state")?,
        error: opt_text_of(row, "error")?,
        attempts: report_count_of(row, "attempts")?,
        created_at: report_stamp_of(row, "created_at")?,
    })
}

fn reports_of(root: &Value) -> Option<LegalReports> {
    if !root.is_object() {
        return None;
    }
    let as_of = root.get("asOf")?.as_i64().filter(|as_of| *as_of >= 0)?;
    let mut registers = Vec::new();
    for row in root.get("registers")?.as_array()? {
        registers.push(report_register_of(row)?);
    }
    let upcoming_rows = root.get("upcoming")?.as_array()?;
    if upcoming_rows.len() > 100 {
        return None;
    }
    let mut upcoming = Vec::with_capacity(upcoming_rows.len());
    for row in upcoming_rows {
        upcoming.push(report_upcoming_of(row)?);
    }
    let mut workflows = Vec::new();
    for row in root.get("workflows")?.as_array()? {
        let workflow = report_workflow_of(row)?;
        if workflows
            .iter()
            .any(|seen: &ReportWorkflow| seen.category == workflow.category)
        {
            return None;
        }
        workflows.push(workflow);
    }
    let mut costs = Vec::new();
    for row in root.get("costs")?.as_array()? {
        costs.push(report_cost_of(row)?);
    }
    let access_rows = root.get("access")?.as_array()?;
    if access_rows.len() > 200 {
        return None;
    }
    let mut access = Vec::with_capacity(access_rows.len());
    for row in access_rows {
        access.push(report_access_of(row)?);
    }
    let job_rows = root.get("jobs")?.as_array()?;
    if job_rows.len() > 100 {
        return None;
    }
    let mut jobs = Vec::with_capacity(job_rows.len());
    for row in job_rows {
        jobs.push(report_job_of(row)?);
    }
    let invitation_rows = root.get("invitations")?.as_array()?;
    if invitation_rows.len() > 100 {
        return None;
    }
    let mut invitations = Vec::with_capacity(invitation_rows.len());
    for row in invitation_rows {
        invitations.push(report_invitation_of(row)?);
    }
    Some(LegalReports {
        as_of,
        registers,
        upcoming,
        workflows,
        costs,
        access,
        jobs,
        invitations,
    })
}

fn retention_policy_of(row: &Value) -> Option<RetentionPolicy> {
    if !row.is_object() {
        return None;
    }
    let state = text_of(row, "state")?;
    if !matches!(state.as_str(), "draft" | "approved" | "retired") {
        return None;
    }
    let days = row.get("days")?.as_i64().filter(|days| *days >= 1)?;
    Some(RetentionPolicy {
        id: nonempty_text(row, "id")?,
        name: nonempty_text(row, "name")?,
        days,
        state,
        version: version_of(row)?,
    })
}

fn retention_assignment_of(row: &Value) -> Option<RetentionAssignment> {
    if !row.is_object() {
        return None;
    }
    Some(RetentionAssignment {
        policy_id: nonempty_text(row, "policy_id")?,
        policy_version: row.get("policy_version")?.as_i64().filter(|v| *v > 0)?,
        eligible_at: row.get("eligible_at")?.as_i64()?,
        assigned_by: nonempty_text(row, "assigned_by")?,
    })
}

fn destruction_of(row: &Value) -> Option<DestructionRequest> {
    if !row.is_object() {
        return None;
    }
    let state = text_of(row, "state")?;
    if !matches!(
        state.as_str(),
        "requested" | "approved" | "executing" | "completed" | "blocked" | "cancelled" | "failed"
    ) {
        return None;
    }
    Some(DestructionRequest {
        id: nonempty_text(row, "id")?,
        policy_id: nonempty_text(row, "policy_id")?,
        policy_version: row.get("policy_version")?.as_i64().filter(|v| *v > 0)?,
        requested_by: nonempty_text(row, "requested_by")?,
        approved_by: opt_text_of(row, "approved_by")?,
        state,
        reason: text_of(row, "reason")?,
        created_at: row.get("created_at")?.as_i64()?,
        error: opt_text_of(row, "error")?,
    })
}

fn retention_state_of(root: &Value) -> Option<RetentionState> {
    if !root.is_object() {
        return None;
    }
    let policy_rows = root.get("policies")?.as_array()?;
    if policy_rows.len() > 200 {
        return None;
    }
    let mut policies = Vec::with_capacity(policy_rows.len());
    for row in policy_rows {
        policies.push(retention_policy_of(row)?);
    }
    let assignment = match root.get("assignment")? {
        Value::Null => None,
        value => Some(retention_assignment_of(value)?),
    };
    let request_rows = root.get("requests")?.as_array()?;
    if request_rows.len() > 100 {
        return None;
    }
    let mut requests = Vec::with_capacity(request_rows.len());
    for row in request_rows {
        requests.push(destruction_of(row)?);
    }
    Some(RetentionState {
        policies,
        assignment,
        requests,
    })
}

fn release_gate_of(row: &Value) -> Option<ReleaseGate> {
    let state = text_of(row, "state")?;
    if state != "pending" && state != "passed" {
        return None;
    }
    let label = nonempty_text(row, "label")?;
    let owner = nonempty_text(row, "owner")?;
    let permission = text_of(row, "permission")?;
    if permission.is_empty() {
        return None;
    }
    let reviewed_at = match row.get("reviewedAt") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_i64()?),
    };
    Some(ReleaseGate {
        id: nonempty_text(row, "id")?,
        label,
        owner,
        permission,
        state,
        reviewer_id: opt_text_of(row, "reviewerId")?,
        reason: opt_text_of(row, "reason")?,
        reviewed_at,
    })
}

fn release_inputs_of(row: &Value) -> Option<ReleaseInputs> {
    let scope_version = text_of(row, "scopeVersion")?;
    if scope_version != LEGAL_RELEASE_SCOPE {
        return None;
    }
    let software_version = text_of(row, "softwareVersion")?;
    if software_version.is_empty() || software_version.chars().count() > 100 {
        return None;
    }
    let configuration_revision = row.get("configurationRevision")?.as_i64()?;
    let setup_version = row.get("setupVersion")?.as_i64()?;
    let establishment_count = row.get("establishmentCount")?.as_i64()?;
    if configuration_revision < 0 || setup_version < 0 || establishment_count < 0 {
        return None;
    }
    Some(ReleaseInputs {
        scope_version,
        software_version,
        configuration_revision,
        setup_version,
        setup_accepted: row.get("setupAccepted")?.as_bool()?,
        establishment_count,
        currency_compatible: row.get("currencyCompatible")?.as_bool()?,
    })
}

fn release_submission_of(row: &Value) -> Option<ReleaseSubmission> {
    let id = checked_release_id(text_of(row, "id")?.as_str())?;
    let version = row.get("version")?.as_i64()?;
    let configuration_revision = row.get("configurationRevision")?.as_i64()?;
    let setup_version = row.get("setupVersion")?.as_i64()?;
    if version < 1 || configuration_revision < 0 || setup_version < 0 {
        return None;
    }
    if text_of(row, "scopeVersion")? != LEGAL_RELEASE_SCOPE {
        return None;
    }
    let software_version = text_of(row, "softwareVersion")?;
    if software_version.is_empty() || software_version.chars().count() > 100 {
        return None;
    }
    let evidence_sha256 = text_of(row, "evidenceSha256")?;
    if evidence_sha256.len() != 64
        || !evidence_sha256
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
    {
        return None;
    }
    let evidence = row.get("evidence")?.clone();
    if !evidence.is_array() {
        return None;
    }
    let revoked_at = match row.get("revokedAt") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_i64().filter(|stamp| *stamp >= 0)?),
    };
    let created_at = row.get("createdAt")?.as_i64().filter(|stamp| *stamp >= 0)?;
    Some(ReleaseSubmission {
        id,
        version,
        requested_by: nonempty_text(row, "requestedBy")?,
        reason: text_of(row, "reason")?,
        scope_version: LEGAL_RELEASE_SCOPE.to_owned(),
        software_version,
        configuration_revision,
        setup_version,
        evidence_sha256,
        evidence,
        revoked_at,
        created_at,
    })
}

fn release_status_of(data: &Value) -> Option<ReleaseStatus> {
    let state = text_of(data, "state")?;
    if state != "pending" && state != "passed" {
        return None;
    }
    let inputs = release_inputs_of(data.get("inputs")?)?;
    let release = match data.get("release") {
        None | Some(Value::Null) => None,
        Some(row) => Some(release_submission_of(row)?),
    };
    let gate_rows = data.get("gates")?.as_array()?;
    if gate_rows.len() != LEGAL_RELEASE_CRITERIA.len() {
        return None;
    }
    let mut gates = Vec::with_capacity(gate_rows.len());
    for (row, want) in gate_rows.iter().zip(LEGAL_RELEASE_CRITERIA.iter()) {
        let gate = release_gate_of(row)?;
        if gate.id != *want {
            return None;
        }
        gates.push(gate);
    }
    let blocker_rows = data.get("blockers")?.as_array()?;
    let mut blockers = Vec::with_capacity(blocker_rows.len());
    for row in blocker_rows {
        blockers.push(row.as_str()?.to_owned());
    }
    Some(ReleaseStatus {
        state,
        inputs,
        release,
        gates,
        blockers,
    })
}

fn runtime_task_of(row: &Value) -> Option<RuntimeTask> {
    let task = text_of(row, "task")?;
    if task.is_empty() || task.chars().count() > 200 {
        return None;
    }
    let failure_count = row.get("failure_count")?.as_i64()?;
    if failure_count < 0 {
        return None;
    }
    Some(RuntimeTask {
        task,
        stale: row.get("stale")?.as_bool()?,
        failure_count,
        last_error: opt_text_of(row, "last_error")?,
    })
}

fn runtime_health_of(data: &Value) -> Option<RuntimeHealth> {
    let task_rows = data.get("tasks")?.as_array()?;
    let mut tasks = Vec::with_capacity(task_rows.len());
    for row in task_rows {
        tasks.push(runtime_task_of(row)?);
    }
    Some(RuntimeHealth {
        company_ready: data.get("companyReady")?.as_bool()?,
        notice: text_of(data, "notice")?,
        tasks,
    })
}

fn thailand_preview_of(data: &Value, sent: usize) -> Option<ThailandPreview> {
    let rows = data.get("rows")?.as_array()?;
    if rows.iter().any(|row| !row.is_object()) {
        return None;
    }
    let raw_errors = data.get("errors")?.as_array()?;
    let mut errors = Vec::with_capacity(raw_errors.len());
    for error in raw_errors {
        let row = error.get("row")?.as_i64()?;
        let message = error.get("message")?.as_str()?;
        if row < 1 || js_trim(message).is_empty() {
            return None;
        }
        errors.push(ThailandPreviewError {
            row,
            message: message.to_owned(),
        });
    }
    let digest = checked_digest(data.get("digest")?.as_str()?)?;
    let count = data.get("count")?.as_i64()?;
    if count < 0 || count as usize != sent || rows.len() + errors.len() != sent {
        return None;
    }
    Some(ThailandPreview {
        rows: Value::Array(rows.clone()),
        errors,
        digest,
        count,
    })
}

fn data_of(body: &str) -> Result<Value, LegalError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| LegalError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| LegalError::Unavailable("missing data envelope".into()))
}

fn feature_row_of(row: &Value, spec: &FeatureSpec) -> Option<FeatureRow> {
    let id = nonempty_text(row, "id")?;
    let title = nonempty_text(row, "title")?;
    let owner_id = nonempty_text(row, "owner_id")?;
    let state = nonempty_text(row, "state")?;
    if !spec.states.iter().any(|(name, _)| *name == state) {
        return None;
    }
    let version = row.get("version")?.as_i64().filter(|version| *version > 0)?;
    let due_date = match row.get("due_date") {
        None | Some(Value::Null) => String::new(),
        Some(value) => {
            let text = value.as_str()?;
            if !text.is_empty() && !valid_citation_date(text) {
                return None;
            }
            text.to_owned()
        }
    };
    let raw_data = row.get("data")?;
    let parsed;
    let data_value = match raw_data {
        Value::String(text) => {
            parsed = serde_json::from_str::<Value>(text).ok()?;
            &parsed
        }
        value => value,
    };
    let object = data_value.as_object()?;
    let mut data = BTreeMap::new();
    for (key, value) in object {
        if !spec.fields.iter().any(|field| field.key == key.as_str()) {
            return None;
        }
        let text = match value {
            Value::String(text) => text.clone(),
            Value::Number(number) => number.to_string(),
            _ => return None,
        };
        data.insert(key.clone(), text);
    }
    Some(FeatureRow {
        id,
        title,
        owner_id,
        due_date,
        state,
        version,
        data,
        created_by: text_of(row, "created_by").unwrap_or_default(),
        updated_by: text_of(row, "updated_by").unwrap_or_default(),
    })
}

fn feature_groups_of(root: &Value, category: &str) -> Option<Vec<FeatureGroup>> {
    let rows = root.as_array()?;
    if rows.len() > 10 {
        return None;
    }
    let spec = feature_spec(category)?;
    let mut groups = Vec::new();
    for row in rows {
        let group_category = nonempty_text(row, "category")?;
        let group_spec = feature_spec(&group_category)?;
        if group_spec.category != spec.category {
            return None;
        }
        let total = row.get("total")?.as_i64().filter(|total| *total >= 0)?;
        let page = row.get("page")?.as_i64().filter(|page| *page >= 1)?;
        let mut items = Vec::new();
        for entry in row.get("rows")?.as_array()? {
            items.push(feature_row_of(entry, group_spec)?);
        }
        groups.push(FeatureGroup {
            category: group_category,
            total,
            page,
            rows: items,
        });
    }
    Some(groups)
}

impl<T: Transport + Send + Sync> LegalPort for HttpLegalPort<T> {
    fn list_kind<'a>(&'a self, kind: &'a str, page: i64) -> Fut<'a, RecordPage> {
        Box::pin(async move { self.fetch_list(kind, page) })
    }

    fn list_filtered<'a>(
        &'a self,
        kind: &'a str,
        page: i64,
        state: &'a str,
    ) -> Fut<'a, RecordPage> {
        Box::pin(async move { self.fetch_list_state(kind, page, state, false) })
    }

    fn list_mine<'a>(&'a self, kind: &'a str, page: i64) -> Fut<'a, RecordPage> {
        Box::pin(async move { self.fetch_list_mine(kind, page) })
    }

    fn get_citation<'a>(
        &'a self,
        source_id: &'a str,
        as_of: &'a str,
    ) -> Fut<'a, Option<LegalCitation>> {
        Box::pin(async move { self.fetch_citation(source_id, as_of) })
    }

    fn search_knowledge<'a>(
        &'a self,
        query: &'a str,
        as_of: &'a str,
    ) -> Fut<'a, KnowledgeResult> {
        Box::pin(async move { self.fetch_knowledge(query, as_of) })
    }

    fn list_laws<'a>(&'a self, rule_id: &'a str) -> Fut<'a, LawCorpus> {
        Box::pin(async move { self.fetch_laws(rule_id) })
    }

    fn register_law_source_kind<'a>(
        &'a self,
        rule_id: &'a str,
        title: &'a str,
        source_url: &'a str,
        reason: &'a str,
    ) -> Fut<'a, LawSourceReceipt> {
        Box::pin(async move { self.fetch_law_source_register(rule_id, title, source_url, reason) })
    }

    fn register_law_source_exact<'a>(
        &'a self,
        rule_id: &'a str,
        title: &'a str,
        source_url: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, LawSourceReceipt> {
        Box::pin(async move {
            self.fetch_law_source_register_exact(
                rule_id,
                title,
                source_url,
                reason,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn import_law_revision_kind<'a>(
        &'a self,
        rule_id: &'a str,
        import: &'a LawRevisionImport,
    ) -> Fut<'a, LawReceipt> {
        Box::pin(async move { self.fetch_law_import(rule_id, import) })
    }

    fn import_law_revision_exact<'a>(
        &'a self,
        rule_id: &'a str,
        import: &'a LawRevisionImport,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, LawReceipt> {
        Box::pin(async move {
            self.fetch_law_import_exact(rule_id, import, expected_version, expected_state, key)
        })
    }

    fn approve_law_revision_kind<'a>(
        &'a self,
        rule_id: &'a str,
        revision_id: &'a str,
        revision_version: i64,
        reason: &'a str,
    ) -> Fut<'a, LawReceipt> {
        Box::pin(async move {
            self.fetch_law_approve(rule_id, revision_id, revision_version, reason)
        })
    }

    fn approve_law_revision_exact<'a>(
        &'a self,
        rule_id: &'a str,
        revision_id: &'a str,
        revision_version: i64,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, LawReceipt> {
        Box::pin(async move {
            self.fetch_law_approve_exact(
                rule_id,
                revision_id,
                revision_version,
                reason,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn retire_law_revision_kind<'a>(
        &'a self,
        rule_id: &'a str,
        revision_id: &'a str,
        revision_version: i64,
        reason: &'a str,
    ) -> Fut<'a, LawReceipt> {
        Box::pin(async move {
            self.fetch_law_retire(rule_id, revision_id, revision_version, reason)
        })
    }

    fn retire_law_revision_exact<'a>(
        &'a self,
        rule_id: &'a str,
        revision_id: &'a str,
        revision_version: i64,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, LawReceipt> {
        Box::pin(async move {
            self.fetch_law_retire_exact(
                rule_id,
                revision_id,
                revision_version,
                reason,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn propose_applicability_kind<'a>(
        &'a self,
        rule_id: &'a str,
        revision_id: &'a str,
        applies: bool,
        basis: &'a str,
        reason: &'a str,
    ) -> Fut<'a, LawReceipt> {
        Box::pin(async move {
            self.fetch_law_propose(rule_id, revision_id, applies, basis, reason)
        })
    }

    fn propose_applicability_exact<'a>(
        &'a self,
        rule_id: &'a str,
        revision_id: &'a str,
        applies: bool,
        basis: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, LawReceipt> {
        Box::pin(async move {
            self.fetch_law_propose_exact(
                rule_id,
                revision_id,
                applies,
                basis,
                reason,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn approve_applicability_kind<'a>(
        &'a self,
        rule_id: &'a str,
        applicability_id: &'a str,
        applicability_version: i64,
        reason: &'a str,
    ) -> Fut<'a, LawReceipt> {
        Box::pin(async move {
            self.fetch_law_applicability_approve(
                rule_id,
                applicability_id,
                applicability_version,
                reason,
            )
        })
    }

    fn approve_applicability_exact<'a>(
        &'a self,
        rule_id: &'a str,
        applicability_id: &'a str,
        applicability_version: i64,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, LawReceipt> {
        Box::pin(async move {
            self.fetch_law_applicability_approve_exact(
                rule_id,
                applicability_id,
                applicability_version,
                reason,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn reviews_kind<'a>(&'a self, kind: &'a str, id: &'a str) -> Fut<'a, Vec<TextReview>> {
        Box::pin(async move { self.fetch_text_reviews(kind, id) })
    }

    fn import_knowledge_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        import: &'a KnowledgeImport,
    ) -> Fut<'a, LawReceipt> {
        Box::pin(async move { self.fetch_knowledge_import(kind, id, import) })
    }

    fn import_knowledge_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        import: &'a KnowledgeImport,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, LawReceipt> {
        Box::pin(async move {
            self.fetch_knowledge_import_exact(kind, id, import, expected_version, expected_state, key)
        })
    }

    fn approve_text_review_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        text_review_id: &'a str,
        text_review_version: i64,
        reason: &'a str,
    ) -> Fut<'a, LawReceipt> {
        Box::pin(async move {
            self.fetch_text_review_approve(kind, id, text_review_id, text_review_version, reason)
        })
    }

    fn approve_text_review_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        text_review_id: &'a str,
        text_review_version: i64,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, LawReceipt> {
        Box::pin(async move {
            self.fetch_text_review_approve_exact(
                kind,
                id,
                text_review_id,
                text_review_version,
                reason,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn list_reports<'a>(&'a self) -> Fut<'a, LegalReports> {
        Box::pin(async move { self.fetch_reports() })
    }

    fn preview_thailand<'a>(&'a self, owner_id: &'a str) -> Fut<'a, ThailandPreview> {
        Box::pin(async move { self.fetch_thailand_preview(owner_id) })
    }

    fn commit_thailand<'a>(
        &'a self,
        owner_id: &'a str,
        digest: &'a str,
    ) -> Fut<'a, ThailandCommitReceipt> {
        Box::pin(async move { self.fetch_thailand_commit(owner_id, digest) })
    }

    fn commit_thailand_exact<'a>(
        &'a self,
        owner_id: &'a str,
        rows: &'a Value,
        digest: &'a str,
        key: &'a str,
    ) -> Fut<'a, ThailandCommitReceipt> {
        Box::pin(async move {
            self.fetch_thailand_commit_exact(owner_id, rows, digest, key)
        })
    }

    fn release_status<'a>(&'a self) -> Fut<'a, ReleaseStatus> {
        Box::pin(async move { self.fetch_release_status() })
    }

    fn runtime_health<'a>(&'a self) -> Fut<'a, RuntimeHealth> {
        Box::pin(async move { self.fetch_runtime_health() })
    }

    fn submit_release<'a>(
        &'a self,
        reason: &'a str,
        evidence: &'a [ReleaseEvidence],
    ) -> Fut<'a, ReleaseSubmitReceipt> {
        Box::pin(async move { self.fetch_submit_release(reason, evidence) })
    }

    fn submit_release_exact<'a>(
        &'a self,
        scope_version: &'a str,
        software_version: &'a str,
        expected_configuration_revision: i64,
        expected_setup_version: i64,
        reason: &'a str,
        evidence: &'a [ReleaseEvidence],
        key: &'a str,
    ) -> Fut<'a, ReleaseSubmitReceipt> {
        Box::pin(async move {
            self.fetch_submit_release_exact(
                scope_version,
                software_version,
                expected_configuration_revision,
                expected_setup_version,
                reason,
                evidence,
                key,
            )
        })
    }

    fn review_release<'a>(
        &'a self,
        id: &'a str,
        criterion_id: &'a str,
        state: &'a str,
        reason: &'a str,
    ) -> Fut<'a, ReleaseReviewReceipt> {
        Box::pin(async move { self.fetch_review_release(id, criterion_id, state, reason) })
    }

    fn review_release_exact<'a>(
        &'a self,
        id: &'a str,
        criterion_id: &'a str,
        state: &'a str,
        reason: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, ReleaseReviewReceipt> {
        Box::pin(async move {
            self.fetch_review_release_exact(id, criterion_id, state, reason, expected_version, key)
        })
    }

    fn revoke_release<'a>(
        &'a self,
        id: &'a str,
        reason: &'a str,
    ) -> Fut<'a, ReleaseRevokeReceipt> {
        Box::pin(async move { self.fetch_revoke_release(id, reason) })
    }

    fn revoke_release_exact<'a>(
        &'a self,
        id: &'a str,
        reason: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, ReleaseRevokeReceipt> {
        Box::pin(async move {
            self.fetch_revoke_release_exact(id, reason, expected_version, key)
        })
    }

    fn get_kind<'a>(&'a self, kind: &'a str, id: &'a str) -> Fut<'a, Option<LegalDetail>> {
        Box::pin(async move { self.fetch_get(kind, id) })
    }

    fn facts_kind<'a>(&'a self, kind: &'a str, id: &'a str) -> Fut<'a, Option<RecordFacts>> {
        Box::pin(async move { self.fetch_facts(kind, id) })
    }

    fn activity_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
    ) -> Fut<'a, Option<RecordActivity>> {
        Box::pin(async move { self.fetch_activity(kind, id) })
    }

    fn transition_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        state: &'a str,
        reason: &'a str,
    ) -> Fut<'a, TransitionReceipt> {
        Box::pin(async move { self.fetch_transition(kind, id, state, reason) })
    }

    fn assign_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        owner_id: &'a str,
        reason: &'a str,
    ) -> Fut<'a, AssignReceipt> {
        Box::pin(async move { self.fetch_assign(kind, id, owner_id, reason) })
    }

    fn comment_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        body: &'a str,
    ) -> Fut<'a, CommentReceipt> {
        Box::pin(async move { self.fetch_comment(kind, id, body) })
    }

    fn transition_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        state: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, TransitionReceipt> {
        Box::pin(async move {
            self.fetch_transition_exact(
                kind,
                id,
                state,
                reason,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn assign_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        owner_id: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, AssignReceipt> {
        Box::pin(async move {
            self.fetch_assign_exact(
                kind,
                id,
                owner_id,
                reason,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn comment_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        body: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, CommentReceipt> {
        Box::pin(async move {
            self.fetch_comment_exact(kind, id, body, expected_version, expected_state, key)
        })
    }

    fn link_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        target_id: &'a str,
        relation: &'a str,
    ) -> Fut<'a, LinkReceipt> {
        Box::pin(async move { self.fetch_link(kind, id, target_id, relation) })
    }

    fn link_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        target_id: &'a str,
        relation: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, LinkReceipt> {
        Box::pin(async move {
            self.fetch_link_exact(
                kind,
                id,
                target_id,
                relation,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn doc_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        name: &'a str,
        body: &'a str,
    ) -> Fut<'a, DocumentReceipt> {
        Box::pin(async move { self.fetch_doc(kind, id, name, body) })
    }

    fn doc_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        name: &'a str,
        body: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, DocumentReceipt> {
        Box::pin(async move {
            self.fetch_doc_exact(kind, id, name, body, expected_version, expected_state, key)
        })
    }

    fn hold_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        reason: &'a str,
    ) -> Fut<'a, HoldReceipt> {
        Box::pin(async move { self.fetch_hold(kind, id, reason) })
    }

    fn hold_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, HoldReceipt> {
        Box::pin(async move {
            self.fetch_hold_exact(kind, id, reason, expected_version, expected_state, key)
        })
    }

    fn hold_request_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        hold_id: &'a str,
        reason: &'a str,
    ) -> Fut<'a, HoldReceipt> {
        Box::pin(async move { self.fetch_hold_request(kind, id, hold_id, reason) })
    }

    fn hold_request_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        hold_id: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, HoldReceipt> {
        Box::pin(async move {
            self.fetch_hold_request_exact(
                kind,
                id,
                hold_id,
                reason,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn hold_release_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        hold_id: &'a str,
        reason: &'a str,
    ) -> Fut<'a, HoldReceipt> {
        Box::pin(async move { self.fetch_hold_release(kind, id, hold_id, reason) })
    }

    fn hold_release_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        hold_id: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, HoldReceipt> {
        Box::pin(async move {
            self.fetch_hold_release_exact(
                kind,
                id,
                hold_id,
                reason,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn member_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        user_id: &'a str,
        access: &'a str,
    ) -> Fut<'a, MemberReceipt> {
        Box::pin(async move { self.fetch_member(kind, id, user_id, access) })
    }

    fn member_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        user_id: &'a str,
        access: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, MemberReceipt> {
        Box::pin(async move {
            self.fetch_member_exact(
                kind,
                id,
                user_id,
                access,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn share_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        document_id: &'a str,
        email: &'a str,
        expires_at: i64,
    ) -> Fut<'a, ShareReceipt> {
        Box::pin(async move { self.fetch_share(kind, id, document_id, email, expires_at) })
    }

    fn share_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        document_id: &'a str,
        email: &'a str,
        expires_at: i64,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, ShareReceipt> {
        Box::pin(async move {
            self.fetch_share_exact(
                kind,
                id,
                document_id,
                email,
                expires_at,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn share_revoke_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        share_id: &'a str,
    ) -> Fut<'a, ShareReceipt> {
        Box::pin(async move { self.fetch_share_revoke(kind, id, share_id) })
    }

    fn share_revoke_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        share_id: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, ShareReceipt> {
        Box::pin(async move {
            self.fetch_share_revoke_exact(
                kind,
                id,
                share_id,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn hold_ack_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        hold_id: &'a str,
        note: &'a str,
    ) -> Fut<'a, HoldReceipt> {
        Box::pin(async move { self.fetch_hold_ack(kind, id, hold_id, note) })
    }

    fn hold_ack_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        hold_id: &'a str,
        note: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, HoldReceipt> {
        Box::pin(async move {
            self.fetch_hold_ack_exact(
                kind,
                id,
                hold_id,
                note,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn retention_state<'a>(&'a self, id: &'a str) -> Fut<'a, RetentionState> {
        Box::pin(async move { self.fetch_retention(id) })
    }

    fn retention_assign_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        policy_id: &'a str,
        reason: &'a str,
    ) -> Fut<'a, RetentionReceipt> {
        Box::pin(async move { self.fetch_retention_assign(kind, id, policy_id, reason) })
    }

    fn retention_assign_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        policy_id: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, RetentionReceipt> {
        Box::pin(async move {
            self.fetch_retention_assign_exact(
                kind,
                id,
                policy_id,
                reason,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn retention_request_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        reason: &'a str,
    ) -> Fut<'a, RetentionReceipt> {
        Box::pin(async move { self.fetch_retention_request(kind, id, reason) })
    }

    fn retention_request_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, RetentionReceipt> {
        Box::pin(async move {
            self.fetch_retention_request_exact(
                kind,
                id,
                reason,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn retention_decide_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        request_id: &'a str,
        action: &'a str,
        confirmation: &'a str,
        reason: &'a str,
    ) -> Fut<'a, RetentionReceipt> {
        Box::pin(async move {
            self.fetch_retention_decide(kind, id, request_id, action, confirmation, reason)
        })
    }

    fn retention_decide_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        request_id: &'a str,
        action: &'a str,
        confirmation: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, RetentionReceipt> {
        Box::pin(async move {
            self.fetch_retention_decide_exact(
                kind,
                id,
                request_id,
                action,
                confirmation,
                reason,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn feature_groups_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        category: &'a str,
        page: i64,
        search: &'a str,
    ) -> Fut<'a, Vec<FeatureGroup>> {
        Box::pin(async move { self.fetch_feature_groups(kind, id, category, page, search) })
    }

    fn feature_create_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        category: &'a str,
        title: &'a str,
        owner_id: &'a str,
        due_date: &'a str,
        data: &'a BTreeMap<String, String>,
    ) -> Fut<'a, FeatureReceipt> {
        Box::pin(async move {
            self.fetch_feature_create(kind, id, category, title, owner_id, due_date, data)
        })
    }

    fn feature_create_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        category: &'a str,
        title: &'a str,
        owner_id: &'a str,
        due_date: &'a str,
        data: &'a BTreeMap<String, String>,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, FeatureReceipt> {
        Box::pin(async move {
            self.fetch_feature_create_exact(
                kind,
                id,
                category,
                title,
                owner_id,
                due_date,
                data,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn feature_update_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        category: &'a str,
        feature_id: &'a str,
        feature_version: i64,
        data: &'a BTreeMap<String, String>,
        reason: &'a str,
    ) -> Fut<'a, FeatureReceipt> {
        Box::pin(async move {
            self.fetch_feature_update(kind, id, category, feature_id, feature_version, data, reason)
        })
    }

    fn feature_update_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        category: &'a str,
        feature_id: &'a str,
        feature_version: i64,
        data: &'a BTreeMap<String, String>,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, FeatureReceipt> {
        Box::pin(async move {
            self.fetch_feature_update_exact(
                kind,
                id,
                category,
                feature_id,
                feature_version,
                data,
                reason,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn feature_transition_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        category: &'a str,
        feature_id: &'a str,
        feature_version: i64,
        state: &'a str,
        data: &'a BTreeMap<String, String>,
        reason: &'a str,
    ) -> Fut<'a, FeatureReceipt> {
        Box::pin(async move {
            self.fetch_feature_transition(
                kind,
                id,
                category,
                feature_id,
                feature_version,
                state,
                data,
                reason,
            )
        })
    }

    fn feature_transition_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        category: &'a str,
        feature_id: &'a str,
        feature_version: i64,
        state: &'a str,
        data: &'a BTreeMap<String, String>,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, FeatureReceipt> {
        Box::pin(async move {
            self.fetch_feature_transition_exact(
                kind,
                id,
                category,
                feature_id,
                feature_version,
                state,
                data,
                reason,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn revision_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        title: &'a str,
        reason: &'a str,
    ) -> Fut<'a, RevisionReceipt> {
        Box::pin(async move { self.fetch_revision(kind, id, title, reason) })
    }

    fn revision_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        title: &'a str,
        reason: &'a str,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, RevisionReceipt> {
        Box::pin(async move {
            self.fetch_revision_exact(
                kind,
                id,
                title,
                reason,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn template_detail<'a>(
        &'a self,
        template_id: &'a str,
    ) -> Fut<'a, Option<TemplateDetail>> {
        Box::pin(async move { self.fetch_template_detail(template_id) })
    }

    fn template_apply_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        template_id: &'a str,
        values: &'a BTreeMap<String, String>,
    ) -> Fut<'a, DocumentReceipt> {
        Box::pin(async move {
            self.fetch_template_apply(kind, id, template_id, values)
        })
    }

    fn template_apply_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        template_id: &'a str,
        values: &'a BTreeMap<String, String>,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, DocumentReceipt> {
        Box::pin(async move {
            self.fetch_template_apply_exact(
                kind,
                id,
                template_id,
                values,
                expected_version,
                expected_state,
                key,
            )
        })
    }

    fn create_kind<'a>(&'a self, create: &'a LegalCreate) -> Fut<'a, CreateReceipt> {
        Box::pin(async move { self.fetch_create(create) })
    }

    fn create_exact<'a>(
        &'a self,
        create: &'a LegalCreate,
        key: &'a str,
    ) -> Fut<'a, CreateReceipt> {
        Box::pin(async move { self.fetch_create_exact(create, key) })
    }

    fn convert_kind<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        create: &'a LegalCreate,
    ) -> Fut<'a, CreateReceipt> {
        Box::pin(async move { self.fetch_convert(kind, id, create) })
    }

    fn convert_exact<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        create: &'a LegalCreate,
        expected_version: i64,
        expected_state: &'a str,
        key: &'a str,
    ) -> Fut<'a, CreateReceipt> {
        Box::pin(async move {
            self.fetch_convert_exact(kind, id, create, expected_version, expected_state, key)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    struct Rec {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        reply: Arc<Result<(u16, String), String>>,
    }

    impl Rec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                reply: Arc::new(Ok((status, body.to_owned()))),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for Rec {
        fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            Err("create does not read".to_owned())
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "POST".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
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
            Err("create does not patch".to_owned())
        }
    }

    fn run<T>(future: impl Future<Output = T>) -> T {
        let waker = std::task::Waker::noop();
        let mut context = std::task::Context::from_waker(&waker);
        let mut boxed = Box::pin(future);
        loop {
            match boxed.as_mut().poll(&mut context) {
                std::task::Poll::Ready(value) => return value,
                std::task::Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    fn request_create() -> LegalCreate {
        LegalCreate {
            kind: "request".to_owned(),
            title: "  Stamp duty question  ".to_owned(),
            description: String::new(),
            classification: String::new(),
            country: String::new(),
            jurisdiction: String::new(),
            language: String::new(),
            currency: String::new(),
            timezone: String::new(),
            priority: String::new(),
            due_date: None,
            owner_id: " u1 ".to_owned(),
            data: vec![
                CreateField {
                    key: "requestType".to_owned(),
                    value: CreateValue::Text("advice".to_owned()),
                },
                CreateField {
                    key: "question".to_owned(),
                    value: CreateValue::Text("Which rate applies?".to_owned()),
                },
            ],
        }
    }

    fn matter_create() -> LegalCreate {
        LegalCreate {
            kind: "matter".to_owned(),
            title: "Labour dispute".to_owned(),
            description: String::new(),
            classification: "internal".to_owned(),
            country: "TH".to_owned(),
            jurisdiction: "Thailand".to_owned(),
            language: "th".to_owned(),
            currency: "THB".to_owned(),
            timezone: "Asia/Bangkok".to_owned(),
            priority: "high".to_owned(),
            due_date: Some("2027-01-31".to_owned()),
            owner_id: "u2".to_owned(),
            data: vec![
                CreateField {
                    key: "parties".to_owned(),
                    value: CreateValue::Text("Acme v Supplier".to_owned()),
                },
                CreateField {
                    key: "exposure".to_owned(),
                    value: CreateValue::Number(125_000),
                },
            ],
        }
    }

    fn held_key() -> String {
        let item = checked_create_item(&request_create()).expect("checked item");
        create_key(&item, "0123456789abcdef0123456789abcdef").expect("held key")
    }

    fn port(rec: Rec) -> HttpLegalPort<Rec> {
        HttpLegalPort::new("http://127.0.0.1:4100", "acme", vec![], rec)
    }

    #[test]
    fn checked_create_applies_server_defaults() {
        let item = checked_create_item(&request_create()).expect("checked item");
        assert_eq!(item["title"], "Stamp duty question");
        assert_eq!(item["classification"], "confidential");
        assert_eq!(item["country"], "TH");
        assert_eq!(item["jurisdiction"], "Thailand");
        assert_eq!(item["language"], "th");
        assert_eq!(item["currency"], "THB");
        assert_eq!(item["timezone"], "Asia/Bangkok");
        assert_eq!(item["priority"], "normal");
        assert_eq!(item["dueDate"], Value::Null);
        assert_eq!(item["ownerId"], "u1");
        assert_eq!(item["data"]["question"], "Which rate applies?");
    }

    #[test]
    fn checked_create_rejects_server_invalid_shapes() {
        let mut bad = request_create();
        bad.title = "x".to_owned();
        assert!(checked_create_item(&bad).is_none());
        let mut bad = request_create();
        bad.kind = "unknown".to_owned();
        assert!(checked_create_item(&bad).is_none());
        let mut bad = request_create();
        bad.data.retain(|field| field.key != "question");
        assert!(checked_create_item(&bad).is_none());
        let mut bad = matter_create();
        bad.data.push(CreateField {
            key: "unknown".to_owned(),
            value: CreateValue::Text("x".to_owned()),
        });
        assert!(checked_create_item(&bad).is_none());
        let mut bad = matter_create();
        bad.data[1].value = CreateValue::Text("lots".to_owned());
        assert!(checked_create_item(&bad).is_none());
        let mut bad = matter_create();
        bad.due_date = Some("2027-02-30".to_owned());
        assert!(checked_create_item(&bad).is_none());
        let mut bad = matter_create();
        bad.kind = "contract".to_owned();
        bad.data = vec![
            CreateField {
                key: "contractType".to_owned(),
                value: CreateValue::Text("service".to_owned()),
            },
            CreateField {
                key: "parties".to_owned(),
                value: CreateValue::Text("Acme".to_owned()),
            },
            CreateField {
                key: "effectiveDate".to_owned(),
                value: CreateValue::Text("2027-02-01".to_owned()),
            },
            CreateField {
                key: "endDate".to_owned(),
                value: CreateValue::Text("2027-01-01".to_owned()),
            },
        ];
        assert!(checked_create_item(&bad).is_none());
        let mut bad = matter_create();
        bad.kind = "rule".to_owned();
        bad.data = vec![
            CreateField {
                key: "source".to_owned(),
                value: CreateValue::Text("http://example.com/law".to_owned()),
            },
            CreateField {
                key: "applicability".to_owned(),
                value: CreateValue::Text("All branches".to_owned()),
            },
            CreateField {
                key: "procedure".to_owned(),
                value: CreateValue::Text("Review yearly".to_owned()),
            },
        ];
        assert!(checked_create_item(&bad).is_none());
    }

    #[test]
    fn create_key_is_fresh_and_fail_closed() {
        let item = checked_create_item(&request_create()).expect("checked item");
        let key = create_key(&item, "0123456789abcdef0123456789abcdef").expect("key");
        assert!(valid_command_key(&key));
        assert!(create_key(&item, "short").is_none());
        assert!(create_key(&item, "").is_none());
        let other = create_key(&item, "fedcba9876543210fedcba9876543210").expect("key");
        assert_ne!(key, other);
    }

    #[test]
    fn http_create_exact_posts_records_write_and_reads_receipt() {
        let key = held_key();
        let body = format!(r#"{{"data":{{"id":"{key}","version":1}}}}"#);
        let rec = Rec::new(200, &body);
        let done = run(port(rec.clone()).create_exact(&request_create(), &key)).expect("create");
        assert_eq!(done.id, key);
        assert_eq!(done.version, 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/legal/records-write/commands"
        );
        assert_eq!(
            calls[0]
                .2
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                .map(|(_, value)| value.as_str()),
            Some(key.as_str())
        );
        assert!(calls[0].3.contains("\"action\":\"create\""));
        assert!(calls[0].3.contains("\"title\":\"Stamp duty question\""));
        assert!(calls[0].3.contains("\"ownerId\":\"u1\""));
        assert!(calls[0].3.contains("\"question\":\"Which rate applies?\""));
    }

    #[test]
    fn http_create_exact_validation_stays_local() {
        let rec = Rec::new(200, "{}");
        let mut bad = request_create();
        bad.owner_id = String::new();
        let err = run(port(rec.clone()).create_exact(&bad, &held_key())).expect_err("bad owner");
        assert_eq!(
            err,
            LegalError::Invalid("complete the required Legal record fields".into())
        );
        assert!(rec.calls().is_empty());
        let err = run(port(rec.clone()).create_exact(&request_create(), "bad key!"))
            .expect_err("bad key");
        assert_eq!(err, LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_create_exact_denied_unexpected_and_replay() {
        let key = held_key();
        let denied = Rec::new(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
        );
        let err = run(port(denied).create_exact(&request_create(), &key)).expect_err("denied");
        assert_eq!(
            err,
            LegalError::Invalid("Your selected role does not grant this permission.".into())
        );
        let forbidden = Rec::new(
            403,
            r#"{"error":{"code":"LEGAL_REQUESTER_SCOPE","message":"Create a request owned by you; the Legal team records advice."}}"#,
        );
        let err =
            run(port(forbidden).create_exact(&request_create(), &key)).expect_err("requester");
        assert_eq!(err, LegalError::Forbidden);
        let wrong = Rec::new(200, r#"{"data":{"id":"other","version":1}}"#);
        let err = run(port(wrong).create_exact(&request_create(), &key)).expect_err("wrong id");
        assert_eq!(
            err,
            LegalError::Unavailable("unexpected Legal create response".into())
        );
        let body = format!(r#"{{"data":{{"id":"{key}","version":1}}}}"#);
        let rec = Rec::new(200, &body);
        let http = port(rec.clone());
        let first = run(http.create_exact(&request_create(), &key)).expect("first create");
        let second = run(http.create_exact(&request_create(), &key)).expect("replay create");
        assert_eq!(first, second);
        assert_eq!(rec.calls().len(), 2);
        assert_eq!(rec.calls()[0].3, rec.calls()[1].3);
    }

    #[test]
    fn http_create_exact_conflict_is_definite() {
        let key = held_key();
        let rec = Rec::new(
            409,
            r#"{"error":{"code":"LEGAL_VERSION_CONFLICT","message":"This record changed. Reload it, then try again."}}"#,
        );
        let err = run(port(rec.clone()).create_exact(&request_create(), &key))
            .expect_err("conflict create must fail");
        assert_eq!(
            err,
            LegalError::Conflict("This record changed. Reload it, then try again.".into())
        );
        assert_eq!(err.to_string(), "conflict: This record changed. Reload it, then try again.");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0]
                .2
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                .map(|(_, value)| value.as_str()),
            Some(key.as_str())
        );
    }

    #[test]
    fn mock_default_create_fails_closed() {
        struct Stub;
        impl LegalPort for Stub {
            fn list_kind<'a>(&'a self, _kind: &'a str, _page: i64) -> Fut<'a, RecordPage> {
                Box::pin(async move { Err(LegalError::Unavailable("stub".into())) })
            }
            fn get_kind<'a>(
                &'a self,
                _kind: &'a str,
                _id: &'a str,
            ) -> Fut<'a, Option<LegalDetail>> {
                Box::pin(async move { Ok(None) })
            }
        }
        let stub = Stub;
        let create = request_create();
        let err = run(stub.create_kind(&create)).expect_err("default create must fail");
        assert_eq!(
            err,
            LegalError::Invalid("record creation is unavailable".into())
        );
        let err = run(stub.create_exact(&create, "held")).expect_err("default exact must fail");
        assert_eq!(
            err,
            LegalError::Invalid("record creation is unavailable".into())
        );
        let err = run(stub.convert_kind("request", "r1", &create)).expect_err("default convert must fail");
        assert_eq!(
            err,
            LegalError::Invalid("request conversions are unavailable".into())
        );
    }

    #[test]
    fn http_convert_exact_posts_operations_and_reads_receipt() {
        let item = checked_create_item(&matter_create()).expect("checked item");
        let key = convert_key("r1", 3, &item, "0123456789abcdef0123456789abcdef").expect("key");
        let rec = Rec::new(200, r#"{"data":{"id":"m-new","version":1}}"#);
        let done = run(
            port(rec.clone()).convert_exact("request", "r1", &matter_create(), 3, "active", &key),
        )
        .expect("convert");
        assert_eq!(done.id, "m-new");
        assert_eq!(done.version, 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/legal"
        );
        assert_eq!(
            calls[0]
                .2
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                .map(|(_, value)| value.as_str()),
            Some(key.as_str())
        );
        assert!(calls[0].3.contains("\"action\":\"request.convert\""));
        assert!(calls[0].3.contains("\"id\":\"r1\""));
        assert!(calls[0].3.contains("\"expectedVersion\":3"));
        assert!(calls[0].3.contains("\"kind\":\"matter\""));
        assert!(calls[0].3.contains("\"title\":\"Labour dispute\""));
        assert!(calls[0].3.contains("\"ownerId\":\"u2\""));
    }

    #[test]
    fn http_convert_rejects_wrong_source_and_target_locally() {
        let rec = Rec::new(200, "{}");
        let item = checked_create_item(&matter_create()).expect("checked item");
        let key = convert_key("r1", 3, &item, "0123456789abcdef0123456789abcdef").expect("key");
        let err = run(
            port(rec.clone()).convert_exact("matter", "r1", &matter_create(), 3, "active", &key),
        )
        .expect_err("wrong source kind must fail");
        assert!(matches!(err, LegalError::Invalid(_)));
        let mut wrong_target = matter_create();
        wrong_target.kind = "obligation".to_owned();
        let err = run(
            port(rec.clone()).convert_exact("request", "r1", &wrong_target, 3, "active", &key),
        )
        .expect_err("wrong target kind must fail");
        assert_eq!(
            err,
            LegalError::Invalid("convert a request into a contract or matter".into())
        );
        let mut incomplete = matter_create();
        incomplete.owner_id = String::new();
        let err = run(
            port(rec.clone()).convert_exact("request", "r1", &incomplete, 3, "active", &key),
        )
        .expect_err("missing owner must fail");
        assert_eq!(
            err,
            LegalError::Invalid("complete the required Legal record fields".into())
        );
        let err = run(
            port(rec.clone()).convert_exact("request", "r1", &matter_create(), 3, "active", "bad key!"),
        )
        .expect_err("bad key must fail");
        assert!(matches!(err, LegalError::Unavailable(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_convert_maps_denied_and_unexpected_receipts() {
        let item = checked_create_item(&matter_create()).expect("checked item");
        let key = convert_key("r1", 3, &item, "0123456789abcdef0123456789abcdef").expect("key");
        let denied = run(
            port(Rec::new(
                403,
                r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
            ))
            .convert_exact("request", "r1", &matter_create(), 3, "active", &key),
        )
        .expect_err("denied convert must fail");
        assert_eq!(
            denied,
            LegalError::Invalid("Your selected role does not grant this permission.".into())
        );
        let odd = run(
            port(Rec::new(200, r#"{"data":{"id":"","version":2}}"#))
                .convert_exact("request", "r1", &matter_create(), 3, "active", &key),
        )
        .expect_err("unexpected receipt must fail");
        assert_eq!(
            odd,
            LegalError::Unavailable("unexpected Legal convert response".into())
        );
    }

    #[derive(Clone)]
    struct Dual {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        get_body: Arc<String>,
        post_body: Arc<String>,
    }

    impl Dual {
        fn new(get_body: &str, post_body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                get_body: Arc::new(get_body.to_owned()),
                post_body: Arc::new(post_body.to_owned()),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for Dual {
        fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                String::new(),
            ));
            Ok(TransportResponse {
                status: 200,
                body: (*self.get_body).clone(),
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "POST".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            Ok(TransportResponse {
                status: 200,
                body: (*self.post_body).clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("hold moves do not patch".to_owned())
        }
    }

    fn dual_port(dual: Dual) -> HttpLegalPort<Dual> {
        HttpLegalPort::new("http://127.0.0.1:4100", "acme", vec![], dual)
    }

    const ACT_T: &str = r#"{"data":{"item":{"id":"m1","kind":"matter","title":"Labour dispute","description":"d","classification":"confidential","jurisdiction":"Thailand","priority":"high","due_date":"2027-01-31","owner_id":"u1","state":"active","version":4},"documents":[{"id":"doc1","item_id":"m1","version":2,"name":"Brief","media_type":"text/plain","checksum":"abc123","bytes":10,"body":"text","created_by":"u1","created_at":1700000000,"locked":true,"object_key":null}],"events":[{"id":"e1","item_id":"m1","action":"hold.create","actor_id":"u2","note":"preserve","version":4,"created_at":1700000100}],"members":[{"user_id":"u2","access":"edit"}],"holds":[{"id":"h1","reason":"Preserve evidence","state":"%hold%","direct":true,"acknowledged_at":null}],"links":[{"target_id":"c1","relation":"related","title":"MSA Acme"}],"comments":[{"id":"cm1","body":"Check exposure","visibility":"internal","created_by":"u2","created_at":1700000200}],"can_edit":true,"can_hold":true,"can_release_hold":true,"can_share":false},"context":{}}"#;

    fn activity_body(hold_state: &str) -> String {
        ACT_T.replace("%hold%", hold_state)
    }

    #[test]
    fn hold_move_keys_are_fresh_and_fail_closed() {
        assert_eq!(checked_hold_id(" h1 ").as_deref(), Some("h1"));
        assert!(checked_hold_id("").is_none());
        assert!(checked_hold_id("  ").is_none());
        assert!(checked_hold_id(&"x".repeat(201)).is_none());
        assert!(checked_hold_id("h\u{0001}1").is_none());
        let nonce = "0123456789abcdef0123456789abcdef";
        let request = hold_request_key("m1", 4, "h1", "Hold no longer needed.", nonce)
            .expect("request key");
        let release = hold_release_key("m1", 4, "h1", "Hold no longer needed.", nonce)
            .expect("release key");
        assert!(valid_command_key(&request));
        assert!(valid_command_key(&release));
        assert_ne!(request, release);
        let other = hold_request_key(
            "m1",
            4,
            "h1",
            "Hold no longer needed.",
            "fedcba9876543210fedcba9876543210",
        )
        .expect("other key");
        assert_ne!(request, other);
        assert!(hold_request_key("m1", 4, "h1", "Hold no longer needed.", "short").is_none());
        assert!(hold_release_key("m1", 4, "h1", "Hold no longer needed.", "").is_none());
    }

    #[test]
    fn http_activity_parses_full_detail() {
        let dual = Dual::new(&activity_body("release_requested"), "{}");
        let http = dual_port(dual.clone());
        let act = run(http.activity_kind("matter", "m1"))
            .expect("activity")
            .expect("record present");
        assert_eq!(act.id, "m1");
        assert_eq!(act.version, 4);
        assert_eq!(act.state, "active");
        assert!(act.can_hold);
        assert!(act.can_release_hold);
        assert!(!act.can_share);
        assert_eq!(act.documents.len(), 1);
        assert_eq!(act.documents[0].name, "Brief");
        assert!(act.documents[0].locked);
        assert_eq!(act.comments.len(), 1);
        assert_eq!(act.comments[0].body, "Check exposure");
        assert_eq!(act.links[0].target_id, "c1");
        assert_eq!(act.holds.len(), 1);
        assert_eq!(act.holds[0].id, "h1");
        assert_eq!(act.holds[0].state, "release_requested");
        assert_eq!(act.members[0].user_id, "u2");
        assert_eq!(act.events[0].action, "hold.create");
        let calls = dual.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/legal/records/m1"
        );
    }

    #[test]
    fn http_activity_missing_collection_and_kind_mismatch() {
        let missing = activity_body("active").replace(
            r#""holds":[{"id":"h1","reason":"Preserve evidence","state":"active","direct":true,"acknowledged_at":null}],"#,
            "",
        );
        let dual = Dual::new(&missing, "{}");
        let err = run(dual_port(dual).activity_kind("matter", "m1")).expect_err("missing holds");
        assert_eq!(
            err,
            LegalError::Unavailable("missing holds in Legal response".into())
        );
        let dual = Dual::new(&activity_body("active"), "{}");
        let none = run(dual_port(dual).activity_kind("contract", "m1")).expect("kind mismatch");
        assert!(none.is_none());
    }

    fn held_release_key() -> String {
        hold_release_key(
            "m1",
            4,
            "h1",
            "Evidence preserved and reviewed.",
            "0123456789abcdef0123456789abcdef",
        )
        .expect("held release key")
    }

    fn held_request_key() -> String {
        hold_request_key(
            "m1",
            4,
            "h1",
            "Matter settled with the counterparty.",
            "0123456789abcdef0123456789abcdef",
        )
        .expect("held request key")
    }

    #[test]
    fn http_hold_release_exact_posts_and_reads_receipt() {
        let dual = Dual::new(
            &activity_body("release_requested"),
            r#"{"data":{"id":"m1","version":5,"state":"active","holdId":"h1"}}"#,
        );
        let http = dual_port(dual.clone());
        let done = run(http.hold_release_exact(
            "matter",
            "m1",
            "h1",
            "Evidence preserved and reviewed.",
            4,
            "active",
            &held_release_key(),
        ))
        .expect("release hold");
        assert_eq!(done.id, "m1");
        assert_eq!(done.version, 5);
        assert_eq!(done.state, "active");
        assert_eq!(done.hold_id, "h1");
        let calls = dual.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(calls[1].0, "POST");
        assert!(calls[1].3.contains("\"action\":\"hold.release\""));
        assert!(calls[1].3.contains("\"holdId\":\"h1\""));
        assert!(calls[1].3.contains("\"expectedVersion\":4"));
    }

    #[test]
    fn http_hold_move_exact_validation_stays_local() {
        let dual = Dual::new("{}", "{}");
        let http = dual_port(dual.clone());
        let err = run(http.hold_release_exact(
            "matter",
            "m1",
            "",
            "Evidence preserved and reviewed.",
            4,
            "active",
            &held_release_key(),
        ))
        .expect_err("empty hold");
        assert_eq!(
            err,
            LegalError::Invalid("choose a current Legal hold".into())
        );
        let err = run(http.hold_request_exact(
            "matter",
            "m1",
            "h1",
            "no",
            4,
            "active",
            &held_request_key(),
        ))
        .expect_err("short reason");
        assert_eq!(
            err,
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        );
        let err = run(http.hold_release_exact(
            "matter",
            "m1",
            "h1",
            "Evidence preserved and reviewed.",
            4,
            "active",
            "bad key!",
        ))
        .expect_err("bad key");
        assert_eq!(err, LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        assert!(dual.calls().is_empty());
    }

    #[test]
    fn http_hold_release_exact_unexpected_receipt_is_unavailable() {
        let dual = Dual::new(
            &activity_body("release_requested"),
            r#"{"data":{"id":"m1","version":5,"state":"active","holdId":"h9"}}"#,
        );
        let err = run(dual_port(dual).hold_release_exact(
            "matter",
            "m1",
            "h1",
            "Evidence preserved and reviewed.",
            4,
            "active",
            &held_release_key(),
        ))
        .expect_err("wrong hold receipt");
        assert_eq!(
            err,
            LegalError::Unavailable("unexpected Legal hold response".into())
        );
    }

    #[test]
    fn http_hold_request_kind_round_trip_and_state_gate() {
        let receipt = r#"{"data":{"id":"m1","version":5,"state":"active","holdId":"h1"}}"#;
        let dual = Dual::new(&activity_body("active"), receipt);
        let done = run(dual_port(dual.clone()).hold_request_kind(
            "matter",
            "m1",
            "h1",
            "Matter settled with the counterparty.",
        ))
        .expect("request release");
        assert_eq!(done.hold_id, "h1");
        assert_eq!(done.version, 5);
        let calls = dual.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(calls[1].0, "POST");
        assert!(calls[1].3.contains("\"action\":\"hold.request-release\""));
        let dual = Dual::new(&activity_body("release_requested"), receipt);
        let err = run(dual_port(dual.clone()).hold_request_kind(
            "matter",
            "m1",
            "h1",
            "Matter settled with the counterparty.",
        ))
        .expect_err("requested hold cannot re-request");
        assert_eq!(
            err,
            LegalError::Invalid("this Legal hold is not active".into())
        );
        assert_eq!(dual.calls().len(), 1);
        let dual = Dual::new(&activity_body("active"), receipt);
        let err = run(dual_port(dual.clone()).hold_release_kind(
            "matter",
            "m1",
            "h1",
            "Evidence preserved and reviewed.",
        ))
        .expect_err("active hold cannot release");
        assert_eq!(
            err,
            LegalError::Invalid("this Legal hold is not awaiting release".into())
        );
        assert_eq!(dual.calls().len(), 1);
    }

    #[test]
    fn mock_default_hold_moves_and_activity_fail_closed() {
        struct Stub;
        impl LegalPort for Stub {
            fn list_kind<'a>(&'a self, _kind: &'a str, _page: i64) -> Fut<'a, RecordPage> {
                Box::pin(async move { Err(LegalError::Unavailable("stub".into())) })
            }
            fn get_kind<'a>(
                &'a self,
                _kind: &'a str,
                _id: &'a str,
            ) -> Fut<'a, Option<LegalDetail>> {
                Box::pin(async move { Ok(None) })
            }
        }
        let stub = Stub;
        let err = run(stub.activity_kind("matter", "m1")).expect_err("default activity");
        assert_eq!(
            err,
            LegalError::Invalid("record activity is unavailable".into())
        );
        let err =
            run(stub.hold_request_kind("matter", "m1", "h1", "Matter settled."))
                .expect_err("default request");
        assert_eq!(
            err,
            LegalError::Invalid("hold release requests are unavailable".into())
        );
        let err = run(stub.hold_release_exact("matter", "m1", "h1", "Reviewed.", 4, "active", "k"))
            .expect_err("default release");
        assert_eq!(
            err,
            LegalError::Invalid("hold releases are unavailable".into())
        );
    }

    #[test]
    fn checked_share_expiry_converts_gregorian_dates() {
        assert_eq!(checked_share_expiry("1970-01-02"), Some(86_400_000));
        assert_eq!(checked_share_expiry("1970-01-01"), None);
        assert_eq!(checked_share_expiry("2027-02-29"), None);
        assert_eq!(checked_share_expiry("2027-13-01"), None);
        let feb_end = checked_share_expiry("2027-02-28").expect("feb 2027");
        let mar_start = checked_share_expiry("2027-03-01").expect("mar 2027");
        assert_eq!(mar_start - feb_end, 86_400_000);
        let leap_end = checked_share_expiry("2028-02-28").expect("feb 2028");
        let leap_start = checked_share_expiry("2028-03-01").expect("mar 2028");
        assert_eq!(leap_start - leap_end, 172_800_000);
        assert_eq!(checked_access("read"), Some("read".to_owned()));
        assert_eq!(checked_access("own"), None);
        assert_eq!(
            checked_email("  Ext@Example.com "),
            Some("ext@example.com".to_owned())
        );
        assert_eq!(checked_email("no-at-sign"), None);
        assert_eq!(checked_ack_note("short"), None);
        assert!(checked_ack_note("Preservation received.").is_some());
    }

    fn shareable_activity() -> String {
        activity_body("active").replace(
            "\"can_share\":false",
            "\"can_share\":true,\"shares\":[{\"id\":\"s1\",\"email\":\"ext@example.com\",\"document_id\":\"doc1\",\"user_id\":null,\"expires_at\":1801353600000,\"revoked_at\":null}]",
        )
    }

    #[test]
    fn http_member_kind_round_trip_and_share_gate() {
        let receipt = r#"{"data":{"id":"m1","version":5,"state":"active"}}"#;
        let dual = Dual::new(&shareable_activity(), receipt);
        let done = run(dual_port(dual.clone()).member_kind(
            "matter",
            "m1",
            "u2",
            "edit",
        ))
        .expect("member");
        assert_eq!(done.user_id, "u2");
        assert_eq!(done.access, "edit");
        assert_eq!(done.version, 5);
        let calls = dual.calls();
        assert_eq!(calls.len(), 2);
        assert!(calls[1].3.contains("\"action\":\"member\""));
        assert!(calls[1].3.contains("\"userId\":\"u2\""));
        let dual = Dual::new(&activity_body("active"), receipt);
        let err = run(dual_port(dual.clone()).member_kind(
            "matter",
            "m1",
            "u2",
            "edit",
        ))
        .expect_err("share permission required");
        assert_eq!(
            err,
            LegalError::Invalid("your role cannot change who can access this record".into())
        );
        assert_eq!(dual.calls().len(), 1);
    }

    #[test]
    fn http_share_kind_and_revoke_round_trips() {
        let receipt = r#"{"data":{"id":"m1","version":5,"state":"active"}}"#;
        let dual = Dual::new(&shareable_activity(), receipt);
        let done = run(dual_port(dual.clone()).share_kind(
            "matter",
            "m1",
            "doc1",
            "Ext@Example.com",
            1801353600000,
        ))
        .expect("share");
        assert_eq!(done.version, 5);
        let calls = dual.calls();
        assert_eq!(calls.len(), 2);
        assert!(calls[1].3.contains("\"action\":\"share\""));
        assert!(calls[1].3.contains("\"email\":\"ext@example.com\""));
        let dual = Dual::new(&shareable_activity(), receipt);
        let done = run(dual_port(dual.clone()).share_revoke_kind("matter", "m1", "s1"))
            .expect("revoke");
        assert_eq!(done.id, "m1");
        let calls = dual.calls();
        assert!(calls[1].3.contains("\"action\":\"share.revoke\""));
        assert!(calls[1].3.contains("\"shareId\":\"s1\""));
        let dual = Dual::new(&shareable_activity(), receipt);
        let err = run(dual_port(dual.clone()).share_kind(
            "matter",
            "m1",
            "doc1",
            "not-an-email",
            1801353600000,
        ))
        .expect_err("email required");
        assert_eq!(
            err,
            LegalError::Invalid("enter the verified account email".into())
        );
        assert_eq!(dual.calls().len(), 0);
    }

    #[test]
    fn http_hold_ack_kind_round_trip_and_note_gate() {
        let receipt = r#"{"data":{"id":"m1","version":5,"state":"active","holdId":"h1"}}"#;
        let dual = Dual::new(&activity_body("active"), receipt);
        let done = run(dual_port(dual.clone()).hold_ack_kind(
            "matter",
            "m1",
            "h1",
            "Preservation notice received.",
        ))
        .expect("acknowledge");
        assert_eq!(done.hold_id, "h1");
        assert_eq!(done.version, 5);
        let calls = dual.calls();
        assert_eq!(calls.len(), 2);
        assert!(calls[1].3.contains("\"action\":\"hold.acknowledge\""));
        let dual = Dual::new(&activity_body("active"), receipt);
        let err = run(dual_port(dual.clone()).hold_ack_kind("matter", "m1", "h1", "short"))
            .expect_err("note too short");
        assert_eq!(
            err,
            LegalError::Invalid(
                "record a preservation acknowledgement between 10 and 4000 characters".into()
            )
        );
        assert_eq!(dual.calls().len(), 0);
        let acked = activity_body("active").replace(
            "\"acknowledged_at\":null",
            "\"acknowledged_at\":1700000300",
        );
        let dual = Dual::new(&acked, receipt);
        let err = run(dual_port(dual.clone()).hold_ack_kind(
            "matter",
            "m1",
            "h1",
            "Preservation notice received.",
        ))
        .expect_err("already acknowledged");
        assert_eq!(
            err,
            LegalError::Invalid("this Legal hold is already acknowledged".into())
        );
        assert_eq!(dual.calls().len(), 1);
    }

    #[test]
    fn mock_default_member_share_and_ack_fail_closed() {
        struct Stub;
        impl LegalPort for Stub {
            fn list_kind<'a>(&'a self, _kind: &'a str, _page: i64) -> Fut<'a, RecordPage> {
                Box::pin(async move { Err(LegalError::Unavailable("stub".into())) })
            }
            fn get_kind<'a>(
                &'a self,
                _kind: &'a str,
                _id: &'a str,
            ) -> Fut<'a, Option<LegalDetail>> {
                Box::pin(async move { Ok(None) })
            }
        }
        let stub = Stub;
        let err = run(stub.member_kind("matter", "m1", "u2", "read")).expect_err("default member");
        assert_eq!(
            err,
            LegalError::Invalid("record member access is unavailable".into())
        );
        let err = run(stub.share_kind("matter", "m1", "doc1", "a@b.com", 1)).expect_err("default share");
        assert_eq!(
            err,
            LegalError::Invalid("external record shares are unavailable".into())
        );
        let err = run(stub.share_revoke_kind("matter", "m1", "s1")).expect_err("default revoke");
        assert_eq!(
            err,
            LegalError::Invalid("external share revocation is unavailable".into())
        );
        let err = run(stub.hold_ack_kind("matter", "m1", "h1", "Preservation received."))
            .expect_err("default ack");
        assert_eq!(
            err,
            LegalError::Invalid("hold acknowledgements are unavailable".into())
        );
    }

    fn held_revision_key() -> String {
        revision_key(
            "c1",
            3,
            "MSA renewal draft",
            "Renew pricing terms.",
            "0123456789abcdef0123456789abcdef",
        )
        .expect("held revision key")
    }

    fn revision_receipt_body(key: &str) -> String {
        format!(r#"{{"data":{{"id":"{key}:create","version":1}}}}"#)
    }

    #[test]
    fn revision_title_kind_and_key_bounds() {
        assert!(revisionable_kind("contract"));
        assert!(revisionable_kind("rule"));
        assert!(revisionable_kind("template"));
        assert!(!revisionable_kind("matter"));
        assert!(!revisionable_kind("request"));
        assert!(!revisionable_kind(""));
        assert_eq!(
            checked_revision_title("  MSA renewal draft  ").as_deref(),
            Some("MSA renewal draft")
        );
        assert_eq!(checked_revision_title("ab"), None);
        assert_eq!(checked_revision_title("  ab  "), None);
        assert!(checked_revision_title(&"x".repeat(3)).is_some());
        assert!(checked_revision_title(&"x".repeat(240)).is_some());
        assert_eq!(checked_revision_title(&"x".repeat(241)), None);
        assert_eq!(checked_revision_title(&"é".repeat(2)), None);
        assert!(checked_revision_title(&"é".repeat(3)).is_some());
        let nonce = "0123456789abcdef0123456789abcdef";
        let key = revision_key("c1", 3, "MSA renewal draft", "Renew pricing terms.", nonce)
            .expect("revision key");
        assert!(valid_command_key(&key));
        let other = revision_key(
            "c1",
            3,
            "MSA renewal draft",
            "Renew pricing terms.",
            "fedcba9876543210fedcba9876543210",
        )
        .expect("other revision key");
        assert_ne!(key, other);
        let retitled = revision_key("c1", 3, "MSA renewal two", "Renew pricing terms.", nonce)
            .expect("retitled revision key");
        assert_ne!(key, retitled);
        assert!(revision_key("c1", 3, "MSA renewal draft", "Renew pricing terms.", "short").is_none());
        assert!(revision_key("c1", 3, "MSA renewal draft", "Renew pricing terms.", "").is_none());
    }

    #[test]
    fn http_revision_exact_posts_and_reads_receipt() {
        let key = held_revision_key();
        let rec = Rec::new(200, &revision_receipt_body(&key));
        let done = run(port(rec.clone()).revision_exact(
            "contract",
            "c1",
            "MSA renewal draft",
            "Renew pricing terms.",
            3,
            "active",
            &key,
        ))
        .expect("create revision");
        assert_eq!(done.id, format!("{key}:create"));
        assert_eq!(done.version, 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/legal"
        );
        assert_eq!(
            calls[0]
                .2
                .iter()
                .find(|(name, _)| name == "idempotency-key")
                .map(|(_, value)| value.as_str()),
            Some(key.as_str())
        );
        assert!(calls[0].3.contains("\"action\":\"revision.create\""));
        assert!(calls[0].3.contains("\"id\":\"c1\""));
        assert!(calls[0].3.contains("\"expectedVersion\":3"));
        assert!(calls[0].3.contains("\"title\":\"MSA renewal draft\""));
        assert!(calls[0].3.contains("\"reason\":\"Renew pricing terms.\""));
    }

    #[test]
    fn http_revision_exact_validation_stays_local() {
        let key = held_revision_key();
        let rec = Rec::new(200, &revision_receipt_body(&key));
        let http = port(rec.clone());
        let err = run(http.revision_exact(
            "matter",
            "m1",
            "Matter revision draft",
            "Split the work.",
            3,
            "active",
            &key,
        ))
        .expect_err("matter cannot revise");
        assert_eq!(
            err,
            LegalError::Invalid(
                "revisions are available for contracts, rules and templates".into()
            )
        );
        let err = run(http.revision_exact(
            "contract",
            "c1",
            "ab",
            "Renew pricing terms.",
            3,
            "active",
            &key,
        ))
        .expect_err("short title");
        assert_eq!(
            err,
            LegalError::Invalid("name the revision with 3 to 240 characters".into())
        );
        let err = run(http.revision_exact(
            "contract",
            "c1",
            "MSA renewal draft",
            "ab",
            3,
            "active",
            &key,
        ))
        .expect_err("short reason");
        assert_eq!(
            err,
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        );
        let err = run(http.revision_exact(
            "contract",
            "c1",
            "MSA renewal draft",
            "Renew pricing terms.",
            0,
            "active",
            &key,
        ))
        .expect_err("zero version");
        assert_eq!(
            err,
            LegalError::Invalid("check this record before trying again".into())
        );
        let err = run(http.revision_exact(
            "contract",
            "c1",
            "MSA renewal draft",
            "Renew pricing terms.",
            3,
            "active",
            "short",
        ))
        .expect_err("bad key");
        assert_eq!(
            err,
            LegalError::Unavailable(
                "secure request key is unavailable; reload the page, then try again".into()
            )
        );
        assert_eq!(rec.calls().len(), 0);
    }

    #[test]
    fn http_revision_exact_unexpected_forbidden_conflict_and_replay() {
        let key = held_revision_key();
        let wrong = Rec::new(200, r#"{"data":{"id":"other","version":1}}"#);
        let err = run(port(wrong).revision_exact(
            "contract",
            "c1",
            "MSA renewal draft",
            "Renew pricing terms.",
            3,
            "active",
            &key,
        ))
        .expect_err("wrong created id");
        assert_eq!(
            err,
            LegalError::Unavailable("unexpected Legal revision response".into())
        );
        let bumped = Rec::new(
            200,
            &format!(r#"{{"data":{{"id":"{key}:create","version":2}}}}"#),
        );
        let err = run(port(bumped).revision_exact(
            "contract",
            "c1",
            "MSA renewal draft",
            "Renew pricing terms.",
            3,
            "active",
            &key,
        ))
        .expect_err("wrong created version");
        assert_eq!(
            err,
            LegalError::Unavailable("unexpected Legal revision response".into())
        );
        let denied = Rec::new(
            403,
            r#"{"error":{"code":"LEGAL_EDITOR_REQUIRED","message":"An editor membership is required."}}"#,
        );
        let err = run(port(denied).revision_exact(
            "contract",
            "c1",
            "MSA renewal draft",
            "Renew pricing terms.",
            3,
            "active",
            &key,
        ))
        .expect_err("editor required");
        assert_eq!(err, LegalError::Forbidden);
        let unpermitted = Rec::new(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
        );
        let err = run(port(unpermitted).revision_exact(
            "contract",
            "c1",
            "MSA renewal draft",
            "Renew pricing terms.",
            3,
            "active",
            &key,
        ))
        .expect_err("permission required");
        assert_eq!(
            err,
            LegalError::Invalid(
                "Your selected role does not grant this permission.".to_owned()
            )
        );
        let stale = Rec::new(
            409,
            r#"{"error":{"code":"LEGAL_VERSION_CONFLICT","message":"The source changed. Refresh first."}}"#,
        );
        let err = run(port(stale).revision_exact(
            "contract",
            "c1",
            "MSA renewal draft",
            "Renew pricing terms.",
            3,
            "active",
            &key,
        ))
        .expect_err("version conflict");
        assert_eq!(
            err,
            LegalError::Conflict("The source changed. Refresh first.".to_owned())
        );
        let rec = Rec::new(200, &revision_receipt_body(&key));
        let http = port(rec.clone());
        let first = run(http.revision_exact(
            "contract",
            "c1",
            "MSA renewal draft",
            "Renew pricing terms.",
            3,
            "active",
            &key,
        ))
        .expect("first revision");
        let second = run(http.revision_exact(
            "contract",
            "c1",
            "MSA renewal draft",
            "Renew pricing terms.",
            3,
            "active",
            &key,
        ))
        .expect("replayed revision");
        assert_eq!(first, second);
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].3, calls[1].3);
        assert_eq!(calls[0].2, calls[1].2);
    }

    #[derive(Clone)]
    struct Echo {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        get_body: Arc<String>,
    }

    impl Echo {
        fn new(get_body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                get_body: Arc::new(get_body.to_owned()),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for Echo {
        fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                String::new(),
            ));
            Ok(TransportResponse {
                status: 200,
                body: (*self.get_body).clone(),
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "POST".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            let key = headers
                .iter()
                .find(|(name, _)| name == "idempotency-key")
                .map(|(_, value)| value.clone())
                .unwrap_or_default();
            Ok(TransportResponse {
                status: 200,
                body: format!(r#"{{"data":{{"id":"{key}:create","version":1}}}}"#),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("revision does not patch".to_owned())
        }
    }

    fn echo_port(echo: Echo) -> HttpLegalPort<Echo> {
        HttpLegalPort::new("http://127.0.0.1:4100", "acme", vec![], echo)
    }

    fn contract_facts() -> String {
        activity_body("active").replace("\"kind\":\"matter\"", "\"kind\":\"contract\"")
    }

    #[test]
    fn http_revision_kind_round_trip_and_can_edit_gate() {
        let echo = Echo::new(&contract_facts());
        let done = run(echo_port(echo.clone()).revision_kind(
            "contract",
            "m1",
            "MSA renewal draft",
            "Renew pricing terms.",
        ))
        .expect("create revision");
        assert_eq!(done.version, 1);
        assert!(done.id.ends_with(":create"));
        let calls = echo.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.ends_with("/legal/records/m1"));
        assert_eq!(calls[1].0, "POST");
        assert_eq!(
            calls[1].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/legal"
        );
        assert!(calls[1].3.contains("\"action\":\"revision.create\""));
        assert!(calls[1].3.contains("\"expectedVersion\":4"));
        let read_only = Echo::new(&contract_facts().replace("\"can_edit\":true", "\"can_edit\":false"));
        let err = run(echo_port(read_only.clone()).revision_kind(
            "contract",
            "m1",
            "MSA renewal draft",
            "Renew pricing terms.",
        ))
        .expect_err("cannot edit");
        assert_eq!(
            err,
            LegalError::Invalid(
                "your role cannot create a revision of this record".into()
            )
        );
        assert_eq!(read_only.calls().len(), 1);
        let echo = Echo::new(&contract_facts());
        let err = run(echo_port(echo.clone()).revision_kind(
            "matter",
            "m1",
            "Matter revision draft",
            "Split the work.",
        ))
        .expect_err("matter cannot revise");
        assert_eq!(
            err,
            LegalError::Invalid(
                "revisions are available for contracts, rules and templates".into()
            )
        );
        assert_eq!(echo.calls().len(), 0);
    }

    #[test]
    fn mock_default_revision_fails_closed() {
        struct Stub;
        impl LegalPort for Stub {
            fn list_kind<'a>(&'a self, _kind: &'a str, _page: i64) -> Fut<'a, RecordPage> {
                Box::pin(async move { Err(LegalError::Unavailable("stub".into())) })
            }
            fn get_kind<'a>(
                &'a self,
                _kind: &'a str,
                _id: &'a str,
            ) -> Fut<'a, Option<LegalDetail>> {
                Box::pin(async move { Ok(None) })
            }
        }
        let stub = Stub;
        let err = run(stub.revision_kind("contract", "c1", "MSA renewal draft", "Renew pricing terms."))
            .expect_err("default revision");
        assert_eq!(
            err,
            LegalError::Invalid("record revisions are unavailable".into())
        );
        let err = run(stub.revision_exact(
            "contract",
            "c1",
            "MSA renewal draft",
            "Renew pricing terms.",
            3,
            "active",
            "held",
        ))
        .expect_err("default exact revision");
        assert_eq!(
            err,
            LegalError::Invalid("record revisions are unavailable".into())
        );
    }

    fn template_values() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("amount".to_owned(), "5".to_owned()),
            ("name".to_owned(), "Acme".to_owned()),
        ])
    }

    fn held_template_key() -> String {
        template_apply_key(
            "c1",
            3,
            "tpl1",
            &template_values(),
            "0123456789abcdef0123456789abcdef",
        )
        .expect("held template key")
    }

    fn template_receipt_body() -> &'static str {
        r#"{"data":{"id":"c1","version":4,"state":"draft","documentId":"d9"}}"#
    }

    fn record_wire(
        id: &str,
        kind: &str,
        state: &str,
        version: i64,
        can_edit: bool,
        body_json: &str,
    ) -> String {
        format!(
            r#"{{"data":{{"item":{{"id":"{id}","kind":"{kind}","title":"Title {id}","description":"d","classification":"confidential","jurisdiction":"Thailand","priority":"normal","due_date":null,"owner_id":"u1","state":"{state}","version":{version},"data":{{"body":{body_json}}}}},"can_edit":{can_edit},"can_hold":false}},"context":{{}}}}"#
        )
    }

    #[test]
    fn template_variables_values_and_key_bounds() {
        assert_eq!(
            template_variables("Dear {{name}}, total {{amount1}} for {{name}}. {{1bad}} {{ }} {{{name}}}"),
            vec!["name".to_owned(), "amount1".to_owned()]
        );
        assert_eq!(template_variables("no variables here"), Vec::<String>::new());
        assert_eq!(template_variables("{{name}"), Vec::<String>::new());
        assert_eq!(
            template_variables("{{a_b}} x {{Z9}}"),
            vec!["a_b".to_owned(), "Z9".to_owned()]
        );
        assert!(checked_template_values(&template_values()).is_some());
        assert!(checked_template_values(&BTreeMap::new()).is_some());
        let long_value = BTreeMap::from([("name".to_owned(), "x".repeat(10_001))]);
        assert_eq!(checked_template_values(&long_value), None);
        let max_value = BTreeMap::from([("name".to_owned(), "x".repeat(10_000))]);
        assert!(checked_template_values(&max_value).is_some());
        let blank_name = BTreeMap::from([("".to_owned(), "v".to_owned())]);
        assert_eq!(checked_template_values(&blank_name), None);
        let control_name = BTreeMap::from([("a\u{0001}b".to_owned(), "v".to_owned())]);
        assert_eq!(checked_template_values(&control_name), None);
        let nonce = "0123456789abcdef0123456789abcdef";
        let key = template_apply_key("c1", 3, "tpl1", &template_values(), nonce)
            .expect("template key");
        assert!(valid_command_key(&key));
        let other = template_apply_key(
            "c1",
            3,
            "tpl1",
            &template_values(),
            "fedcba9876543210fedcba9876543210",
        )
        .expect("other template key");
        assert_ne!(key, other);
        let changed = BTreeMap::from([("name".to_owned(), "Beta".to_owned())]);
        let other_values = template_apply_key("c1", 3, "tpl1", &changed, nonce)
            .expect("changed template key");
        assert_ne!(key, other_values);
        assert!(template_apply_key("c1", 3, "tpl1", &template_values(), "short").is_none());
        assert!(template_apply_key("c1", 3, "tpl1", &template_values(), "").is_none());
    }

    #[test]
    fn http_template_detail_parses_body_and_variables() {
        let body = record_wire(
            "tpl1",
            "template",
            "approved",
            2,
            false,
            r#""Dear {{name}}, total {{amount}}.""#,
        );
        let echo = Echo::new(&body);
        let found = run(echo_port(echo).template_detail("tpl1"))
            .expect("template detail")
            .expect("template present");
        assert_eq!(found.record.kind, "template");
        assert_eq!(found.record.state, "approved");
        assert_eq!(found.body, "Dear {{name}}, total {{amount}}.");
        assert_eq!(found.variables, vec!["name".to_owned(), "amount".to_owned()]);
        let object_body = record_wire("tpl1", "template", "approved", 2, false, "{}");
        let echo = Echo::new(&object_body);
        let found = run(echo_port(echo).template_detail("tpl1"))
            .expect("object body detail")
            .expect("template present");
        assert_eq!(found.body, "[object Object]");
        assert!(found.variables.is_empty());
        let contract = record_wire("tpl1", "contract", "draft", 1, true, r#""x""#);
        let echo = Echo::new(&contract);
        assert_eq!(
            run(echo_port(echo).template_detail("tpl1")).expect("contract detail"),
            None
        );
    }

    #[test]
    fn http_template_apply_exact_posts_and_reads_receipt() {
        let key = held_template_key();
        let rec = Rec::new(200, template_receipt_body());
        let done = run(port(rec.clone()).template_apply_exact(
            "contract",
            "c1",
            "tpl1",
            &template_values(),
            3,
            "draft",
            &key,
        ))
        .expect("apply template");
        assert_eq!(done.id, "c1");
        assert_eq!(done.version, 4);
        assert_eq!(done.state, "draft");
        assert_eq!(done.document_id, "d9");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/legal"
        );
        assert_eq!(
            calls[0]
                .2
                .iter()
                .find(|(name, _)| name == "idempotency-key")
                .map(|(_, value)| value.as_str()),
            Some(key.as_str())
        );
        assert!(calls[0].3.contains("\"action\":\"template.apply\""));
        assert!(calls[0].3.contains("\"id\":\"c1\""));
        assert!(calls[0].3.contains("\"expectedVersion\":3"));
        assert!(calls[0].3.contains("\"templateId\":\"tpl1\""));
        assert!(calls[0].3.contains("\"name\":\"Acme\""));
        assert!(calls[0].3.contains("\"amount\":\"5\""));
    }

    #[test]
    fn http_template_apply_exact_validation_stays_local() {
        let key = held_template_key();
        let rec = Rec::new(200, template_receipt_body());
        let http = port(rec.clone());
        let err = run(http.template_apply_exact(
            "bogus",
            "c1",
            "tpl1",
            &template_values(),
            3,
            "draft",
            &key,
        ))
        .expect_err("unsupported kind");
        assert_eq!(
            err,
            LegalError::Invalid("unsupported legal kind: bogus".into())
        );
        let err = run(http.template_apply_exact(
            "contract",
            "",
            "tpl1",
            &template_values(),
            3,
            "draft",
            &key,
        ))
        .expect_err("record id required");
        assert_eq!(err, LegalError::Invalid("record id is required".into()));
        let err = run(http.template_apply_exact(
            "contract",
            "c1",
            "  ",
            &template_values(),
            3,
            "draft",
            &key,
        ))
        .expect_err("template required");
        assert_eq!(
            err,
            LegalError::Invalid("choose an approved template".into())
        );
        let long_value = BTreeMap::from([("name".to_owned(), "x".repeat(10_001))]);
        let err = run(http.template_apply_exact(
            "contract",
            "c1",
            "tpl1",
            &long_value,
            3,
            "draft",
            &key,
        ))
        .expect_err("value too long");
        assert_eq!(
            err,
            LegalError::Invalid(
                "supply template values of at most 10000 characters".into()
            )
        );
        let err = run(http.template_apply_exact(
            "contract",
            "c1",
            "tpl1",
            &template_values(),
            3,
            "active",
            &key,
        ))
        .expect_err("draft only");
        assert_eq!(
            err,
            LegalError::Invalid("templates apply only to drafts".into())
        );
        let err = run(http.template_apply_exact(
            "contract",
            "c1",
            "tpl1",
            &template_values(),
            3,
            "draft",
            "held",
        ))
        .expect_err("key required");
        assert!(matches!(err, LegalError::Unavailable(_)));
        assert_eq!(rec.calls().len(), 0);
    }

    #[test]
    fn http_template_apply_exact_unexpected_and_forbidden() {
        let key = held_template_key();
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"c1","version":9,"state":"draft","documentId":"d9"}}"#,
        );
        let err = run(port(rec).template_apply_exact(
            "contract",
            "c1",
            "tpl1",
            &template_values(),
            3,
            "draft",
            &key,
        ))
        .expect_err("unexpected version");
        assert_eq!(
            err,
            LegalError::Unavailable("unexpected Legal template response".into())
        );
        let rec = Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#,
        );
        let err = run(port(rec).template_apply_exact(
            "contract",
            "c1",
            "tpl1",
            &template_values(),
            3,
            "draft",
            &key,
        ))
        .expect_err("forbidden");
        assert_eq!(err, LegalError::Forbidden);
    }

    #[derive(Clone)]
    struct Tpl {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        target: Arc<String>,
        template: Arc<String>,
    }

    impl Tpl {
        fn new(target: &str, template: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                target: Arc::new(target.to_owned()),
                template: Arc::new(template.to_owned()),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for Tpl {
        fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                String::new(),
            ));
            let body = if url.ends_with("/records/tpl1") {
                (*self.template).clone()
            } else {
                (*self.target).clone()
            };
            Ok(TransportResponse { status: 200, body })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "POST".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            Ok(TransportResponse {
                status: 200,
                body: template_receipt_body().to_owned(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("template apply does not patch".to_owned())
        }
    }

    fn tpl_port(tpl: Tpl) -> HttpLegalPort<Tpl> {
        HttpLegalPort::new(
            "http://127.0.0.1:4100",
            "acme",
            Vec::new(),
            tpl,
        )
    }

    #[test]
    fn http_template_apply_kind_round_trip_and_gates() {
        let target = record_wire("c1", "contract", "draft", 3, true, "null");
        let template = record_wire("tpl1", "template", "approved", 2, false, r#""Body""#);
        let tpl = Tpl::new(&target, &template);
        let done = run(tpl_port(tpl.clone()).template_apply_kind(
            "contract",
            "c1",
            "tpl1",
            &template_values(),
        ))
        .expect("apply template");
        assert_eq!(done.version, 4);
        assert_eq!(done.document_id, "d9");
        let calls = tpl.calls();
        assert_eq!(calls.len(), 3);
        assert!(calls[0].1.ends_with("/legal/records/c1"));
        assert!(calls[1].1.ends_with("/legal/records/tpl1"));
        assert_eq!(calls[2].0, "POST");
        assert!(calls[2].3.contains("\"action\":\"template.apply\""));
        assert!(calls[2].3.contains("\"expectedVersion\":3"));
        let read_only = record_wire("c1", "contract", "draft", 3, false, "null");
        let tpl = Tpl::new(&read_only, &template);
        let err = run(tpl_port(tpl.clone()).template_apply_kind(
            "contract",
            "c1",
            "tpl1",
            &template_values(),
        ))
        .expect_err("cannot edit");
        assert_eq!(
            err,
            LegalError::Invalid(
                "your role cannot apply a template to this record".into()
            )
        );
        assert_eq!(tpl.calls().len(), 1);
        let active = record_wire("c1", "contract", "active", 3, true, "null");
        let tpl = Tpl::new(&active, &template);
        let err = run(tpl_port(tpl.clone()).template_apply_kind(
            "contract",
            "c1",
            "tpl1",
            &template_values(),
        ))
        .expect_err("draft only");
        assert_eq!(
            err,
            LegalError::Invalid("templates apply only to drafts".into())
        );
        assert_eq!(tpl.calls().len(), 1);
        let unapproved = record_wire("tpl1", "template", "draft", 2, false, r#""Body""#);
        let tpl = Tpl::new(&target, &unapproved);
        let err = run(tpl_port(tpl.clone()).template_apply_kind(
            "contract",
            "c1",
            "tpl1",
            &template_values(),
        ))
        .expect_err("approved template required");
        assert_eq!(
            err,
            LegalError::Invalid("use an approved template".into())
        );
        assert_eq!(tpl.calls().len(), 2);
    }

    #[test]
    fn mock_default_template_apply_fails_closed() {
        struct Stub;
        impl LegalPort for Stub {
            fn list_kind<'a>(&'a self, _kind: &'a str, _page: i64) -> Fut<'a, RecordPage> {
                Box::pin(async move { Err(LegalError::Unavailable("stub".into())) })
            }
            fn get_kind<'a>(
                &'a self,
                _kind: &'a str,
                _id: &'a str,
            ) -> Fut<'a, Option<LegalDetail>> {
                Box::pin(async move { Ok(None) })
            }
        }
        let stub = Stub;
        let err = run(stub.template_detail("tpl1")).expect_err("default template detail");
        assert_eq!(
            err,
            LegalError::Invalid("approved templates are unavailable".into())
        );
        let err = run(stub.template_apply_kind(
            "contract",
            "c1",
            "tpl1",
            &template_values(),
        ))
        .expect_err("default template apply");
        assert_eq!(
            err,
            LegalError::Invalid("template applications are unavailable".into())
        );
        let err = run(stub.template_apply_exact(
            "contract",
            "c1",
            "tpl1",
            &template_values(),
            3,
            "draft",
            "held",
        ))
        .expect_err("default exact template apply");
        assert_eq!(
            err,
            LegalError::Invalid("template applications are unavailable".into())
        );
    }

    #[derive(Clone)]
    struct Trio {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        activity: Arc<String>,
        retention: Arc<String>,
        post_body: Arc<String>,
        post_status: Arc<u16>,
    }

    impl Trio {
        fn new(activity: &str, retention: &str, post_body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                activity: Arc::new(activity.to_owned()),
                retention: Arc::new(retention.to_owned()),
                post_body: Arc::new(post_body.to_owned()),
                post_status: Arc::new(200),
            }
        }

        fn denied() -> Self {
            let mut trio = Self::new(RET_ACT, RET_BODY, "{}");
            trio.post_status = Arc::new(403);
            trio.post_body = Arc::new(
                r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role cannot authorize Legal destruction."}}"#
                    .to_owned(),
            );
            trio
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }

        fn posts(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.calls()
                .into_iter()
                .filter(|call| call.0 == "POST")
                .collect()
        }
    }

    impl Transport for Trio {
        fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                String::new(),
            ));
            let body = if url.contains("/retention/") {
                (*self.retention).clone()
            } else {
                (*self.activity).clone()
            };
            Ok(TransportResponse { status: 200, body })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "POST".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            Ok(TransportResponse {
                status: *self.post_status,
                body: (*self.post_body).clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("retention does not patch".to_owned())
        }
    }

    fn trio_port(trio: Trio) -> HttpLegalPort<Trio> {
        HttpLegalPort::new("http://127.0.0.1:4100", "acme", vec![], trio)
    }

    const RET_ACT: &str = r#"{"data":{"item":{"id":"m1","kind":"matter","title":"Closed matter","description":"d","classification":"confidential","jurisdiction":"Thailand","priority":"normal","due_date":"","owner_id":"u1","state":"closed","version":4},"documents":[],"events":[],"members":[],"holds":[],"links":[],"comments":[],"can_edit":true,"can_hold":true,"can_release_hold":true,"can_share":false},"context":{}}"#;

    const RET_BODY: &str = r#"{"policies":[{"id":"pol1","company_id":"co1","name":"Seven years","days":2555,"basis":"law","state":"approved","created_by":"u1","approved_by":"u2","version":2,"created_at":1700000000},{"id":"pol2","company_id":"co1","name":"Draft policy","days":365,"basis":"law","state":"draft","created_by":"u1","approved_by":null,"version":1,"created_at":1700000000}],"assignment":null,"requests":[{"id":"des1","item_id":"m1","policy_id":"pol1","policy_version":2,"requested_by":"u1","approved_by":null,"state":"requested","reason":"Retention elapsed","manifest":{},"created_at":1700000100,"approved_at":null,"completed_at":null,"error":null,"version":1}]}"#;

    const RET_ASSIGNED: &str = r#"{"policies":[{"id":"pol1","company_id":"co1","name":"Seven years","days":2555,"basis":"law","state":"approved","created_by":"u1","approved_by":"u2","version":2,"created_at":1700000000}],"assignment":{"item_id":"m1","policy_id":"pol1","policy_version":2,"eligible_at":1800000000000,"assigned_by":"u2","created_at":1700000200},"requests":[]}"#;

    const RET_RECEIPT: &str = r#"{"data":{"id":"m1","version":5}}"#;

    fn held_assign_key() -> String {
        retention_assign_key(
            "m1",
            4,
            "pol1",
            "Close file under policy.",
            "0123456789abcdef0123456789abcdef",
        )
        .expect("held assign key")
    }

    #[test]
    fn retention_keys_gates_and_bounds() {
        assert_eq!(checked_retention_id(" pol1 ").as_deref(), Some("pol1"));
        assert!(checked_retention_id("").is_none());
        assert!(checked_retention_id(&"x".repeat(201)).is_none());
        assert!(checked_retention_id("p\u{0001}1").is_none());
        for state in ["archived", "closed", "completed", "expired", "terminated"] {
            assert!(retention_assignable(state), "{state}");
        }
        for state in ["draft", "active", "review", "approved"] {
            assert!(!retention_assignable(state), "{state}");
        }
        assert!(destruction_actionable("approve", "requested"));
        assert!(!destruction_actionable("approve", "approved"));
        assert!(destruction_actionable("cancel", "requested"));
        assert!(destruction_actionable("cancel", "approved"));
        assert!(!destruction_actionable("cancel", "executing"));
        assert!(!destruction_actionable("cancel", "completed"));
        assert!(destruction_actionable("retry", "blocked"));
        assert!(destruction_actionable("retry", "failed"));
        assert!(!destruction_actionable("retry", "requested"));
        assert!(!destruction_actionable("destroy", "requested"));
        assert!(valid_decide_action("approve"));
        assert!(!valid_decide_action("assign"));
        let nonce = "0123456789abcdef0123456789abcdef";
        let assign = retention_assign_key("m1", 4, "pol1", "Close file under policy.", nonce)
            .expect("assign key");
        let request =
            retention_request_key("m1", 4, "Retention elapsed.", nonce).expect("request key");
        let approve = retention_decide_key(
            "m1",
            4,
            "des1",
            "approve",
            "des1",
            "Reviewed and approved.",
            nonce,
        )
        .expect("approve key");
        assert!(valid_command_key(&assign));
        assert!(valid_command_key(&request));
        assert!(valid_command_key(&approve));
        assert_ne!(assign, request);
        assert_ne!(request, approve);
        assert_ne!(assign, approve);
        assert!(retention_assign_key("m1", 4, "pol1", "Close file under policy.", "short").is_none());
        assert!(retention_decide_key("m1", 4, "des1", "destroy", "", "Reviewed.", nonce).is_none());
    }

    #[test]
    fn http_retention_state_parses_and_rejects_malformed() {
        let trio = Trio::new(RET_ACT, RET_BODY, RET_RECEIPT);
        let state = run(trio_port(trio.clone()).retention_state("m1")).expect("retention state");
        assert_eq!(state.policies.len(), 2);
        assert_eq!(state.policies[0].id, "pol1");
        assert_eq!(state.policies[0].name, "Seven years");
        assert_eq!(state.policies[0].days, 2555);
        assert_eq!(state.policies[0].state, "approved");
        assert_eq!(state.policies[0].version, 2);
        assert!(state.assignment.is_none());
        assert_eq!(state.requests.len(), 1);
        assert_eq!(state.requests[0].id, "des1");
        assert_eq!(state.requests[0].state, "requested");
        assert_eq!(state.requests[0].requested_by, "u1");
        assert_eq!(state.requests[0].approved_by, None);
        let calls = trio.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/legal/retention/m1"
        );
        let missing = RET_BODY.replace(r#""requests":"#, r#""gone":"#);
        let trio = Trio::new(RET_ACT, &missing, RET_RECEIPT);
        let err = run(trio_port(trio).retention_state("m1")).expect_err("missing requests");
        assert_eq!(
            err,
            LegalError::Unavailable("malformed retention in Legal response".into())
        );
        let bad_state = RET_BODY.replace(r#""state":"approved""#, r#""state":"archived""#);
        let trio = Trio::new(RET_ACT, &bad_state, RET_RECEIPT);
        let err = run(trio_port(trio).retention_state("m1")).expect_err("bad policy state");
        assert_eq!(
            err,
            LegalError::Unavailable("malformed retention in Legal response".into())
        );
    }

    #[test]
    fn http_retention_assign_exact_posts_and_reads_receipt() {
        let trio = Trio::new(RET_ACT, RET_BODY, RET_RECEIPT);
        let receipt = run(trio_port(trio.clone()).retention_assign_exact(
            "matter",
            "m1",
            "pol1",
            "Close file under policy.",
            4,
            "closed",
            &held_assign_key(),
        ))
        .expect("assign receipt");
        assert_eq!(receipt.id, "m1");
        assert_eq!(receipt.version, 5);
        let posts = trio.posts();
        assert_eq!(posts.len(), 1);
        assert_eq!(
            posts[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/legal/retention/commands"
        );
        let sent: Value = serde_json::from_str(&posts[0].3).expect("sent body");
        assert_eq!(sent["action"], "retention.assign");
        assert_eq!(sent["id"], "m1");
        assert_eq!(sent["expectedVersion"], 4);
        assert_eq!(sent["policyId"], "pol1");
        assert_eq!(sent["reason"], "Close file under policy.");
        let key_header = posts[0]
            .2
            .iter()
            .find(|(name, _)| name == "idempotency-key")
            .map(|(_, value)| value.as_str());
        assert_eq!(key_header, Some(held_assign_key().as_str()));
    }

    #[test]
    fn http_retention_exact_validation_stays_local() {
        let trio = Trio::new(RET_ACT, RET_BODY, RET_RECEIPT);
        let err = run(trio_port(trio.clone()).retention_assign_exact(
            "matter",
            "m1",
            "pol1",
            "no",
            4,
            "closed",
            &held_assign_key(),
        ))
        .expect_err("short reason");
        assert_eq!(
            err,
            LegalError::Invalid("explain the decision in 3 to 4000 characters".into())
        );
        assert_eq!(trio.calls().len(), 0);
        let err = run(trio_port(trio.clone()).retention_assign_exact(
            "matter",
            "m1",
            "pol2",
            "Close file under policy.",
            4,
            "closed",
            &held_assign_key(),
        ))
        .expect_err("draft policy");
        assert_eq!(
            err,
            LegalError::Invalid("choose an approved Company retention policy".into())
        );
        assert!(trio.posts().is_empty());
        let active = RET_ACT.replace(r#""state":"closed""#, r#""state":"active""#);
        let trio = Trio::new(&active, RET_BODY, RET_RECEIPT);
        let err = run(trio_port(trio.clone()).retention_assign_exact(
            "matter",
            "m1",
            "pol1",
            "Close file under policy.",
            4,
            "active",
            &held_assign_key(),
        ))
        .expect_err("active record");
        assert_eq!(
            err,
            LegalError::Invalid(
                "close or archive the record before assigning retention".into()
            )
        );
        assert!(trio.posts().is_empty());
        let trio = Trio::new(RET_ACT, RET_BODY, RET_RECEIPT);
        let err = run(trio_port(trio.clone()).retention_decide_exact(
            "matter",
            "m1",
            "des1",
            "approve",
            "other",
            "Reviewed and approved.",
            4,
            "closed",
            &held_assign_key(),
        ))
        .expect_err("wrong confirmation");
        assert_eq!(
            err,
            LegalError::Invalid("confirm the exact destruction request ID".into())
        );
        assert!(trio.posts().is_empty());
    }

    #[test]
    fn http_retention_request_and_decide_round_trips() {
        let key = retention_request_key(
            "m1",
            4,
            "Retention elapsed under policy.",
            "0123456789abcdef0123456789abcdef",
        )
        .expect("request key");
        let trio = Trio::new(RET_ACT, RET_ASSIGNED, RET_RECEIPT);
        let receipt = run(trio_port(trio.clone()).retention_request_exact(
            "matter",
            "m1",
            "Retention elapsed under policy.",
            4,
            "closed",
            &key,
        ))
        .expect("request receipt");
        assert_eq!(receipt.version, 5);
        let posts = trio.posts();
        assert_eq!(posts.len(), 1);
        let sent: Value = serde_json::from_str(&posts[0].3).expect("sent body");
        assert_eq!(sent["action"], "retention.request");
        assert_eq!(sent["expectedVersion"], 4);
        let unassigned = Trio::new(RET_ACT, RET_BODY, RET_RECEIPT);
        let err = run(
            trio_port(unassigned.clone())
                .retention_request_exact("matter", "m1", "Retention elapsed.", 4, "closed", &key),
        )
        .expect_err("no assignment");
        assert_eq!(
            err,
            LegalError::Invalid(
                "assign an approved retention policy before requesting destruction".into()
            )
        );
        assert!(unassigned.posts().is_empty());
        let decide_key = retention_decide_key(
            "m1",
            4,
            "des1",
            "approve",
            "des1",
            "Reviewed and approved.",
            "0123456789abcdef0123456789abcdef",
        )
        .expect("decide key");
        let trio = Trio::new(RET_ACT, RET_BODY, RET_RECEIPT);
        let receipt = run(trio_port(trio.clone()).retention_decide_exact(
            "matter",
            "m1",
            "des1",
            "approve",
            "des1",
            "Reviewed and approved.",
            4,
            "closed",
            &decide_key,
        ))
        .expect("decide receipt");
        assert_eq!(receipt.id, "m1");
        assert_eq!(receipt.version, 5);
        let posts = trio.posts();
        assert_eq!(posts.len(), 1);
        let sent: Value = serde_json::from_str(&posts[0].3).expect("sent body");
        assert_eq!(sent["action"], "retention.approve");
        assert_eq!(sent["requestId"], "des1");
        assert_eq!(sent["confirmation"], "des1");
        let denied = Trio::denied();
        let err = run(trio_port(denied.clone()).retention_decide_exact(
            "matter",
            "m1",
            "des1",
            "approve",
            "des1",
            "Reviewed and approved.",
            4,
            "closed",
            &decide_key,
        ))
        .expect_err("denied role");
        assert_eq!(
            err,
            LegalError::Invalid(
                "Your selected role cannot authorize Legal destruction.".into()
            )
        );
        assert_eq!(denied.posts().len(), 1);
    }

    #[test]
    fn mock_default_retention_fails_closed() {
        struct Stub;
        impl LegalPort for Stub {
            fn list_kind<'a>(&'a self, _kind: &'a str, _page: i64) -> Fut<'a, RecordPage> {
                Box::pin(async move { Err(LegalError::Unavailable("stub".into())) })
            }
            fn get_kind<'a>(
                &'a self,
                _kind: &'a str,
                _id: &'a str,
            ) -> Fut<'a, Option<LegalDetail>> {
                Box::pin(async move { Ok(None) })
            }
        }
        let stub = Stub;
        let err = run(stub.retention_state("m1")).expect_err("default retention state");
        assert_eq!(
            err,
            LegalError::Invalid("retention state is unavailable".into())
        );
        let err = run(stub.retention_assign_kind("matter", "m1", "pol1", "Close file."))
            .expect_err("default assign");
        assert_eq!(
            err,
            LegalError::Invalid("retention assignments are unavailable".into())
        );
        let err = run(stub.retention_request_kind("matter", "m1", "Retention elapsed."))
            .expect_err("default request");
        assert_eq!(
            err,
            LegalError::Invalid("destruction requests are unavailable".into())
        );
        let err = run(stub.retention_decide_kind(
            "matter",
            "m1",
            "des1",
            "approve",
            "des1",
            "Reviewed and approved.",
        ))
        .expect_err("default decide");
        assert_eq!(
            err,
            LegalError::Invalid("destruction decisions are unavailable".into())
        );
        let err = run(stub.retention_assign_exact(
            "matter",
            "m1",
            "pol1",
            "Close file under policy.",
            4,
            "closed",
            "held",
        ))
        .expect_err("default exact assign");
        assert_eq!(
            err,
            LegalError::Invalid("retention assignments are unavailable".into())
        );
    }

    fn held_law_source_key() -> String {
        law_source_key(
            "rule1",
            3,
            "Labour Act official text",
            "https://www.moi.go.th/law",
            "Official gazette source",
            "0123456789abcdef0123456789abcdef",
        )
        .expect("held law source key")
    }

    fn law_source_post<'a>(
        http: &'a HttpLegalPort<Rec>,
        key: &'a str,
    ) -> impl Future<Output = Result<LawSourceReceipt, LegalError>> + 'a {
        http.register_law_source_exact(
            "rule1",
            "Labour Act official text",
            "https://www.moi.go.th/law",
            "Official gazette source",
            3,
            "active",
            key,
        )
    }

    fn rule_facts_body(can_edit: bool) -> String {
        format!(
            "{{\"data\":{{\"item\":{{\"id\":\"rule1\",\"kind\":\"rule\",\"title\":\"Labour protection rule\",\"description\":\"d\",\"classification\":\"internal\",\"jurisdiction\":\"Thailand\",\"priority\":\"normal\",\"due_date\":null,\"owner_id\":\"u1\",\"state\":\"active\",\"version\":3}},\"can_edit\":{can_edit},\"can_hold\":false}},\"context\":{{}}}}"
        )
    }

    #[derive(Clone)]
    struct LawEcho {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        get_body: Arc<String>,
    }

    impl LawEcho {
        fn new(get_body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                get_body: Arc::new(get_body.to_owned()),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for LawEcho {
        fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                String::new(),
            ));
            Ok(TransportResponse {
                status: 200,
                body: (*self.get_body).clone(),
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "POST".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            let key = headers
                .iter()
                .find(|(name, _)| name == "idempotency-key")
                .map(|(_, value)| value.clone())
                .unwrap_or_default();
            Ok(TransportResponse {
                status: 200,
                body: format!(
                    "{{\"data\":{{\"id\":\"rule1\",\"evidenceId\":\"{key}\",\"version\":4,\"state\":\"pending\"}}}}"
                ),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("law sources do not patch".to_owned())
        }
    }

    #[test]
    fn law_official_url_title_and_key_bounds() {
        assert_eq!(
            checked_official_url("https://www.moi.go.th/law").as_deref(),
            Some("https://www.moi.go.th/law")
        );
        assert_eq!(
            checked_official_url(" HTTPS://WWW.MOI.GO.TH:443/law?x=1 ").as_deref(),
            Some("https://www.moi.go.th/law?x=1")
        );
        assert_eq!(
            checked_official_url("https://www.moi.go.th").as_deref(),
            Some("https://www.moi.go.th/")
        );
        for bad in [
            "http://www.moi.go.th/law",
            "https://example.com/law",
            "https://www.moi.go.th/law#page=2",
            "https://user@www.moi.go.th/law",
            "https://www.moi.go.th:8443/law",
            "https://www.moi.go.th./law",
            "https://www.moi.go.th/la w",
            "https://.go.th/law",
            "",
        ] {
            assert!(checked_official_url(bad).is_none(), "{bad}");
        }
        assert!(checked_source_title("ab").is_none());
        assert_eq!(checked_source_title(" abc ").as_deref(), Some("abc"));
        assert!(checked_source_title(&"x".repeat(301)).is_none());
        let first = law_source_key(
            "rule1",
            3,
            "Labour Act official text",
            "https://www.moi.go.th/law",
            "Official gazette source",
            "0123456789abcdef0123456789abcdef",
        )
        .expect("first key");
        let second = law_source_key(
            "rule1",
            3,
            "Labour Act official text",
            "https://www.moi.go.th/law",
            "Official gazette source",
            "fedcba9876543210fedcba9876543210",
        )
        .expect("second key");
        assert_ne!(first, second);
        assert!(valid_command_key(&first));
        assert!(law_source_key("rule1", 3, "t", "u", "r", "short").is_none());
    }

    #[test]
    fn http_law_source_exact_request_and_receipt() {
        let key = held_law_source_key();
        let body = format!(
            "{{\"data\":{{\"id\":\"rule1\",\"evidenceId\":\"{key}\",\"version\":4,\"state\":\"pending\"}}}}"
        );
        let rec = Rec::new(200, &body);
        let http = HttpLegalPort::new("http://127.0.0.1:4100", "acme", vec![], rec.clone());
        let done = run(law_source_post(&http, &key)).expect("register source");
        assert_eq!(done.id, "rule1");
        assert_eq!(done.evidence_id, key);
        assert_eq!(done.version, 4);
        assert_eq!(done.state, "pending");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0]
            .1
            .ends_with("/legal/law-corpus/commands"));
        assert!(calls[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && value == &key));
        assert!(calls[0].3.contains("\"action\":\"law.source.register\""));
        assert!(calls[0].3.contains("\"id\":\"rule1\""));
        assert!(calls[0].3.contains("\"expectedVersion\":3"));
        assert!(calls[0].3.contains("\"sourceUrl\":\"https://www.moi.go.th/law\""));
        assert!(calls[0].3.contains("\"title\":\"Labour Act official text\""));
    }

    #[test]
    fn http_law_source_exact_validation_and_replay() {
        let key = held_law_source_key();
        let body = format!(
            "{{\"data\":{{\"id\":\"rule1\",\"evidenceId\":\"{key}\",\"version\":4,\"state\":\"pending\"}}}}"
        );
        let rec = Rec::new(200, &body);
        let http = HttpLegalPort::new("http://127.0.0.1:4100", "acme", vec![], rec.clone());
        let err = run(http.register_law_source_exact(
            "rule1",
            "ab",
            "https://www.moi.go.th/law",
            "Official gazette source",
            3,
            "active",
            &key,
        ))
        .expect_err("short title");
        assert_eq!(
            err,
            LegalError::Invalid("name the official source in 3 to 300 characters".into())
        );
        let err = run(http.register_law_source_exact(
            "rule1",
            "Labour Act official text",
            "https://example.com/law",
            "Official gazette source",
            3,
            "active",
            &key,
        ))
        .expect_err("unofficial url");
        assert_eq!(
            err,
            LegalError::Invalid(
                "use an official Thai government HTTPS source without credentials, a port or a fragment"
                    .into()
            )
        );
        let err = run(http.register_law_source_exact(
            "rule1",
            "Labour Act official text",
            "https://www.moi.go.th/law",
            "no",
            3,
            "active",
            &key,
        ))
        .expect_err("short reason");
        assert_eq!(
            err,
            LegalError::Invalid("record a reason between 3 and 4000 characters".into())
        );
        let err = run(http.register_law_source_exact(
            "rule1",
            "Labour Act official text",
            "https://www.moi.go.th/law",
            "Official gazette source",
            3,
            "active",
            "bad key!",
        ))
        .expect_err("bad key");
        assert_eq!(err, LegalError::Unavailable(KEY_UNAVAILABLE.into()));
        let err = run(http.register_law_source_exact(
            "rule1",
            "Labour Act official text",
            "https://www.moi.go.th/law",
            "Official gazette source",
            0,
            "active",
            &key,
        ))
        .expect_err("bad version");
        assert_eq!(
            err,
            LegalError::Invalid("check this record before trying again".into())
        );
        assert!(rec.calls().is_empty());
        let first = run(law_source_post(&http, &key)).expect("first register");
        let second = run(law_source_post(&http, &key)).expect("replay register");
        assert_eq!(first, second);
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].3, calls[1].3);
        assert_eq!(calls[0].2, calls[1].2);
    }

    #[test]
    fn http_law_source_exact_unexpected_denied_and_conflict() {
        let key = held_law_source_key();
        let wrong = Rec::new(
            200,
            "{\"data\":{\"id\":\"rule1\",\"evidenceId\":\"other\",\"version\":4,\"state\":\"pending\"}}",
        );
        let http = HttpLegalPort::new("http://127.0.0.1:4100", "acme", vec![], wrong);
        let err = run(law_source_post(&http, &key)).expect_err("wrong evidence");
        assert_eq!(
            err,
            LegalError::Unavailable("unexpected Legal law source response".into())
        );
        assert_eq!(key.len(), 72);
        let denied = Rec::new(
            403,
            "{\"error\":{\"code\":\"PERMISSION_REQUIRED\",\"message\":\"Your selected role cannot run this Legal law command.\"}}",
        );
        let http = HttpLegalPort::new("http://127.0.0.1:4100", "acme", vec![], denied);
        let err = run(law_source_post(&http, &key)).expect_err("denied role");
        assert_eq!(
            err,
            LegalError::Invalid(
                "Your selected role cannot run this Legal law command.".into()
            )
        );
        let conflict = Rec::new(
            409,
            "{\"error\":{\"code\":\"LEGAL_VERSION_CONFLICT\",\"message\":\"The record changed. Refresh first.\"}}",
        );
        let http = HttpLegalPort::new("http://127.0.0.1:4100", "acme", vec![], conflict);
        let err = run(law_source_post(&http, &key)).expect_err("stale version");
        assert_eq!(
            err,
            LegalError::Conflict("The record changed. Refresh first.".into())
        );
    }

    #[test]
    fn http_law_source_kind_round_trip_and_edit_gate() {
        let echo = LawEcho::new(&rule_facts_body(true));
        let http = HttpLegalPort::new("http://127.0.0.1:4100", "acme", vec![], echo.clone());
        let done = run(http.register_law_source_kind(
            "rule1",
            "Labour Act official text",
            "https://www.moi.go.th/law",
            "Official gazette source",
        ))
        .expect("kind register");
        assert_eq!(done.version, 4);
        assert_eq!(done.state, "pending");
        assert!(!done.evidence_id.is_empty());
        let calls = echo.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.ends_with("/legal/records/rule1"));
        assert_eq!(calls[1].0, "POST");
        assert!(calls[1].3.contains("\"expectedVersion\":3"));
        let echo = LawEcho::new(&rule_facts_body(false));
        let http = HttpLegalPort::new("http://127.0.0.1:4100", "acme", vec![], echo.clone());
        let err = run(http.register_law_source_kind(
            "rule1",
            "Labour Act official text",
            "https://www.moi.go.th/law",
            "Official gazette source",
        ))
        .expect_err("cannot edit gate");
        assert_eq!(
            err,
            LegalError::Invalid("your role cannot register a law source for this rule".into())
        );
        assert_eq!(echo.calls().len(), 1);
    }

    fn law_import() -> LawRevisionImport {
        LawRevisionImport {
            source_id: "src1".to_owned(),
            document_id: "doc1".to_owned(),
            extraction_method: "manual".to_owned(),
            inspection_id: None,
            revision_label: "2026 amendment".to_owned(),
            published_on: "2026-01-15".to_owned(),
            effective_from: "2026-04-01".to_owned(),
            effective_until: None,
            chunks: vec![LawChunk {
                page: 1,
                page_mapping: true,
                section: "Section 1".to_owned(),
                text: "Official passage text".to_owned(),
            }],
            reason: "Transcribed from gazette".to_owned(),
        }
    }

    #[test]
    fn law_decide_keys_and_bounds() {
        let nonce = "0123456789abcdef0123456789abcdef";
        let a = law_revision_approve_key("rule1", 3, "rev1", 2, "Verified original", nonce).unwrap();
        let b = law_revision_approve_key(
            "rule1",
            3,
            "rev1",
            2,
            "Verified original",
            "fedcba9876543210fedcba9876543210",
        )
        .unwrap();
        assert_ne!(a, b);
        assert!(law_revision_approve_key("rule1", 3, "rev1", 2, "Verified", "short").is_none());
        assert!(law_revision_approve_key("rule1", 3, "rev1", 0, "Verified", nonce).is_none());
        assert!(law_revision_retire_key("rule1", 3, "rev1", 1, "Superseded", nonce).is_some());
        assert!(law_applicability_approve_key("rule1", 3, "app1", 1, "Confirmed", nonce).is_some());
        assert!(law_applicability_approve_key("rule1", 3, "app1", 0, "Confirmed", nonce).is_none());
        assert!(law_applicability_propose_key(
            "rule1",
            3,
            "rev1",
            true,
            "Applies because the company operates in Thailand",
            "Assessed scope",
            nonce,
        )
        .is_some());
        assert!(checked_basis("short").is_none());
        assert!(checked_basis("Applies because the company operates in Thailand").is_some());
        assert!(checked_law_chunks(&[]).is_none());
        assert!(checked_law_chunks(&law_import().chunks).is_some());
        let mut bad = law_import();
        bad.chunks[0].page = 0;
        assert!(checked_law_chunks(&bad.chunks).is_none());
        let mut bad = law_import();
        bad.effective_until = Some("2026-01-01".to_owned());
        assert!(checked_law_import(&bad).is_none());
        let mut bad = law_import();
        bad.extraction_method = "ocr".to_owned();
        assert!(checked_law_import(&bad).is_none());
        assert!(checked_law_import(&law_import()).is_some());
    }

    #[test]
    fn http_law_exact_requests_and_receipts() {
        let nonce = "0123456789abcdef0123456789abcdef";
        let approve_key =
            law_revision_approve_key("rule1", 3, "rev1", 2, "Verified original", nonce).unwrap();
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"rule1","version":4,"state":"approved","evidenceId":"rev1"}}"#,
        );
        let done = run(port(rec.clone()).approve_law_revision_exact(
            "rule1",
            "rev1",
            2,
            "Verified original",
            3,
            "active",
            &approve_key,
        ))
        .expect("approve exact");
        assert_eq!(done.state, "approved");
        assert_eq!(done.evidence_id, "rev1");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.ends_with("/legal/law-corpus/commands"));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "law.revision.approve");
        assert_eq!(sent["revisionId"], "rev1");
        assert_eq!(sent["revisionVersion"], 2);
        assert_eq!(sent["originalVerified"], true);
        assert_eq!(sent["datesVerified"], true);
        assert_eq!(sent["textVerified"], true);

        let retire_key =
            law_revision_retire_key("rule1", 3, "rev1", 2, "Superseded text", nonce).unwrap();
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"rule1","version":4,"state":"retired","evidenceId":"rev1"}}"#,
        );
        let done = run(port(rec.clone()).retire_law_revision_exact(
            "rule1",
            "rev1",
            2,
            "Superseded text",
            3,
            "active",
            &retire_key,
        ))
        .expect("retire exact");
        assert_eq!(done.state, "retired");

        let propose_key = law_applicability_propose_key(
            "rule1",
            3,
            "rev1",
            true,
            "Applies because the company operates in Thailand",
            "Assessed scope",
            nonce,
        )
        .unwrap();
        let propose_body = format!(
            r#"{{"data":{{"id":"rule1","version":4,"state":"pending","evidenceId":"{}"}}}}"#,
            propose_key
        );
        let rec = Rec::new(200, &propose_body);
        let done = run(port(rec).propose_applicability_exact(
            "rule1",
            "rev1",
            true,
            "Applies because the company operates in Thailand",
            "Assessed scope",
            3,
            "active",
            &propose_key,
        ))
        .expect("propose exact");
        assert_eq!(done.evidence_id, propose_key);

        let app_key =
            law_applicability_approve_key("rule1", 3, "app1", 1, "Confirmed scope", nonce).unwrap();
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"rule1","version":4,"state":"approved","evidenceId":"app1"}}"#,
        );
        let done = run(port(rec).approve_applicability_exact(
            "rule1",
            "app1",
            1,
            "Confirmed scope",
            3,
            "active",
            &app_key,
        ))
        .expect("applicability approve exact");
        assert_eq!(done.evidence_id, "app1");

        let import_key = law_revision_import_key("rule1", 3, &law_import(), nonce).unwrap();
        let import_body = format!(
            r#"{{"data":{{"id":"rule1","version":4,"state":"pending","evidenceId":"{}"}}}}"#,
            import_key
        );
        let rec = Rec::new(200, &import_body);
        let done = run(port(rec.clone()).import_law_revision_exact(
            "rule1",
            &law_import(),
            3,
            "active",
            &import_key,
        ))
        .expect("import exact");
        assert_eq!(done.evidence_id, import_key);
        let calls = rec.calls();
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "law.revision.import");
        assert_eq!(sent["sourceId"], "src1");
        assert_eq!(sent["documentId"], "doc1");
        assert_eq!(sent["chunks"][0]["page"], 1);
        assert!(sent.get("effectiveUntil").is_none());
    }

    #[test]
    fn http_law_exact_validation_and_unexpected_receipt() {
        let rec = Rec::new(200, "{}");
        let stale = port(rec.clone());
        let good_key = law_revision_approve_key(
            "rule1",
            3,
            "rev1",
            2,
            "Verified original",
            "0123456789abcdef0123456789abcdef",
        )
        .unwrap();
        assert!(matches!(
            run(stale.approve_law_revision_exact(
                "rule1",
                "rev1",
                2,
                "Verified original",
                0,
                "active",
                &good_key,
            )),
            Err(LegalError::Invalid(_))
        ));
        assert!(matches!(
            run(stale.approve_law_revision_exact("rule1", "rev1", 2, "x", 3, "active", &good_key)),
            Err(LegalError::Invalid(_))
        ));
        assert!(matches!(
            run(stale.approve_law_revision_exact(
                "rule1",
                "rev1",
                2,
                "Verified original",
                3,
                "active",
                "held",
            )),
            Err(LegalError::Unavailable(_))
        ));
        assert!(rec.calls().is_empty());

        let nonce = "0123456789abcdef0123456789abcdef";
        let key =
            law_revision_approve_key("rule1", 3, "rev1", 2, "Verified original", nonce).unwrap();
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"rule1","version":9,"state":"approved","evidenceId":"rev1"}}"#,
        );
        assert!(matches!(
            run(port(rec).approve_law_revision_exact(
                "rule1",
                "rev1",
                2,
                "Verified original",
                3,
                "active",
                &key,
            )),
            Err(LegalError::Unavailable(_))
        ));
    }

    #[test]
    fn mock_default_law_decide_fails_closed() {
        struct Stub;
        impl LegalPort for Stub {
            fn list_kind<'a>(&'a self, _kind: &'a str, _page: i64) -> Fut<'a, RecordPage> {
                Box::pin(async move { Err(LegalError::Unavailable("stub".into())) })
            }
            fn get_kind<'a>(
                &'a self,
                _kind: &'a str,
                _id: &'a str,
            ) -> Fut<'a, Option<LegalDetail>> {
                Box::pin(async move { Ok(None) })
            }
        }
        let stub = Stub;
        assert!(matches!(
            run(stub.approve_law_revision_kind("rule1", "rev1", 2, "Verified original")),
            Err(LegalError::Invalid(_))
        ));
        assert!(matches!(
            run(stub.retire_law_revision_kind("rule1", "rev1", 2, "Superseded text")),
            Err(LegalError::Invalid(_))
        ));
        assert!(matches!(
            run(stub.import_law_revision_kind("rule1", &law_import())),
            Err(LegalError::Invalid(_))
        ));
        assert!(matches!(
            run(stub.propose_applicability_kind(
                "rule1",
                "rev1",
                true,
                "Applies because the company operates in Thailand",
                "Assessed scope",
            )),
            Err(LegalError::Invalid(_))
        ));
        assert!(matches!(
            run(stub.approve_applicability_kind("rule1", "app1", 1, "Confirmed scope")),
            Err(LegalError::Invalid(_))
        ));
    }

    #[test]
    fn mock_default_law_source_registration_fails_closed() {
        struct Stub;
        impl LegalPort for Stub {
            fn list_kind<'a>(&'a self, _kind: &'a str, _page: i64) -> Fut<'a, RecordPage> {
                Box::pin(async move { Err(LegalError::Unavailable("stub".into())) })
            }
            fn get_kind<'a>(
                &'a self,
                _kind: &'a str,
                _id: &'a str,
            ) -> Fut<'a, Option<LegalDetail>> {
                Box::pin(async move { Ok(None) })
            }
        }
        let stub = Stub;
        let err = run(stub.register_law_source_kind(
            "rule1",
            "Labour Act official text",
            "https://www.moi.go.th/law",
            "Official gazette source",
        ))
        .expect_err("default register");
        assert_eq!(
            err,
            LegalError::Invalid("legal law source registration is unavailable".into())
        );
        let err = run(stub.register_law_source_exact(
            "rule1",
            "Labour Act official text",
            "https://www.moi.go.th/law",
            "Official gazette source",
            3,
            "active",
            "held",
        ))
        .expect_err("default exact register");
        assert_eq!(
            err,
            LegalError::Invalid("legal law source registration is unavailable".into())
        );
    }

    fn knowledge_import() -> KnowledgeImport {
        KnowledgeImport {
            document_id: "doc1".to_owned(),
            extraction_method: "manual".to_owned(),
            inspection_id: None,
            chunks: vec![LawChunk {
                page: 2,
                page_mapping: true,
                section: "Clause 4".to_owned(),
                text: "Reviewed passage text".to_owned(),
            }],
            reason: "Transcribed from signed original".to_owned(),
        }
    }

    #[test]
    fn knowledge_keys_and_bounds() {
        let nonce = "0123456789abcdef0123456789abcdef";
        let a = knowledge_import_key("c1", 3, &knowledge_import(), nonce).unwrap();
        let b = knowledge_import_key(
            "c1",
            3,
            &knowledge_import(),
            "fedcba9876543210fedcba9876543210",
        )
        .unwrap();
        assert_ne!(a, b);
        assert!(knowledge_import_key("c1", 3, &knowledge_import(), "short").is_none());
        let mut ocr = knowledge_import();
        ocr.extraction_method = "ocr".to_owned();
        assert!(checked_knowledge_import(&ocr).is_none());
        ocr.inspection_id = Some("insp1".to_owned());
        assert!(checked_knowledge_import(&ocr).is_some());
        let mut bad = knowledge_import();
        bad.document_id = "  ".to_owned();
        assert!(checked_knowledge_import(&bad).is_none());
        assert!(checked_knowledge_import(&knowledge_import()).is_some());
        assert!(text_review_approve_key("c1", 3, "rev1", 1, "Checked text", nonce).is_some());
        assert!(text_review_approve_key("c1", 3, "rev1", 0, "Checked text", nonce).is_none());
        assert!(text_review_approve_key("c1", 3, "rev1", 1, "Checked", "short").is_none());
    }

    #[test]
    fn http_knowledge_exact_requests_and_receipts() {
        let nonce = "0123456789abcdef0123456789abcdef";
        let import_key = knowledge_import_key("c1", 3, &knowledge_import(), nonce).unwrap();
        let import_body = format!(
            r#"{{"data":{{"id":"c1","version":4,"state":"pending","evidenceId":"{}"}}}}"#,
            import_key
        );
        let rec = Rec::new(200, &import_body);
        let done = run(port(rec.clone()).import_knowledge_exact(
            "contract",
            "c1",
            &knowledge_import(),
            3,
            "active",
            &import_key,
        ))
        .expect("import exact");
        assert_eq!(done.state, "pending");
        assert_eq!(done.evidence_id, import_key);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.ends_with("/legal/law-corpus/commands"));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "knowledge.document.import");
        assert_eq!(sent["id"], "c1");
        assert_eq!(sent["documentId"], "doc1");
        assert_eq!(sent["chunks"][0]["page"], 2);
        assert!(sent.get("sourceId").is_none());
        assert!(sent.get("inspectionId").is_none());

        let approve_key =
            text_review_approve_key("c1", 3, "rev1", 1, "Checked against original", nonce).unwrap();
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"c1","version":4,"state":"approved","evidenceId":"rev1"}}"#,
        );
        let done = run(port(rec.clone()).approve_text_review_exact(
            "contract",
            "c1",
            "rev1",
            1,
            "Checked against original",
            3,
            "active",
            &approve_key,
        ))
        .expect("approve exact");
        assert_eq!(done.state, "approved");
        assert_eq!(done.evidence_id, "rev1");
        let sent: Value = serde_json::from_str(&rec.calls()[0].3).expect("sent json");
        assert_eq!(sent["action"], "knowledge.document.approve");
        assert_eq!(sent["textReviewId"], "rev1");
        assert_eq!(sent["textReviewVersion"], 1);
        assert_eq!(sent["textVerified"], true);
        assert!(sent.get("originalVerified").is_none());
    }

    #[test]
    fn http_knowledge_validation_rule_gate_and_reviews_parse() {
        let rec = Rec::new(200, "{}");
        let stale = port(rec.clone());
        let nonce = "0123456789abcdef0123456789abcdef";
        let key = text_review_approve_key("c1", 3, "rev1", 1, "Checked text", nonce).unwrap();
        assert!(matches!(
            run(stale.import_knowledge_kind("rule", "rule1", &knowledge_import())),
            Err(LegalError::Invalid(_))
        ));
        assert_eq!(
            run(stale.approve_text_review_kind("rule", "rule1", "rev1", 1, "Checked text"))
                .expect_err("rule approve gate"),
            LegalError::Invalid("use the law corpus for a jurisdiction rule".into())
        );
        assert!(matches!(
            run(stale.approve_text_review_exact(
                "contract",
                "c1",
                "rev1",
                1,
                "Checked text",
                0,
                "active",
                &key,
            )),
            Err(LegalError::Invalid(_))
        ));
        assert_eq!(
            run(stale.approve_text_review_exact(
                "contract",
                "c1",
                "rev1",
                1,
                "Checked text",
                3,
                "active",
                "held",
            ))
            .expect_err("bad key"),
            LegalError::Unavailable(KEY_UNAVAILABLE.into())
        );
        assert!(matches!(
            run(stale.approve_text_review_exact(
                "contract",
                "c1",
                "rev1",
                1,
                "no",
                3,
                "active",
                &key,
            )),
            Err(LegalError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());

        let body = r#"{"textReviews":[{"id":"rev1","item_id":"c1","document_id":"doc1","extraction_method":"manual","state":"pending","version":1,"record_title":"MSA Acme"}],"notice":"n","sources":[],"revisions":[],"applicability":[],"checks":[],"chunks":[],"impacts":[]}"#;
        let echo = LawEcho::new(body);
        let http = HttpLegalPort::new("http://127.0.0.1:4100", "acme", vec![], echo.clone());
        let reviews = run(http.reviews_kind("contract", "c1")).expect("reviews");
        assert_eq!(reviews.len(), 1);
        assert_eq!(reviews[0].id, "rev1");
        assert_eq!(reviews[0].state, "pending");
        assert_eq!(reviews[0].record_title, "MSA Acme");
        assert!(echo.calls()[0].1.ends_with("/legal/laws?ruleId=c1"));

        let wrong = LawEcho::new(
            r#"{"textReviews":[{"id":"rev1","item_id":"other","document_id":"doc1","extraction_method":"manual","state":"pending","version":1,"record_title":"Other"}]}"#,
        );
        let http = HttpLegalPort::new("http://127.0.0.1:4100", "acme", vec![], wrong);
        assert!(matches!(
            run(http.reviews_kind("contract", "c1")),
            Err(LegalError::Unavailable(_))
        ));
        let echo = LawEcho::new("{}");
        let http = HttpLegalPort::new("http://127.0.0.1:4100", "acme", vec![], echo.clone());
        assert!(matches!(
            run(http.reviews_kind("bogus", "c1")),
            Err(LegalError::Invalid(_))
        ));
        assert!(echo.calls().is_empty());
    }

    #[test]
    fn http_knowledge_kind_round_trips_and_gates() {
        #[derive(Clone)]
        struct Echo {
            log: Arc<Mutex<Vec<(String, String, String)>>>,
            can_edit: bool,
        }
        impl Transport for Echo {
            fn get(&self, url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
                self.log.lock().expect("log lock").push((
                    "GET".to_owned(),
                    url.to_owned(),
                    String::new(),
                ));
                Ok(TransportResponse {
                    status: 200,
                    body: format!(
                        "{{\"data\":{{\"item\":{{\"id\":\"c1\",\"kind\":\"contract\",\"title\":\"MSA Acme\",\"description\":\"d\",\"classification\":\"confidential\",\"jurisdiction\":\"TH\",\"priority\":\"high\",\"due_date\":\"2026-01-31\",\"owner_id\":\"u1\",\"state\":\"active\",\"version\":3}},\"can_edit\":{},\"can_hold\":false}},\"context\":{{}}}}",
                        self.can_edit
                    ),
                })
            }
            fn post(
                &self,
                url: &str,
                headers: &[(String, String)],
                body: &str,
            ) -> Result<TransportResponse, String> {
                self.log.lock().expect("log lock").push((
                    "POST".to_owned(),
                    url.to_owned(),
                    body.to_owned(),
                ));
                if body.contains("knowledge.document.approve") {
                    return Ok(TransportResponse {
                        status: 200,
                        body: r#"{"data":{"id":"c1","version":4,"state":"approved","evidenceId":"rev1"}}"#
                            .to_owned(),
                    });
                }
                let key = headers
                    .iter()
                    .find(|(name, _)| name == "idempotency-key")
                    .map(|(_, value)| value.clone())
                    .unwrap_or_default();
                Ok(TransportResponse {
                    status: 200,
                    body: format!(
                        "{{\"data\":{{\"id\":\"c1\",\"evidenceId\":\"{key}\",\"version\":4,\"state\":\"pending\"}}}}"
                    ),
                })
            }
            fn patch(
                &self,
                _url: &str,
                _headers: &[(String, String)],
                _body: &str,
            ) -> Result<TransportResponse, String> {
                Err("knowledge does not patch".to_owned())
            }
        }
        let echo = Echo {
            log: Arc::new(Mutex::new(Vec::new())),
            can_edit: true,
        };
        let http = HttpLegalPort::new("http://127.0.0.1:4100", "acme", vec![], echo.clone());
        let done = run(http.import_knowledge_kind("contract", "c1", &knowledge_import()))
            .expect("kind import");
        assert_eq!(done.state, "pending");
        let done = run(http.approve_text_review_kind(
            "contract",
            "c1",
            "rev1",
            1,
            "Checked against original",
        ))
        .expect("kind approve");
        assert_eq!(done.state, "approved");
        assert_eq!(done.evidence_id, "rev1");
        let calls = echo.log.lock().expect("log lock").clone();
        assert_eq!(calls.len(), 4);
        assert!(calls[0].1.ends_with("/legal/records/c1"));
        assert!(calls[1].1.ends_with("/legal/law-corpus/commands"));

        let denied = Echo {
            log: Arc::new(Mutex::new(Vec::new())),
            can_edit: false,
        };
        let http = HttpLegalPort::new("http://127.0.0.1:4100", "acme", vec![], denied.clone());
        assert_eq!(
            run(http.import_knowledge_kind("contract", "c1", &knowledge_import()))
                .expect_err("cannot edit gate"),
            LegalError::Invalid("your role cannot import document text for this record".into())
        );
        assert_eq!(denied.log.lock().expect("log lock").len(), 1);
    }

    #[test]
    fn mock_default_knowledge_fails_closed() {
        struct Stub;
        impl LegalPort for Stub {
            fn list_kind<'a>(&'a self, _kind: &'a str, _page: i64) -> Fut<'a, RecordPage> {
                Box::pin(async move { Err(LegalError::Unavailable("stub".into())) })
            }
            fn get_kind<'a>(
                &'a self,
                _kind: &'a str,
                _id: &'a str,
            ) -> Fut<'a, Option<LegalDetail>> {
                Box::pin(async move { Ok(None) })
            }
        }
        let stub = Stub;
        assert!(matches!(
            run(stub.reviews_kind("contract", "c1")),
            Err(LegalError::Invalid(_))
        ));
        assert!(matches!(
            run(stub.import_knowledge_kind("contract", "c1", &knowledge_import())),
            Err(LegalError::Invalid(_))
        ));
        assert!(matches!(
            run(stub.approve_text_review_kind("contract", "c1", "rev1", 1, "Checked text")),
            Err(LegalError::Invalid(_))
        ));
    }

    #[derive(Clone)]
    struct FeatEcho {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        get_body: Arc<String>,
    }

    impl FeatEcho {
        fn new(get_body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                get_body: Arc::new(get_body.to_owned()),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for FeatEcho {
        fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                String::new(),
            ));
            Ok(TransportResponse {
                status: 200,
                body: (*self.get_body).clone(),
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "POST".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            Ok(TransportResponse {
                status: 200,
                body: "{\"data\":{\"id\":\"m1\",\"version\":4}}".to_owned(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("features do not patch".to_owned())
        }
    }

    fn feat_data(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    fn feat_nonce() -> String {
        "a".repeat(32)
    }

    #[test]
    fn feature_specs_cover_kinds_states_and_editable() {
        let matter: Vec<&str> = feature_categories("matter")
            .iter()
            .map(|spec| spec.category)
            .collect();
        assert_eq!(matter, vec!["case_event", "schedule", "custody"]);
        assert!(feature_categories("template").is_empty());
        let request: Vec<&str> = feature_categories("request")
            .iter()
            .map(|spec| spec.category)
            .collect();
        assert_eq!(request, vec!["custody", "intake"]);
        assert_eq!(FEATURE_SPECS.len(), 10);
        assert_eq!(
            feature_next_states("intake", "requested"),
            ["responded", "cancelled"]
        );
        assert!(feature_editable_state("pending"));
        assert!(!feature_editable_state("acknowledged"));
        for spec in &FEATURE_SPECS {
            assert!(
                spec.states.iter().any(|(name, _)| *name == spec.initial),
                "{} initial state",
                spec.category
            );
        }
    }

    #[test]
    fn checked_feature_data_matches_server_rules() {
        assert!(checked_feature_data("intake", &feat_data(&[("question", "Q?")])).is_some());
        assert!(checked_feature_data("intake", &feat_data(&[])).is_none());
        assert!(
            checked_feature_data("intake", &feat_data(&[("question", "Q?"), ("bogus", "x")]))
                .is_none()
        );
        assert!(
            checked_feature_data(
                "counsel_entry",
                &feat_data(&[("entryType", "time"), ("description", "d"), ("amount", "12.5")])
            )
            .is_none()
        );
        assert!(
            checked_feature_data(
                "counsel_entry",
                &feat_data(&[("entryType", "time"), ("description", "d"), ("amount", "1250")])
            )
            .is_some()
        );
        assert!(
            checked_feature_data(
                "case_event",
                &feat_data(&[("eventType", "party"), ("authority", "a"), ("details", "d")])
            )
            .is_none()
        );
        assert!(
            checked_feature_data(
                "privacy_case",
                &feat_data(&[("caseType", "breach"), ("basis", "b"), ("scope", "s")])
            )
            .is_none()
        );
        assert!(
            checked_feature_data(
                "privacy_case",
                &feat_data(&[
                    ("caseType", "breach"),
                    ("basis", "b"),
                    ("scope", "s"),
                    ("knownAt", "2026-01-01T00:00:00Z"),
                ])
            )
            .is_some()
        );
        assert!(
            checked_feature_data(
                "privacy_case",
                &feat_data(&[
                    ("caseType", "breach"),
                    ("basis", "b"),
                    ("scope", "s"),
                    ("knownAt", "2026-01-01"),
                ])
            )
            .is_none()
        );
    }

    #[test]
    fn privacy_decision_error_matches_server_gate() {
        let mut data = feat_data(&[
            ("caseType", "subject_request"),
            ("basis", "b"),
            ("scope", "s"),
            ("assessment", "done"),
        ]);
        assert!(privacy_decision_error(&data, "assessed").is_some());
        data.insert("identityVerification".into(), "verified".into());
        data.insert("thirdPartyData".into(), "none".into());
        assert_eq!(privacy_decision_error(&data, "assessed"), None);
        assert!(privacy_decision_error(&data, "review").is_some());
        data.insert("responseDecision".into(), "provide".into());
        assert_eq!(privacy_decision_error(&data, "review"), None);
        assert!(privacy_decision_error(&data, "closed").is_some());
    }

    #[test]
    fn feature_groups_parse_rows_and_url() {
        let body = "[{\"category\":\"intake\",\"total\":1,\"page\":1,\"rows\":[{\"id\":\"f1\",\"title\":\"Invoice copy\",\"owner_id\":\"u1\",\"due_date\":null,\"state\":\"requested\",\"version\":2,\"data\":{\"question\":\"Send the invoice?\"},\"created_by\":\"u1\",\"updated_by\":\"u2\"}]}]";
        let echo = FeatEcho::new(body);
        let http = HttpLegalPort::new("http://127.0.0.1:4100", "acme", Vec::new(), echo.clone());
        let groups = run(http.feature_groups_kind("request", "r1", "intake", 1, "")).expect("groups");
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].total, 1);
        assert_eq!(groups[0].rows[0].data["question"], "Send the invoice?");
        assert_eq!(groups[0].rows[0].version, 2);
        let calls = echo.calls();
        assert!(calls[0].1.ends_with("/legal/features/r1?category=intake&page=1&search="));
        let wrong = FeatEcho::new(
            "[{\"category\":\"custody\",\"total\":0,\"page\":1,\"rows\":[]}]",
        );
        let http = HttpLegalPort::new("http://127.0.0.1:4100", "acme", Vec::new(), wrong);
        assert!(matches!(
            run(http.feature_groups_kind("request", "r1", "intake", 1, "")),
            Err(LegalError::Unavailable(_))
        ));
    }

    #[test]
    fn feature_create_exact_posts_command_with_key() {
        let rec = Rec::new(200, "{\"data\":{\"id\":\"m1\",\"version\":4}}");
        let http = HttpLegalPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let data = feat_data(&[
            ("eventType", "hearing"),
            ("authority", "Court"),
            ("details", "Bring the bundle"),
        ]);
        let key = feature_create_key(
            "m1",
            3,
            "case_event",
            "Hearing next week",
            "u1",
            "2026-02-01",
            &data,
            &feat_nonce(),
        )
        .expect("key");
        let receipt = run(http.feature_create_exact(
            "matter",
            "m1",
            "case_event",
            "Hearing next week",
            "u1",
            "2026-02-01",
            &data,
            3,
            "draft",
            &key,
        ))
        .expect("create");
        assert_eq!(receipt.version, 4);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.ends_with("/legal/feature/commands"));
        assert!(calls[0].3.contains("\"feature.create\""));
        assert!(calls[0].3.contains("\"category\":\"case_event\""));
        assert!(calls[0].2.iter().any(|(name, value)| name == "idempotency-key" && value == &key));
    }

    #[test]
    fn feature_commands_reject_wrong_kind_and_incomplete_data() {
        let rec = Rec::new(200, "{\"data\":{\"id\":\"m1\",\"version\":4}}");
        let http = HttpLegalPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let key = feature_create_key(
            "m1",
            3,
            "intake",
            "A question",
            "u1",
            "",
            &feat_data(&[("question", "Q?")]),
            &feat_nonce(),
        )
        .expect("key");
        assert!(matches!(
            run(http.feature_create_exact(
                "matter",
                "m1",
                "intake",
                "A question",
                "u1",
                "",
                &feat_data(&[("question", "Q?")]),
                3,
                "draft",
                &key,
            )),
            Err(LegalError::Invalid(_))
        ));
        assert_eq!(rec.calls().len(), 0);
    }

    #[test]
    fn feature_transition_gates_evidence_and_privacy() {
        let echo = FeatEcho::new("[]");
        let http = HttpLegalPort::new("http://127.0.0.1:4100", "acme", Vec::new(), echo.clone());
        let key = feature_transition_key(
            "m1",
            3,
            "case_event",
            "f1",
            2,
            "review",
            &feat_data(&[
                ("eventType", "hearing"),
                ("authority", "Court"),
                ("details", "Bundle"),
            ]),
            "Ready for review",
            &feat_nonce(),
        )
        .expect("key");
        assert!(matches!(
            run(http.feature_transition_exact(
                "matter",
                "m1",
                "case_event",
                "f1",
                2,
                "review",
                &feat_data(&[
                    ("eventType", "hearing"),
                    ("authority", "Court"),
                    ("details", "Bundle"),
                ]),
                "Ready for review",
                3,
                "draft",
                &key,
            )),
            Err(LegalError::Invalid(_))
        ));
        assert_eq!(echo.calls().len(), 0);
        let ready = run(http.feature_transition_exact(
            "matter",
            "m1",
            "case_event",
            "f1",
            2,
            "review",
            &feat_data(&[
                ("eventType", "hearing"),
                ("authority", "Court"),
                ("details", "Bundle"),
                ("evidence", "Filed receipt"),
            ]),
            "Ready for review",
            3,
            "draft",
            &key,
        ))
        .expect("transition");
        assert_eq!(ready.version, 4);
        assert!(echo.calls()[0].3.contains("\"feature.transition\""));
    }

    #[test]
    fn feature_update_exact_posts_command() {
        let rec = Rec::new(200, "{\"data\":{\"id\":\"m1\",\"version\":4}}");
        let http = HttpLegalPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let data = feat_data(&[("question", "Q?"), ("response", "Here it is")]);
        let key = feature_update_key(
            "m1",
            3,
            "intake",
            "f1",
            2,
            &data,
            "Added the response",
            &feat_nonce(),
        )
        .expect("key");
        let receipt = run(http.feature_update_exact(
            "request",
            "m1",
            "intake",
            "f1",
            2,
            &data,
            "Added the response",
            3,
            "draft",
            &key,
        ))
        .expect("update");
        assert_eq!(receipt.version, 4);
        let calls = rec.calls();
        assert!(calls[0].3.contains("\"feature.update\""));
        assert!(calls[0].3.contains("\"featureId\":\"f1\""));
    }

    #[test]
    fn mock_default_features_fail_closed() {
        struct Stub;
        impl LegalPort for Stub {
            fn list_kind<'a>(&'a self, _kind: &'a str, _page: i64) -> Fut<'a, RecordPage> {
                Box::pin(async move { Err(LegalError::Unavailable("stub".into())) })
            }
            fn get_kind<'a>(
                &'a self,
                _kind: &'a str,
                _id: &'a str,
            ) -> Fut<'a, Option<LegalDetail>> {
                Box::pin(async move { Ok(None) })
            }
        }
        let stub = Stub;
        assert!(matches!(
            run(stub.feature_groups_kind("matter", "m1", "case_event", 1, "")),
            Err(LegalError::Invalid(_))
        ));
        assert!(matches!(
            run(stub.feature_create_kind(
                "matter",
                "m1",
                "case_event",
                "Hearing",
                "u1",
                "",
                &BTreeMap::new(),
            )),
            Err(LegalError::Invalid(_))
        ));
    }
}

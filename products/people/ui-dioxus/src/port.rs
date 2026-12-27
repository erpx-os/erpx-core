use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::wire::{error_code, error_message, escape, public_headers, valid_command_key};
use erpx_client::{Context, ContextIdentity, Transport, TransportResponse};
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
    pub pay_group_id: String,
    pub period_start: String,
    pub period_end: String,
    pub pay_date: String,
    pub currency: String,
    pub state: String,
    pub net_minor: Option<i64>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunCreate {
    pub pay_group_id: String,
    pub country_pack_id: Option<String>,
    pub period_start: String,
    pub period_end: String,
    pub pay_date: String,
    pub currency: String,
    pub mode: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunCreated {
    pub id: String,
    pub status: String,
    pub mode: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunApprove {
    pub id: String,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunApproved {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunDetail {
    pub id: String,
    pub state: String,
    pub mode: String,
    pub version: i64,
    pub input_digest: Option<String>,
    pub submitted_by: Option<String>,
    pub approved_by: Option<String>,
    pub posted_by: Option<String>,
    pub adjustment_of_run_id: Option<String>,
    pub net_minor: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunCalculate {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunCalculated {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub gross_minor: i64,
    pub deductions_minor: i64,
    pub employer_minor: i64,
    pub net_minor: i64,
    pub headcount: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunSubmitReview {
    pub id: String,
    pub expected_version: i64,
    pub input_digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunSubmitted {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub submitted_by: String,
    pub input_digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunCancel {
    pub id: String,
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunCancelled {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub cancellation_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunPost {
    pub id: String,
    pub expected_version: i64,
    pub entry_date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunPosted {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub journal_id: String,
    pub net_payable_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunReadinessBlocker {
    pub code: String,
    pub message: String,
    pub href: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunReadiness {
    pub run_id: String,
    pub status: String,
    pub version: i64,
    pub input_digest: Option<String>,
    pub ready_to_calculate: bool,
    pub ready_to_submit: bool,
    pub ready_to_approve: bool,
    pub source_fresh: bool,
    pub blockers: Vec<RunReadinessBlocker>,
}

pub const CORRECTION_ACTIONS: [&str; 2] = ["approve", "reject"];
pub const CORRECTION_STATUSES: [&str; 4] = ["pending", "approved", "rejected", "cancelled"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunCorrection {
    pub id: String,
    pub run_id: String,
    pub status: String,
    pub version: i64,
    pub run_version: i64,
    pub run_revision: i64,
    pub reason: String,
    pub requested_by: String,
    pub reviewed_by: Option<String>,
    pub review_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunCorrectionView {
    pub run_id: String,
    pub run_state: String,
    pub run_version: i64,
    pub run_has_digest: bool,
    pub corrections: Vec<RunCorrection>,
    pub actor_id: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunCorrectionRequest {
    pub run_id: String,
    pub expected_version: i64,
    pub reason: String,
    pub attachment_set_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunCorrectionRequested {
    pub id: String,
    pub run_id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunCorrectionDecision {
    pub id: String,
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunCorrectionDecided {
    pub id: String,
    pub run_id: String,
    pub status: String,
    pub version: i64,
    pub run_status: String,
}

pub const PAYMENT_FORMATS: [&str; 2] = ["generic-csv", "iso20022"];
pub const PAYMENT_BATCH_STATUSES: [&str; 6] = [
    "draft",
    "approved",
    "exported",
    "partially_settled",
    "settled",
    "cancelled",
];
pub const PAYMENT_ITEM_STATUSES: [&str; 4] = ["outstanding", "confirmed", "failed", "settled"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentBatch {
    pub id: String,
    pub source_type: String,
    pub source_id: String,
    pub currency: String,
    pub status: String,
    pub format_code: String,
    pub file_key: Option<String>,
    pub file_checksum: Option<String>,
    pub total_minor: i64,
    pub version: i64,
    pub created_by: String,
    pub approved_by: Option<String>,
    pub exported_at: Option<i64>,
    pub bank_account_id: Option<String>,
    pub retry_requested_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentItem {
    pub id: String,
    pub batch_id: String,
    pub engagement_id: Option<String>,
    pub person_id: Option<String>,
    pub reference: String,
    pub payee_name: String,
    pub amount_minor: i64,
    pub currency: String,
    pub status: String,
    pub confirmation_ref: Option<String>,
    pub settled_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentBatchView {
    pub run_id: String,
    pub run_state: String,
    pub batch: Option<PaymentBatch>,
    pub items: Vec<PaymentItem>,
    pub actor_id: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentCreate {
    pub source_type: String,
    pub source_id: String,
    pub format_code: String,
    pub bank_account_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentCreated {
    pub id: String,
    pub status: String,
    pub total_minor: i64,
    pub item_count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentApprove {
    pub id: String,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentApproved {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentRetry {
    pub id: String,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentRetried {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub retry_items: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentExport {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentExported {
    pub id: String,
    pub status: String,
    pub file_key: String,
    pub checksum: String,
    pub item_count: i64,
    pub total_minor: i64,
    pub synthetic: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentConfirmRow {
    pub reference: String,
    pub status: String,
    pub confirmation_ref: Option<String>,
    pub bank_transaction_id: Option<String>,
    pub bank_version: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentConfirm {
    pub id: String,
    pub rows: Vec<PaymentConfirmRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentConfirmed {
    pub id: String,
    pub status: String,
    pub confirmed: i64,
    pub failed: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentImport {
    pub id: String,
    pub csv: String,
}

pub fn run_digest_ok(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonPage {
    pub items: Vec<Person>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunPage {
    pub items: Vec<Run>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeaveBalance {
    pub id: String,
    pub code: String,
    pub name: String,
    pub tracked: bool,
    pub available: f64,
    pub reserved: f64,
    pub used: f64,
    pub accrued: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeaveItem {
    pub id: String,
    pub number: String,
    pub start_date: String,
    pub end_date: Option<String>,
    pub units: Option<f64>,
    pub days: i64,
    pub state: String,
    pub leave_type_name: Option<String>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveHoliday {
    pub date: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeaveSummary {
    pub setup_required: bool,
    pub setup_message: Option<String>,
    pub policy_id: Option<String>,
    pub policy_name: String,
    pub policy_version: i64,
    pub balances: Vec<LeaveBalance>,
    pub upcoming: Vec<LeaveItem>,
    pub pending: Vec<LeaveItem>,
    pub history: Vec<LeaveItem>,
    pub holidays: Vec<LeaveHoliday>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeavePreviewRequest {
    pub leave_type_id: String,
    pub start_date: String,
    pub end_date: String,
    pub start_segment: String,
    pub end_segment: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeaveDay {
    pub date: String,
    pub segment: String,
    pub units: f64,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeaveAccount {
    pub year: i64,
    pub units: f64,
    pub available: f64,
    pub reserved: f64,
    pub used: f64,
    pub accrued: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveApprover {
    pub stage: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeavePreview {
    pub units: f64,
    pub days: Vec<LeaveDay>,
    pub accounts: Vec<LeaveAccount>,
    pub balance_before: Option<f64>,
    pub balance_after: Option<f64>,
    pub can_submit: bool,
    pub blockers: Vec<String>,
    pub evidence_required: bool,
    pub evidence_due_stage: String,
    pub evidence_note: String,
    pub evidence: Value,
    pub policy_id: String,
    pub policy_name: String,
    pub policy_version: i64,
    pub leave_type_id: String,
    pub leave_type_name: String,
    pub tracked: bool,
    pub approvers: Vec<LeaveApprover>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeaveCreate {
    pub leave_type_id: String,
    pub start_date: String,
    pub end_date: String,
    pub start_segment: String,
    pub end_segment: String,
    pub handover_note: String,
    pub days: i64,
    pub calculated_units: f64,
    pub policy_version_id: String,
    pub evidence: Value,
    pub submit: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveCreated {
    pub id: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeaveDetail {
    pub id: String,
    pub number: String,
    pub start_date: String,
    pub end_date: Option<String>,
    pub units: Option<f64>,
    pub days: i64,
    pub state: String,
    pub cancellation_state: Option<String>,
    pub decision_note: Option<String>,
    pub leave_type_id: Option<String>,
    pub handover_note: String,
    pub version: i64,
    pub permitted_actions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveCancel {
    pub id: String,
    pub reason: String,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveCancelled {
    pub id: String,
    pub state: String,
    pub cancellation_state: Option<String>,
    pub version: i64,
}

pub const LEAVE_DECIDE_ACTIONS: [&str; 6] = [
    "approve",
    "reject",
    "override_approve",
    "override_reject",
    "approve_cancellation",
    "reject_cancellation",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveCommand {
    pub id: String,
    pub action: String,
    pub expected_version: i64,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveCommanded {
    pub id: String,
    pub state: String,
    pub cancellation_state: Option<String>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeaveSubmit {
    pub id: String,
    pub start_date: String,
    pub end_date: Option<String>,
    pub days: i64,
    pub calculated_units: Option<f64>,
    pub handover_note: String,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveCalendar {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveAdminData {
    pub calendars: Vec<LeaveCalendar>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveCalendarCreate {
    pub name: String,
    pub timezone: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveHolidayCreate {
    pub calendar_id: String,
    pub date: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveAdminCreated {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveType {
    pub id: String,
    pub name: String,
    pub tracked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeavePolicyVersion {
    pub id: String,
    pub name: String,
    pub version: i64,
    pub effective_from: String,
    pub effective_to: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveEngagement {
    pub id: String,
    pub name: String,
    pub worker_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveAssignment {
    pub id: String,
    pub name: String,
    pub policy: String,
    pub effective_from: String,
    pub effective_to: Option<String>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveEligibility {
    pub engagement_id: String,
    pub eligible: bool,
    pub version: i64,
    pub top_level: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveHolidayRow {
    pub id: String,
    pub calendar_id: String,
    pub holiday_date: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveSettingsData {
    pub types: Vec<LeaveType>,
    pub policies: Vec<LeavePolicyVersion>,
    pub calendars: Vec<LeaveCalendar>,
    pub engagements: Vec<LeaveEngagement>,
    pub assignments: Vec<LeaveAssignment>,
    pub eligibilities: Vec<LeaveEligibility>,
    pub holidays: Vec<LeaveHolidayRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeaveTypeCreate {
    pub code: String,
    pub name: String,
    pub description: String,
    pub tracked: bool,
    pub evidence_after_units: Option<f64>,
    pub evidence_note: String,
}

pub const LEAVE_GRANT_KINDS: [&str; 4] = ["annual", "period", "accrual", "untracked"];
pub const LEAVE_ACCRUAL_PERIODS: [&str; 3] = ["monthly", "quarterly", "annual"];
pub const LEAVE_EVIDENCE_PURPOSES: [&str; 2] = ["medical_certificate", "leave_supporting_photo"];
pub const LEAVE_EVIDENCE_DUE_STAGES: [&str; 2] = ["before_submit", "before_final_approval"];

#[derive(Clone, Debug, PartialEq)]
pub struct LeavePolicyRule {
    pub leave_type_id: String,
    pub grant_kind: String,
    pub grant_units: f64,
    pub accrual_units: f64,
    pub accrual_period: Option<String>,
    pub carryover_limit: Option<f64>,
    pub employee_eligible: bool,
    pub contractor_eligible: bool,
    pub evidence_purpose: Option<String>,
    pub evidence_min_units: Option<f64>,
    pub evidence_min_count: i64,
    pub evidence_due_stage: String,
    pub evidence_grace_days: i64,
    pub evidence_note: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeavePolicyCreate {
    pub policy_key: String,
    pub version: i64,
    pub name: String,
    pub effective_from: String,
    pub effective_to: Option<String>,
    pub timezone: String,
    pub workweek: Vec<i64>,
    pub allow_negative: bool,
    pub rules: Vec<LeavePolicyRule>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveAssignmentCreate {
    pub engagement_id: String,
    pub policy_version_id: String,
    pub calendar_id: Option<String>,
    pub effective_from: String,
    pub effective_to: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveAssignmentEnd {
    pub id: String,
    pub expected_version: i64,
    pub effective_to: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeaveAdjustmentCreate {
    pub engagement_id: String,
    pub leave_type_id: String,
    pub units: f64,
    pub effective_date: String,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimeDetails {
    pub mode: String,
    pub start_local: String,
    pub end_local: String,
    pub timezone: String,
    pub break_minutes: i64,
    pub reason: String,
    pub late_explanation: String,
    pub roster_shift_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimeItem {
    pub id: String,
    pub state: String,
    pub minutes: i64,
    pub version: i64,
    pub details: OvertimeDetails,
    pub decision_note: String,
    pub permitted_actions: Vec<String>,
    pub can_decide: bool,
    pub can_override: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimePage {
    pub items: Vec<OvertimeItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimePreviewRequest {
    pub details: OvertimeDetails,
    pub actual: bool,
    pub id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimeReviewer {
    pub stage: String,
    pub user_id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OvertimePreview {
    pub details: OvertimeDetails,
    pub starts_at: i64,
    pub ends_at: i64,
    pub minutes: i64,
    pub hours: f64,
    pub blockers: Vec<String>,
    pub can_submit: bool,
    pub reviewers: Vec<OvertimeReviewer>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimeCreated {
    pub id: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimeCommand {
    pub id: String,
    pub action: String,
    pub expected_version: i64,
    pub note: String,
    pub override_decision: bool,
    pub details: Option<OvertimeDetails>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimeCommanded {
    pub id: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileFields {
    pub name: String,
    pub email: String,
    pub work_email: String,
    pub phone: String,
    pub work_phone: String,
    pub job_title: String,
    pub worker_type: String,
    pub employment_type: String,
    pub start_date: String,
    pub end_date: String,
    pub level_name: String,
    pub engagement_status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonProfile {
    pub person_id: String,
    pub engagement_id: String,
    pub tabs: Vec<String>,
    pub fields: Option<ProfileFields>,
}

pub const PERSON_STATUSES: [&str; 3] = ["active", "inactive", "archived"];
pub const PERSON_EMPLOYMENT_TYPES: [&str; 4] = ["salaried", "daily", "hourly", "shift"];
pub const PERSON_CURRENCIES: [&str; 6] = ["USD", "EUR", "GBP", "THB", "SGD", "CAD"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonDirectoryFacts {
    pub person_id: String,
    pub version: i64,
    pub status: String,
    pub engagement_id: Option<String>,
    pub engagement_version: Option<i64>,
    pub engagement_status: Option<String>,
    pub legal_name: String,
    pub preferred_name: Option<String>,
    pub email: String,
    pub phone: Option<String>,
    pub work_email: Option<String>,
    pub work_phone: Option<String>,
    pub country_code: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub job_title: String,
    pub worker_type: String,
    pub employment_type: String,
    pub start_date: String,
    pub currency: String,
    pub manager_person_id: Option<String>,
    pub level_id: Option<String>,
    pub position_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonSave {
    pub legal_name: String,
    pub preferred_name: Option<String>,
    pub email: String,
    pub phone: Option<String>,
    pub work_email: Option<String>,
    pub work_phone: Option<String>,
    pub country_code: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub job_title: String,
    pub worker_type: String,
    pub employment_type: String,
    pub start_date: String,
    pub currency: String,
    pub manager_person_id: Option<String>,
    pub level_id: Option<String>,
    pub position_id: Option<String>,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonUpdate {
    pub id: String,
    pub profile: PersonSave,
    pub expected_version: i64,
    pub engagement_id: Option<String>,
    pub expected_engagement_version: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonSaved {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonStatusCommand {
    pub id: String,
    pub status: String,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonStatusSaved {
    pub id: String,
    pub status: String,
    pub version: i64,
}

pub const ACCESS_ROLES: [&str; 36] = [
    "support_agent",
    "support_manager",
    "quality_inspector",
    "quality_manager",
    "legal_counsel",
    "legal_manager",
    "legal_requester",
    "executive_author",
    "pms_reservation",
    "pms_frontdesk",
    "pms_cashier",
    "pms_housekeeping",
    "pms_supervisor",
    "pms_maintenance",
    "pms_night_auditor",
    "pms_manager",
    "pos_cashier",
    "pos_server",
    "pos_kitchen",
    "pos_manager",
    "it_admin",
    "employee",
    "people_manager",
    "hr_admin",
    "payroll_preparer",
    "payroll_approver",
    "finance_preparer",
    "finance_approver",
    "treasury",
    "sales_operator",
    "sales_manager",
    "purchasing_operator",
    "purchasing_manager",
    "warehouse_manager",
    "operations_manager",
    "auditor",
];
pub const ACCESS_SCOPES: [&str; 3] = ["holding", "branch", "department"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryGrant {
    pub person_id: String,
    pub role: String,
    pub scope: String,
    pub expires_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonInvited {
    pub id: String,
    pub token: String,
    pub review_id: String,
    pub delivery_state: String,
    pub message: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonAccessCommanded {
    pub id: String,
    pub status: String,
    pub message: Option<String>,
    pub person_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryRevoke {
    pub person_id: String,
    pub assignment_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvitationCommanded {
    pub id: String,
    pub status: String,
}

pub fn record_id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= 200
        && !value.chars().any(char::is_control)
        && value.trim() == value
}

pub fn person_email_ok(value: &str) -> bool {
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayslipItem {
    pub id: String,
    pub run_id: String,
    pub run_revision: i64,
    pub pay_date: String,
    pub currency: String,
    pub gross_minor: i64,
    pub deductions_minor: i64,
    pub net_minor: i64,
    pub source_digest: String,
    pub checksum: String,
    pub issued_at: i64,
    pub employee_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayslipPage {
    pub items: Vec<PayslipItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayslipComponent {
    pub label: String,
    pub kind: String,
    pub amount_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayslipDetail {
    pub id: String,
    pub checksum: String,
    pub company_name: String,
    pub employee_name: String,
    pub job_title: String,
    pub run_id: String,
    pub run_revision: i64,
    pub run_version: i64,
    pub run_mode: String,
    pub period_start: String,
    pub period_end: String,
    pub pay_date: String,
    pub currency: String,
    pub journal_id: String,
    pub gross_minor: i64,
    pub deductions_minor: i64,
    pub net_minor: i64,
    pub statutory: bool,
    pub statutory_adapter_id: Option<String>,
    pub statutory_source_digest: Option<String>,
    pub source_digest: String,
    pub components: Vec<PayslipComponent>,
    pub payment_status: Option<String>,
    pub payment_settled_at: Option<String>,
    pub payment_batch_status: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitPlan {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub coverage_type: String,
    pub currency: String,
    pub employee_deduction_minor: i64,
    pub employer_cost_minor: i64,
    pub effective_from: String,
    pub effective_to: Option<String>,
    pub status: String,
    pub version: i64,
    pub created_by: String,
    pub reviewed_by: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub required_eligibility_code: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitWindow {
    pub id: String,
    pub name: String,
    pub opens_on: String,
    pub closes_on: String,
    pub effective_on: String,
    pub status: String,
    pub version: i64,
    pub created_by: String,
    pub reviewed_by: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitDependent {
    pub id: String,
    pub person_id: String,
    pub name: String,
    pub relationship: String,
    pub birth_date: String,
    pub status: String,
    pub version: i64,
    pub created_by: String,
    pub reviewed_by: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitElection {
    pub id: String,
    pub person_id: String,
    pub engagement_id: String,
    pub plan_id: String,
    pub plan_name: String,
    pub employee_name: String,
    pub plan_version: i64,
    pub window_id: String,
    pub window_version: i64,
    pub coverage_type: String,
    pub currency: String,
    pub employee_deduction_minor: i64,
    pub employer_cost_minor: i64,
    pub effective_from: String,
    pub effective_to: Option<String>,
    pub status: String,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitPurchase {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BenefitWorkspace {
    pub actor_id: String,
    pub can_write: bool,
    pub can_review: bool,
    pub can_manage_documents: bool,
    pub work_context: String,
    pub plans: Vec<BenefitPlan>,
    pub windows: Vec<BenefitWindow>,
    pub dependents: Vec<BenefitDependent>,
    pub elections: Vec<BenefitElection>,
    pub purchase: Option<BenefitPurchase>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitDetailElection {
    pub id: String,
    pub person_id: String,
    pub engagement_id: String,
    pub plan_id: String,
    pub plan_name: String,
    pub employee_name: String,
    pub plan_version: i64,
    pub plan_current_version: i64,
    pub plan_status: String,
    pub window_id: String,
    pub window_version: i64,
    pub coverage_type: String,
    pub dependent_ids: Vec<String>,
    pub currency: String,
    pub employee_deduction_minor: i64,
    pub employer_cost_minor: i64,
    pub effective_from: String,
    pub effective_to: Option<String>,
    pub status: String,
    pub created_by: String,
    pub submitted_by: Option<String>,
    pub provider_reference: Option<String>,
    pub acknowledged_by: Option<String>,
    pub released_by: Option<String>,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitEvent {
    pub id: String,
    pub election_id: String,
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub status: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitPayrollInput {
    pub id: String,
    pub election_id: String,
    pub person_id: String,
    pub engagement_id: String,
    pub currency: String,
    pub employee_deduction_minor: i64,
    pub employer_cost_minor: i64,
    pub effective_from: String,
    pub effective_to: Option<String>,
    pub source_election_version: i64,
    pub status: String,
    pub released_by: Option<String>,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BenefitDetail {
    pub election: BenefitDetailElection,
    pub history: Vec<BenefitEvent>,
    pub payroll: Option<BenefitPayrollInput>,
    pub can_review: bool,
    pub can_manage_documents: bool,
    pub is_owner: bool,
    pub actor_id: String,
    pub can_write: bool,
    pub work_context: String,
    pub purchase: Option<BenefitPurchase>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitElectionCreate {
    pub plan_id: String,
    pub plan_version: i64,
    pub window_id: String,
    pub window_version: i64,
    pub dependent_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitDependentCreate {
    pub name: String,
    pub relationship: String,
    pub birth_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitCommand {
    pub entity: String,
    pub id: String,
    pub action: String,
    pub expected_version: i64,
    pub reason: String,
    pub provider_reference: Option<String>,
    pub attachment_set_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitCommanded {
    pub id: String,
    pub status: String,
    pub version: i64,
}

pub const BENEFIT_ENTITIES: [&str; 4] = ["plan", "window", "dependent", "election"];

pub const BENEFIT_ACTIONS: [&str; 11] = [
    "publish",
    "reject",
    "retire",
    "open",
    "close",
    "cancel",
    "verify",
    "remove",
    "submit",
    "acknowledge",
    "release",
];

pub const BENEFIT_STATUSES: [&str; 14] = [
    "draft",
    "published",
    "rejected",
    "retired",
    "open",
    "closed",
    "cancelled",
    "pending",
    "verified",
    "removed",
    "elected",
    "submitted",
    "acknowledged",
    "released",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgLegacyCase {
    pub id: String,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgDraftItem {
    pub kind: String,
    pub id: String,
    pub parked: bool,
    pub position_id: Option<String>,
    pub department_id: Option<String>,
    pub level_id: Option<String>,
    pub branch_id: Option<String>,
    pub manager_person_id: Option<String>,
    pub reports_to_position_id: Option<String>,
    pub accept_recommended_leave: Option<bool>,
    pub supersede_legacy_case: Option<OrgLegacyCase>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgDraftDefinition {
    pub items: Vec<OrgDraftItem>,
    pub reason: String,
    pub effective_at: i64,
    pub timezone: String,
    pub managers: std::collections::BTreeMap<String, Option<String>>,
    pub leave: std::collections::BTreeMap<String, bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OrgDraft {
    pub id: String,
    pub company_id: String,
    pub owner_id: String,
    pub state: String,
    pub version: i64,
    pub definition: OrgDraftDefinition,
    pub base_snapshot: Value,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgDraftRequest {
    pub id: String,
    pub item_keys: Vec<String>,
    pub state: String,
    pub last_error: Option<String>,
    pub change_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgRecentDraft {
    pub id: String,
    pub updated_at: i64,
    pub count: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OrgDraftView {
    pub draft: Option<OrgDraft>,
    pub requests: Vec<OrgDraftRequest>,
    pub recent: Vec<OrgRecentDraft>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OrgDraftSaved {
    pub draft: OrgDraft,
    pub requests: Vec<OrgDraftRequest>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgDraftSave {
    pub id: String,
    pub expected_version: i64,
    pub definition: OrgDraftDefinition,
    pub action: String,
}

pub const ORG_DRAFT_SAVE_ACTIONS: [&str; 3] = ["save", "discard", "rebase"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgDraftPreviewRequest {
    pub id: String,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgDraftPlacement {
    pub position_id: Option<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub level_id: Option<String>,
    pub manager_person_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgDraftDiffRow {
    pub key: String,
    pub kind: String,
    pub id: String,
    pub label: String,
    pub before: String,
    pub after: String,
    pub affected: Vec<String>,
    pub blockers: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgDraftPreviewLegacy {
    pub engagement_id: String,
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgDraftAffectedPerson {
    pub id: String,
    pub name: String,
    pub before: OrgDraftPlacement,
    pub after: OrgDraftPlacement,
    pub direct: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgDraftLeaveImpact {
    pub engagement_id: String,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgDraftPolicyImpact {
    pub added: i64,
    pub removed: i64,
    pub retained: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgDraftPreview {
    pub stale_sources: Vec<String>,
    pub ready: bool,
    pub token: String,
    pub version: i64,
    pub diff: Vec<OrgDraftDiffRow>,
    pub blockers: Vec<String>,
    pub legacy: Vec<OrgDraftPreviewLegacy>,
    pub affected_people: Vec<OrgDraftAffectedPerson>,
    pub leave_impact: Vec<OrgDraftLeaveImpact>,
    pub policy_impact: OrgDraftPolicyImpact,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OrgDraftReview {
    pub draft: OrgDraft,
    pub requests: Vec<OrgDraftRequest>,
    pub recent: Vec<OrgRecentDraft>,
    pub preview: OrgDraftPreview,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgDraftSubmit {
    pub id: String,
    pub expected_version: i64,
    pub preview_token: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgDraftSubmitted {
    pub id: String,
    pub version: i64,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgDraftContinue {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgMoveManager {
    pub engagement_id: String,
    pub manager_person_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgMoveInput {
    pub position_id: String,
    pub expected_version: i64,
    pub target_kind: String,
    pub target_id: String,
    pub effective_at: i64,
    pub timezone: String,
    pub manager_assignments: Vec<OrgMoveManager>,
    pub reports_to_position_id: Option<Option<String>>,
    pub reason: String,
}

pub const ORG_MOVE_TARGET_KINDS: [&str; 2] = ["department", "level"];

pub const ORG_MOVE_STATUSES: [&str; 4] = ["scheduled", "cancelled", "applied", "needs_review"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgMovePlacement {
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub level_id: Option<String>,
    pub manager_person_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgMovePerson {
    pub engagement_id: String,
    pub person_id: String,
    pub name: String,
    pub before: OrgMovePlacement,
    pub after: OrgMovePlacement,
    pub leave_effective_from: Option<String>,
    pub leave_note: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgMovePolicySource {
    pub rule_id: String,
    pub kind: String,
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgMovePolicyImpact {
    pub connection_id: String,
    pub gpo_id: String,
    pub user_filter_group_id: String,
    pub computer_target_ou_id: String,
    pub before_sources: Vec<OrgMovePolicySource>,
    pub after_sources: Vec<OrgMovePolicySource>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgMovePolicyChanges {
    pub added: Vec<OrgMovePolicyImpact>,
    pub removed: Vec<OrgMovePolicyImpact>,
    pub retained: Vec<OrgMovePolicyImpact>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgMovePreview {
    pub preview_token: String,
    pub expires_at: i64,
    pub ready: bool,
    pub blockers: Vec<String>,
    pub before: OrgMovePlacement,
    pub after: OrgMovePlacement,
    pub people: Vec<OrgMovePerson>,
    pub policy_changes: OrgMovePolicyChanges,
    pub affected_count: i64,
    pub effective_at: i64,
    pub timezone: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgMove {
    pub id: String,
    pub company_id: String,
    pub position_id: String,
    pub status: String,
    pub version: i64,
    pub effective_at: i64,
    pub definition: OrgMoveInput,
    pub preview: OrgMovePreview,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub applied_at: Option<i64>,
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgMoveSubmit {
    pub input: OrgMoveInput,
    pub preview_token: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgMoveSubmitted {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub effective_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgMoveCancel {
    pub id: String,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgMoveCancelled {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterDepartment {
    pub id: String,
    pub name: String,
    pub branch_id: Option<String>,
    pub branch_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterWeek {
    pub id: String,
    pub branch_id: Option<String>,
    pub department_id: String,
    pub week_start: String,
    pub timezone: String,
    pub state: String,
    pub version: i64,
    pub published_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterTemplate {
    pub id: String,
    pub department_id: String,
    pub name: String,
    pub start_time: String,
    pub end_time: String,
    pub capacity: i64,
    pub active: bool,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterShift {
    pub id: String,
    pub week_id: String,
    pub template_id: Option<String>,
    pub name: String,
    pub local_date: String,
    pub start_time: String,
    pub end_time: String,
    pub starts_at: i64,
    pub ends_at: i64,
    pub capacity: i64,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterAssignment {
    pub id: String,
    pub shift_id: String,
    pub person_id: String,
    pub person_name: String,
    pub engagement_id: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterRequest {
    pub id: String,
    pub department_id: String,
    pub kind: String,
    pub requester_person_id: String,
    pub requester_name: String,
    pub coworker_person_id: Option<String>,
    pub coworker_name: Option<String>,
    pub source_assignment_id: Option<String>,
    pub source_version: Option<i64>,
    pub target_shift_id: String,
    pub target_assignment_id: Option<String>,
    pub target_version: Option<i64>,
    pub state: String,
    pub reason: String,
    pub decision_note: String,
    pub version: i64,
    pub permitted_actions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterPerson {
    pub person_id: String,
    pub legal_name: String,
    pub engagement_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterGap {
    pub person_id: String,
    pub legal_name: String,
    pub engagement_id: String,
    pub week_start: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterConflict {
    pub shift_id: Option<String>,
    pub person_id: Option<String>,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterHistory {
    pub id: String,
    pub record_id: String,
    pub action: String,
    pub reason: String,
    pub created_at: i64,
    pub actor_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterPurchase {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RosterData {
    pub as_of: i64,
    pub departments: Vec<RosterDepartment>,
    pub department_id: Option<String>,
    pub week_start: String,
    pub week: Option<RosterWeek>,
    pub weeks: Vec<RosterWeek>,
    pub templates: Vec<RosterTemplate>,
    pub shifts: Vec<RosterShift>,
    pub assignments: Vec<RosterAssignment>,
    pub requests: Vec<RosterRequest>,
    pub people: Vec<RosterPerson>,
    pub history: Vec<RosterHistory>,
    pub conflicts: Vec<RosterConflict>,
    pub coverage_gaps: Vec<RosterGap>,
    pub self_person_id: Option<String>,
    pub self_roster_required: bool,
    pub can_manage: bool,
    pub can_approve: bool,
    pub purchase: Option<RosterPurchase>,
}

pub const ROSTER_ACTIONS: [&str; 7] = [
    "template.save",
    "week.create",
    "week.publish",
    "shift.save",
    "shift.cancel",
    "request.create",
    "request.decide",
];

pub const ROSTER_REQUEST_KINDS: [&str; 3] = ["extra", "move", "swap"];

pub const ROSTER_DECISIONS: [&str; 4] = ["accept", "approve", "reject", "withdraw"];

pub const ROSTER_REQUEST_STATES: [&str; 6] = [
    "pending_coworker",
    "pending_manager",
    "approved",
    "rejected",
    "withdrawn",
    "invalidated",
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RosterCommand {
    pub action: String,
    pub department_id: Option<String>,
    pub id: Option<String>,
    pub expected_version: Option<i64>,
    pub name: Option<String>,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub capacity: Option<i64>,
    pub active: Option<bool>,
    pub week_start: Option<String>,
    pub timezone: Option<String>,
    pub copy_week_id: Option<String>,
    pub week_id: Option<String>,
    pub template_id: Option<String>,
    pub date: Option<String>,
    pub person_ids: Vec<String>,
    pub kind: Option<String>,
    pub source_assignment_id: Option<String>,
    pub target_shift_id: Option<String>,
    pub target_assignment_id: Option<String>,
    pub decision: Option<String>,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterCommanded {
    pub id: String,
    pub version: i64,
    pub state: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationshipOrganization {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationshipTeam {
    pub id: String,
    pub name: String,
    pub organization_id: String,
    pub department_id: Option<String>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationshipUnit {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub branch_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationshipSubject {
    pub id: String,
    pub name: String,
    pub email: String,
    pub kind: String,
    pub classification: String,
    pub user_id: Option<String>,
    pub person_id: Option<String>,
    pub organization_id: Option<String>,
    pub team_id: Option<String>,
    pub sponsor_person_id: Option<String>,
    pub expires_at: Option<i64>,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationshipsSnapshot {
    pub can_manage: bool,
    pub subjects: Vec<RelationshipSubject>,
    pub organizations: Vec<RelationshipOrganization>,
    pub teams: Vec<RelationshipTeam>,
    pub units: Vec<RelationshipUnit>,
}

pub const RELATIONSHIP_OPERATIONS: [&str; 3] = ["organization", "team", "subject"];

pub const RELATIONSHIP_ORG_KINDS: [&str; 2] = ["organization", "independent"];

pub const RELATIONSHIP_SUBJECT_STATUSES: [&str; 2] = ["active", "suspended"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationshipChange {
    pub operation: String,
    pub id: Option<String>,
    pub expected_version: i64,
    pub name: String,
    pub kind: String,
    pub organization_id: String,
    pub department_id: Option<String>,
    pub email: String,
    pub team_id: Option<String>,
    pub sponsor_person_id: Option<String>,
    pub expires_at: Option<i64>,
    pub status: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationshipPreview {
    pub token: String,
    pub summary: String,
    pub operation: String,
    pub name: String,
    pub expected_version: i64,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationshipApply {
    pub token: String,
    pub operation: String,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationshipApplied {
    pub id: String,
    pub operation: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HireHandoffQueueRow {
    pub id: String,
    pub offer_id: String,
    pub company_id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub candidate_id: String,
    pub source_offer_version: i64,
    pub status: String,
    pub created_at: i64,
    pub application_id: String,
    pub currency: String,
    pub base_amount_minor: i64,
    pub start_date: String,
    pub offer_version: i64,
    pub legal_name: String,
    pub candidate_version: i64,
    pub candidate_status: String,
    pub job_title: String,
    pub receipt_id: Option<String>,
    pub person_id: Option<String>,
    pub engagement_id: Option<String>,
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
pub struct HireHandoffDetail {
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
    pub handoff: HireHandoffDetail,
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
pub struct AdvanceItem {
    pub id: String,
    pub engagement_id: String,
    pub person_id: String,
    pub status: String,
    pub version: i64,
    pub amount_minor: i64,
    pub installment_count: i64,
    pub first_deduction_period: String,
    pub currency: String,
    pub reason: String,
    pub requested_by: String,
    pub legal_name: String,
    pub job_title: String,
    pub pay_group_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdvanceOption {
    pub engagement_id: String,
    pub legal_name: String,
    pub currency: String,
    pub pay_group_id: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AdvanceWorkspace {
    pub actor_id: String,
    pub permissions: Vec<String>,
    pub items: Vec<AdvanceItem>,
    pub options: Vec<AdvanceOption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdvanceRequest {
    pub engagement_id: String,
    pub amount: String,
    pub installment_count: i64,
    pub first_deduction_period: String,
    pub currency: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdvanceRequested {
    pub id: String,
    pub engagement_id: String,
    pub person_id: String,
    pub status: String,
    pub version: i64,
    pub amount_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdvanceDecision {
    pub id: String,
    pub action: String,
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdvanceDecided {
    pub id: String,
    pub status: String,
    pub version: i64,
}

pub const ADVANCE_DECIDE_ACTIONS: [&str; 3] = ["approve", "reject", "cancel"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryItem {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub employee_user_id: String,
    pub person_id: String,
    pub engagement_id: String,
    pub requested_by: String,
    pub reviewed_by: Option<String>,
    pub amount_minor: i64,
    pub installment_count: i64,
    pub first_deduction_period: String,
    pub reason: String,
    pub source_ref: String,
    pub original_run_id: String,
    pub original_item_id: String,
    pub journal_id: Option<String>,
    pub legal_basis_ref: Option<String>,
    pub legal_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryEvent {
    pub id: String,
    pub recovery_id: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecoveryWorkspace {
    pub items: Vec<RecoveryItem>,
    pub events: Vec<RecoveryEvent>,
    pub policy_version: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryRequest {
    pub run_id: String,
    pub expected_version: i64,
    pub original_item_id: String,
    pub source_ref: String,
    pub amount_minor: i64,
    pub installment_count: i64,
    pub first_deduction_period: String,
    pub reason: String,
    pub evidence_ref: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryRequested {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub run_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryConsent {
    pub id: String,
    pub action: String,
    pub expected_version: i64,
    pub signed_name: String,
    pub agreement_acknowledged: bool,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryConsented {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub agreement_checksum: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryReview {
    pub id: String,
    pub action: String,
    pub expected_version: i64,
    pub reason: String,
    pub legal_basis_ref: Option<String>,
    pub reviewed_permissibility: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryReviewed {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryRecognize {
    pub id: String,
    pub expected_version: i64,
    pub entry_date: String,
    pub period_id: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryRecognized {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub journal_id: String,
    pub advance_id: String,
}

pub const RECOVERY_CONSENT_ACTIONS: [&str; 2] = ["consent", "decline"];
pub const RECOVERY_REVIEW_ACTIONS: [&str; 3] = ["approve", "reject", "cancel"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationEmployee {
    pub id: String,
    pub person_id: String,
    pub name: String,
    pub user_id: Option<String>,
    pub position_id: Option<String>,
    pub level_id: Option<String>,
    pub job_title: String,
    pub department: Option<String>,
    pub currency: String,
    pub start_date: String,
    pub end_date: Option<String>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationAssessment {
    pub id: String,
    pub engagement_id: String,
    pub cycle_id: String,
    pub role_id: String,
    pub role_version: i64,
    pub period_start: String,
    pub period_end: String,
    pub status: String,
    pub version: i64,
    pub created_by: String,
    pub reviewed_by: Option<String>,
    pub confirmed_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationRow {
    pub key: String,
    pub employee: EvaluationEmployee,
    pub assessment: Option<EvaluationAssessment>,
    pub role_ref_id: Option<String>,
    pub role_ref_version: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EvaluationWorkspace {
    pub rows: Vec<EvaluationRow>,
    pub cycle_id: Option<String>,
    pub actor_id: String,
    pub can_write: bool,
    pub can_configure: bool,
    pub can_confirm: bool,
    pub can_compensation: bool,
    pub can_approve_compensation: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EvaluationGraphRow {
    pub key: String,
    pub name: String,
    pub job_title: String,
    pub department: Option<String>,
    pub status: Option<String>,
    pub fit: Option<f64>,
    pub performance: Option<f64>,
    pub difficulty: Option<f64>,
    pub responsibility: Option<f64>,
    pub coverage: f64,
    pub conclusion: String,
    pub compa_ratio: Option<f64>,
    pub comp_missing: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EvaluationGraphWorkspace {
    pub rows: Vec<EvaluationGraphRow>,
    pub can_compensation: bool,
}

pub const EVALUATION_DEFINITION_KINDS: [&str; 6] = [
    "skill", "role", "policy", "benchmark", "band", "cycle",
];
pub const EVALUATION_SKILL_CATEGORIES: [&str; 4] = [
    "professional",
    "knowledge",
    "collaboration",
    "leadership",
];
pub const EVALUATION_CYCLE_STATUSES: [&str; 3] = ["draft", "open", "closed"];

#[derive(Clone, Debug, PartialEq)]
pub struct EvaluationSkillDefinition {
    pub name: String,
    pub category: String,
    pub behaviors: Vec<String>,
    pub confirmed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EvaluationRoleRequirement {
    pub skill_id: String,
    pub skill_version: i64,
    pub level: i64,
    pub weight: f64,
    pub critical: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EvaluationRoleDefinition {
    pub name: String,
    pub position_id: String,
    pub level_id: String,
    pub family: String,
    pub location: String,
    pub requirements: Vec<EvaluationRoleRequirement>,
    pub difficulty: i64,
    pub autonomy: i64,
    pub impact: i64,
    pub responsibility: i64,
    pub description: String,
    pub confirmed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EvaluationPolicyDefinition {
    pub name: String,
    pub weights_results: f64,
    pub weights_quality: f64,
    pub weights_collaboration: f64,
    pub fit_threshold: f64,
    pub coverage_threshold: f64,
    pub outperform_threshold: i64,
    pub market_max_age_days: i64,
    pub max_raise_percent: Option<f64>,
    pub compensation_rule: Option<String>,
    pub ai_enabled: bool,
    pub confirmed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationBenchmarkDefinition {
    pub name: String,
    pub family: String,
    pub level_id: String,
    pub location: String,
    pub currency: String,
    pub source: String,
    pub observed_on: String,
    pub valid_until: String,
    pub basis: String,
    pub minimum_minor: i64,
    pub midpoint_minor: i64,
    pub maximum_minor: i64,
    pub confirmed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationBandDefinition {
    pub name: String,
    pub family: String,
    pub level_id: String,
    pub location: String,
    pub currency: String,
    pub basis: String,
    pub minimum_minor: i64,
    pub midpoint_minor: i64,
    pub maximum_minor: i64,
    pub effective_from: String,
    pub effective_to: String,
    pub benchmark_id: Option<String>,
    pub benchmark_version: Option<i64>,
    pub confirmed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationCycleDefinition {
    pub name: String,
    pub year: i64,
    pub policy_id: String,
    pub policy_version: i64,
    pub status: String,
    pub confirmed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EvaluationDefinitionData {
    Skill(EvaluationSkillDefinition),
    Role(EvaluationRoleDefinition),
    Policy(EvaluationPolicyDefinition),
    Benchmark(EvaluationBenchmarkDefinition),
    Band(EvaluationBandDefinition),
    Cycle(EvaluationCycleDefinition),
}

#[derive(Clone, Debug, PartialEq)]
pub struct EvaluationDefinition {
    pub id: String,
    pub kind: String,
    pub version: i64,
    pub updated_at: i64,
    pub data: EvaluationDefinitionData,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EvaluationDefinitionsWorkspace {
    pub definitions: Vec<EvaluationDefinition>,
    pub cycle_id: Option<String>,
    pub can_configure: bool,
    pub can_compensation: bool,
    pub can_evidence_files: bool,
    pub purchase_new_work: Option<bool>,
    pub purchase_settle_existing: Option<bool>,
}

pub fn evaluation_can_view_criteria(workspace: &EvaluationDefinitionsWorkspace) -> bool {
    workspace.can_configure
}

pub fn evaluation_criteria_definitions<'a>(
    workspace: &'a EvaluationDefinitionsWorkspace,
) -> Vec<&'a EvaluationDefinition> {
    workspace
        .definitions
        .iter()
        .filter(|definition| {
            definition.kind != "cycle"
                && (workspace.can_compensation
                    || !matches!(definition.kind.as_str(), "band" | "benchmark"))
        })
        .collect()
}

pub fn evaluation_cycle_definitions<'a>(
    workspace: &'a EvaluationDefinitionsWorkspace,
) -> Vec<&'a EvaluationDefinition> {
    workspace
        .definitions
        .iter()
        .filter(|definition| definition.kind == "cycle")
        .collect()
}

pub fn evaluation_purchase_allows_new_work(workspace: &EvaluationDefinitionsWorkspace) -> bool {
    workspace.purchase_new_work != Some(false)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationEvidence {
    pub id: String,
    pub source_type: String,
    pub source_id: Option<String>,
    pub description: String,
    pub observed_on: String,
    pub created_by: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationHistory {
    pub version: i64,
    pub status: String,
    pub actor_id: String,
    pub reason: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EvaluationDetail {
    pub assessment: EvaluationAssessment,
    pub evidence: Vec<EvaluationEvidence>,
    pub history: Vec<EvaluationHistory>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationCreate {
    pub engagement_id: String,
    pub cycle_id: String,
    pub role_id: String,
    pub role_version: i64,
    pub period_start: String,
    pub period_end: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationCreated {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationTransition {
    pub id: String,
    pub action: String,
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationEvidenceAdd {
    pub id: String,
    pub expected_version: i64,
    pub source_type: String,
    pub source_id: Option<String>,
    pub description: String,
    pub observed_on: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationEvidenceAdded {
    pub id: String,
    pub assessment_version: i64,
}

pub const EVALUATION_TRANSITIONS: [&str; 4] = ["submit", "calibrate", "confirm", "reopen"];
pub const EVALUATION_EVIDENCE_SOURCES: [&str; 5] = ["kpi", "task", "project", "learning", "file"];

pub const HR_TOPICS: [&str; 6] = [
    "levels",
    "leave",
    "calendars",
    "pay-groups",
    "templates",
    "lifecycle",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HrTopicRow {
    pub id: String,
    pub label: String,
    pub sub: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HrTopicData {
    pub topic: String,
    pub rows: Vec<HrTopicRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffLevel {
    pub id: String,
    pub code: String,
    pub name: String,
    pub rank: i64,
    pub level_number: Option<i64>,
    pub active: bool,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LevelLeaveDefault {
    pub level_id: String,
    pub version: i64,
    pub annual_days: f64,
    pub sick_days: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LevelsData {
    pub levels: Vec<StaffLevel>,
    pub defaults: Vec<LevelLeaveDefault>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffLevelSave {
    pub id: Option<String>,
    pub code: String,
    pub name: String,
    pub rank: i64,
    pub level_number: Option<i64>,
    pub active: bool,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffLevelSaved {
    pub id: String,
    pub operation: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LevelLeaveSave {
    pub level_id: String,
    pub annual_days: f64,
    pub sick_days: f64,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelLeaveSaved {
    pub id: String,
    pub version: i64,
    pub policy_version_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffLevelsInstalled {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleCase {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub version: i64,
    pub person_id: String,
    pub engagement_id: String,
    pub effective_at: i64,
    pub departure_reason: Option<String>,
    pub cutoff_effective: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleTask {
    pub id: String,
    pub position_id: Option<String>,
    pub case_id: Option<String>,
    pub clearance_type: Option<String>,
    pub title: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecyclePosition {
    pub id: String,
    pub title: String,
    pub version: i64,
    pub package_id: Option<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub level_id: Option<String>,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleNode {
    pub id: String,
    pub name: String,
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleRoster {
    pub person_id: String,
    pub name: String,
    pub engagement_id: Option<String>,
    pub position_id: Option<String>,
    pub manager_person_id: Option<String>,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleOwner {
    pub id: String,
    pub name: String,
    pub payroll: bool,
    pub finance: bool,
    pub equipment: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LifecycleData {
    pub cases: Vec<LifecycleCase>,
    pub tasks: Vec<LifecycleTask>,
    pub positions: Vec<LifecyclePosition>,
    pub nodes: Vec<LifecycleNode>,
    pub roster: Vec<LifecycleRoster>,
    pub clearance_owners: Vec<LifecycleOwner>,
    pub can_prepare: bool,
    pub can_manage: bool,
    pub can_review: bool,
    pub settings: LifecycleSettings,
    pub purchase: Option<LifecyclePurchase>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleTaskComplete {
    pub id: String,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleTaskDone {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub warnings: Vec<String>,
}

pub const LIFECYCLE_KINDS: [&str; 4] = ["onboarding", "transfer", "offboarding", "suspend"];

pub const LIFECYCLE_PLACEMENT_KINDS: [&str; 2] = ["onboarding", "transfer"];

pub const LIFECYCLE_DEPARTURE_REASONS: [&str; 2] = ["retirement", "other"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LifecycleClearanceOwners {
    pub equipment: Option<String>,
    pub payroll: Option<String>,
    pub finance: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleInput {
    pub id: Option<String>,
    pub expected_version: i64,
    pub kind: String,
    pub person_id: String,
    pub engagement_id: String,
    pub position_id: Option<String>,
    pub manager_person_id: Option<String>,
    pub accept_recommended_pay: bool,
    pub accept_recommended_leave: bool,
    pub effective_at: i64,
    pub departure_reason: String,
    pub timezone: String,
    pub clearance_owners: LifecycleClearanceOwners,
    pub last_working_date: Option<String>,
    pub reason: String,
}

impl LifecycleInput {
    pub fn incoming(&self) -> bool {
        matches!(self.kind.trim(), "onboarding" | "transfer")
    }

    pub fn outgoing(&self) -> bool {
        matches!(self.kind.trim(), "offboarding" | "suspend")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleRecommendation {
    pub level_name: Option<String>,
    pub currency: Option<String>,
    pub monthly_amount_minor: Option<i64>,
    pub annual_days: Option<String>,
    pub sick_days: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleLegacyCase {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub kind: String,
    pub effective_at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LifecyclePreview {
    pub recommendation: Option<LifecycleRecommendation>,
    pub token: String,
    pub ready: bool,
    pub blockers: Vec<String>,
    pub legacy_case_to_supersede: Option<LifecycleLegacyCase>,
    pub definition: Option<Value>,
    pub removed: Vec<String>,
    pub added: Vec<String>,
    pub accounts: Vec<String>,
    pub affected_positions: Vec<String>,
    pub affected_people: Vec<String>,
    pub affected_computers: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleSaved {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LifecycleSettings {
    pub version: i64,
    pub it_assignee_id: Option<String>,
    pub onboarding_tasks: Vec<String>,
    pub offboarding_tasks: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecyclePurchase {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleSettingsSave {
    pub expected_version: i64,
    pub it_assignee_id: Option<String>,
    pub onboarding_tasks: Vec<String>,
    pub offboarding_tasks: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleSettingsSaved {
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleRehire {
    pub person_id: String,
    pub engagement_id: String,
    pub position_id: String,
    pub start_date: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleRehireCreated {
    pub id: String,
    pub person_id: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleCancel {
    pub id: String,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleCancelled {
    pub id: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchSupersede {
    pub id: String,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchMoveItem {
    pub engagement_id: String,
    pub position_id: String,
    pub manager_person_id: Option<String>,
    pub accept_recommended_leave: bool,
    pub supersede: Option<BatchSupersede>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchMoveInput {
    pub effective_at: i64,
    pub timezone: String,
    pub reason: String,
    pub items: Vec<BatchMoveItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchItemPreview {
    pub engagement_id: String,
    pub ready: bool,
    pub blockers: Vec<String>,
    pub affected_people: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BatchMovePreview {
    pub ready: bool,
    pub token: Option<String>,
    pub items: Vec<BatchItemPreview>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchMoveSubmitted {
    pub ids: Vec<String>,
    pub count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayrollSummary {
    pub people: i64,
    pub active: i64,
    pub contractors: i64,
    pub payroll_runs: i64,
    pub pending_leave: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayrollMonthRow {
    pub pay_month: String,
    pub currency: String,
    pub run_count: i64,
    pub headcount: i64,
    pub gross_minor: i64,
    pub deductions_minor: i64,
    pub employer_cost_minor: i64,
    pub net_minor: i64,
}

pub fn payroll_month_ok(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 7 || bytes[4] != b'-' {
        return false;
    }
    if !bytes[..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..].iter().all(u8::is_ascii_digit)
    {
        return false;
    }
    let month = i32::from(bytes[5] - b'0') * 10 + i32::from(bytes[6] - b'0');
    (1..=12).contains(&month)
}

pub const ACCESS_VIEW_KINDS: [&str; 4] = ["person", "identity", "group", "connection"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessNode {
    pub id: String,
    pub parent_id: Option<String>,
    pub kind: String,
    pub label: String,
    pub source: String,
    pub status: String,
    pub child_count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessRoleRow {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessMetadata {
    pub tree: Vec<AccessNode>,
    pub root: String,
    pub full_directory: bool,
    pub can_manage: bool,
    pub current_user_id: String,
    pub roles: Vec<AccessRoleRow>,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessEntry {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub email: Option<String>,
    pub user_id: Option<String>,
    pub person_id: Option<String>,
    pub connection_id: Option<String>,
    pub external_id: Option<String>,
    pub source: String,
    pub status: String,
    pub account: String,
    pub sync: String,
    pub access_status: Option<String>,
    pub nodes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessEntriesPage {
    pub items: Vec<AccessEntry>,
    pub total: i64,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessAssignmentRow {
    pub id: String,
    pub role: String,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessMembershipRow {
    pub connection_id: Option<String>,
    pub group_id: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessDetail {
    pub entry: AccessEntry,
    pub assignments: Vec<AccessAssignmentRow>,
    pub memberships: Vec<AccessMembershipRow>,
    pub linked: Vec<AccessEntry>,
    pub group_edge_count: usize,
    pub mapping_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessComparison {
    pub assignments: Vec<AccessAssignmentRow>,
    pub decision_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedRow {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PostingOptions {
    pub charts: Vec<NamedRow>,
    pub periods: Vec<NamedRow>,
    pub accounts: Vec<NamedRow>,
    pub mappings: Vec<NamedRow>,
    pub groups: Vec<NamedRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThaiProfileRow {
    pub id: String,
    pub engagement_id: String,
    pub tax_year: i64,
    pub effective_from: String,
    pub effective_to: String,
    pub status: String,
    pub version: i64,
    pub created_by: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThaiEmployeeRow {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub legal_name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ThaiConfiguration {
    pub profiles: Vec<ThaiProfileRow>,
    pub employees: Vec<ThaiEmployeeRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThaiProfileCreate {
    pub engagement_id: String,
    pub expected_engagement_version: i64,
    pub tax_year: i64,
    pub effective_from: String,
    pub effective_to: String,
    pub verified_annual_deductions_minor: i64,
    pub scheduled_pays_in_year: i64,
    pub social_security_eligible: bool,
    pub social_security_exemption_evidence: Option<String>,
    pub opening_through_date: String,
    pub opening_taxable_minor: i64,
    pub opening_irregular_minor: i64,
    pub opening_withheld_minor: i64,
    pub prior_income_complete: bool,
    pub evidence_ref: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThaiProfileCreated {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThaiProfileDecision {
    pub id: String,
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThaiProfileDecided {
    pub id: String,
    pub status: String,
    pub version: i64,
}

pub const THAI_PROFILE_STATUSES: [&str; 3] = ["draft", "approved", "superseded"];
pub const THAI_PROFILE_DECIDE_ACTIONS: [&str; 2] = ["approve", "supersede"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingGroup {
    pub id: String,
    pub name: String,
    pub currency: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingChart {
    pub id: String,
    pub name: String,
    pub base_currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingAccount {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    pub control_kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingPeriod {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingRate {
    pub id: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub confirmed_at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PostingView {
    pub company_id: String,
    pub available: bool,
    pub context_key: Option<String>,
    pub selection: Option<PostingGroup>,
    pub groups: Vec<PostingGroup>,
    pub can_create_chart: bool,
    pub can_create_account: bool,
    pub can_create_period: bool,
    pub can_confirm_rate: bool,
    pub charts: Vec<PostingChart>,
    pub accounts: Vec<PostingAccount>,
    pub periods: Vec<PostingPeriod>,
    pub rates: Vec<PostingRate>,
    pub unavailable_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingChartCreate {
    pub pay_group_id: String,
    pub context_key: String,
    pub name: String,
    pub base_currency: String,
    pub accounting_basis: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingChartCreated {
    pub id: String,
    pub name: String,
    pub base_currency: String,
    pub accounting_basis: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingAccountCreate {
    pub pay_group_id: String,
    pub context_key: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub parent_id: Option<String>,
    pub currency: Option<String>,
    pub is_control: bool,
    pub control_kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingAccountCreated {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    pub is_control: bool,
    pub control_kind: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingPeriodCreate {
    pub pay_group_id: String,
    pub context_key: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingPeriodCreated {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingRateCreate {
    pub pay_group_id: String,
    pub context_key: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingRateCreated {
    pub id: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub confirmed_at: i64,
}

pub const POSTING_KINDS: [&str; 4] = ["chart", "account", "period", "rate"];
pub const POSTING_ACCOUNT_CATEGORIES: [&str; 3] = ["asset", "liability", "expense"];
pub const POSTING_GROUP_STATUSES: [&str; 3] = ["draft", "active", "archived"];
pub const POSTING_CONTROL_KINDS: [&str; 2] = ["none", "bank"];
pub const POSTING_UNAVAILABLE_REASONS: [&str; 5] = [
    "authority-required",
    "purchase-required",
    "pay-group-required",
    "pay-group-unavailable",
    "currency-unsupported",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExplorerDetail {
    pub kind: String,
    pub id: String,
    pub tab: String,
    pub tabs: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CountryPack {
    pub id: String,
    pub country_code: String,
    pub version: String,
    pub status: String,
    pub effective_from: Option<String>,
    pub effective_to: Option<String>,
    pub adapter_id: Option<String>,
    pub source_digest: Option<String>,
    pub record_version: i64,
    pub export_formats: Vec<String>,
    pub validated_by: Option<String>,
    pub updated_at: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CountryPackCreate {
    pub country_code: String,
    pub version: String,
    pub rules: Value,
    pub export_formats: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CountryPackCreated {
    pub id: String,
    pub country_code: String,
    pub version: String,
    pub status: String,
    pub record_version: i64,
    pub adapter_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CountryPackTransition {
    pub id: String,
    pub expected_version: i64,
    pub status: String,
    pub proof: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CountryPackTransitioned {
    pub id: String,
    pub status: String,
    pub record_version: i64,
}

pub const HOLDING_TEMPLATE_FIELD_TARGETS: [&str; 3] = ["person", "group", "unit"];

pub const HOLDING_TEMPLATE_FIELD_TYPES: [&str; 6] = [
    "text",
    "number",
    "date",
    "checkbox",
    "single-select",
    "multi-select",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoldingTemplateField {
    pub key: String,
    pub label: String,
    pub help: String,
    pub target: String,
    pub field_type: String,
    pub required: bool,
    pub options: Vec<String>,
    pub archived: bool,
    pub owner_role: Option<String>,
    pub read_roles: Option<Vec<String>>,
    pub write_roles: Option<Vec<String>>,
    pub branch_override: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoldingTemplateDefinition {
    pub onboarding_tasks: Vec<String>,
    pub offboarding_tasks: Vec<String>,
    pub attributes: Vec<HoldingTemplateField>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoldingTemplate {
    pub id: String,
    pub name: String,
    pub version: i64,
    pub definition: HoldingTemplateDefinition,
    pub adopted_version: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoldingTemplatesData {
    pub templates: Vec<HoldingTemplate>,
    pub can_publish: bool,
    pub can_adopt: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoldingTemplatePublish {
    pub id: Option<String>,
    pub expected_version: i64,
    pub name: String,
    pub definition: HoldingTemplateDefinition,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoldingTemplatePublished {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoldingTemplatePreview {
    pub template_id: String,
    pub revision: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoldingTemplateAdopt {
    pub template_id: String,
    pub revision: i64,
    pub reason: String,
    pub preview_token: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoldingTemplateAdopted {
    pub preview_token: String,
    pub onboarding_tasks: Vec<String>,
    pub offboarding_tasks: Vec<String>,
    pub attributes: Vec<String>,
    pub message: String,
}

pub fn country_pack_allowed_transition(from: &str, to: &str) -> bool {
    (from == "testing" && to == "validated")
        || (from == "validated" && to == "active")
        || (from == "active" && to == "superseded")
}

pub const MAPPING_ACCOUNT_FIELDS: [&str; 13] = [
    "chartId",
    "expenseAccountId",
    "netPayableAccountId",
    "taxPayableAccountId",
    "employerContributionAccountId",
    "employerExpenseAccountId",
    "socialSecurityPayableAccountId",
    "advanceReceivableAccountId",
    "benefitPayableAccountId",
    "otherDeductionPayableAccountId",
    "serviceChargeExpenseAccountId",
    "overtimeExpenseAccountId",
    "bonusExpenseAccountId",
];

pub fn mapping_required_category(field: &str) -> &'static str {
    if field == "advanceReceivableAccountId" {
        "asset"
    } else if field == "expenseAccountId" || field.ends_with("ExpenseAccountId") {
        "expense"
    } else {
        "liability"
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingGroup {
    pub id: String,
    pub name: String,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingChart {
    pub id: String,
    pub name: String,
    pub base_currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingAccount {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayrollMappingRow {
    pub id: String,
    pub pay_group_id: String,
    pub chart_id: String,
    pub status: String,
    pub version: i64,
    pub created_by: String,
    pub approved_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MappingWorkspace {
    pub groups: Vec<MappingGroup>,
    pub charts: Vec<MappingChart>,
    pub accounts: Vec<MappingAccount>,
    pub mappings: Vec<PayrollMappingRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountMappingSave {
    pub pay_group_id: String,
    pub accounts: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountMappingSaved {
    pub id: String,
    pub pay_group_id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountMappingApprove {
    pub id: String,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountMappingApproved {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CostAssignmentRow {
    pub id: String,
    pub effective_from: String,
    pub effective_to: Option<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub evidence_status: String,
    pub source: String,
    pub version: i64,
    pub evidence_ref: Option<String>,
    pub verified_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CostAssignmentVerify {
    pub id: String,
    pub expected_version: i64,
    pub evidence_ref: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CostAssignmentVerified {
    pub id: String,
    pub status: String,
    pub version: i64,
}

pub const ENGAGEMENT_WORKER_TYPES: [&str; 2] = ["employee", "contractor"];

pub const ENGAGEMENT_EMPLOYMENT_TYPES: [&str; 5] =
    ["salaried", "daily", "hourly", "shift", "contractor"];

pub const ENGAGEMENT_TRANSITION_STATUSES: [&str; 3] = ["active", "suspended", "ended"];

pub const COMPENSATION_PAY_FREQUENCIES: [&str; 5] =
    ["weekly", "fortnightly", "semimonthly", "monthly", "off_cycle"];

pub const COMPENSATION_COMPONENT_KINDS: [&str; 3] = ["earning", "deduction", "employer"];

pub const COMPENSATION_TRANSITION_STATUSES: [&str; 2] = ["approved", "superseded"];

pub const CORE_PAY_GROUP_FREQUENCIES: [&str; 4] =
    ["weekly", "fortnightly", "semimonthly", "monthly"];

pub const CORE_PAY_GROUP_PRORATIONS: [&str; 2] = ["calendar_days", "none"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngagementCreate {
    pub person_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub worker_type: String,
    pub employment_type: String,
    pub start_date: String,
    pub end_date: Option<String>,
    pub manager_person_id: Option<String>,
    pub job_title: String,
    pub currency: String,
    pub pay_group_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngagementCreated {
    pub id: String,
    pub person_id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngagementPayGroupAssign {
    pub id: String,
    pub pay_group_id: Option<String>,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngagementPayGroupAssigned {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngagementTransition {
    pub id: String,
    pub status: String,
    pub expected_version: i64,
    pub end_date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngagementTransitioned {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompensationComponentInput {
    pub code: String,
    pub label: String,
    pub kind: String,
    pub amount: String,
    pub taxable: bool,
    pub income_timing: Option<String>,
    pub social_security_wage: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompensationCreate {
    pub engagement_id: String,
    pub effective_from: String,
    pub effective_to: Option<String>,
    pub pay_frequency: String,
    pub base_amount: String,
    pub hourly_rate: String,
    pub daily_rate: String,
    pub standard_daily_hours: f64,
    pub expected_hours: f64,
    pub currency: String,
    pub components: Vec<CompensationComponentInput>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompensationCreated {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompensationTransition {
    pub id: String,
    pub status: String,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompensationTransitioned {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayGroupCreate {
    pub name: String,
    pub country_code: String,
    pub currency: String,
    pub frequency: String,
    pub timezone: String,
    pub overtime_multiplier_bps: i64,
    pub proration_method: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayGroupCreated {
    pub id: String,
    pub name: String,
    pub country_code: String,
    pub currency: String,
    pub frequency: String,
    pub timezone: String,
    pub overtime_multiplier_bps: i64,
    pub proration_method: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TimeEntryCreate {
    pub engagement_id: String,
    pub work_date: String,
    pub regular_hours: f64,
    pub overtime_hours: f64,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TimeEntryUpdate {
    pub id: String,
    pub work_date: String,
    pub regular_hours: f64,
    pub overtime_hours: f64,
    pub note: String,
    pub expected_version: i64,
    pub attachment_set_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeEntryReview {
    pub id: String,
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeEntryApprove {
    pub id: String,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeEntryCommanded {
    pub id: String,
    pub status: String,
    pub version: i64,
}

pub const EXPLORER_KINDS: [&str; 8] = [
    "company",
    "branch",
    "department",
    "team",
    "position",
    "person",
    "level",
    "unassigned",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeopleError {
    Unauthorized,
    Forbidden(String),
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for PeopleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PeopleError::Unauthorized => write!(f, "unauthorized"),
            PeopleError::Forbidden(message) => write!(f, "forbidden: {message}"),
            PeopleError::NotFound => write!(f, "not found"),
            PeopleError::Unavailable(message) => write!(f, "unavailable: {message}"),
            PeopleError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for PeopleError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, PeopleError>> + Send + 'a>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductEntryChoice {
    pub product_id: String,
    pub href: String,
    pub holding_slug: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductEntryHolding {
    pub holding_slug: String,
    pub origin: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountContinueRequest {
    pub next: Option<String>,
    pub company_id: Option<String>,
    pub resume: bool,
    pub account: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountResumed {
    pub ok: bool,
    pub user_id: String,
}

fn entry_slug_ok(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() || first.is_ascii_digit() => {}
        _ => return false,
    }
    chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-')
}

fn entry_origin(value: &str) -> Option<String> {
    let rest = value.get(8..).filter(|_| {
        value
            .get(..8)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
    })?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let pathname = rest.get(authority.len()..).unwrap_or_default();
    if authority.is_empty()
        || authority.contains('@')
        || rest.contains('?')
        || rest.contains('#')
        || !matches!(pathname, "" | "/")
    {
        return None;
    }
    Some(format!("https://{authority}"))
}

pub fn direct_product_entry_href(
    host: &str,
    choices: &[ProductEntryChoice],
    holding: Option<&ProductEntryHolding>,
) -> Option<String> {
    if host.is_empty()
        || matches!(
            host,
            "apps" | "admin" | "account" | "booking" | "portal" | "legal-portal" | "forms"
        )
    {
        return None;
    }
    let [choice] = choices else {
        return None;
    };
    if choice.product_id != host || !entry_slug_ok(&choice.holding_slug) {
        return None;
    }
    let expected_origin = match holding {
        Some(holding) => {
            if !entry_slug_ok(&holding.holding_slug)
                || holding.holding_slug != choice.holding_slug
            {
                return None;
            }
            Some(entry_origin(&holding.origin)?)
        }
        None => None,
    };
    let href = &choice.href;
    if href.is_empty()
        || href.encode_utf16().count() > 4096
        || href.starts_with("//")
        || href
            .chars()
            .any(|ch| ch.is_whitespace() || ch == '\\' || ch.is_control() || ch == '\u{7f}')
    {
        return None;
    }
    if let Some(path) = href.strip_prefix('/') {
        let path = path.split(['?', '#']).next().unwrap_or_default();
        if path.is_empty() {
            return None;
        }
        return Some(href.clone());
    }
    if let Some(rest) = href.get(8..).filter(|_| {
        href.get(..8)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
    }) {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if authority.is_empty() || authority.contains('@') {
            return None;
        }
        if let Some(expected) = &expected_origin {
            if !format!("https://{authority}").eq_ignore_ascii_case(expected) {
                return None;
            }
        }
        return Some(href.clone());
    }
    let head = href.split(['/', '?', '#']).next().unwrap_or_default();
    if head.contains(':') || expected_origin.is_some() || head.is_empty() {
        return None;
    }
    Some(href.clone())
}

fn continue_percent_decode_strict(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                let high = (*bytes.get(index + 1)? as char).to_digit(16)?;
                let low = (*bytes.get(index + 2)? as char).to_digit(16)?;
                decoded.push((high * 16 + low) as u8);
                index += 3;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded).ok()
}

fn continue_percent_decode_lossy(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                match (
                    (bytes[index + 1] as char).to_digit(16),
                    (bytes[index + 2] as char).to_digit(16),
                ) {
                    (Some(high), Some(low)) => {
                        decoded.push((high * 16 + low) as u8);
                        index += 3;
                    }
                    _ => {
                        decoded.push(b'%');
                        index += 1;
                    }
                }
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn continue_form_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                encoded.push(byte as char)
            }
            b' ' => encoded.push('+'),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

pub fn safe_account_return_path(value: Option<&str>) -> String {
    let Some(value) = value else {
        return "/".into();
    };
    if value.is_empty()
        || value.chars().count() > 4096
        || !value.starts_with('/')
        || value.starts_with("//")
        || value
            .chars()
            .any(|ch| ch == '\\' || ch.is_whitespace() || (ch as u32) <= 0x1f || ch as u32 == 0x7f)
    {
        return "/".into();
    }
    let Some(decoded) = continue_percent_decode_strict(value) else {
        return "/".into();
    };
    if decoded.starts_with("//")
        || decoded
            .chars()
            .any(|ch| ch == '\\' || (ch as u32) <= 0x1f || ch as u32 == 0x7f)
    {
        return "/".into();
    }
    let without_fragment = value.split('#').next().unwrap_or_default();
    let (raw_pathname, raw_search) = match without_fragment.split_once('?') {
        Some((pathname, search)) => (pathname, search),
        None => (without_fragment, ""),
    };
    let decoded_pathname = continue_percent_decode_strict(raw_pathname).unwrap_or_default();
    for blocked in ["sso", "api/auth", "login", "product-entry"] {
        let prefix = format!("/{blocked}");
        if decoded_pathname == prefix || decoded_pathname.starts_with(&format!("{prefix}/")) {
            return "/".into();
        }
    }
    let kept: Vec<String> = raw_search
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter(|pair| {
            let name = pair.split('=').next().unwrap_or_default();
            !matches!(
                continue_percent_decode_lossy(name).as_str(),
                "code" | "state" | "token" | "session_token" | "_rsc"
            )
        })
        .map(str::to_owned)
        .collect();
    if kept.is_empty() {
        raw_pathname.to_owned()
    } else {
        format!("{raw_pathname}?{}", kept.join("&"))
    }
}

pub fn account_continue_href(req: &AccountContinueRequest) -> Result<String, PeopleError> {
    if let Some(company_id) = &req.company_id
        && !record_id_ok(company_id)
    {
        return Err(PeopleError::Invalid(
            "Choose the company for this continuation.".into(),
        ));
    }
    if req.resume {
        match &req.account {
            Some(account) if record_id_ok(account) => {}
            _ => {
                return Err(PeopleError::Invalid(
                    "Name the original account for this continuation.".into(),
                ));
            }
        }
    } else if req.account.is_some() {
        return Err(PeopleError::Invalid(
            "Name the original account only when resuming it.".into(),
        ));
    }
    let next = safe_account_return_path(req.next.as_deref());
    let mut params = vec![format!("next={}", continue_form_encode(&next))];
    if let Some(company_id) = &req.company_id {
        params.push(format!("companyId={}", continue_form_encode(company_id)));
    }
    if req.resume {
        params.push("resume=1".to_owned());
        params.push(format!(
            "account={}",
            continue_form_encode(req.account.as_deref().unwrap_or_default())
        ));
    }
    Ok(format!("/account/continue?{}", params.join("&")))
}

pub fn account_resumed_of(data: &Value) -> Option<AccountResumed> {
    let object = data.as_object()?;
    if object.len() != 3 {
        return None;
    }
    if object.get("type").and_then(Value::as_str) != Some("erpx:account-resumed") {
        return None;
    }
    let ok = object.get("ok").and_then(Value::as_bool)?;
    let user_id = object.get("userId").and_then(Value::as_str)?;
    if !record_id_ok(user_id) {
        return None;
    }
    Some(AccountResumed {
        ok,
        user_id: user_id.to_owned(),
    })
}

pub fn account_resume_ok(outcome: &AccountResumed, expected_user_id: &str) -> bool {
    outcome.ok && record_id_ok(expected_user_id) && outcome.user_id == expected_user_id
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
    if req_str(row, "id").as_deref() != Some(want)
        || req_str(row, "status").as_deref() != Some("active")
    {
        return None;
    }
    let name = req_str(row, "name")?;
    if name.chars().count() > 200 || name.chars().any(|ch| ch <= '\u{1f}' || ch == '\u{7f}') {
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
    let ok = value.len() == 36 && value.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-');
    ok.then_some(value)
}

fn login_dot_segment(segment: &str) -> bool {
    matches!(
        continue_percent_decode_strict(segment).as_deref(),
        Some("." | "..")
    )
}

fn login_next(value: Option<&str>) -> Option<String> {
    let value = value?;
    if value.encode_utf16().count() > 2000
        || value.chars().any(|ch| {
            ch == '\\'
                || matches!(
                    ch,
                    '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' '
                        | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}'
                        | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}'
                        | '\u{3000}' | '\u{feff}' | '\u{0000}'..='\u{001f}' | '\u{7f}'
                )
        })
    {
        return None;
    }
    let decoded = continue_percent_decode_strict(value)?;
    if decoded.starts_with("//")
        || decoded
            .chars()
            .any(|ch| ch == '\\' || ('\u{0}'..='\u{1f}').contains(&ch) || ch == '\u{7f}')
    {
        return None;
    }
    let path_end = value.find(|ch| ch == '?' || ch == '#').unwrap_or(value.len());
    let path = &value[..path_end];
    if path.contains('\\') {
        return None;
    }
    let bytes = path.as_bytes();
    let mut index = 0;
    while index + 2 < bytes.len() {
        if bytes[index] == b'%' {
            if let Ok(hex) = std::str::from_utf8(&bytes[index + 1..index + 3]) {
                if let Ok(byte) = u8::from_str_radix(hex, 16) {
                    if byte == 0x2f || byte == 0x5c || byte <= 0x1f || byte == 0x7f {
                        return None;
                    }
                }
            }
            index += 3;
        } else {
            index += 1;
        }
    }
    let rest = path
        .strip_prefix("/holdings/")
        .or_else(|| path.strip_prefix("/platform/"))?;
    let mut segments = rest.split('/');
    match segments.next() {
        Some(first) if !first.is_empty() && !login_dot_segment(first) => {}
        _ => return None,
    }
    if segments.any(login_dot_segment) {
        return None;
    }
    let (before_fragment, fragment) = match value.split_once('#') {
        Some((head, tail)) => (head, format!("#{tail}")),
        None => (value, String::new()),
    };
    let Some((clean_path, query)) = before_fragment.split_once('?') else {
        return Some(value.to_owned());
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter(|pair| {
            let name = pair.split('=').next().unwrap_or_default();
            !matches!(
                continue_percent_decode_lossy(name).as_str(),
                "code" | "state" | "token" | "session_token" | "_rsc"
            )
        })
        .collect();
    if kept.is_empty() {
        Some(format!("{clean_path}{fragment}"))
    } else {
        Some(format!("{clean_path}?{}{fragment}", kept.join("&")))
    }
}

pub trait PeoplePort: Send + Sync {
    fn scope_stamp(&self) -> String {
        String::new()
    }
    fn list_people<'a>(&'a self) -> Fut<'a, PersonPage>;
    fn product_entry_choices<'a>(&'a self) -> Fut<'a, Vec<ProductEntryChoice>> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "product entry is unavailable".into(),
            ))
        })
    }
    fn account_continue_href<'a>(
        &'a self,
        _req: &'a AccountContinueRequest,
    ) -> Fut<'a, String> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "account continue is unavailable".into(),
            ))
        })
    }
    fn list_archived_people<'a>(&'a self) -> Fut<'a, PersonPage> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "archived people is unavailable".into(),
            ))
        })
    }
    fn get_person<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Person>>;
    fn get_person_profile<'a>(&'a self, _person_id: &'a str) -> Fut<'a, PersonProfile> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "person profile is unavailable".into(),
            ))
        })
    }
    fn list_runs<'a>(&'a self) -> Fut<'a, RunPage>;
    fn get_run<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Run>>;
    fn get_leave_summary<'a>(&'a self) -> Fut<'a, LeaveSummary> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "leave summary is unavailable".into(),
            ))
        })
    }
    fn preview_leave<'a>(&'a self, _req: &'a LeavePreviewRequest) -> Fut<'a, LeavePreview> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "leave preview is unavailable".into(),
            ))
        })
    }
    fn create_leave<'a>(&'a self, _req: &'a LeaveCreate, _key: &'a str) -> Fut<'a, LeaveCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "leave create is unavailable".into(),
            ))
        })
    }
    fn get_leave<'a>(&'a self, _id: &'a str) -> Fut<'a, LeaveDetail> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "leave detail is unavailable".into(),
            ))
        })
    }
    fn cancel_leave<'a>(&'a self, _req: &'a LeaveCancel, _key: &'a str) -> Fut<'a, LeaveCancelled> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "leave cancel is unavailable".into(),
            ))
        })
    }
    fn decide_leave<'a>(
        &'a self,
        _req: &'a LeaveCommand,
        _key: &'a str,
    ) -> Fut<'a, LeaveCommanded> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "leave decision is unavailable".into(),
            ))
        })
    }
    fn submit_leave<'a>(
        &'a self,
        _req: &'a LeaveSubmit,
        _key: &'a str,
    ) -> Fut<'a, LeaveCommanded> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "leave submit is unavailable".into(),
            ))
        })
    }
    fn get_leave_admin<'a>(&'a self) -> Fut<'a, LeaveAdminData> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "leave administration is unavailable".into(),
            ))
        })
    }
    fn create_leave_calendar<'a>(
        &'a self,
        _req: &'a LeaveCalendarCreate,
        _key: &'a str,
    ) -> Fut<'a, LeaveAdminCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "leave calendar create is unavailable".into(),
            ))
        })
    }
    fn create_leave_holiday<'a>(
        &'a self,
        _req: &'a LeaveHolidayCreate,
        _key: &'a str,
    ) -> Fut<'a, LeaveAdminCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "leave holiday create is unavailable".into(),
            ))
        })
    }
    fn get_leave_settings<'a>(&'a self) -> Fut<'a, LeaveSettingsData> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "leave settings are unavailable".into(),
            ))
        })
    }
    fn create_leave_type<'a>(
        &'a self,
        _req: &'a LeaveTypeCreate,
        _key: &'a str,
    ) -> Fut<'a, LeaveAdminCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "leave type create is unavailable".into(),
            ))
        })
    }
    fn create_leave_policy<'a>(
        &'a self,
        _req: &'a LeavePolicyCreate,
        _key: &'a str,
    ) -> Fut<'a, LeaveAdminCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "leave policy create is unavailable".into(),
            ))
        })
    }
    fn assign_leave_policy<'a>(
        &'a self,
        _req: &'a LeaveAssignmentCreate,
        _key: &'a str,
    ) -> Fut<'a, LeaveAdminCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "leave assignment is unavailable".into(),
            ))
        })
    }
    fn end_leave_assignment<'a>(
        &'a self,
        _req: &'a LeaveAssignmentEnd,
        _key: &'a str,
    ) -> Fut<'a, LeaveAdminCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "leave assignment end is unavailable".into(),
            ))
        })
    }
    fn record_leave_adjustment<'a>(
        &'a self,
        _req: &'a LeaveAdjustmentCreate,
        _key: &'a str,
    ) -> Fut<'a, LeaveAdminCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "leave adjustment is unavailable".into(),
            ))
        })
    }
    fn list_overtime<'a>(&'a self) -> Fut<'a, OvertimePage> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "overtime list is unavailable".into(),
            ))
        })
    }
    fn get_overtime<'a>(&'a self, _id: &'a str) -> Fut<'a, OvertimeItem> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "overtime detail is unavailable".into(),
            ))
        })
    }
    fn preview_overtime<'a>(
        &'a self,
        _req: &'a OvertimePreviewRequest,
    ) -> Fut<'a, OvertimePreview> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "overtime preview is unavailable".into(),
            ))
        })
    }
    fn create_overtime<'a>(
        &'a self,
        _details: &'a OvertimeDetails,
        _key: &'a str,
    ) -> Fut<'a, OvertimeCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "overtime create is unavailable".into(),
            ))
        })
    }
    fn command_overtime<'a>(
        &'a self,
        _req: &'a OvertimeCommand,
        _key: &'a str,
    ) -> Fut<'a, OvertimeCommanded> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "overtime command is unavailable".into(),
            ))
        })
    }
    fn list_payslips<'a>(&'a self) -> Fut<'a, PayslipPage> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payslip list is unavailable".into(),
            ))
        })
    }
    fn list_run_payslips<'a>(&'a self, _run_id: &'a str) -> Fut<'a, PayslipPage> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "run payslip list is unavailable".into(),
            ))
        })
    }
    fn get_payslip<'a>(&'a self, _id: &'a str) -> Fut<'a, PayslipDetail> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payslip detail is unavailable".into(),
            ))
        })
    }
    fn get_payslip_export<'a>(&'a self, _id: &'a str) -> Fut<'a, String> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payslip export is unavailable".into(),
            ))
        })
    }
    fn get_benefits<'a>(&'a self, _personal: bool) -> Fut<'a, BenefitWorkspace> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "benefits workspace is unavailable".into(),
            ))
        })
    }
    fn get_benefit_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, BenefitDetail> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "benefit detail is unavailable".into(),
            ))
        })
    }
    fn create_run<'a>(&'a self, _req: &'a RunCreate, _key: &'a str) -> Fut<'a, RunCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll run create is unavailable".into(),
            ))
        })
    }
    fn approve_run<'a>(&'a self, _req: &'a RunApprove, _key: &'a str) -> Fut<'a, RunApproved> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll run approve is unavailable".into(),
            ))
        })
    }
    fn get_run_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<RunDetail>> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll run detail is unavailable".into(),
            ))
        })
    }
    fn get_run_readiness<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<RunReadiness>> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll run readiness is unavailable".into(),
            ))
        })
    }
    fn calculate_run<'a>(
        &'a self,
        _req: &'a RunCalculate,
        _key: &'a str,
    ) -> Fut<'a, RunCalculated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll run calculate is unavailable".into(),
            ))
        })
    }
    fn submit_run_review<'a>(
        &'a self,
        _req: &'a RunSubmitReview,
        _key: &'a str,
    ) -> Fut<'a, RunSubmitted> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll run submit review is unavailable".into(),
            ))
        })
    }
    fn cancel_run<'a>(&'a self, _req: &'a RunCancel, _key: &'a str) -> Fut<'a, RunCancelled> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll run cancel is unavailable".into(),
            ))
        })
    }
    fn post_run<'a>(&'a self, _req: &'a RunPost, _key: &'a str) -> Fut<'a, RunPosted> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll run post is unavailable".into(),
            ))
        })
    }
    fn get_run_corrections<'a>(
        &'a self,
        _run_id: &'a str,
    ) -> Fut<'a, RunCorrectionView> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll corrections are unavailable".into(),
            ))
        })
    }
    fn request_run_correction<'a>(
        &'a self,
        _req: &'a RunCorrectionRequest,
        _key: &'a str,
    ) -> Fut<'a, RunCorrectionRequested> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll correction request is unavailable".into(),
            ))
        })
    }
    fn decide_run_correction<'a>(
        &'a self,
        _req: &'a RunCorrectionDecision,
        _key: &'a str,
    ) -> Fut<'a, RunCorrectionDecided> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll correction decision is unavailable".into(),
            ))
        })
    }
    fn create_benefit_election<'a>(
        &'a self,
        _req: &'a BenefitElectionCreate,
        _key: &'a str,
    ) -> Fut<'a, BenefitCommanded> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "benefit election create is unavailable".into(),
            ))
        })
    }
    fn create_benefit_dependent<'a>(
        &'a self,
        _req: &'a BenefitDependentCreate,
        _key: &'a str,
    ) -> Fut<'a, BenefitCommanded> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "benefit dependent create is unavailable".into(),
            ))
        })
    }
    fn command_benefit<'a>(
        &'a self,
        _req: &'a BenefitCommand,
        _key: &'a str,
    ) -> Fut<'a, BenefitCommanded> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "benefit command is unavailable".into(),
            ))
        })
    }
    fn get_org_draft<'a>(&'a self, _key: &'a str) -> Fut<'a, OrgDraftView> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "organization draft is unavailable".into(),
            ))
        })
    }
    fn get_org_draft_by_id<'a>(&'a self, _id: &'a str, _key: &'a str) -> Fut<'a, OrgDraftView> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "organization draft is unavailable".into(),
            ))
        })
    }
    fn open_org_draft<'a>(&'a self, _key: &'a str) -> Fut<'a, OrgDraftView> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "organization draft open is unavailable".into(),
            ))
        })
    }
    fn save_org_draft<'a>(
        &'a self,
        _req: &'a OrgDraftSave,
        _key: &'a str,
    ) -> Fut<'a, OrgDraftSaved> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "organization draft save is unavailable".into(),
            ))
        })
    }
    fn preview_org_draft<'a>(
        &'a self,
        _req: &'a OrgDraftPreviewRequest,
        _key: &'a str,
    ) -> Fut<'a, OrgDraftPreview> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "organization draft preview is unavailable".into(),
            ))
        })
    }
    fn get_org_draft_review<'a>(
        &'a self,
        _id: &'a str,
        _key: &'a str,
    ) -> Fut<'a, OrgDraftReview> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "organization draft review is unavailable".into(),
            ))
        })
    }
    fn submit_org_draft<'a>(
        &'a self,
        _req: &'a OrgDraftSubmit,
        _key: &'a str,
    ) -> Fut<'a, OrgDraftSubmitted> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "organization draft submit is unavailable".into(),
            ))
        })
    }
    fn continue_org_draft<'a>(
        &'a self,
        _req: &'a OrgDraftContinue,
        _key: &'a str,
    ) -> Fut<'a, OrgDraftSaved> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "organization draft continue is unavailable".into(),
            ))
        })
    }
    fn list_org_moves<'a>(&'a self) -> Fut<'a, Vec<OrgMove>> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "organization position moves are unavailable".into(),
            ))
        })
    }
    fn get_org_move<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<OrgMove>> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "organization position move is unavailable".into(),
            ))
        })
    }
    fn preview_org_move<'a>(&'a self, _req: &'a OrgMoveInput) -> Fut<'a, OrgMovePreview> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "organization position move preview is unavailable".into(),
            ))
        })
    }
    fn submit_org_move<'a>(
        &'a self,
        _req: &'a OrgMoveSubmit,
        _key: &'a str,
    ) -> Fut<'a, OrgMoveSubmitted> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "organization position move submit is unavailable".into(),
            ))
        })
    }
    fn cancel_org_move<'a>(
        &'a self,
        _req: &'a OrgMoveCancel,
        _key: &'a str,
    ) -> Fut<'a, OrgMoveCancelled> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "organization position move cancel is unavailable".into(),
            ))
        })
    }
    fn get_roster<'a>(
        &'a self,
        _department_id: &'a str,
        _week_start: &'a str,
    ) -> Fut<'a, RosterData> {
        Box::pin(async { Err(PeopleError::Unavailable("roster is unavailable".into())) })
    }
    fn command_roster<'a>(
        &'a self,
        _req: &'a RosterCommand,
        _key: &'a str,
    ) -> Fut<'a, RosterCommanded> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "roster command is unavailable".into(),
            ))
        })
    }
    fn get_relationships<'a>(&'a self) -> Fut<'a, RelationshipsSnapshot> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "people relationships are unavailable".into(),
            ))
        })
    }
    fn preview_relationship<'a>(
        &'a self,
        _req: &'a RelationshipChange,
    ) -> Fut<'a, RelationshipPreview> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "relationship preview is unavailable".into(),
            ))
        })
    }
    fn apply_relationship<'a>(
        &'a self,
        _req: &'a RelationshipApply,
        _key: &'a str,
    ) -> Fut<'a, RelationshipApplied> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "relationship apply is unavailable".into(),
            ))
        })
    }
    fn get_person_directory<'a>(&'a self, _person_id: &'a str) -> Fut<'a, PersonDirectoryFacts> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "person directory facts are unavailable".into(),
            ))
        })
    }
    fn create_person<'a>(&'a self, _req: &'a PersonSave, _key: &'a str) -> Fut<'a, PersonSaved> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "person create is unavailable".into(),
            ))
        })
    }
    fn update_person<'a>(&'a self, _req: &'a PersonUpdate, _key: &'a str) -> Fut<'a, PersonSaved> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "person update is unavailable".into(),
            ))
        })
    }
    fn set_person_status<'a>(
        &'a self,
        _req: &'a PersonStatusCommand,
        _key: &'a str,
    ) -> Fut<'a, PersonStatusSaved> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "person status is unavailable".into(),
            ))
        })
    }
    fn invite_person_access<'a>(
        &'a self,
        _req: &'a DirectoryGrant,
        _key: &'a str,
    ) -> Fut<'a, PersonInvited> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "person invite is unavailable".into(),
            ))
        })
    }
    fn grant_person_access<'a>(
        &'a self,
        _req: &'a DirectoryGrant,
        _key: &'a str,
    ) -> Fut<'a, PersonAccessCommanded> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "person access grant is unavailable".into(),
            ))
        })
    }
    fn revoke_person_access<'a>(
        &'a self,
        _req: &'a DirectoryRevoke,
        _key: &'a str,
    ) -> Fut<'a, PersonAccessCommanded> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "person access revoke is unavailable".into(),
            ))
        })
    }
    fn retry_person_invitation<'a>(
        &'a self,
        _person_id: &'a str,
        _invitation_id: &'a str,
        _key: &'a str,
    ) -> Fut<'a, InvitationCommanded> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "person invitation retry is unavailable".into(),
            ))
        })
    }
    fn revoke_person_invitation<'a>(
        &'a self,
        _person_id: &'a str,
        _invitation_id: &'a str,
        _key: &'a str,
    ) -> Fut<'a, InvitationCommanded> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "person invitation revoke is unavailable".into(),
            ))
        })
    }
    fn list_hire_handoffs<'a>(&'a self) -> Fut<'a, Vec<HireHandoffQueueRow>> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "hire handoffs are unavailable".into(),
            ))
        })
    }
    fn get_hire_workspace<'a>(&'a self, _id: &'a str) -> Fut<'a, HireWorkspace> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "hire handoff workspace is unavailable".into(),
            ))
        })
    }
    fn create_hire_pay_group<'a>(
        &'a self,
        _req: &'a HirePayGroupCreate,
        _key: &'a str,
    ) -> Fut<'a, HirePayGroupCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "hire pay group create is unavailable".into(),
            ))
        })
    }
    fn consume_hire_handoff<'a>(
        &'a self,
        _req: &'a HireConsume,
        _key: &'a str,
    ) -> Fut<'a, HireConsumed> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "hire handoff consume is unavailable".into(),
            ))
        })
    }
    fn list_advances<'a>(&'a self) -> Fut<'a, AdvanceWorkspace> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll advances are unavailable".into(),
            ))
        })
    }
    fn request_advance<'a>(
        &'a self,
        _req: &'a AdvanceRequest,
        _key: &'a str,
    ) -> Fut<'a, AdvanceRequested> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll advance request is unavailable".into(),
            ))
        })
    }
    fn decide_advance<'a>(
        &'a self,
        _req: &'a AdvanceDecision,
        _key: &'a str,
    ) -> Fut<'a, AdvanceDecided> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll advance decision is unavailable".into(),
            ))
        })
    }
    fn list_recoveries<'a>(&'a self) -> Fut<'a, RecoveryWorkspace> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll recoveries are unavailable".into(),
            ))
        })
    }
    fn request_recovery<'a>(
        &'a self,
        _req: &'a RecoveryRequest,
        _key: &'a str,
    ) -> Fut<'a, RecoveryRequested> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll recovery request is unavailable".into(),
            ))
        })
    }
    fn consent_recovery<'a>(
        &'a self,
        _req: &'a RecoveryConsent,
        _key: &'a str,
    ) -> Fut<'a, RecoveryConsented> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll recovery consent is unavailable".into(),
            ))
        })
    }
    fn review_recovery<'a>(
        &'a self,
        _req: &'a RecoveryReview,
        _key: &'a str,
    ) -> Fut<'a, RecoveryReviewed> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll recovery review is unavailable".into(),
            ))
        })
    }
    fn recognize_recovery<'a>(
        &'a self,
        _req: &'a RecoveryRecognize,
        _key: &'a str,
    ) -> Fut<'a, RecoveryRecognized> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll recovery recognition is unavailable".into(),
            ))
        })
    }
    fn get_evaluation<'a>(&'a self) -> Fut<'a, EvaluationWorkspace> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "evaluation workspace is unavailable".into(),
            ))
        })
    }
    fn get_evaluation_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, EvaluationDetail> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "evaluation detail is unavailable".into(),
            ))
        })
    }
    fn get_evaluation_graph<'a>(&'a self) -> Fut<'a, EvaluationGraphWorkspace> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "evaluation graph is unavailable".into(),
            ))
        })
    }
    fn get_evaluation_definitions<'a>(
        &'a self,
    ) -> Fut<'a, EvaluationDefinitionsWorkspace> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "evaluation definitions are unavailable".into(),
            ))
        })
    }
    fn create_evaluation<'a>(
        &'a self,
        _req: &'a EvaluationCreate,
        _key: &'a str,
    ) -> Fut<'a, EvaluationCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "evaluation create is unavailable".into(),
            ))
        })
    }
    fn transition_evaluation<'a>(
        &'a self,
        _req: &'a EvaluationTransition,
        _key: &'a str,
    ) -> Fut<'a, EvaluationCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "evaluation transition is unavailable".into(),
            ))
        })
    }
    fn add_evaluation_evidence<'a>(
        &'a self,
        _req: &'a EvaluationEvidenceAdd,
        _key: &'a str,
    ) -> Fut<'a, EvaluationEvidenceAdded> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "evaluation evidence is unavailable".into(),
            ))
        })
    }
    fn list_hr_topics<'a>(&'a self) -> Fut<'a, Vec<String>> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "HR settings topics are unavailable".into(),
            ))
        })
    }
    fn get_hr_topic<'a>(&'a self, _topic: &'a str) -> Fut<'a, HrTopicData> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "HR settings topic is unavailable".into(),
            ))
        })
    }
    fn get_levels<'a>(&'a self) -> Fut<'a, LevelsData> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "staff levels are unavailable".into(),
            ))
        })
    }
    fn save_staff_level<'a>(
        &'a self,
        _req: &'a StaffLevelSave,
        _key: &'a str,
    ) -> Fut<'a, StaffLevelSaved> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "staff level save is unavailable".into(),
            ))
        })
    }
    fn save_level_leave_default<'a>(
        &'a self,
        _req: &'a LevelLeaveSave,
        _key: &'a str,
    ) -> Fut<'a, LevelLeaveSaved> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "level leave default save is unavailable".into(),
            ))
        })
    }
    fn install_staff_levels<'a>(&'a self, _key: &'a str) -> Fut<'a, StaffLevelsInstalled> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "staff level install is unavailable".into(),
            ))
        })
    }
    fn get_lifecycle<'a>(&'a self) -> Fut<'a, LifecycleData> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "lifecycle data is unavailable".into(),
            ))
        })
    }
    fn complete_lifecycle_task<'a>(
        &'a self,
        _req: &'a LifecycleTaskComplete,
        _key: &'a str,
    ) -> Fut<'a, LifecycleTaskDone> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "lifecycle task completion is unavailable".into(),
            ))
        })
    }
    fn preview_lifecycle<'a>(
        &'a self,
        _req: &'a LifecycleInput,
        _placement_only: bool,
        _key: &'a str,
    ) -> Fut<'a, LifecyclePreview> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "lifecycle preview is unavailable".into(),
            ))
        })
    }
    fn draft_lifecycle<'a>(
        &'a self,
        _req: &'a LifecycleInput,
        _placement_only: bool,
        _key: &'a str,
    ) -> Fut<'a, LifecycleSaved> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "lifecycle draft is unavailable".into(),
            ))
        })
    }
    fn submit_lifecycle<'a>(
        &'a self,
        _req: &'a LifecycleInput,
        _placement_only: bool,
        _token: &'a str,
        _supersede: Option<&'a BatchSupersede>,
        _key: &'a str,
    ) -> Fut<'a, LifecycleSaved> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "lifecycle submit is unavailable".into(),
            ))
        })
    }
    fn save_lifecycle_settings<'a>(
        &'a self,
        _req: &'a LifecycleSettingsSave,
        _key: &'a str,
    ) -> Fut<'a, LifecycleSettingsSaved> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "lifecycle settings save is unavailable".into(),
            ))
        })
    }
    fn rehire_lifecycle<'a>(
        &'a self,
        _req: &'a LifecycleRehire,
        _key: &'a str,
    ) -> Fut<'a, LifecycleRehireCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "lifecycle rehire is unavailable".into(),
            ))
        })
    }
    fn cancel_lifecycle_case<'a>(
        &'a self,
        _req: &'a LifecycleCancel,
        _key: &'a str,
    ) -> Fut<'a, LifecycleCancelled> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "lifecycle case cancel is unavailable".into(),
            ))
        })
    }
    fn preview_move_batch<'a>(
        &'a self,
        _req: &'a BatchMoveInput,
        _key: &'a str,
    ) -> Fut<'a, BatchMovePreview> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "placement batch preview is unavailable".into(),
            ))
        })
    }
    fn submit_move_batch<'a>(
        &'a self,
        _req: &'a BatchMoveInput,
        _token: &'a str,
        _key: &'a str,
    ) -> Fut<'a, BatchMoveSubmitted> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "placement batch submit is unavailable".into(),
            ))
        })
    }
    fn get_payroll_summary<'a>(&'a self) -> Fut<'a, PayrollSummary> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll summary is unavailable".into(),
            ))
        })
    }
    fn get_payroll_month<'a>(&'a self, _month: &'a str) -> Fut<'a, Vec<PayrollMonthRow>> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll month is unavailable".into(),
            ))
        })
    }
    fn get_posting_options<'a>(&'a self) -> Fut<'a, PostingOptions> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "posting options are unavailable".into(),
            ))
        })
    }
    fn get_thai_configuration<'a>(&'a self) -> Fut<'a, ThaiConfiguration> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "Thai payroll configuration is unavailable".into(),
            ))
        })
    }
    fn create_thai_profile<'a>(
        &'a self,
        _req: &'a ThaiProfileCreate,
        _key: &'a str,
    ) -> Fut<'a, ThaiProfileCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "Thai payroll profile create is unavailable".into(),
            ))
        })
    }
    fn decide_thai_profile<'a>(
        &'a self,
        _req: &'a ThaiProfileDecision,
        _key: &'a str,
    ) -> Fut<'a, ThaiProfileDecided> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "Thai payroll profile decision is unavailable".into(),
            ))
        })
    }
    fn get_posting_prerequisites<'a>(
        &'a self,
        _pay_group_id: Option<&'a str>,
    ) -> Fut<'a, PostingView> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "posting prerequisites are unavailable".into(),
            ))
        })
    }
    fn create_posting_chart<'a>(
        &'a self,
        _req: &'a PostingChartCreate,
        _key: &'a str,
    ) -> Fut<'a, PostingChartCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "posting chart create is unavailable".into(),
            ))
        })
    }
    fn create_posting_account<'a>(
        &'a self,
        _req: &'a PostingAccountCreate,
        _key: &'a str,
    ) -> Fut<'a, PostingAccountCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "posting account create is unavailable".into(),
            ))
        })
    }
    fn create_posting_period<'a>(
        &'a self,
        _req: &'a PostingPeriodCreate,
        _key: &'a str,
    ) -> Fut<'a, PostingPeriodCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "posting period create is unavailable".into(),
            ))
        })
    }
    fn create_posting_rate<'a>(
        &'a self,
        _req: &'a PostingRateCreate,
        _key: &'a str,
    ) -> Fut<'a, PostingRateCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "posting rate create is unavailable".into(),
            ))
        })
    }
    fn get_explorer_detail<'a>(
        &'a self,
        _kind: &'a str,
        _id: &'a str,
        _tab: &'a str,
    ) -> Fut<'a, ExplorerDetail> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "directory explorer detail is unavailable".into(),
            ))
        })
    }
    fn list_country_packs<'a>(&'a self) -> Fut<'a, Vec<CountryPack>> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "country packs are unavailable".into(),
            ))
        })
    }
    fn create_country_pack<'a>(
        &'a self,
        _req: &'a CountryPackCreate,
        _key: &'a str,
    ) -> Fut<'a, CountryPackCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "country pack create is unavailable".into(),
            ))
        })
    }
    fn transition_country_pack<'a>(
        &'a self,
        _req: &'a CountryPackTransition,
        _key: &'a str,
    ) -> Fut<'a, CountryPackTransitioned> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "country pack transition is unavailable".into(),
            ))
        })
    }
    fn get_holding_templates<'a>(&'a self) -> Fut<'a, HoldingTemplatesData> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "holding templates are unavailable".into(),
            ))
        })
    }
    fn publish_holding_template<'a>(
        &'a self,
        _req: &'a HoldingTemplatePublish,
        _key: &'a str,
    ) -> Fut<'a, HoldingTemplatePublished> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "holding template publish is unavailable".into(),
            ))
        })
    }
    fn preview_holding_template<'a>(
        &'a self,
        _req: &'a HoldingTemplatePreview,
        _key: &'a str,
    ) -> Fut<'a, HoldingTemplateAdopted> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "holding template preview is unavailable".into(),
            ))
        })
    }
    fn adopt_holding_template<'a>(
        &'a self,
        _req: &'a HoldingTemplateAdopt,
        _key: &'a str,
    ) -> Fut<'a, HoldingTemplateAdopted> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "holding template adopt is unavailable".into(),
            ))
        })
    }
    fn create_time_entry<'a>(
        &'a self,
        _req: &'a TimeEntryCreate,
        _key: &'a str,
    ) -> Fut<'a, TimeEntryCommanded> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "time entry create is unavailable".into(),
            ))
        })
    }
    fn update_time_entry<'a>(
        &'a self,
        _req: &'a TimeEntryUpdate,
        _key: &'a str,
    ) -> Fut<'a, TimeEntryCommanded> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "time entry update is unavailable".into(),
            ))
        })
    }
    fn reject_time_entry<'a>(
        &'a self,
        _req: &'a TimeEntryReview,
        _key: &'a str,
    ) -> Fut<'a, TimeEntryCommanded> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "time entry reject is unavailable".into(),
            ))
        })
    }
    fn approve_time_entry<'a>(
        &'a self,
        _req: &'a TimeEntryApprove,
        _key: &'a str,
    ) -> Fut<'a, TimeEntryCommanded> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "time entry approve is unavailable".into(),
            ))
        })
    }
    fn get_payment_batch<'a>(&'a self, _run_id: &'a str) -> Fut<'a, PaymentBatchView> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payment batch is unavailable".into(),
            ))
        })
    }
    fn create_payment_batch<'a>(
        &'a self,
        _req: &'a PaymentCreate,
        _key: &'a str,
    ) -> Fut<'a, PaymentCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payment batch create is unavailable".into(),
            ))
        })
    }
    fn approve_payment_batch<'a>(
        &'a self,
        _req: &'a PaymentApprove,
        _key: &'a str,
    ) -> Fut<'a, PaymentApproved> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payment batch approve is unavailable".into(),
            ))
        })
    }
    fn retry_payment_batch<'a>(
        &'a self,
        _req: &'a PaymentRetry,
        _key: &'a str,
    ) -> Fut<'a, PaymentRetried> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payment batch retry is unavailable".into(),
            ))
        })
    }
    fn export_payment_batch<'a>(
        &'a self,
        _req: &'a PaymentExport,
        _key: &'a str,
    ) -> Fut<'a, PaymentExported> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payment batch export is unavailable".into(),
            ))
        })
    }
    fn confirm_payment_batch<'a>(
        &'a self,
        _req: &'a PaymentConfirm,
        _key: &'a str,
    ) -> Fut<'a, PaymentConfirmed> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payment batch confirm is unavailable".into(),
            ))
        })
    }
    fn import_payment_batch<'a>(
        &'a self,
        _req: &'a PaymentImport,
        _key: &'a str,
    ) -> Fut<'a, PaymentConfirmed> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payment batch import is unavailable".into(),
            ))
        })
    }
    fn get_payment_batch_file<'a>(&'a self, _id: &'a str) -> Fut<'a, String> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payment batch file is unavailable".into(),
            ))
        })
    }
    fn get_mapping_workspace<'a>(&'a self) -> Fut<'a, MappingWorkspace> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll account mappings are unavailable".into(),
            ))
        })
    }
    fn list_cost_assignments<'a>(
        &'a self,
        _engagement_id: &'a str,
    ) -> Fut<'a, Vec<CostAssignmentRow>> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "cost assignments are unavailable".into(),
            ))
        })
    }
    fn save_account_mapping<'a>(
        &'a self,
        _req: &'a AccountMappingSave,
        _key: &'a str,
    ) -> Fut<'a, AccountMappingSaved> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll account mapping save is unavailable".into(),
            ))
        })
    }
    fn approve_account_mapping<'a>(
        &'a self,
        _req: &'a AccountMappingApprove,
        _key: &'a str,
    ) -> Fut<'a, AccountMappingApproved> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "payroll account mapping approve is unavailable".into(),
            ))
        })
    }
    fn verify_cost_assignment<'a>(
        &'a self,
        _req: &'a CostAssignmentVerify,
        _key: &'a str,
    ) -> Fut<'a, CostAssignmentVerified> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "cost assignment verify is unavailable".into(),
            ))
        })
    }
    fn create_engagement<'a>(
        &'a self,
        _req: &'a EngagementCreate,
        _key: &'a str,
    ) -> Fut<'a, EngagementCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "engagement create is unavailable".into(),
            ))
        })
    }
    fn assign_engagement_pay_group<'a>(
        &'a self,
        _req: &'a EngagementPayGroupAssign,
        _key: &'a str,
    ) -> Fut<'a, EngagementPayGroupAssigned> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "engagement pay-group assignment is unavailable".into(),
            ))
        })
    }
    fn transition_engagement<'a>(
        &'a self,
        _req: &'a EngagementTransition,
        _key: &'a str,
    ) -> Fut<'a, EngagementTransitioned> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "engagement transition is unavailable".into(),
            ))
        })
    }
    fn create_compensation<'a>(
        &'a self,
        _req: &'a CompensationCreate,
        _key: &'a str,
    ) -> Fut<'a, CompensationCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "compensation create is unavailable".into(),
            ))
        })
    }
    fn transition_compensation<'a>(
        &'a self,
        _req: &'a CompensationTransition,
        _key: &'a str,
    ) -> Fut<'a, CompensationTransitioned> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "compensation transition is unavailable".into(),
            ))
        })
    }
    fn create_pay_group<'a>(
        &'a self,
        _req: &'a PayGroupCreate,
        _key: &'a str,
    ) -> Fut<'a, PayGroupCreated> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "pay-group create is unavailable".into(),
            ))
        })
    }
    fn get_access_metadata<'a>(&'a self) -> Fut<'a, AccessMetadata> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "people access metadata is unavailable".into(),
            ))
        })
    }
    fn list_access_entries<'a>(
        &'a self,
        _node: &'a str,
        _query: &'a str,
        _cursor: &'a str,
    ) -> Fut<'a, AccessEntriesPage> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "people access entries are unavailable".into(),
            ))
        })
    }
    fn get_access_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, AccessDetail> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "people access detail is unavailable".into(),
            ))
        })
    }
    fn compare_access<'a>(&'a self, _ids: &'a [String]) -> Fut<'a, AccessComparison> {
        Box::pin(async {
            Err(PeopleError::Unavailable(
                "people access comparison is unavailable".into(),
            ))
        })
    }
}

pub fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes[..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..].iter().all(u8::is_ascii_digit)
    {
        return false;
    }
    let year: i32 = value[..4].parse().unwrap_or(0);
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..].parse().unwrap_or(0);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    };
    day >= 1 && day <= max
}

fn days_from_civil(date: &str) -> i64 {
    let mut year: i64 = date[..4].parse().unwrap_or(0);
    let month: i64 = date[5..7].parse().unwrap_or(0);
    let day: i64 = date[8..].parse().unwrap_or(0);
    if month <= 2 {
        year -= 1;
    }
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn date_span(start: &str, end: &str) -> Option<i64> {
    if !valid_date(start) || !valid_date(end) {
        return None;
    }
    Some(days_from_civil(end) - days_from_civil(start))
}

pub fn segment_ok(value: &str) -> bool {
    matches!(value, "full" | "first_half" | "second_half")
}

pub fn key_ok(key: &str) -> bool {
    valid_command_key(key)
}

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

const STALE_HEADERS: [&str; 6] = [
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
    "x-erpx-context-role",
    "x-erpx-context-roles",
    "x-erpx-requested-company",
];

fn authority_header(name: &str) -> bool {
    CTX_HEADERS
        .iter()
        .any(|seen| seen.eq_ignore_ascii_case(name))
        || STALE_HEADERS
            .iter()
            .any(|seen| seen.eq_ignore_ascii_case(name))
        || name.eq_ignore_ascii_case("x-erpx-context-user")
        || name.eq_ignore_ascii_case("x-erpx-context-record")
}

pub struct HttpPeoplePort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    context_user: Option<String>,
    context_user_explicit: bool,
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
            context_user: None,
            context_user_explicit: false,
            transport,
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        if !self.context_user_explicit && self.context_user.is_none() {
            let mut stamped = self
                .headers
                .iter()
                .filter(|(name, _)| name.as_str() == "x-erpx-context-user");
            if let Some((_, user_id)) = stamped.next() {
                let user_id = user_id.clone();
                if stamped.next().is_none()
                    && !user_id.is_empty()
                    && user_id.len() <= 256
                    && user_id.chars().all(|ch| (' '..='~').contains(&ch))
                {
                    self.context_user = Some(user_id);
                }
            }
        }
        self
    }

    pub fn with_context_user(mut self, user_id: impl Into<String>) -> Self {
        self.context_user_explicit = true;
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

    fn send_headers(&self) -> Vec<(String, String)> {
        let base = public_headers(
            &self.headers,
            &[
                "x-erpx-context-module",
                "x-erpx-context-destination",
                "x-erpx-context-proof",
                "x-erpx-context-role",
                "x-erpx-context-roles",
            ],
        );
        let strip_ctx = self.context.is_some();
        let mut kept_ids: Vec<String> = Vec::new();
        let mut out: Vec<(String, String)> = base
            .iter()
            .filter(|(name, _)| {
                if name.eq_ignore_ascii_case("x-erpx-context-record") {
                    return false;
                }
                if strip_ctx
                    && (CTX_HEADERS
                        .iter()
                        .any(|seen| seen.eq_ignore_ascii_case(name))
                        || name.eq_ignore_ascii_case("x-erpx-requested-company"))
                {
                    return false;
                }
                if authority_header(name) {
                    if kept_ids
                        .iter()
                        .any(|kept| kept.eq_ignore_ascii_case(name))
                    {
                        return false;
                    }
                    kept_ids.push(name.clone());
                }
                true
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
        out.retain(|(name, _)| !name.eq_ignore_ascii_case("x-erpx-context-user"));
        if let Some(user_id) = &self.context_user {
            out.push(("x-erpx-context-user".to_owned(), user_id.clone()));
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

    fn send_headers_with(&self, extra: &[(String, String)]) -> Vec<(String, String)> {
        let mut out = self.send_headers();
        let kept: Vec<(String, String)> = extra
            .iter()
            .filter(|(name, _)| !authority_header(name))
            .cloned()
            .collect();
        out.retain(|(name, _)| {
            !kept
                .iter()
                .any(|(seen, _)| seen.eq_ignore_ascii_case(name))
        });
        out.extend(kept);
        out
    }

    fn send(&self, suffix: &str) -> Result<TransportResponse, FetchError> {
        self.send_with(suffix, &[])
    }

    fn send_with(
        &self,
        suffix: &str,
        extra: &[(String, String)],
    ) -> Result<TransportResponse, FetchError> {
        if self.slug.is_empty() {
            return Err(FetchError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers_with(extra))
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

    fn get_with(
        &self,
        suffix: &str,
        extra: &[(String, String)],
    ) -> Result<TransportResponse, PeopleError> {
        self.send_with(suffix, extra)
            .map_err(FetchError::into_error)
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

    fn get_product_entry(&self) -> Result<TransportResponse, PeopleError> {
        let url = format!("{}/api/v1/account/switcher-context", self.base);
        let reply = self
            .transport
            .get(&url, &self.send_headers())
            .map_err(FetchError::Transport)
            .map_err(FetchError::into_error)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(FetchError::Http {
            status: reply.status,
            code: error_code(&reply.body),
            message: error_message(&reply.body)
                .unwrap_or_else(|| format!("http {}", reply.status)),
        }
        .into_error())
    }

    fn post_raw(
        &self,
        suffix: &str,
        body: &str,
        key: Option<&str>,
    ) -> Result<TransportResponse, FetchError> {
        if self.slug.is_empty() {
            return Err(FetchError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("content-type")
                && !name.eq_ignore_ascii_case("idempotency-key")
        });
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        if let Some(key) = key {
            if !key_ok(key) {
                return Err(FetchError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            headers.push(("idempotency-key".to_owned(), key.to_owned()));
        }
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(FetchError::Transport)?;
        if !(200..300).contains(&reply.status) {
            return Err(FetchError::Http {
                status: reply.status,
                code: error_code(&reply.body),
                message: error_message(&reply.body)
                    .unwrap_or_else(|| format!("http {}", reply.status)),
            });
        }
        Ok(reply)
    }

    fn post(
        &self,
        suffix: &str,
        body: &str,
        key: Option<&str>,
    ) -> Result<TransportResponse, PeopleError> {
        let reply = self
            .post_raw(suffix, body, key)
            .map_err(FetchError::into_error)?;
        data_of(&reply.body)?;
        Ok(reply)
    }

    fn patch_raw(
        &self,
        suffix: &str,
        body: &str,
        key: Option<&str>,
    ) -> Result<TransportResponse, FetchError> {
        if self.slug.is_empty() {
            return Err(FetchError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("content-type")
                && !name.eq_ignore_ascii_case("idempotency-key")
        });
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        if let Some(key) = key {
            if !key_ok(key) {
                return Err(FetchError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
            headers.push(("idempotency-key".to_owned(), key.to_owned()));
        }
        let reply = self
            .transport
            .patch(&self.url(suffix), &headers, body)
            .map_err(FetchError::Transport)?;
        if !(200..300).contains(&reply.status) {
            return Err(FetchError::Http {
                status: reply.status,
                code: error_code(&reply.body),
                message: error_message(&reply.body)
                    .unwrap_or_else(|| format!("http {}", reply.status)),
            });
        }
        Ok(reply)
    }

    fn patch(
        &self,
        suffix: &str,
        body: &str,
        key: Option<&str>,
    ) -> Result<TransportResponse, PeopleError> {
        let reply = self
            .patch_raw(suffix, body, key)
            .map_err(FetchError::into_error)?;
        data_of(&reply.body)?;
        Ok(reply)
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

    fn person_raw(&self, id: &str) -> Result<Option<Value>, PeopleError> {
        self.check_record(id, "person id is required")?;
        let suffix = format!("/people/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["PERSON_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        let raw = data
            .get("person")
            .ok_or_else(|| PeopleError::Unavailable("missing person".into()))?;
        Ok(Some(raw.clone()))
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
                status,
                code,
                message,
            } => match status {
                403 if matches!(
                    code.as_deref(),
                    Some("PACKAGE_REQUIRED" | "MODULE_UNAVAILABLE")
                ) =>
                {
                    PeopleError::Unavailable(message)
                }
                403 => PeopleError::Forbidden(message),
                401 => PeopleError::Unauthorized,
                404 => PeopleError::NotFound,
                400 | 422 => PeopleError::Invalid(message),
                _ => PeopleError::Unavailable(message),
            },
        }
    }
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
    let branch = match row.get("branch_name") {
        Some(Value::String(name)) if !name.is_empty() => name.clone(),
        Some(Value::String(_)) | Some(Value::Null) | None => opt_str(row, "branch_id")?,
        Some(_) => return None,
    };
    Some(Person {
        id,
        name: if legal.is_empty() { preferred } else { legal },
        email: opt_str(row, "email")?,
        job_title: opt_str(row, "job_title")?,
        branch,
        state: opt_str(row, "status")?,
    })
}

fn query_id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 180
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || byte == b'-'
                || byte == b'_'
                || byte == b'.'
                || byte == b':'
        })
}

fn org_id_ok(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 180
}

fn org_timezone_ok(value: &str) -> bool {
    if value.is_empty() || value.chars().count() > 80 {
        return false;
    }
    if matches!(value, "UTC" | "GMT" | "Etc/UTC" | "Etc/GMT") {
        return true;
    }
    let parts: Vec<&str> = value.split('/').collect();
    (1..=3).contains(&parts.len())
        && parts.iter().all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '+' | '.'))
        })
}

pub fn org_definition_ok(definition: &OrgDraftDefinition) -> bool {
    if definition.items.len() > 20
        || definition.reason.chars().count() > 1000
        || definition.effective_at < 1
        || !org_timezone_ok(&definition.timezone)
    {
        return false;
    }
    let mut keys: Vec<(&str, &str)> = Vec::new();
    for item in &definition.items {
        if !matches!(item.kind.as_str(), "person" | "position" | "department")
            || !org_id_ok(&item.id)
        {
            return false;
        }
        for field in [
            &item.position_id,
            &item.department_id,
            &item.level_id,
            &item.branch_id,
            &item.manager_person_id,
            &item.reports_to_position_id,
        ] {
            if let Some(value) = field {
                if !org_id_ok(value) {
                    return false;
                }
            }
        }
        if item.kind != "person"
            && (item.position_id.is_some()
                || item.manager_person_id.is_some()
                || item.supersede_legacy_case.is_some())
        {
            return false;
        }
        if item.kind != "position"
            && (item.department_id.is_some()
                || item.level_id.is_some()
                || item.reports_to_position_id.is_some())
        {
            return false;
        }
        if item.kind != "department" && item.branch_id.is_some() {
            return false;
        }
        if let Some(legacy) = &item.supersede_legacy_case {
            if !org_id_ok(&legacy.id) || legacy.expected_version < 1 {
                return false;
            }
        }
        let key = (item.kind.as_str(), item.id.as_str());
        if keys.contains(&key) {
            return false;
        }
        keys.push(key);
    }
    for value in definition.managers.values() {
        if let Some(manager) = value {
            if !org_id_ok(manager) {
                return false;
            }
        }
    }
    true
}

fn org_item_of(row: &Value) -> Option<OrgDraftItem> {
    let object = row.as_object()?;
    for key in object.keys() {
        if !matches!(
            key.as_str(),
            "kind"
                | "id"
                | "parked"
                | "positionId"
                | "departmentId"
                | "levelId"
                | "branchId"
                | "managerPersonId"
                | "reportsToPositionId"
                | "acceptRecommendedLeave"
                | "supersedeLegacyCase"
        ) {
            return None;
        }
    }
    let parked = object.get("parked")?.as_bool()?;
    let opt_id = |key: &str| -> Option<Option<String>> {
        match object.get(key) {
            None | Some(Value::Null) => Some(None),
            Some(value) => {
                let text = value.as_str()?;
                if org_id_ok(text) {
                    Some(Some(text.to_owned()))
                } else {
                    None
                }
            }
        }
    };
    let accept = match object.get("acceptRecommendedLeave") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_bool()?),
    };
    let legacy = match object.get("supersedeLegacyCase") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let legacy = value.as_object()?;
            for key in legacy.keys() {
                if key != "id" && key != "expectedVersion" {
                    return None;
                }
            }
            let id = legacy.get("id")?.as_str()?;
            let version = legacy.get("expectedVersion")?.as_i64()?;
            if !org_id_ok(id) || version < 1 {
                return None;
            }
            Some(OrgLegacyCase {
                id: id.to_owned(),
                expected_version: version,
            })
        }
    };
    Some(OrgDraftItem {
        kind: req_str(row, "kind")?,
        id: req_str(row, "id")?,
        parked,
        position_id: opt_id("positionId")?,
        department_id: opt_id("departmentId")?,
        level_id: opt_id("levelId")?,
        branch_id: opt_id("branchId")?,
        manager_person_id: opt_id("managerPersonId")?,
        reports_to_position_id: opt_id("reportsToPositionId")?,
        accept_recommended_leave: accept,
        supersede_legacy_case: legacy,
    })
}

fn org_definition_of(row: &Value) -> Option<OrgDraftDefinition> {
    let object = row.as_object()?;
    for key in object.keys() {
        if !matches!(
            key.as_str(),
            "items" | "reason" | "effectiveAt" | "timezone" | "managers" | "leave"
        ) {
            return None;
        }
    }
    let items: Vec<OrgDraftItem> = object
        .get("items")?
        .as_array()?
        .iter()
        .map(org_item_of)
        .collect::<Option<Vec<_>>>()?;
    let mut managers = std::collections::BTreeMap::new();
    match object.get("managers") {
        None | Some(Value::Null) => {}
        Some(Value::Object(map)) => {
            for (key, value) in map {
                match value {
                    Value::Null => {
                        managers.insert(key.clone(), None);
                    }
                    Value::String(text) if org_id_ok(text) => {
                        managers.insert(key.clone(), Some(text.clone()));
                    }
                    _ => return None,
                }
            }
        }
        _ => return None,
    }
    let mut leave = std::collections::BTreeMap::new();
    match object.get("leave") {
        None | Some(Value::Null) => {}
        Some(Value::Object(map)) => {
            for (key, value) in map {
                leave.insert(key.clone(), value.as_bool()?);
            }
        }
        _ => return None,
    }
    let definition = OrgDraftDefinition {
        items,
        reason: req_str(row, "reason")?,
        effective_at: object.get("effectiveAt")?.as_i64()?,
        timezone: req_str(row, "timezone")?,
        managers,
        leave,
    };
    if org_definition_ok(&definition) {
        Some(definition)
    } else {
        None
    }
}

fn org_draft_of(row: &Value) -> Option<OrgDraft> {
    let company_id = req_str(row, "company_id")?;
    let owner_id = req_str(row, "owner_id")?;
    let state = req_str(row, "state")?;
    let version = row.get("version")?.as_i64()?;
    let base_snapshot = row.get("base_snapshot")?.clone();
    if !query_id_ok(&company_id)
        || !query_id_ok(&owner_id)
        || !matches!(state.as_str(), "draft" | "submitted" | "discarded")
        || version < 1
        || !base_snapshot.is_object()
    {
        return None;
    }
    Some(OrgDraft {
        id: id_of(row)?,
        company_id,
        owner_id,
        state,
        version,
        definition: org_definition_of(row.get("definition")?)?,
        base_snapshot,
        created_at: row.get("created_at")?.as_i64()?,
        updated_at: row.get("updated_at")?.as_i64()?,
    })
}

fn org_request_of(row: &Value) -> Option<OrgDraftRequest> {
    let keys: Vec<String> = match row.get("item_keys") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|v| v.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()?,
        _ => return None,
    };
    Some(OrgDraftRequest {
        id: id_of(row)?,
        item_keys: keys,
        state: req_str(row, "state")?,
        last_error: opt_text_of(row, "last_error").flatten(),
        change_id: opt_text_of(row, "change_id").flatten(),
    })
}

fn org_requests_of(data: &Value) -> Option<Vec<OrgDraftRequest>> {
    match data.get("requests") {
        None | Some(Value::Null) => Some(Vec::new()),
        Some(Value::Array(rows)) => rows.iter().map(org_request_of).collect(),
        _ => None,
    }
}

fn org_view_of(data: &Value) -> Option<OrgDraftView> {
    let draft = match data.get("draft") {
        None | Some(Value::Null) => None,
        Some(row) => Some(org_draft_of(row)?),
    };
    let recent = match data.get("recent") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(rows)) => {
            let mut out = Vec::new();
            for row in rows {
                out.push(OrgRecentDraft {
                    id: id_of(row)?,
                    updated_at: row.get("updated_at").and_then(Value::as_i64).unwrap_or(0),
                    count: row.get("count").and_then(Value::as_i64).unwrap_or(0),
                });
            }
            out
        }
        _ => return None,
    };
    Some(OrgDraftView {
        draft,
        requests: org_requests_of(data)?,
        recent,
    })
}

fn org_saved_of(data: &Value) -> Option<OrgDraftSaved> {
    Some(OrgDraftSaved {
        draft: org_draft_of(data.get("draft")?)?,
        requests: org_requests_of(data)?,
    })
}

fn org_texts_of(row: &Value, key: &str) -> Option<Vec<String>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|value| value.as_str().map(str::to_owned))
            .collect(),
        _ => None,
    }
}

fn org_rows_of<T>(data: &Value, key: &str, parse: fn(&Value) -> Option<T>) -> Option<Vec<T>> {
    match data.get(key) {
        None | Some(Value::Null) => Some(Vec::new()),
        Some(Value::Array(rows)) => rows.iter().map(|row| parse(row)).collect(),
        _ => None,
    }
}

fn org_placement_of(row: &Value) -> Option<OrgDraftPlacement> {
    Some(OrgDraftPlacement {
        position_id: opt_id_of(row, "positionId")?,
        branch_id: opt_id_of(row, "branchId")?,
        department_id: opt_id_of(row, "departmentId")?,
        level_id: opt_id_of(row, "levelId")?,
        manager_person_id: opt_id_of(row, "managerPersonId")?,
    })
}

fn org_diff_row_of(row: &Value) -> Option<OrgDraftDiffRow> {
    let diff = OrgDraftDiffRow {
        key: req_str(row, "key")?,
        kind: req_str(row, "kind")?,
        id: req_str(row, "id")?,
        label: req_str(row, "label")?,
        before: req_str(row, "before")?,
        after: req_str(row, "after")?,
        affected: org_texts_of(row, "affected")?,
        blockers: org_texts_of(row, "blockers")?,
    };
    if diff.key.trim().is_empty()
        || !query_id_ok(&diff.id)
        || !matches!(diff.kind.as_str(), "person" | "position" | "department")
    {
        return None;
    }
    Some(diff)
}

fn org_preview_legacy_of(row: &Value) -> Option<OrgDraftPreviewLegacy> {
    let legacy = OrgDraftPreviewLegacy {
        engagement_id: req_str(row, "engagementId")?,
        id: req_str(row, "id")?,
        version: row.get("version")?.as_i64()?,
        status: req_str(row, "status")?,
    };
    if legacy.version < 1
        || !query_id_ok(&legacy.engagement_id)
        || !query_id_ok(&legacy.id)
        || legacy.status.trim().is_empty()
    {
        return None;
    }
    Some(legacy)
}

fn org_affected_of(row: &Value) -> Option<OrgDraftAffectedPerson> {
    let person = OrgDraftAffectedPerson {
        id: req_str(row, "id")?,
        name: req_str(row, "name")?,
        before: org_placement_of(row.get("before")?)?,
        after: org_placement_of(row.get("after")?)?,
        direct: row.get("direct")?.as_bool()?,
    };
    if !query_id_ok(&person.id) {
        return None;
    }
    Some(person)
}

fn org_leave_impact_of(row: &Value) -> Option<OrgDraftLeaveImpact> {
    let impact = OrgDraftLeaveImpact {
        engagement_id: req_str(row, "engagementId")?,
        note: req_str(row, "note")?,
    };
    if !query_id_ok(&impact.engagement_id) {
        return None;
    }
    Some(impact)
}

fn org_policy_impact_of(row: &Value) -> Option<OrgDraftPolicyImpact> {
    let impact = OrgDraftPolicyImpact {
        added: row.get("added")?.as_i64()?,
        removed: row.get("removed")?.as_i64()?,
        retained: row.get("retained")?.as_i64()?,
    };
    if impact.added < 0 || impact.removed < 0 || impact.retained < 0 {
        return None;
    }
    Some(impact)
}

fn org_preview_of(data: &Value, expected_version: i64) -> Option<OrgDraftPreview> {
    let preview = OrgDraftPreview {
        stale_sources: org_texts_of(data, "staleSources")?,
        ready: data.get("ready")?.as_bool()?,
        token: req_str(data, "token")?,
        version: data.get("version")?.as_i64()?,
        diff: org_rows_of(data, "diff", org_diff_row_of)?,
        blockers: org_texts_of(data, "blockers")?,
        legacy: org_rows_of(data, "legacy", org_preview_legacy_of)?,
        affected_people: org_rows_of(data, "affectedPeople", org_affected_of)?,
        leave_impact: org_rows_of(data, "leaveImpact", org_leave_impact_of)?,
        policy_impact: org_policy_impact_of(data.get("policyImpact")?)?,
    };
    if preview.version != expected_version
        || preview.token.trim().is_empty()
        || preview.ready != preview.blockers.is_empty()
    {
        return None;
    }
    Some(preview)
}

fn org_move_placement_of(row: &Value) -> Option<OrgMovePlacement> {
    Some(OrgMovePlacement {
        branch_id: opt_id_of(row, "branchId")?,
        department_id: opt_id_of(row, "departmentId")?,
        level_id: opt_id_of(row, "levelId")?,
        manager_person_id: opt_id_of(row, "managerPersonId")?,
    })
}

fn org_move_person_of(row: &Value) -> Option<OrgMovePerson> {
    Some(OrgMovePerson {
        engagement_id: word_of(row, "engagementId")?,
        person_id: word_of(row, "personId")?,
        name: req_str(row, "name")?,
        before: org_move_placement_of(row.get("before")?)?,
        after: org_move_placement_of(row.get("after")?)?,
        leave_effective_from: opt_id_of(row, "leaveEffectiveFrom")?,
        leave_note: req_str(row, "leaveNote")?,
    })
}

fn org_move_source_of(row: &Value) -> Option<OrgMovePolicySource> {
    Some(OrgMovePolicySource {
        rule_id: word_of(row, "ruleId")?,
        kind: req_str(row, "kind")?,
        id: word_of(row, "id")?,
    })
}

fn org_move_sources_of(row: &Value, key: &str) -> Option<Vec<OrgMovePolicySource>> {
    row.get(key)?
        .as_array()?
        .iter()
        .map(org_move_source_of)
        .collect()
}

fn org_move_impact_of(row: &Value) -> Option<OrgMovePolicyImpact> {
    Some(OrgMovePolicyImpact {
        connection_id: word_of(row, "connectionId")?,
        gpo_id: word_of(row, "gpoId")?,
        user_filter_group_id: word_of(row, "userFilterGroupId")?,
        computer_target_ou_id: word_of(row, "computerTargetOuId")?,
        before_sources: org_move_sources_of(row, "beforeSources")?,
        after_sources: org_move_sources_of(row, "afterSources")?,
    })
}

fn org_move_impacts_of(row: &Value, key: &str) -> Option<Vec<OrgMovePolicyImpact>> {
    row.get(key)?
        .as_array()?
        .iter()
        .map(org_move_impact_of)
        .collect()
}

fn org_move_preview_of(row: &Value) -> Option<OrgMovePreview> {
    let preview_token = word_of(row, "previewToken")?;
    let expires_at = int_of(row, "expiresAt")?;
    let ready = bool_of(row, "ready")?;
    let blockers: Vec<String> = row
        .get("blockers")?
        .as_array()?
        .iter()
        .map(|value| value.as_str().map(str::to_owned))
        .collect::<Option<Vec<String>>>()?;
    let affected_count = int_of(row, "affectedCount")?;
    let effective_at = int_of(row, "effectiveAt")?;
    if expires_at < 1 || affected_count < 0 || effective_at < 1 || ready != blockers.is_empty() {
        return None;
    }
    let changes = row.get("policyChanges")?;
    Some(OrgMovePreview {
        preview_token,
        expires_at,
        ready,
        blockers,
        before: org_move_placement_of(row.get("before")?)?,
        after: org_move_placement_of(row.get("after")?)?,
        people: row
            .get("people")?
            .as_array()?
            .iter()
            .map(org_move_person_of)
            .collect::<Option<Vec<OrgMovePerson>>>()?,
        policy_changes: OrgMovePolicyChanges {
            added: org_move_impacts_of(changes, "added")?,
            removed: org_move_impacts_of(changes, "removed")?,
            retained: org_move_impacts_of(changes, "retained")?,
        },
        affected_count,
        effective_at,
        timezone: word_of(row, "timezone")?,
    })
}

fn org_move_input_of(row: &Value) -> Option<OrgMoveInput> {
    let manager_assignments: Vec<OrgMoveManager> = row
        .get("managerAssignments")?
        .as_array()?
        .iter()
        .map(|item| {
            let manager_person_id = match item.get("managerPersonId")? {
                Value::Null => None,
                Value::String(value) if !value.is_empty() => Some(value.clone()),
                _ => return None,
            };
            Some(OrgMoveManager {
                engagement_id: word_of(item, "engagementId")?,
                manager_person_id,
            })
        })
        .collect::<Option<Vec<OrgMoveManager>>>()?;
    let reports_to_position_id = match row.get("reportsToPositionId") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(value)) if !value.is_empty() => Some(Some(value.clone())),
        Some(_) => return None,
    };
    let input = OrgMoveInput {
        position_id: word_of(row, "positionId")?,
        expected_version: int_of(row, "expectedVersion")?,
        target_kind: req_str(row, "targetKind")?,
        target_id: word_of(row, "targetId")?,
        effective_at: int_of(row, "effectiveAt")?,
        timezone: req_str(row, "timezone")?,
        manager_assignments,
        reports_to_position_id,
        reason: req_str(row, "reason")?,
    };
    check_org_move_input(&input).ok()?;
    Some(input)
}

fn org_move_of(row: &Value) -> Option<OrgMove> {
    let status = req_str(row, "status")?;
    if !ORG_MOVE_STATUSES.contains(&status.as_str()) {
        return None;
    }
    let applied_at = match row.get("applied_at")? {
        Value::Null => None,
        Value::Number(number) => Some(number.as_i64()?),
        _ => return None,
    };
    let last_error = match row.get("last_error")? {
        Value::Null => None,
        Value::String(value) => Some(value.clone()),
        _ => return None,
    };
    let definition = org_move_input_of(row.get("definition")?)?;
    let preview = org_move_preview_of(row.get("preview")?)?;
    let effective_at = int_of(row, "effective_at")?;
    if effective_at < 1
        || effective_at != definition.effective_at
        || preview.effective_at != definition.effective_at
        || preview.timezone != definition.timezone
    {
        return None;
    }
    Some(OrgMove {
        id: word_of(row, "id")?,
        company_id: word_of(row, "company_id")?,
        position_id: word_of(row, "position_id")?,
        status,
        version: version_of(row, "version")?,
        effective_at,
        definition,
        preview,
        created_by: word_of(row, "created_by")?,
        created_at: int_of(row, "created_at")?,
        updated_at: int_of(row, "updated_at")?,
        applied_at,
        last_error,
    })
}

fn org_move_input_value(input: &OrgMoveInput) -> Value {
    let mut value = serde_json::json!({
        "positionId": input.position_id,
        "expectedVersion": input.expected_version,
        "targetKind": input.target_kind,
        "targetId": input.target_id,
        "effectiveAt": input.effective_at,
        "timezone": input.timezone,
        "managerAssignments": input
            .manager_assignments
            .iter()
            .map(|item| serde_json::json!({
                "engagementId": item.engagement_id,
                "managerPersonId": item.manager_person_id,
            }))
            .collect::<Vec<Value>>(),
        "reason": input.reason.trim(),
    });
    if let Some(reports_to) = &input.reports_to_position_id {
        value["reportsToPositionId"] = serde_json::json!(reports_to);
    }
    value
}

fn org_item_value(item: &OrgDraftItem) -> Value {
    let mut value = serde_json::json!({
        "kind": item.kind,
        "id": item.id,
        "parked": item.parked,
    });
    if let Some(v) = &item.position_id {
        value["positionId"] = Value::String(v.clone());
    }
    if let Some(v) = &item.department_id {
        value["departmentId"] = Value::String(v.clone());
    }
    if let Some(v) = &item.level_id {
        value["levelId"] = Value::String(v.clone());
    }
    if let Some(v) = &item.branch_id {
        value["branchId"] = Value::String(v.clone());
    }
    if let Some(v) = &item.manager_person_id {
        value["managerPersonId"] = Value::String(v.clone());
    }
    if let Some(v) = &item.reports_to_position_id {
        value["reportsToPositionId"] = Value::String(v.clone());
    }
    if let Some(v) = item.accept_recommended_leave {
        value["acceptRecommendedLeave"] = Value::Bool(v);
    }
    if let Some(legacy) = &item.supersede_legacy_case {
        value["supersedeLegacyCase"] = serde_json::json!({
            "id": legacy.id,
            "expectedVersion": legacy.expected_version,
        });
    }
    value
}

fn org_definition_value(definition: &OrgDraftDefinition) -> Value {
    serde_json::json!({
        "items": definition.items.iter().map(org_item_value).collect::<Vec<_>>(),
        "reason": definition.reason,
        "effectiveAt": definition.effective_at,
        "timezone": definition.timezone,
        "managers": definition.managers,
        "leave": definition.leave,
    })
}

fn profile_fields_of(row: &Value) -> Option<ProfileFields> {
    let legal = opt_str(row, "legal_name")?;
    let preferred = opt_str(row, "preferred_name")?;
    Some(ProfileFields {
        name: if legal.is_empty() { preferred } else { legal },
        email: opt_str(row, "email").unwrap_or_default(),
        work_email: opt_str(row, "work_email").unwrap_or_default(),
        phone: opt_str(row, "phone").unwrap_or_default(),
        work_phone: opt_str(row, "work_phone").unwrap_or_default(),
        job_title: opt_str(row, "job_title").unwrap_or_default(),
        worker_type: opt_str(row, "worker_type").unwrap_or_default(),
        employment_type: opt_str(row, "employment_type").unwrap_or_default(),
        start_date: opt_str(row, "start_date").unwrap_or_default(),
        end_date: opt_str(row, "end_date").unwrap_or_default(),
        level_name: opt_str(row, "level_name").unwrap_or_default(),
        engagement_status: opt_str(row, "engagement_status").unwrap_or_default(),
    })
}

fn person_profile_of(data: &Value, person_id: &str, engagement_id: &str) -> Option<PersonProfile> {
    let selection = data.get("selection")?;
    if req_str(selection, "kind")? != "person" || req_str(selection, "id")? != engagement_id {
        return None;
    }
    if req_str(data, "tab")? != "Profile" {
        return None;
    }
    let tab_rows = data.get("tabs")?.as_array()?;
    if tab_rows.is_empty() || tab_rows.len() > 8 {
        return None;
    }
    let mut tabs = Vec::new();
    for row in tab_rows {
        let tab = row.as_str()?;
        if tab.is_empty() || tab.len() > 40 || tabs.iter().any(|seen| seen == tab) {
            return None;
        }
        tabs.push(tab.to_owned());
    }
    if !tabs.iter().any(|tab| tab == "Profile") {
        return None;
    }
    let fields = match data.get("privatePerson") {
        None | Some(Value::Null) => None,
        Some(private) if private.is_object() => match private.get("person") {
            None | Some(Value::Null) => None,
            Some(person) if person.is_object() => {
                if req_str(person, "id").as_deref() != Some(person_id)
                    || req_str(person, "engagement_id").as_deref() != Some(engagement_id)
                {
                    return None;
                }
                profile_fields_of(person)
            }
            _ => return None,
        },
        _ => return None,
    };
    Some(PersonProfile {
        person_id: person_id.to_owned(),
        engagement_id: engagement_id.to_owned(),
        tabs,
        fields,
    })
}

fn person_directory_facts_of(row: &Value) -> Option<PersonDirectoryFacts> {
    Some(PersonDirectoryFacts {
        person_id: id_of(row)?,
        version: version_of(row, "version")?,
        status: word_of(row, "status")?,
        engagement_id: opt_id_of(row, "engagement_id")?,
        engagement_version: opt_version_of(row, "engagement_version")?,
        engagement_status: opt_text_of(row, "engagement_status")?,
        legal_name: opt_str(row, "legal_name")?,
        preferred_name: opt_text_of(row, "preferred_name")?,
        email: opt_str(row, "email")?,
        phone: opt_text_of(row, "phone")?,
        work_email: opt_text_of(row, "work_email")?,
        work_phone: opt_text_of(row, "work_phone")?,
        country_code: word_of(row, "country_code")?,
        branch_id: word_of(row, "branch_id")?,
        department_id: opt_id_of(row, "department_id")?,
        job_title: word_of(row, "job_title")?,
        worker_type: word_of(row, "worker_type")?,
        employment_type: word_of(row, "employment_type")?,
        start_date: date_of(row, "start_date")?,
        currency: word_of(row, "currency")?,
        manager_person_id: opt_id_of(row, "manager_person_id")?,
        level_id: opt_id_of(row, "level_id")?,
        position_id: opt_id_of(row, "position_id")?,
    })
}

fn run_of(row: &Value) -> Option<Run> {
    let period_start = req_str(row, "period_start")?;
    let period_end = req_str(row, "period_end")?;
    let pay_date = req_str(row, "pay_date")?;
    if !valid_date(&period_start)
        || !valid_date(&period_end)
        || !valid_date(&pay_date)
        || period_end < period_start
    {
        return None;
    }
    Some(Run {
        id: id_of(row)?,
        pay_group_id: req_str(row, "pay_group_id").unwrap_or_default(),
        period_start,
        period_end,
        pay_date,
        currency: req_str(row, "currency")?,
        state: req_str(row, "status")?,
        net_minor: net_of(row)?,
        version: row.get("version").and_then(Value::as_i64).unwrap_or(0),
    })
}

fn run_detail_of(row: &Value) -> Option<RunDetail> {
    let mode = req_str(row, "mode")?;
    if !matches!(mode.as_str(), "preview" | "final_pay" | "production") {
        return None;
    }
    let version = row.get("version").and_then(Value::as_i64)?;
    if version < 1 {
        return None;
    }
    let input_digest = opt_id_of(row, "input_digest")?;
    if let Some(digest) = &input_digest {
        if !run_digest_ok(digest) {
            return None;
        }
    }
    Some(RunDetail {
        id: id_of(row)?,
        state: req_str(row, "status")?,
        mode,
        version,
        input_digest,
        submitted_by: opt_id_of(row, "submitted_by")?,
        approved_by: opt_id_of(row, "approved_by")?,
        posted_by: opt_id_of(row, "posted_by")?,
        adjustment_of_run_id: opt_id_of(row, "adjustment_of_run_id")?,
        net_minor: net_of(row).unwrap_or(None),
    })
}

fn readiness_blocker_of(row: &Value) -> Option<RunReadinessBlocker> {
    let code = req_str(row, "code")?;
    if code.trim().is_empty() {
        return None;
    }
    let message = req_str(row, "message")?;
    if message.trim().is_empty() {
        return None;
    }
    let href = match opt_text_of(row, "href")? {
        None => None,
        Some(value) if !value.is_empty() => Some(value),
        Some(_) => return None,
    };
    Some(RunReadinessBlocker {
        code,
        message,
        href,
    })
}

fn run_readiness_of(row: &Value) -> Option<RunReadiness> {
    let run_id = req_str(row, "runId")?;
    if run_id.trim().is_empty() {
        return None;
    }
    let status = req_str(row, "status")?;
    if status.trim().is_empty() {
        return None;
    }
    let version = row.get("version").and_then(Value::as_i64)?;
    if version < 1 {
        return None;
    }
    let input_digest = opt_id_of(row, "inputDigest")?;
    if let Some(digest) = &input_digest {
        if !run_digest_ok(digest) {
            return None;
        }
    }
    let ready_to_calculate = row.get("readyToCalculate").and_then(Value::as_bool)?;
    let ready_to_submit = row.get("readyToSubmit").and_then(Value::as_bool)?;
    let ready_to_approve = row.get("readyToApprove").and_then(Value::as_bool)?;
    let source_fresh = row.get("sourceFresh").and_then(Value::as_bool)?;
    if (ready_to_submit || ready_to_approve) && !(ready_to_calculate && source_fresh) {
        return None;
    }
    let blockers = row
        .get("blockers")?
        .as_array()?
        .iter()
        .map(readiness_blocker_of)
        .collect::<Option<Vec<_>>>()?;
    Some(RunReadiness {
        run_id,
        status,
        version,
        input_digest,
        ready_to_calculate,
        ready_to_submit,
        ready_to_approve,
        source_fresh,
        blockers,
    })
}

fn correction_of(row: &Value) -> Option<RunCorrection> {
    let status = req_str(row, "status")?;
    if !CORRECTION_STATUSES.contains(&status.as_str()) {
        return None;
    }
    let version = row.get("version").and_then(Value::as_i64)?;
    let run_version = row.get("run_version").and_then(Value::as_i64)?;
    let run_revision = row.get("run_revision").and_then(Value::as_i64)?;
    if version < 1 || run_version < 1 || run_revision < 1 {
        return None;
    }
    Some(RunCorrection {
        id: id_of(row)?,
        run_id: req_str(row, "run_id")?,
        status,
        version,
        run_version,
        run_revision,
        reason: req_str(row, "reason")?,
        requested_by: req_str(row, "requested_by")?,
        reviewed_by: opt_id_of(row, "reviewed_by")?,
        review_reason: opt_text_of(row, "review_reason")?,
    })
}

fn correction_view_of(
    data: &Value,
    run_id: &str,
    actor_id: String,
    permissions: Vec<String>,
    branch_id: Option<String>,
    department_id: Option<String>,
) -> Option<RunCorrectionView> {
    let raw_run = data.get("run")?;
    let run = run_detail_of(raw_run)?;
    if run.id != run_id {
        return None;
    }
    let raw = data.get("corrections")?.as_array()?;
    let mut corrections = Vec::with_capacity(raw.len());
    for row in raw {
        let entry = correction_of(row)?;
        if entry.run_id != run_id {
            return None;
        }
        corrections.push(entry);
    }
    Some(RunCorrectionView {
        run_id: run_id.to_owned(),
        run_has_digest: run.input_digest.is_some(),
        corrections,
        actor_id,
        permissions,
        branch_id,
        department_id,
        run_state: run.state,
        run_version: run.version,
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

fn num_of(row: &Value, key: &str) -> Option<f64> {
    row.get(key)?.as_f64()
}

fn opt_num(row: &Value, key: &str) -> Option<Option<f64>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::Number(_)) => row.get(key)?.as_f64().map(Some),
        _ => None,
    }
}

fn opt_text_of(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(value)) => Some(Some(value.clone())),
        _ => None,
    }
}

fn items_of(data: &Value, key: &str) -> Option<Vec<LeaveItem>> {
    match data.get(key) {
        None | Some(Value::Null) => Some(Vec::new()),
        Some(Value::Array(rows)) => {
            let items: Vec<LeaveItem> =
                rows.iter().map(leave_item_of).collect::<Option<Vec<_>>>()?;
            if items
                .iter()
                .enumerate()
                .any(|(index, item)| items[..index].iter().any(|seen| seen.id == item.id))
            {
                return None;
            }
            Some(items)
        }
        _ => None,
    }
}

fn leave_item_of(row: &Value) -> Option<LeaveItem> {
    let start = req_str(row, "start_date")?;
    if !valid_date(&start) {
        return None;
    }
    let end_date = opt_text_of(row, "end_date")?;
    if let Some(end) = &end_date {
        if !valid_date(end) || end < &start {
            return None;
        }
    }
    let state = req_str(row, "state")?;
    if id_of(row).is_none() || state.trim().is_empty() {
        return None;
    }
    let days = row.get("days")?.as_i64()?;
    if !(0..=366).contains(&days) {
        return None;
    }
    let units = opt_num(row, "calculated_units")?;
    if let Some(units) = units {
        if !units.is_finite() || units <= 0.0 || units > 366.0 {
            return None;
        }
    }
    let version = row.get("version")?.as_i64()?;
    if version < 1 {
        return None;
    }
    Some(LeaveItem {
        id: id_of(row)?,
        number: req_str(row, "number").unwrap_or_default(),
        start_date: start,
        end_date,
        units,
        days,
        state,
        leave_type_name: opt_text_of(row, "leave_type_name")?,
        version,
    })
}

fn leave_summary_of(data: &Value) -> Option<LeaveSummary> {
    let balances_value = data.get("balances")?.as_array()?;
    let mut balances: Vec<LeaveBalance> = Vec::new();
    for row in balances_value {
        let kind = row.get("type")?;
        let id = id_of(kind)?;
        let name = req_str(kind, "name")?;
        if name.trim().is_empty() {
            return None;
        }
        let available = num_of(row, "available")?;
        let reserved = num_of(row, "reserved")?;
        let used = num_of(row, "used")?;
        let accrued = num_of(row, "accrued")?;
        if ![available, reserved, used, accrued]
            .iter()
            .all(|value| value.is_finite())
            || balances.iter().any(|seen| seen.id == id)
        {
            return None;
        }
        balances.push(LeaveBalance {
            id,
            code: req_str(kind, "code")?,
            name,
            tracked: kind.get("tracked")?.as_bool()?,
            available,
            reserved,
            used,
            accrued,
        });
    }
    let (policy_id, policy_name, policy_version) = match data.get("policy") {
        None | Some(Value::Null) => (None, String::new(), 0),
        Some(policy) => (
            Some(id_of(policy)?),
            req_str(policy, "name").unwrap_or_default(),
            policy.get("version").and_then(Value::as_i64).unwrap_or(0),
        ),
    };
    let mut holidays = Vec::new();
    match data.get("holidays") {
        None | Some(Value::Null) => {}
        Some(Value::Array(rows)) => {
            for row in rows {
                let date = req_str(row, "holiday_date")?;
                if !valid_date(&date) {
                    return None;
                }
                holidays.push(LeaveHoliday {
                    date,
                    name: req_str(row, "name").unwrap_or_default(),
                });
            }
        }
        _ => return None,
    }
    Some(LeaveSummary {
        setup_required: data.get("setupRequired")?.as_bool()?,
        setup_message: opt_text_of(data, "setupMessage")?,
        policy_id,
        policy_name,
        policy_version,
        balances,
        upcoming: items_of(data, "upcoming")?,
        pending: items_of(data, "pending")?,
        history: items_of(data, "history")?,
        holidays,
    })
}

fn leave_calendar_of(row: &Value) -> Option<LeaveCalendar> {
    let name = req_str(row, "name")?;
    if !trimmed_in(&name, 1, 100) || name.trim() != name {
        return None;
    }
    Some(LeaveCalendar {
        id: id_of(row)?,
        name,
    })
}

fn leave_admin_of(data: &Value) -> Option<LeaveAdminData> {
    let rows = data.get("calendars")?.as_array()?;
    let mut calendars = Vec::with_capacity(rows.len());
    for row in rows {
        calendars.push(leave_calendar_of(row)?);
    }
    Some(LeaveAdminData { calendars })
}

fn check_leave_calendar_create(req: &LeaveCalendarCreate) -> Result<(), PeopleError> {
    if !trimmed_in(&req.name, 1, 100) {
        return Err(PeopleError::Invalid(
            "Enter a calendar name between 1 and 100 characters.".into(),
        ));
    }
    if !trimmed_in(&req.timezone, 1, 80) {
        return Err(PeopleError::Invalid(
            "Enter a timezone between 1 and 80 characters.".into(),
        ));
    }
    Ok(())
}

fn leave_calendar_create_value(req: &LeaveCalendarCreate) -> Value {
    serde_json::json!({
        "resource": "calendar",
        "name": req.name.trim(),
        "timezone": req.timezone.trim(),
    })
}

fn check_leave_holiday_create(req: &LeaveHolidayCreate) -> Result<(), PeopleError> {
    if req.calendar_id.trim().is_empty() {
        return Err(PeopleError::Invalid("Choose a holiday calendar.".into()));
    }
    if !valid_date(req.date.trim()) {
        return Err(PeopleError::Invalid(
            "Enter a valid date as YYYY-MM-DD.".into(),
        ));
    }
    if !trimmed_in(&req.name, 1, 100) {
        return Err(PeopleError::Invalid(
            "Enter a holiday name between 1 and 100 characters.".into(),
        ));
    }
    Ok(())
}

fn leave_holiday_create_value(req: &LeaveHolidayCreate) -> Value {
    serde_json::json!({
        "resource": "holiday",
        "calendarId": req.calendar_id.trim(),
        "date": req.date.trim(),
        "name": req.name.trim(),
    })
}

fn leave_admin_created_of(data: &Value) -> Option<LeaveAdminCreated> {
    Some(LeaveAdminCreated { id: id_of(data)? })
}

fn leave_type_of(row: &Value) -> Option<LeaveType> {
    Some(LeaveType {
        id: id_of(row)?,
        name: word_of(row, "name")?,
        tracked: bool_of(row, "tracked")?,
    })
}

fn leave_policy_of(row: &Value) -> Option<LeavePolicyVersion> {
    let effective_from = date_of(row, "effective_from")?;
    Some(LeavePolicyVersion {
        id: id_of(row)?,
        name: word_of(row, "name")?,
        version: version_of(row, "version")?,
        effective_to: eff_to_of(row, "effective_to", &effective_from)?,
        effective_from,
    })
}

fn leave_engagement_of(row: &Value) -> Option<LeaveEngagement> {
    Some(LeaveEngagement {
        id: id_of(row)?,
        name: word_of(row, "name")?,
        worker_type: word_of(row, "worker_type")?,
    })
}

fn leave_assignment_of(row: &Value) -> Option<LeaveAssignment> {
    let effective_from = date_of(row, "effective_from")?;
    Some(LeaveAssignment {
        id: id_of(row)?,
        name: word_of(row, "name")?,
        policy: word_of(row, "policy")?,
        effective_to: eff_to_of(row, "effective_to", &effective_from)?,
        version: version_of(row, "version")?,
        effective_from,
    })
}

fn leave_eligibility_of(row: &Value) -> Option<LeaveEligibility> {
    Some(LeaveEligibility {
        engagement_id: word_of(row, "engagement_id")?,
        eligible: bool_of(row, "eligible")?,
        version: version_of(row, "version")?,
        top_level: bool_of(row, "top_level")?,
    })
}

fn leave_holiday_row_of(row: &Value) -> Option<LeaveHolidayRow> {
    Some(LeaveHolidayRow {
        id: id_of(row)?,
        calendar_id: word_of(row, "calendar_id")?,
        holiday_date: date_of(row, "holiday_date")?,
        name: word_of(row, "name")?,
    })
}

fn leave_settings_of(data: &Value) -> Option<LeaveSettingsData> {
    if req_str(data, "topic").as_deref() != Some("leave") {
        return None;
    }
    Some(LeaveSettingsData {
        types: benefit_rows(data, "types", 1000, leave_type_of)?,
        policies: benefit_rows(data, "policies", 1000, leave_policy_of)?,
        calendars: benefit_rows(data, "calendars", 1000, leave_calendar_of)?,
        engagements: benefit_rows(data, "engagements", 1000, leave_engagement_of)?,
        assignments: benefit_rows(data, "assignments", 1000, leave_assignment_of)?,
        eligibilities: benefit_rows(data, "eligibilities", 1000, leave_eligibility_of)?,
        holidays: benefit_rows(data, "holidays", 1000, leave_holiday_row_of)?,
    })
}

fn invalid(msg: &str) -> PeopleError {
    PeopleError::Invalid(msg.into())
}

fn check_leave_type_create(req: &LeaveTypeCreate) -> Result<(), PeopleError> {
    if !trimmed_in(&req.code, 1, 40) {
        return Err(invalid("Enter a leave type code between 1 and 40 characters."));
    }
    if !trimmed_in(&req.name, 1, 100) {
        return Err(invalid("Enter a leave type name between 1 and 100 characters."));
    }
    if req.description.chars().count() > 500 || req.evidence_note.chars().count() > 500 {
        return Err(invalid("Keep descriptions within 500 characters."));
    }
    if let Some(units) = req.evidence_after_units
        && (!units.is_finite() || units <= 0.0)
    {
        return Err(invalid("Evidence must be required after a positive number of days."));
    }
    Ok(())
}

fn leave_type_create_value(req: &LeaveTypeCreate) -> Value {
    serde_json::json!({
        "resource": "type",
        "code": req.code.trim(),
        "name": req.name.trim(),
        "description": req.description,
        "tracked": req.tracked,
        "evidenceAfterUnits": req.evidence_after_units,
        "evidenceNote": req.evidence_note,
    })
}

fn check_leave_rule(req: &LeavePolicyRule) -> Result<(), PeopleError> {
    if req.leave_type_id.trim().is_empty() {
        return Err(invalid("Choose a leave type for every policy rule."));
    }
    if !LEAVE_GRANT_KINDS.contains(&req.grant_kind.as_str()) {
        return Err(invalid("Choose a grant kind for every policy rule."));
    }
    if !req.grant_units.is_finite()
        || req.grant_units < 0.0
        || !req.accrual_units.is_finite()
        || req.accrual_units < 0.0
    {
        return Err(invalid("Rule units cannot be negative."));
    }
    if req.grant_kind == "accrual" && (req.accrual_period.is_none() || req.accrual_units <= 0.0) {
        return Err(invalid("Choose a positive accrual amount and period."));
    }
    if let Some(period) = &req.accrual_period
        && !LEAVE_ACCRUAL_PERIODS.contains(&period.as_str())
    {
        return Err(invalid("Choose a valid accrual period."));
    }
    if let Some(limit) = req.carryover_limit
        && (!limit.is_finite() || limit < 0.0)
    {
        return Err(invalid("Carryover limit cannot be negative."));
    }
    if let Some(purpose) = &req.evidence_purpose
        && !LEAVE_EVIDENCE_PURPOSES.contains(&purpose.as_str())
    {
        return Err(invalid("Choose a valid evidence purpose."));
    }
    if let Some(units) = req.evidence_min_units
        && (!units.is_finite() || units <= 0.0 || units > 365.0)
    {
        return Err(invalid("Evidence minimum units must be between 0.5 and 365 days."));
    }
    if !(0..=100).contains(&req.evidence_min_count) {
        return Err(invalid("Evidence file count must be between 0 and 100."));
    }
    if !LEAVE_EVIDENCE_DUE_STAGES.contains(&req.evidence_due_stage.as_str()) {
        return Err(invalid("Choose a valid evidence due stage."));
    }
    if !(0..=365).contains(&req.evidence_grace_days) {
        return Err(invalid("Evidence grace days must be between 0 and 365."));
    }
    if req.evidence_note.chars().count() > 500 {
        return Err(invalid("Keep evidence guidance within 500 characters."));
    }
    let configured = req.evidence_purpose.is_some()
        || req.evidence_min_units.is_some()
        || req.evidence_min_count > 0;
    if configured
        && (req.evidence_purpose.is_none()
            || req.evidence_min_units.is_none()
            || req.evidence_min_count < 1)
    {
        return Err(invalid(
            "Evidence rules need a purpose, minimum leave units, and at least one required file.",
        ));
    }
    Ok(())
}

fn check_leave_policy_create(req: &LeavePolicyCreate) -> Result<(), PeopleError> {
    if !trimmed_in(&req.policy_key, 1, 80) {
        return Err(invalid("Enter a policy key between 1 and 80 characters."));
    }
    if req.version < 1 {
        return Err(invalid("Policy version must be positive."));
    }
    if !trimmed_in(&req.name, 1, 100) {
        return Err(invalid("Enter a policy name between 1 and 100 characters."));
    }
    if !valid_date(req.effective_from.trim()) {
        return Err(invalid("Enter a valid effective-from date as YYYY-MM-DD."));
    }
    if let Some(to) = &req.effective_to {
        if !valid_date(to.trim()) {
            return Err(invalid("Enter a valid effective-to date as YYYY-MM-DD."));
        }
        if to.trim() < req.effective_from.trim() {
            return Err(invalid("Effective end must not precede the start."));
        }
    }
    if !trimmed_in(&req.timezone, 1, 80) {
        return Err(invalid("Enter a timezone between 1 and 80 characters."));
    }
    if req.workweek.is_empty() || req.workweek.iter().any(|day| !(1..=7).contains(day)) {
        return Err(invalid("Choose at least one workweek day between 1 and 7."));
    }
    if req.rules.is_empty() {
        return Err(invalid("Add at least one policy rule."));
    }
    for rule in &req.rules {
        check_leave_rule(rule)?;
    }
    if req
        .rules
        .iter()
        .map(|rule| rule.leave_type_id.trim())
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        != req.rules.len()
    {
        return Err(invalid("Use one rule per leave type in this policy."));
    }
    Ok(())
}

fn leave_policy_create_value(req: &LeavePolicyCreate) -> Value {
    serde_json::json!({
        "resource": "policy",
        "policyKey": req.policy_key.trim(),
        "version": req.version,
        "name": req.name.trim(),
        "effectiveFrom": req.effective_from.trim(),
        "effectiveTo": req.effective_to.as_deref().map(str::trim),
        "timezone": req.timezone.trim(),
        "workweek": req.workweek,
        "allowNegative": req.allow_negative,
        "rules": req.rules.iter().map(|rule| serde_json::json!({
            "leaveTypeId": rule.leave_type_id.trim(),
            "grantKind": rule.grant_kind,
            "grantUnits": rule.grant_units,
            "accrualUnits": rule.accrual_units,
            "accrualPeriod": rule.accrual_period,
            "carryoverLimit": rule.carryover_limit,
            "employeeEligible": rule.employee_eligible,
            "contractorEligible": rule.contractor_eligible,
            "evidencePurpose": rule.evidence_purpose,
            "evidenceMinUnits": rule.evidence_min_units,
            "evidenceMinCount": rule.evidence_min_count,
            "evidenceDueStage": rule.evidence_due_stage,
            "evidenceGraceDays": rule.evidence_grace_days,
            "evidenceNote": rule.evidence_note.trim(),
        })).collect::<Vec<Value>>(),
    })
}

fn date_range_ok(from: &str, to: &Option<String>) -> bool {
    valid_date(from.trim())
        && to
            .as_ref()
            .map(|to| valid_date(to.trim()) && to.trim() >= from.trim())
            .unwrap_or(true)
}

fn check_leave_assignment_create(req: &LeaveAssignmentCreate) -> Result<(), PeopleError> {
    if req.engagement_id.trim().is_empty() || req.policy_version_id.trim().is_empty() {
        return Err(invalid("Choose staff and a policy version."));
    }
    if !date_range_ok(&req.effective_from, &req.effective_to) {
        return Err(invalid("Effective end must not precede the start."));
    }
    Ok(())
}

fn leave_assignment_create_value(req: &LeaveAssignmentCreate) -> Value {
    serde_json::json!({
        "resource": "assignment",
        "engagementId": req.engagement_id.trim(),
        "policyVersionId": req.policy_version_id.trim(),
        "calendarId": req.calendar_id.as_deref().map(str::trim),
        "effectiveFrom": req.effective_from.trim(),
        "effectiveTo": req.effective_to.as_deref().map(str::trim),
    })
}

fn check_leave_assignment_end(req: &LeaveAssignmentEnd) -> Result<(), PeopleError> {
    if req.id.trim().is_empty() {
        return Err(invalid("Choose a policy assignment."));
    }
    if req.expected_version < 1 {
        return Err(invalid("Reload the assignment before ending it."));
    }
    if !valid_date(req.effective_to.trim()) {
        return Err(invalid("Enter a valid end date as YYYY-MM-DD."));
    }
    Ok(())
}

fn leave_assignment_end_value(req: &LeaveAssignmentEnd) -> Value {
    serde_json::json!({
        "resource": "assignment_end",
        "id": req.id.trim(),
        "expectedVersion": req.expected_version,
        "effectiveTo": req.effective_to.trim(),
    })
}

fn check_leave_adjustment_create(req: &LeaveAdjustmentCreate) -> Result<(), PeopleError> {
    if req.engagement_id.trim().is_empty() || req.leave_type_id.trim().is_empty() {
        return Err(invalid("Choose staff and a leave type."));
    }
    if !req.units.is_finite() || req.units == 0.0 || !(-365.0..=365.0).contains(&req.units) {
        return Err(invalid("Enter adjustment units between -365 and 365, excluding zero."));
    }
    if !valid_date(req.effective_date.trim()) {
        return Err(invalid("Enter a valid effective date as YYYY-MM-DD."));
    }
    if !trimmed_in(&req.note, 1, 500) {
        return Err(invalid("Enter a reason between 1 and 500 characters."));
    }
    Ok(())
}

fn leave_adjustment_create_value(req: &LeaveAdjustmentCreate) -> Value {
    serde_json::json!({
        "resource": "adjustment",
        "engagementId": req.engagement_id.trim(),
        "leaveTypeId": req.leave_type_id.trim(),
        "units": req.units,
        "effectiveDate": req.effective_date.trim(),
        "note": req.note.trim(),
    })
}

fn leave_preview_of(data: &Value, want: &LeavePreviewRequest) -> Option<LeavePreview> {
    let units = num_of(data, "units")?;
    if !units.is_finite() || units <= 0.0 || units > 366.0 {
        return None;
    }
    let day_rows = data.get("days")?.as_array()?;
    if day_rows.is_empty() || day_rows.len() > 366 {
        return None;
    }
    let mut days = Vec::new();
    let mut total = 0.0;
    for row in day_rows {
        let date = req_str(row, "date")?;
        let segment = req_str(row, "segment")?;
        let day_units = num_of(row, "units")?;
        if !valid_date(&date) || !segment_ok(&segment) || day_units <= 0.0 {
            return None;
        }
        total += day_units;
        days.push(LeaveDay {
            date,
            segment,
            units: day_units,
            source: req_str(row, "source")?,
        });
    }
    if (total - units).abs() > 0.001 {
        return None;
    }
    let kind = data.get("leaveType")?;
    let leave_type_id = id_of(kind)?;
    if leave_type_id != want.leave_type_id {
        return None;
    }
    let policy = data.get("policy")?;
    let evidence = data.get("evidence")?.clone();
    if !evidence.is_object() {
        return None;
    }
    let mut accounts = Vec::new();
    for row in data.get("accounts")?.as_array()? {
        accounts.push(LeaveAccount {
            year: row.get("year")?.as_i64()?,
            units: num_of(row, "units")?,
            available: num_of(row, "available")?,
            reserved: num_of(row, "reserved")?,
            used: num_of(row, "used")?,
            accrued: num_of(row, "accrued")?,
        });
    }
    let mut blockers = Vec::new();
    for item in data.get("blockers")?.as_array()? {
        blockers.push(item.as_str()?.to_owned());
    }
    let mut approvers = Vec::new();
    for row in data.get("approverRoute")?.as_array()? {
        approvers.push(LeaveApprover {
            stage: req_str(row, "stage")?,
            name: req_str(row, "name")?,
        });
    }
    Some(LeavePreview {
        units,
        days,
        accounts,
        balance_before: opt_num(data, "balanceBefore")?,
        balance_after: opt_num(data, "balanceAfter")?,
        can_submit: data.get("canSubmit")?.as_bool()?,
        blockers,
        evidence_required: data.get("evidenceRequired")?.as_bool()?,
        evidence_due_stage: evidence
            .get("dueStage")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        evidence_note: req_str(data, "evidenceNote").unwrap_or_default(),
        evidence,
        policy_id: id_of(policy)?,
        policy_name: req_str(policy, "name")?,
        policy_version: policy.get("version")?.as_i64()?,
        leave_type_id,
        leave_type_name: req_str(kind, "name")?,
        tracked: kind.get("tracked")?.as_bool()?,
        approvers,
    })
}

fn leave_write_of(
    data: &Value,
    want_id: &str,
    want_version: i64,
) -> Option<(String, Option<String>)> {
    if id_of(data)? != want_id {
        return None;
    }
    let state = req_str(data, "state")?;
    if state.trim().is_empty() {
        return None;
    }
    if data.get("version")?.as_i64()? != want_version {
        return None;
    }
    let cancellation_state = opt_text_of(data, "cancellationState")?;
    if cancellation_state
        .as_deref()
        .is_some_and(|value| value.trim().is_empty())
    {
        return None;
    }
    Some((state, cancellation_state))
}

fn leave_detail_of(data: &Value, want_id: &str) -> Option<LeaveDetail> {
    if id_of(data)? != want_id {
        return None;
    }
    let start = req_str(data, "start_date")?;
    if !valid_date(&start) {
        return None;
    }
    let end_date = opt_text_of(data, "end_date")?;
    if let Some(end) = &end_date {
        if !valid_date(end) || end < &start {
            return None;
        }
    }
    let state = req_str(data, "state")?;
    if state.trim().is_empty() {
        return None;
    }
    let version = data.get("version")?.as_i64()?;
    if version < 1 {
        return None;
    }
    let days = data.get("days")?.as_i64()?;
    if !(0..=366).contains(&days) {
        return None;
    }
    let units = opt_num(data, "calculated_units")?;
    if let Some(units) = units {
        if !units.is_finite() || units <= 0.0 || units > 366.0 {
            return None;
        }
    }
    let leave_type_id = opt_text_of(data, "leave_type_id")?;
    if leave_type_id
        .as_deref()
        .is_some_and(|value| value.trim().is_empty())
    {
        return None;
    }
    let handover_note = opt_text_of(data, "handover_note")?.unwrap_or_default();
    if handover_note.encode_utf16().count() > 2048 {
        return None;
    }
    let mut permitted_actions = Vec::new();
    let rows = data.get("permittedActions")?.as_array()?;
    if rows.len() > 16 {
        return None;
    }
    for row in rows {
        let action = row.as_str()?;
        if !matches!(
            action,
            "save"
                | "submit"
                | "cancel"
                | "approve"
                | "reject"
                | "override_approve"
                | "override_reject"
                | "approve_cancellation"
                | "reject_cancellation"
        ) {
            return None;
        }
        permitted_actions.push(action.to_owned());
    }
    Some(LeaveDetail {
        id: want_id.to_owned(),
        number: req_str(data, "number").unwrap_or_default(),
        start_date: start,
        end_date,
        units,
        days,
        state,
        cancellation_state: opt_text_of(data, "cancellation_state")?,
        decision_note: opt_text_of(data, "decision_note")?,
        leave_type_id,
        handover_note,
        version,
        permitted_actions,
    })
}

pub fn valid_local_time(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 16
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
    {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| {
        let mut number = 0usize;
        for &byte in &bytes[range] {
            if !byte.is_ascii_digit() {
                return None;
            }
            number = number * 10 + usize::from(byte - b'0');
        }
        Some(number)
    };
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute)) = (
        digits(0..4),
        digits(5..7),
        digits(8..10),
        digits(11..13),
        digits(14..16),
    ) else {
        return false;
    };
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    hour <= 23 && minute <= 59 && (1..=days_in_month).contains(&day)
}

pub const OVERTIME_ACTIONS: [&str; 9] = [
    "save",
    "submit",
    "authorize",
    "actuals",
    "verify",
    "approve",
    "return",
    "reject",
    "withdraw",
];

fn check_overtime_details(details: &OvertimeDetails) -> Result<(), PeopleError> {
    if !matches!(details.mode.as_str(), "advance" | "retrospective") {
        return Err(PeopleError::Invalid(
            "Choose when this overtime happens.".into(),
        ));
    }
    if !valid_local_time(&details.start_local) || !valid_local_time(&details.end_local) {
        return Err(PeopleError::Invalid(
            "Use valid start and end times.".into(),
        ));
    }
    if details.end_local <= details.start_local {
        return Err(PeopleError::Invalid("End must be after start.".into()));
    }
    if details.timezone.trim().is_empty() || details.timezone.len() > 80 {
        return Err(PeopleError::Invalid("Choose a valid time zone.".into()));
    }
    let reason_len = details.reason.trim().len();
    if !(3..=2048).contains(&reason_len) {
        return Err(PeopleError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    }
    if details.late_explanation.trim().len() > 2048 {
        return Err(PeopleError::Invalid("Explanation is too long.".into()));
    }
    if !(0..=1439).contains(&details.break_minutes) {
        return Err(PeopleError::Invalid("Use a valid break length.".into()));
    }
    if let Some(shift) = &details.roster_shift_id {
        if shift.len() > 180 {
            return Err(PeopleError::Invalid("Use a valid roster shift.".into()));
        }
    }
    Ok(())
}

fn overtime_minutes_ok(starts_at: i64, ends_at: i64, break_minutes: i64, minutes: i64) -> bool {
    if ends_at <= starts_at || !(0..=1439).contains(&break_minutes) {
        return false;
    }
    let elapsed_ms = ends_at - starts_at;
    if elapsed_ms % 60_000 != 0 {
        return false;
    }
    let elapsed = elapsed_ms / 60_000;
    if elapsed <= 0 || elapsed > 1440 || break_minutes >= elapsed {
        return false;
    }
    minutes == elapsed - break_minutes && (1..=1440).contains(&minutes)
}

fn overtime_details_of(data: &Value) -> Option<OvertimeDetails> {
    let roster = match data.get("rosterShiftId") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if value.is_empty() => None,
        Some(Value::String(value)) if value.len() <= 180 => Some(value.clone()),
        _ => return None,
    };
    let break_minutes = data.get("breakMinutes")?.as_i64()?;
    if !(0..=1439).contains(&break_minutes) {
        return None;
    }
    let details = OvertimeDetails {
        mode: req_str(data, "mode")?,
        start_local: req_str(data, "startLocal")?,
        end_local: req_str(data, "endLocal")?,
        timezone: req_str(data, "timezone")?,
        break_minutes,
        reason: req_str(data, "reason")?,
        late_explanation: req_str(data, "lateExplanation").unwrap_or_default(),
        roster_shift_id: roster,
    };
    if !matches!(details.mode.as_str(), "advance" | "retrospective")
        || !valid_local_time(&details.start_local)
        || !valid_local_time(&details.end_local)
        || details.end_local <= details.start_local
        || details.timezone.is_empty()
        || details.timezone.len() > 80
        || !(3..=2048).contains(&details.reason.trim().len())
        || details.late_explanation.trim().len() > 2048
    {
        return None;
    }
    Some(details)
}

fn overtime_item_of(row: &Value) -> Option<OvertimeItem> {
    let id = id_of(row)?;
    let state = req_str(row, "state")?;
    if state.trim().is_empty() {
        return None;
    }
    let starts_at = row.get("starts_at")?.as_i64()?;
    let ends_at = row.get("ends_at")?.as_i64()?;
    let minutes = row.get("minutes")?.as_i64()?;
    let break_minutes = row.get("break_minutes")?.as_i64()?;
    if !overtime_minutes_ok(starts_at, ends_at, break_minutes, minutes) {
        return None;
    }
    let version = row.get("version")?.as_i64()?;
    if version < 1 {
        return None;
    }
    let details = overtime_details_of(&row.get("details")?.clone())?;
    let own = OvertimeDetails {
        mode: req_str(row, "mode")?,
        start_local: req_str(row, "start_local")?,
        end_local: req_str(row, "end_local")?,
        timezone: req_str(row, "timezone")?,
        break_minutes,
        reason: req_str(row, "reason")?,
        late_explanation: req_str(row, "late_explanation")?,
        roster_shift_id: match row.get("roster_shift_id") {
            Some(Value::Null) | None => None,
            Some(Value::String(value)) => Some(value.clone()),
            _ => return None,
        },
    };
    if own != details {
        return None;
    }
    let mut permitted_actions: Vec<String> = Vec::new();
    let actions = row.get("permittedActions")?.as_array()?;
    if actions.len() > OVERTIME_ACTIONS.len() {
        return None;
    }
    for action in actions {
        let action = action.as_str()?;
        if !OVERTIME_ACTIONS.contains(&action)
            || permitted_actions.iter().any(|seen| seen == action)
        {
            return None;
        }
        permitted_actions.push(action.to_owned());
    }
    let approval = row.get("approval")?;
    if !approval.is_object() {
        return None;
    }
    let can_decide = match approval.get("canDecide") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        _ => return None,
    };
    let can_override = match approval.get("canOverride") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        _ => return None,
    };
    if !row
        .get("handoff")
        .is_some_and(|value| value.is_object() || value.is_null())
    {
        return None;
    }
    Some(OvertimeItem {
        id,
        state,
        minutes,
        version,
        details,
        decision_note: req_str(row, "decision_note")?,
        permitted_actions,
        can_decide,
        can_override,
    })
}

fn overtime_preview_of(data: &Value, want: &OvertimePreviewRequest) -> Option<OvertimePreview> {
    let details = overtime_details_of(data)?;
    if details != want.details {
        return None;
    }
    let starts_at = data.get("startsAt")?.as_i64()?;
    let ends_at = data.get("endsAt")?.as_i64()?;
    let minutes = data.get("minutes")?.as_i64()?;
    if !overtime_minutes_ok(starts_at, ends_at, details.break_minutes, minutes) {
        return None;
    }
    let hours = data.get("hours")?.as_f64()?;
    if !hours.is_finite() || (hours - minutes as f64 / 60.0).abs() > 0.001 {
        return None;
    }
    let mut blockers = Vec::new();
    for item in data.get("blockers")?.as_array()? {
        blockers.push(item.as_str()?.to_owned());
    }
    let mut reviewers = Vec::new();
    for item in data.get("reviewers")?.as_array()? {
        if !item.is_object() {
            return None;
        }
        reviewers.push(OvertimeReviewer {
            stage: req_str(item, "stage")?,
            user_id: req_str(item, "userId")?,
            name: req_str(item, "name")?,
        });
    }
    Some(OvertimePreview {
        details,
        starts_at,
        ends_at,
        minutes,
        hours,
        blockers,
        can_submit: data.get("canSubmit")?.as_bool()?,
        reviewers,
    })
}

fn overtime_body(details: &OvertimeDetails) -> String {
    serde_json::json!({
        "mode": details.mode,
        "startLocal": details.start_local,
        "endLocal": details.end_local,
        "timezone": details.timezone,
        "breakMinutes": details.break_minutes,
        "reason": details.reason,
        "lateExplanation": details.late_explanation,
        "rosterShiftId": details.roster_shift_id,
    })
    .to_string()
}

fn check_leave_dates(
    leave_type_id: &str,
    start: &str,
    end: &str,
    start_segment: &str,
    end_segment: &str,
) -> Result<(), PeopleError> {
    if leave_type_id.trim().is_empty() || leave_type_id.len() > 180 {
        return Err(PeopleError::Invalid("Choose a leave type.".into()));
    }
    if !valid_date(start) || !valid_date(end) {
        return Err(PeopleError::Invalid("Use valid leave dates.".into()));
    }
    if end < start {
        return Err(PeopleError::Invalid(
            "End date must be on or after the start date.".into(),
        ));
    }
    match date_span(start, end) {
        Some(span) if span <= 365 => {}
        _ => {
            return Err(PeopleError::Invalid(
                "A request can cover at most 366 calendar dates.".into(),
            ));
        }
    }
    if !segment_ok(start_segment) || !segment_ok(end_segment) {
        return Err(PeopleError::Invalid("Choose a valid day portion.".into()));
    }
    Ok(())
}

fn payslip_item_of(row: &Value) -> Option<PayslipItem> {
    let run_id = req_str(row, "runId")?;
    if run_id.is_empty() {
        return None;
    }
    let run_revision = row.get("runRevision")?.as_i64()?;
    if run_revision < 1 {
        return None;
    }
    let pay_date = req_str(row, "payDate")?;
    if !valid_date(&pay_date) {
        return None;
    }
    let currency = req_str(row, "currency")?;
    if currency.trim().is_empty() {
        return None;
    }
    let gross_minor = row.get("grossMinor")?.as_i64()?;
    let deductions_minor = row.get("deductionsMinor")?.as_i64()?;
    let net_minor = row.get("netMinor")?.as_i64()?;
    if gross_minor.checked_sub(deductions_minor) != Some(net_minor) {
        return None;
    }
    let source_digest = req_str(row, "sourceDigest")?;
    let checksum = req_str(row, "checksum")?;
    if source_digest.is_empty() || checksum.is_empty() {
        return None;
    }
    let issued_at = row.get("issuedAt")?.as_i64()?;
    if issued_at < 0 {
        return None;
    }
    Some(PayslipItem {
        id: id_of(row)?,
        run_id,
        run_revision,
        pay_date,
        currency,
        gross_minor,
        deductions_minor,
        net_minor,
        source_digest,
        checksum,
        issued_at,
        employee_name: req_str(row, "employeeName")?,
    })
}

fn payslip_components_of(snapshot: &Value) -> Option<Vec<PayslipComponent>> {
    let result = snapshot.get("result")?;
    if !result.is_object() {
        return None;
    }
    let explanation = match result.get("explanation") {
        None | Some(Value::Null) => return Some(Vec::new()),
        Some(value) if value.is_object() => value,
        _ => return None,
    };
    let rows = match explanation.get("components") {
        None | Some(Value::Null) => return Some(Vec::new()),
        Some(Value::Array(rows)) => rows,
        _ => return None,
    };
    if rows.len() > 1024 {
        return None;
    }
    let mut components = Vec::new();
    for row in rows {
        if !row.is_object() {
            return None;
        }
        let included = match row.get("includedInTotals") {
            None | Some(Value::Null) | Some(Value::Bool(true)) => true,
            Some(Value::Bool(false)) => false,
            _ => return None,
        };
        if !included {
            continue;
        }
        components.push(PayslipComponent {
            label: req_str(row, "label")?,
            kind: req_str(row, "kind")?,
            amount_minor: row.get("amountMinor")?.as_i64()?,
        });
    }
    Some(components)
}

fn payslip_detail_of(
    data: &Value,
    want_id: &str,
    want_company: Option<&str>,
) -> Option<PayslipDetail> {
    if id_of(data)? != want_id {
        return None;
    }
    let checksum = req_str(data, "checksum")?;
    if checksum.is_empty() {
        return None;
    }
    let snapshot = data.get("snapshot")?;
    if !snapshot.is_object() || req_str(snapshot, "schema")? != "payroll.payslip.v1" {
        return None;
    }
    let company = snapshot.get("company")?;
    if !company.is_object() {
        return None;
    }
    if want_company.is_some_and(|want| {
        company.get("id").and_then(Value::as_str) != Some(want)
    }) {
        return None;
    }
    let employee = snapshot.get("employee")?;
    if !employee.is_object() {
        return None;
    }
    let run = snapshot.get("run")?;
    if !run.is_object() {
        return None;
    }
    let run_id = req_str(run, "id")?;
    let run_revision = run.get("revision")?.as_i64()?;
    let run_version = run.get("version")?.as_i64()?;
    if run_id.is_empty() || run_revision < 1 || run_version < 1 {
        return None;
    }
    let period_start = req_str(run, "periodStart")?;
    let period_end = req_str(run, "periodEnd")?;
    let pay_date = req_str(run, "payDate")?;
    if !valid_date(&period_start)
        || !valid_date(&period_end)
        || !valid_date(&pay_date)
        || period_end < period_start
    {
        return None;
    }
    let currency = req_str(run, "currency")?;
    let journal_id = req_str(run, "journalId")?;
    if currency.trim().is_empty() || journal_id.is_empty() {
        return None;
    }
    let gross_minor = snapshot.get("grossMinor")?.as_i64()?;
    let deductions_minor = snapshot.get("deductionsMinor")?.as_i64()?;
    let net_minor = snapshot.get("netMinor")?.as_i64()?;
    if gross_minor.checked_sub(deductions_minor) != Some(net_minor) {
        return None;
    }
    let result = snapshot.get("result")?;
    if !result.is_object() {
        return None;
    }
    let (statutory_adapter_id, statutory_source_digest) = match result.get("statutory") {
        None | Some(Value::Null) => (None, None),
        Some(value) if value.is_object() => (
            opt_text_of(value, "adapterId")?,
            opt_text_of(value, "sourceDigest")?,
        ),
        _ => return None,
    };
    let (payment_status, payment_settled_at, payment_batch_status) = match data.get("payment") {
        None | Some(Value::Null) => (None, None, None),
        Some(value) if value.is_object() => (
            Some(req_str(value, "status")?),
            opt_text_of(value, "settled_at")?,
            Some(req_str(value, "batch_status")?),
        ),
        _ => return None,
    };
    Some(PayslipDetail {
        id: want_id.to_owned(),
        checksum,
        company_name: req_str(company, "name")?,
        employee_name: req_str(employee, "name")?,
        job_title: req_str(employee, "jobTitle")?,
        run_id,
        run_revision,
        run_version,
        run_mode: req_str(run, "mode")?,
        period_start,
        period_end,
        pay_date,
        currency,
        journal_id,
        gross_minor,
        deductions_minor,
        net_minor,
        statutory: snapshot.get("statutory")?.as_bool()?,
        statutory_adapter_id,
        statutory_source_digest,
        source_digest: req_str(snapshot, "sourceDigest")?,
        components: payslip_components_of(snapshot)?,
        payment_status,
        payment_settled_at,
        payment_batch_status,
    })
}

fn int_of(row: &Value, key: &str) -> Option<i64> {
    row.get(key)?.as_i64()
}

fn bool_of(row: &Value, key: &str) -> Option<bool> {
    row.get(key)?.as_bool()
}

fn word_of(row: &Value, key: &str) -> Option<String> {
    let value = req_str(row, key)?;
    if value.is_empty() { None } else { Some(value) }
}

fn minor_of(row: &Value, key: &str) -> Option<i64> {
    let value = int_of(row, key)?;
    if value < 0 { None } else { Some(value) }
}

fn version_of(row: &Value, key: &str) -> Option<i64> {
    let value = int_of(row, key)?;
    if value < 1 { None } else { Some(value) }
}

fn stamp_of(row: &Value, key: &str) -> Option<i64> {
    minor_of(row, key)
}

fn date_of(row: &Value, key: &str) -> Option<String> {
    let value = req_str(row, key)?;
    if valid_date(&value) {
        Some(value)
    } else {
        None
    }
}

fn currency_ok(value: &str) -> bool {
    value.len() == 3 && value.bytes().all(|byte| byte.is_ascii_uppercase())
}

fn work_context_ok(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn eff_to_of(row: &Value, key: &str, from: &str) -> Option<Option<String>> {
    match opt_text_of(row, key)? {
        None => Some(None),
        Some(value) if valid_date(&value) && value.as_str() >= from => Some(Some(value)),
        Some(_) => None,
    }
}

fn opt_id_of(row: &Value, key: &str) -> Option<Option<String>> {
    match opt_text_of(row, key)? {
        None => Some(None),
        Some(value) if !value.is_empty() => Some(Some(value)),
        Some(_) => None,
    }
}

fn benefit_plan_of(row: &Value) -> Option<BenefitPlan> {
    word_of(row, "company_id")?;
    let effective_from = date_of(row, "effective_from")?;
    let coverage_type = req_str(row, "coverage_type")?;
    let currency = req_str(row, "currency")?;
    let status = req_str(row, "status")?;
    if !matches!(coverage_type.as_str(), "employee" | "family")
        || !currency_ok(&currency)
        || !matches!(
            status.as_str(),
            "draft" | "published" | "rejected" | "retired"
        )
    {
        return None;
    }
    Some(BenefitPlan {
        id: id_of(row)?,
        name: word_of(row, "name")?,
        provider: word_of(row, "provider")?,
        coverage_type,
        currency,
        employee_deduction_minor: minor_of(row, "employee_deduction_minor")?,
        employer_cost_minor: minor_of(row, "employer_cost_minor")?,
        effective_from: effective_from.clone(),
        effective_to: eff_to_of(row, "effective_to", &effective_from)?,
        status,
        version: version_of(row, "version")?,
        created_by: word_of(row, "created_by")?,
        reviewed_by: opt_id_of(row, "reviewed_by")?,
        created_at: stamp_of(row, "created_at")?,
        updated_at: stamp_of(row, "updated_at")?,
        required_eligibility_code: opt_text_of(row, "required_eligibility_code")?,
    })
}

fn benefit_window_of(row: &Value) -> Option<BenefitWindow> {
    word_of(row, "company_id")?;
    let opens_on = date_of(row, "opens_on")?;
    let closes_on = date_of(row, "closes_on")?;
    let status = req_str(row, "status")?;
    if opens_on > closes_on || !matches!(status.as_str(), "draft" | "open" | "closed" | "cancelled")
    {
        return None;
    }
    Some(BenefitWindow {
        id: id_of(row)?,
        name: word_of(row, "name")?,
        opens_on,
        closes_on,
        effective_on: date_of(row, "effective_on")?,
        status,
        version: version_of(row, "version")?,
        created_by: word_of(row, "created_by")?,
        reviewed_by: opt_id_of(row, "reviewed_by")?,
        created_at: stamp_of(row, "created_at")?,
        updated_at: stamp_of(row, "updated_at")?,
    })
}

fn benefit_dependent_of(row: &Value) -> Option<BenefitDependent> {
    word_of(row, "company_id")?;
    let status = req_str(row, "status")?;
    if !matches!(
        status.as_str(),
        "pending" | "verified" | "rejected" | "removed"
    ) {
        return None;
    }
    Some(BenefitDependent {
        id: id_of(row)?,
        person_id: word_of(row, "person_id")?,
        name: word_of(row, "name")?,
        relationship: word_of(row, "relationship")?,
        birth_date: date_of(row, "birth_date")?,
        status,
        version: version_of(row, "version")?,
        created_by: word_of(row, "created_by")?,
        reviewed_by: opt_id_of(row, "reviewed_by")?,
        created_at: stamp_of(row, "created_at")?,
        updated_at: stamp_of(row, "updated_at")?,
    })
}

fn benefit_election_of(row: &Value) -> Option<BenefitElection> {
    word_of(row, "company_id")?;
    let effective_from = date_of(row, "effective_from")?;
    let coverage_type = req_str(row, "coverage_type")?;
    let currency = req_str(row, "currency")?;
    let status = req_str(row, "status")?;
    if !matches!(coverage_type.as_str(), "employee" | "family")
        || !currency_ok(&currency)
        || !matches!(
            status.as_str(),
            "elected" | "submitted" | "acknowledged" | "released" | "cancelled"
        )
    {
        return None;
    }
    let id = id_of(row)?;
    let person_id = word_of(row, "person_id")?;
    let engagement_id = word_of(row, "engagement_id")?;
    let plan_id = word_of(row, "plan_id")?;
    let plan_name = word_of(row, "plan_name")?;
    let employee_name = word_of(row, "employee_name")?;
    let window_id = word_of(row, "window_id")?;
    if !rel_text_ok(&id, 1, 200)
        || !rel_text_ok(&person_id, 1, 200)
        || !rel_text_ok(&engagement_id, 1, 200)
        || !rel_text_ok(&plan_id, 1, 200)
        || !rel_text_ok(&window_id, 1, 200)
        || !rel_text_ok(&plan_name, 2, 160)
        || !rel_text_ok(&employee_name, 2, 160)
    {
        return None;
    }
    Some(BenefitElection {
        id,
        person_id,
        engagement_id,
        plan_id,
        plan_name,
        employee_name,
        plan_version: version_of(row, "plan_version")?,
        window_id,
        window_version: version_of(row, "window_version")?,
        coverage_type,
        currency,
        employee_deduction_minor: minor_of(row, "employee_deduction_minor")?,
        employer_cost_minor: minor_of(row, "employer_cost_minor")?,
        effective_from: effective_from.clone(),
        effective_to: eff_to_of(row, "effective_to", &effective_from)?,
        status,
        version: version_of(row, "version")?,
        created_at: stamp_of(row, "created_at")?,
        updated_at: stamp_of(row, "updated_at")?,
    })
}

fn benefit_purchase_of(row: &Value) -> Option<Option<BenefitPurchase>> {
    match row.get("purchase") {
        None | Some(Value::Null) => Some(None),
        Some(purchase) if purchase.is_object() => {
            let revision = word_of(purchase, "revision")?;
            Some(Some(BenefitPurchase {
                new_work: bool_of(purchase, "newWork")?,
                settle_existing: bool_of(purchase, "settleExisting")?,
                history: bool_of(purchase, "history")?,
                revision,
            }))
        }
        Some(_) => None,
    }
}

fn benefit_rows<T>(
    data: &Value,
    key: &str,
    limit: usize,
    parse: fn(&Value) -> Option<T>,
) -> Option<Vec<T>> {
    let rows = data.get(key)?.as_array()?;
    if rows.len() > limit {
        return None;
    }
    rows.iter().map(parse).collect()
}

fn benefit_company_ok(data: &Value, key: &str, want: Option<&str>) -> bool {
    let Some(want) = want else {
        return true;
    };
    let Some(rows) = data.get(key).and_then(Value::as_array) else {
        return false;
    };
    rows.iter()
        .all(|row| row.get("company_id").and_then(Value::as_str) == Some(want))
}

fn benefit_ordered_unique<'a>(rows: Vec<(i64, &'a str)>) -> bool {
    rows.windows(2)
        .all(|pair| pair[0].0 > pair[1].0 || (pair[0].0 == pair[1].0 && pair[0].1 < pair[1].1))
        && rows
            .iter()
            .enumerate()
            .all(|(index, row)| !rows[..index].iter().any(|seen| seen.1 == row.1))
}

fn benefit_workspace_of(
    data: &Value,
    want_company: Option<&str>,
    want_actor: Option<&str>,
) -> Option<BenefitWorkspace> {
    let actor_id = word_of(data, "actorId")?;
    if want_actor.is_some_and(|want| want != actor_id.as_str()) {
        return None;
    }
    if !benefit_company_ok(data, "plans", want_company)
        || !benefit_company_ok(data, "windows", want_company)
        || !benefit_company_ok(data, "dependents", want_company)
        || !benefit_company_ok(data, "elections", want_company)
    {
        return None;
    }
    let work_context = req_str(data, "workContext")?;
    if !work_context_ok(&work_context) {
        return None;
    }
    let plans = benefit_rows(data, "plans", 500, benefit_plan_of)?;
    let windows = benefit_rows(data, "windows", 500, benefit_window_of)?;
    let dependents = benefit_rows(data, "dependents", 200, benefit_dependent_of)?;
    let elections = benefit_rows(data, "elections", 1_000, benefit_election_of)?;
    if !benefit_ordered_unique(
        plans
            .iter()
            .map(|row| (row.updated_at, row.id.as_str()))
            .collect(),
    ) || !benefit_ordered_unique(
        windows
            .iter()
            .map(|row| (row.updated_at, row.id.as_str()))
            .collect(),
    ) || !benefit_ordered_unique(
        dependents
            .iter()
            .map(|row| (row.updated_at, row.id.as_str()))
            .collect(),
    ) || !benefit_ordered_unique(
        elections
            .iter()
            .map(|row| (row.updated_at, row.id.as_str()))
            .collect(),
    ) {
        return None;
    }
    Some(BenefitWorkspace {
        actor_id,
        can_write: bool_of(data, "canWrite")?,
        can_review: bool_of(data, "canReview")?,
        can_manage_documents: bool_of(data, "canManageDocuments")?,
        work_context,
        plans,
        windows,
        dependents,
        elections,
        purchase: benefit_purchase_of(data)?,
    })
}

fn benefit_detail_election_of(row: &Value) -> Option<BenefitDetailElection> {
    word_of(row, "company_id")?;
    let effective_from = date_of(row, "effective_from")?;
    let coverage_type = req_str(row, "coverage_type")?;
    let currency = req_str(row, "currency")?;
    let status = req_str(row, "status")?;
    if !matches!(coverage_type.as_str(), "employee" | "family")
        || !currency_ok(&currency)
        || !matches!(
            status.as_str(),
            "elected" | "submitted" | "acknowledged" | "released" | "cancelled"
        )
    {
        return None;
    }
    let mut dependent_ids = Vec::new();
    for value in row.get("dependent_ids")?.as_array()? {
        let id = value.as_str()?;
        if id.is_empty() {
            return None;
        }
        dependent_ids.push(id.to_owned());
    }
    Some(BenefitDetailElection {
        id: id_of(row)?,
        person_id: word_of(row, "person_id")?,
        engagement_id: word_of(row, "engagement_id")?,
        plan_id: word_of(row, "plan_id")?,
        plan_name: word_of(row, "plan_name")?,
        employee_name: word_of(row, "employee_name")?,
        plan_version: version_of(row, "plan_version")?,
        plan_current_version: version_of(row, "plan_current_version")?,
        plan_status: word_of(row, "plan_status")?,
        window_id: word_of(row, "window_id")?,
        window_version: version_of(row, "window_version")?,
        coverage_type,
        dependent_ids,
        currency,
        employee_deduction_minor: minor_of(row, "employee_deduction_minor")?,
        employer_cost_minor: minor_of(row, "employer_cost_minor")?,
        effective_from: effective_from.clone(),
        effective_to: eff_to_of(row, "effective_to", &effective_from)?,
        status,
        created_by: word_of(row, "created_by")?,
        submitted_by: opt_id_of(row, "submitted_by")?,
        provider_reference: opt_text_of(row, "provider_reference")?,
        acknowledged_by: opt_id_of(row, "acknowledged_by")?,
        released_by: opt_id_of(row, "released_by")?,
        version: version_of(row, "version")?,
        created_at: stamp_of(row, "created_at")?,
        updated_at: stamp_of(row, "updated_at")?,
    })
}

fn benefit_event_of(row: &Value, want_id: &str) -> Option<BenefitEvent> {
    let election_id = word_of(row, "election_id")?;
    if election_id != want_id {
        return None;
    }
    Some(BenefitEvent {
        id: id_of(row)?,
        election_id,
        version: version_of(row, "version")?,
        action: word_of(row, "action")?,
        actor_id: word_of(row, "actor_id")?,
        reason: req_str(row, "reason")?,
        status: word_of(row, "status")?,
        created_at: stamp_of(row, "created_at")?,
    })
}

fn benefit_payroll_of(row: &Value, want_id: &str) -> Option<BenefitPayrollInput> {
    word_of(row, "company_id")?;
    let election_id = word_of(row, "election_id")?;
    if election_id != want_id {
        return None;
    }
    let effective_from = date_of(row, "effective_from")?;
    let currency = req_str(row, "currency")?;
    if !currency_ok(&currency) {
        return None;
    }
    Some(BenefitPayrollInput {
        id: id_of(row)?,
        election_id,
        person_id: word_of(row, "person_id")?,
        engagement_id: word_of(row, "engagement_id")?,
        currency,
        employee_deduction_minor: minor_of(row, "employee_deduction_minor")?,
        employer_cost_minor: minor_of(row, "employer_cost_minor")?,
        effective_from: effective_from.clone(),
        effective_to: eff_to_of(row, "effective_to", &effective_from)?,
        source_election_version: version_of(row, "source_election_version")?,
        status: word_of(row, "status")?,
        released_by: opt_id_of(row, "released_by")?,
        created_at: stamp_of(row, "created_at")?,
    })
}

fn benefit_detail_of(
    data: &Value,
    want_id: &str,
    want_company: Option<&str>,
    want_actor: Option<&str>,
) -> Option<BenefitDetail> {
    let raw_election = data.get("election")?;
    if want_company.is_some_and(|want| {
        raw_election.get("company_id").and_then(Value::as_str) != Some(want)
    }) {
        return None;
    }
    let election = benefit_detail_election_of(raw_election)?;
    if election.id != want_id {
        return None;
    }
    let actor_id = word_of(data, "actorId")?;
    if want_actor.is_some_and(|want| want != actor_id.as_str()) {
        return None;
    }
    let history_rows = data.get("history")?.as_array()?;
    if history_rows.len() > 1_000 {
        return None;
    }
    let mut history = Vec::new();
    for row in history_rows {
        history.push(benefit_event_of(row, want_id)?);
    }
    let payroll = match data.get("payroll") {
        None | Some(Value::Null) => None,
        Some(raw) if raw.is_object() => {
            if want_company
                .is_some_and(|want| raw.get("company_id").and_then(Value::as_str) != Some(want))
            {
                return None;
            }
            Some(benefit_payroll_of(raw, want_id)?)
        }
        Some(_) => return None,
    };
    let work_context = req_str(data, "workContext")?;
    if !work_context_ok(&work_context) {
        return None;
    }
    Some(BenefitDetail {
        election,
        history,
        payroll,
        can_review: bool_of(data, "canReview")?,
        can_manage_documents: bool_of(data, "canManageDocuments")?,
        is_owner: bool_of(data, "isOwner")?,
        actor_id,
        can_write: bool_of(data, "canWrite")?,
        work_context,
        purchase: benefit_purchase_of(data)?,
    })
}

fn check_org_move_input(req: &OrgMoveInput) -> Result<(), PeopleError> {
    if !query_id_ok(req.position_id.trim()) {
        return Err(PeopleError::Invalid("Choose a valid position.".into()));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the position before moving it.".into(),
        ));
    }
    if !ORG_MOVE_TARGET_KINDS.contains(&req.target_kind.as_str()) {
        return Err(PeopleError::Invalid(
            "Choose a department or level target.".into(),
        ));
    }
    if !query_id_ok(req.target_id.trim()) {
        return Err(PeopleError::Invalid("Choose a valid move target.".into()));
    }
    if req.effective_at < 1 {
        return Err(PeopleError::Invalid(
            "Choose an effective time for this move.".into(),
        ));
    }
    if !org_timezone_ok(&req.timezone) {
        return Err(PeopleError::Invalid("Use a valid timezone.".into()));
    }
    if req.manager_assignments.len() > 10_000 {
        return Err(PeopleError::Invalid(
            "Review the manager assignments for this move.".into(),
        ));
    }
    let mut seen: Vec<&str> = Vec::new();
    for item in &req.manager_assignments {
        if !query_id_ok(item.engagement_id.trim()) || seen.contains(&item.engagement_id.as_str()) {
            return Err(PeopleError::Invalid(
                "Review the manager assignments for this move.".into(),
            ));
        }
        if let Some(manager) = &item.manager_person_id {
            if !query_id_ok(manager.trim()) {
                return Err(PeopleError::Invalid(
                    "Review the manager assignments for this move.".into(),
                ));
            }
        }
        seen.push(&item.engagement_id);
    }
    if let Some(Some(reports_to)) = &req.reports_to_position_id {
        if !query_id_ok(reports_to.trim()) {
            return Err(PeopleError::Invalid(
                "Choose a valid reporting position.".into(),
            ));
        }
    }
    if !(3..=1000).contains(&req.reason.trim().chars().count()) {
        return Err(PeopleError::Invalid(
            "Enter a reason between 3 and 1000 characters.".into(),
        ));
    }
    Ok(())
}

fn check_org_move_submit(req: &OrgMoveSubmit) -> Result<(), PeopleError> {
    check_org_move_input(&req.input)?;
    if req.preview_token.trim().is_empty() || req.preview_token.chars().count() > 1024 {
        return Err(PeopleError::Invalid(
            "Preview this move before submitting.".into(),
        ));
    }
    if req.expires_at < 1 {
        return Err(PeopleError::Invalid(
            "Preview this move before submitting.".into(),
        ));
    }
    Ok(())
}

fn person_text_len(value: &str) -> usize {
    value.trim().chars().count()
}

fn check_person_save(req: &PersonSave) -> Result<(), PeopleError> {
    if !(2..=200).contains(&person_text_len(&req.legal_name)) {
        return Err(PeopleError::Invalid(
            "Enter a legal name between 2 and 200 characters.".into(),
        ));
    }
    if let Some(value) = &req.preferred_name {
        if value.trim().is_empty() || person_text_len(value) > 160 {
            return Err(PeopleError::Invalid(
                "Keep the preferred name up to 160 characters.".into(),
            ));
        }
    }
    if !person_email_ok(req.email.trim()) {
        return Err(PeopleError::Invalid("Enter a valid email address.".into()));
    }
    if let Some(value) = &req.phone {
        if value.trim().is_empty() || person_text_len(value) > 60 {
            return Err(PeopleError::Invalid(
                "Keep the phone up to 60 characters.".into(),
            ));
        }
    }
    if let Some(value) = &req.work_email {
        if !person_email_ok(value.trim()) {
            return Err(PeopleError::Invalid(
                "Enter a valid work email address.".into(),
            ));
        }
    }
    if let Some(value) = &req.work_phone {
        if value.trim().is_empty() || person_text_len(value) > 60 {
            return Err(PeopleError::Invalid(
                "Keep the work phone up to 60 characters.".into(),
            ));
        }
    }
    let country = req.country_code.trim();
    if country.len() != 2 || !country.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err(PeopleError::Invalid(
            "Use a two-letter country code.".into(),
        ));
    }
    if !record_id_ok(&req.branch_id) {
        return Err(PeopleError::Invalid("Choose a valid branch.".into()));
    }
    for value in [
        &req.department_id,
        &req.manager_person_id,
        &req.level_id,
        &req.position_id,
    ] {
        if let Some(id) = value {
            if !record_id_ok(id) {
                return Err(PeopleError::Invalid("Choose a valid placement.".into()));
            }
        }
    }
    if !(2..=160).contains(&person_text_len(&req.job_title)) {
        return Err(PeopleError::Invalid(
            "Enter a job title between 2 and 160 characters.".into(),
        ));
    }
    if req.worker_type.trim() != "employee" {
        return Err(PeopleError::Invalid(
            "Manage external users in People and Access.".into(),
        ));
    }
    if !PERSON_EMPLOYMENT_TYPES.contains(&req.employment_type.trim()) {
        return Err(PeopleError::Invalid(
            "Choose a valid employment type.".into(),
        ));
    }
    if !valid_date(req.start_date.trim()) {
        return Err(PeopleError::Invalid("Choose a valid start date.".into()));
    }
    if !PERSON_CURRENCIES.contains(&req.currency.trim().to_ascii_uppercase().as_str()) {
        return Err(PeopleError::Invalid("Choose a valid currency.".into()));
    }
    if let Some(reason) = &req.reason {
        if !(3..=1000).contains(&person_text_len(reason)) {
            return Err(PeopleError::Invalid(
                "Enter a reason between 3 and 1000 characters.".into(),
            ));
        }
    }
    Ok(())
}

fn check_person_update(req: &PersonUpdate) -> Result<(), PeopleError> {
    check_person_save(&req.profile)?;
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the person before saving.".into(),
        ));
    }
    if let Some(id) = &req.engagement_id {
        if !record_id_ok(id.trim()) {
            return Err(PeopleError::Invalid("Choose a valid engagement.".into()));
        }
    }
    if let Some(version) = req.expected_engagement_version {
        if version < 1 {
            return Err(PeopleError::Invalid(
                "Reload the engagement before saving.".into(),
            ));
        }
    }
    if req
        .profile
        .manager_person_id
        .as_deref()
        .map(str::trim)
        .is_some_and(|manager| manager == req.id)
    {
        return Err(PeopleError::Invalid(
            "A person cannot be their own manager.".into(),
        ));
    }
    Ok(())
}

fn check_person_status(req: &PersonStatusCommand) -> Result<(), PeopleError> {
    if !PERSON_STATUSES.contains(&req.status.as_str()) {
        return Err(PeopleError::Invalid("Choose a valid person status.".into()));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the person before changing status.".into(),
        ));
    }
    Ok(())
}

fn check_directory_grant(req: &DirectoryGrant) -> Result<(), PeopleError> {
    if !record_id_ok(req.person_id.trim()) {
        return Err(PeopleError::Invalid("person id is required".into()));
    }
    if !ACCESS_ROLES.contains(&req.role.trim()) {
        return Err(PeopleError::Invalid("Choose a valid role.".into()));
    }
    if !ACCESS_SCOPES.contains(&req.scope.trim()) {
        return Err(PeopleError::Invalid("Choose a valid scope.".into()));
    }
    if req.role.trim() == "it_admin" && req.scope.trim() != "holding" {
        return Err(PeopleError::Invalid(
            "IT administrators require company scope.".into(),
        ));
    }
    if !valid_date(req.expires_at.trim()) {
        return Err(PeopleError::Invalid("Choose a valid expiry date.".into()));
    }
    Ok(())
}

fn check_directory_revoke(req: &DirectoryRevoke) -> Result<(), PeopleError> {
    if !record_id_ok(req.person_id.trim()) {
        return Err(PeopleError::Invalid("person id is required".into()));
    }
    if !record_id_ok(req.assignment_id.trim()) {
        return Err(PeopleError::Invalid("assignment id is required".into()));
    }
    Ok(())
}

fn check_invitation(person_id: &str, invitation_id: &str) -> Result<(), PeopleError> {
    if !record_id_ok(person_id.trim()) {
        return Err(PeopleError::Invalid("person id is required".into()));
    }
    if !record_id_ok(invitation_id.trim()) {
        return Err(PeopleError::Invalid("invitation id is required".into()));
    }
    Ok(())
}

fn directory_grant_value(req: &DirectoryGrant) -> Value {
    serde_json::json!({
        "role": req.role.trim(),
        "scope": req.scope.trim(),
        "expiresAt": req.expires_at.trim(),
    })
}

fn invited_of(data: &Value) -> Option<PersonInvited> {
    let done = PersonInvited {
        id: id_of(data)?,
        token: req_str(data, "token")?,
        review_id: req_str(data, "reviewId")?,
        delivery_state: req_str(data, "deliveryState")?,
        message: req_str(data, "message")?,
        expires_at: int_of(data, "expiresAt")?,
    };
    if !record_id_ok(&done.id)
        || !done.id.starts_with("invite-")
        || done.token.trim().is_empty()
        || done.token.trim() != done.token
        || !record_id_ok(&done.review_id)
        || done.delivery_state != "awaiting_approval"
        || done.message.trim().is_empty()
        || done.expires_at < 1
    {
        return None;
    }
    Some(done)
}

fn access_commanded_of(
    data: &Value,
    person_id: &str,
    statuses: &[&str],
) -> Option<PersonAccessCommanded> {
    let done = PersonAccessCommanded {
        id: id_of(data)?,
        status: req_str(data, "status")?,
        message: opt_text_of(data, "message")?,
        person_id: req_str(data, "personId")?,
    };
    if !record_id_ok(&done.id)
        || !statuses.contains(&done.status.as_str())
        || done.person_id != person_id
    {
        return None;
    }
    Some(done)
}

fn invitation_commanded_of(
    data: &Value,
    invitation_id: &str,
    status: &str,
) -> Option<InvitationCommanded> {
    let done = InvitationCommanded {
        id: id_of(data)?,
        status: req_str(data, "status")?,
    };
    if done.id != invitation_id || done.status != status {
        return None;
    }
    Some(done)
}

fn person_save_value(req: &PersonSave) -> Value {
    let trimmed = |value: &Option<String>| -> Option<String> {
        value
            .as_ref()
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty())
    };
    serde_json::json!({
        "legalName": req.legal_name.trim(),
        "preferredName": trimmed(&req.preferred_name),
        "email": req.email.trim().to_lowercase(),
        "phone": trimmed(&req.phone),
        "workEmail": trimmed(&req.work_email),
        "workPhone": trimmed(&req.work_phone),
        "countryCode": req.country_code.trim().to_ascii_uppercase(),
        "branchId": req.branch_id.trim(),
        "departmentId": trimmed(&req.department_id),
        "jobTitle": req.job_title.trim(),
        "workerType": req.worker_type.trim(),
        "employmentType": req.employment_type.trim(),
        "startDate": req.start_date.trim(),
        "currency": req.currency.trim().to_ascii_uppercase(),
        "managerPersonId": trimmed(&req.manager_person_id),
        "levelId": trimmed(&req.level_id),
        "positionId": trimmed(&req.position_id),
        "reason": trimmed(&req.reason),
    })
}

fn payment_batch_of(row: &Value) -> Option<PaymentBatch> {
    let status = req_str(row, "status")?;
    if !PAYMENT_BATCH_STATUSES.contains(&status.as_str()) {
        return None;
    }
    let format_code = req_str(row, "format_code")?;
    if format_code.trim().is_empty() || format_code.chars().count() > 80 {
        return None;
    }
    let total_minor = row.get("total_minor")?.as_i64()?;
    let version = row.get("version")?.as_i64()?;
    if total_minor < 0 || version < 1 {
        return None;
    }
    Some(PaymentBatch {
        id: id_of(row)?,
        source_type: req_str(row, "source_type")?,
        source_id: req_str(row, "source_id")?,
        currency: req_str(row, "currency")?,
        status,
        format_code,
        file_key: opt_text_of(row, "file_key")?,
        file_checksum: opt_text_of(row, "file_checksum")?,
        total_minor,
        version,
        created_by: req_str(row, "created_by")?,
        approved_by: opt_id_of(row, "approved_by")?,
        exported_at: opt_num_i64(row, "exported_at")?,
        bank_account_id: opt_id_of(row, "bank_account_id")?,
        retry_requested_by: opt_id_of(row, "retry_requested_by")?,
    })
}

fn batch_net_of(data: &Value, run_id: &str, currency: &str) -> Option<i64> {
    if currency.is_empty() {
        return None;
    }
    let batch = payment_batch_of(data.get("paymentBatch")?)?;
    if batch.source_type != "payroll" || batch.source_id != run_id || batch.currency != currency {
        return None;
    }
    Some(batch.total_minor)
}

fn opt_num_i64(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(value) => value.as_i64().map(Some),
    }
}

fn payment_item_of(row: &Value) -> Option<PaymentItem> {
    let status = req_str(row, "status")?;
    if !PAYMENT_ITEM_STATUSES.contains(&status.as_str()) {
        return None;
    }
    let reference = req_str(row, "reference")?;
    if reference.trim().is_empty() || reference.len() > 256 {
        return None;
    }
    let payee_name = req_str(row, "payee_name")?;
    if payee_name.trim().is_empty() {
        return None;
    }
    let amount_minor = row.get("amount_minor")?.as_i64()?;
    if amount_minor <= 0 {
        return None;
    }
    Some(PaymentItem {
        id: id_of(row)?,
        batch_id: req_str(row, "batch_id")?,
        engagement_id: opt_id_of(row, "engagement_id")?,
        person_id: opt_id_of(row, "person_id")?,
        reference,
        payee_name,
        amount_minor,
        currency: req_str(row, "currency")?,
        status,
        confirmation_ref: opt_text_of(row, "confirmation_ref")?,
        settled_at: opt_num_i64(row, "settled_at")?,
    })
}

fn payment_context_of(body: &str) -> Option<(String, Vec<String>, Option<String>, Option<String>)> {
    let root: Value = serde_json::from_str(body).ok()?;
    let context = root.get("context")?;
    let actor_id = context.get("userId")?.as_str()?.to_owned();
    if actor_id.trim().is_empty() {
        return None;
    }
    let raw_permissions = context.get("permissions")?.as_array()?;
    let mut permissions = Vec::with_capacity(raw_permissions.len());
    for entry in raw_permissions {
        permissions.push(entry.as_str()?.to_owned());
    }
    Some((
        actor_id,
        permissions,
        opt_text_of(context, "branchId")?,
        opt_text_of(context, "departmentId")?,
    ))
}

fn run_ctx_ok(body: &str, raw: &Value, company: Option<&str>, req_ctx: bool) -> bool {
    let root: Value = match serde_json::from_str(body) {
        Ok(root) => root,
        Err(_) => return false,
    };
    let context = match root.get("context") {
        None => {
            if req_ctx {
                return false;
            }
            None
        }
        Some(value) => match value.as_object() {
            Some(object) => Some(object),
            None => return false,
        },
    };
    let user_id = context.and_then(|value| value.get("userId"));
    if user_id.is_none() && req_ctx {
        return false;
    }
    if let Some(user_id) = user_id {
        if !user_id
            .as_str()
            .is_some_and(|value| !value.trim().is_empty())
        {
            return false;
        }
    }
    if req_ctx {
        let company_id = context
            .and_then(|value| value.get("companyId"))
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty());
        let Some(company_id) = company_id else {
            return false;
        };
        if company.is_some_and(|want| want != company_id) {
            return false;
        }
    }
    for value in [
        context.and_then(|value| value.get("companyId")),
        raw.get("company_id"),
    ]
    .into_iter()
    .flatten()
    {
        let Some(value) = value
            .as_str()
            .filter(|value| !value.trim().is_empty())
        else {
            return false;
        };
        if company.is_some_and(|want| want != value) {
            return false;
        }
    }
    true
}

fn payment_view_of(
    data: &Value,
    run_id: &str,
    actor_id: String,
    permissions: Vec<String>,
    branch_id: Option<String>,
    department_id: Option<String>,
) -> Option<PaymentBatchView> {
    let raw_run = data.get("run")?;
    let run = run_detail_of(raw_run)?;
    if run.id != run_id {
        return None;
    }
    let batch_raw = data.get("paymentBatch")?;
    let items_raw = data.get("paymentItems")?.as_array()?;
    let batch = match batch_raw {
        Value::Null => None,
        Value::Object(_) => Some(payment_batch_of(batch_raw)?),
        _ => return None,
    };
    let mut items = Vec::with_capacity(items_raw.len());
    for row in items_raw {
        items.push(payment_item_of(row)?);
    }
    if let Some(found) = &batch {
        if found.source_type != "payroll" || found.source_id != run_id {
            return None;
        }
        if items.iter().any(|item| item.batch_id != found.id) {
            return None;
        }
    } else if !items.is_empty() {
        return None;
    }
    Some(PaymentBatchView {
        run_id: run_id.to_owned(),
        run_state: run.state,
        batch,
        items,
        actor_id,
        permissions,
        branch_id,
        department_id,
    })
}

fn check_payment_create(req: &PaymentCreate) -> Result<(), PeopleError> {
    if req.source_type != "payroll" {
        return Err(PeopleError::Invalid(
            "Prepare the payment batch from a posted payroll run.".into(),
        ));
    }
    if !query_id_ok(&req.source_id) {
        return Err(PeopleError::Invalid("payroll run id is required".into()));
    }
    let format_code = req.format_code.trim();
    if format_code.is_empty()
        || format_code.len() != req.format_code.len()
        || format_code.chars().count() > 80
    {
        return Err(PeopleError::Invalid(
            "Choose the payment export format.".into(),
        ));
    }
    if let Some(bank) = &req.bank_account_id {
        if !query_id_ok(bank) {
            return Err(PeopleError::Invalid(
                "Choose a valid Finance bank account.".into(),
            ));
        }
    }
    Ok(())
}

fn check_payment_version(id: &str, expected_version: i64) -> Result<(), PeopleError> {
    if !query_id_ok(id) {
        return Err(PeopleError::Invalid("payment batch id is required".into()));
    }
    if expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the payment batch before continuing.".into(),
        ));
    }
    Ok(())
}

fn check_payment_confirm(req: &PaymentConfirm) -> Result<(), PeopleError> {
    if !query_id_ok(&req.id) {
        return Err(PeopleError::Invalid("payment batch id is required".into()));
    }
    if req.rows.is_empty() || req.rows.len() > 5000 {
        return Err(PeopleError::Invalid(
            "Review the outstanding payment items.".into(),
        ));
    }
    let mut seen: Vec<&str> = Vec::with_capacity(req.rows.len());
    for row in &req.rows {
        let reference = row.reference.trim();
        if reference.is_empty()
            || reference.len() != row.reference.len()
            || reference.len() > 256
            || seen.contains(&reference)
        {
            return Err(PeopleError::Invalid(
                "Review the outstanding payment items.".into(),
            ));
        }
        seen.push(reference);
        if let Some(confirmation) = &row.confirmation_ref {
            if confirmation.chars().count() > 160 {
                return Err(PeopleError::Invalid(
                    "Review the bank reference for this payment.".into(),
                ));
            }
        }
        match row.status.as_str() {
            "confirmed" => {
                let ready = row
                    .confirmation_ref
                    .as_deref()
                    .is_some_and(|value| !value.trim().is_empty())
                    && row
                        .bank_transaction_id
                        .as_deref()
                        .is_some_and(|value| query_id_ok(value))
                    && row.bank_version.is_some_and(|version| version >= 1);
                if !ready {
                    return Err(PeopleError::Invalid(
                        "Match the bank transaction, version and reference for each confirmed payment."
                            .into(),
                    ));
                }
            }
            "failed" => {
                if row.bank_transaction_id.is_some() || row.bank_version.is_some() {
                    return Err(PeopleError::Invalid(
                        "Rejected rows carry no bank transaction evidence.".into(),
                    ));
                }
            }
            _ => {
                return Err(PeopleError::Invalid(
                    "Choose Confirmed or Failed for each payment.".into(),
                ));
            }
        }
    }
    Ok(())
}

fn payment_confirm_value(req: &PaymentConfirm) -> Value {
    let rows: Vec<Value> = req
        .rows
        .iter()
        .map(|row| {
            let mut object = serde_json::Map::new();
            object.insert(
                "reference".to_owned(),
                Value::String(row.reference.clone()),
            );
            object.insert("status".to_owned(), Value::String(row.status.clone()));
            if let Some(confirmation) = &row.confirmation_ref {
                object.insert(
                    "confirmationRef".to_owned(),
                    Value::String(confirmation.clone()),
                );
            }
            if let Some(transaction) = &row.bank_transaction_id {
                object.insert(
                    "bankTransactionId".to_owned(),
                    Value::String(transaction.clone()),
                );
            }
            if let Some(version) = row.bank_version {
                object.insert("bankVersion".to_owned(), Value::from(version));
            }
            Value::Object(object)
        })
        .collect();
    Value::Object(serde_json::Map::from_iter([(
        "rows".to_owned(),
        Value::Array(rows),
    )]))
}

const PAYMENT_IMPORT_HEADER: [&str; 5] = [
    "reference",
    "status",
    "confirmation_ref",
    "bank_transaction_id",
    "bank_version",
];

const PAYMENT_IMPORT_MAX_BYTES: usize = 2_000_000;
const PAYMENT_IMPORT_MAX_ROWS: usize = 5_000;

fn payment_csv_error(message: String) -> PeopleError {
    PeopleError::Invalid(message)
}

fn payment_csv_cells(source: &str) -> Result<Vec<Vec<String>>, PeopleError> {
    let chars: Vec<char> = source.chars().collect();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut closed_quote = false;
    let mut at_cell_start = true;
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if quoted {
            if ch == '"' && chars.get(i + 1) == Some(&'"') {
                cell.push('"');
                i += 1;
            } else if ch == '"' {
                quoted = false;
                closed_quote = true;
            } else {
                cell.push(ch);
            }
            i += 1;
            continue;
        }
        if ch == '"' {
            if !at_cell_start || closed_quote {
                return Err(payment_csv_error("Malformed CSV quote.".to_owned()));
            }
            quoted = true;
            at_cell_start = false;
            i += 1;
            continue;
        }
        if matches!(ch, ',' | '\n' | '\r') {
            row.push(std::mem::take(&mut cell));
            closed_quote = false;
            at_cell_start = true;
            if ch != ',' {
                if ch == '\r' && chars.get(i + 1) == Some(&'\n') {
                    i += 1;
                }
                rows.push(std::mem::take(&mut row));
                if rows.len() > PAYMENT_IMPORT_MAX_ROWS + 1 {
                    return Err(payment_csv_error(
                        "Bank result exceeds the row limit.".to_owned(),
                    ));
                }
            }
            i += 1;
            continue;
        }
        if closed_quote {
            return Err(payment_csv_error("Malformed CSV quote.".to_owned()));
        }
        cell.push(ch);
        at_cell_start = false;
        i += 1;
    }
    if quoted {
        return Err(payment_csv_error("Unterminated CSV quote.".to_owned()));
    }
    if !cell.is_empty() || !row.is_empty() || !source.ends_with('\n') {
        row.push(cell);
        rows.push(row);
    }
    Ok(rows)
}

fn payment_csv_cell_bad(value: &str, max: usize) -> bool {
    value.is_empty() || value.chars().count() > max || value.contains(['\r', '\n', '\0'])
}

pub(crate) fn parse_payment_import_csv(csv: &str) -> Result<Vec<PaymentConfirmRow>, PeopleError> {
    if csv.len() > PAYMENT_IMPORT_MAX_BYTES {
        return Err(payment_csv_error(
            "Bank result exceeds the file limit.".to_owned(),
        ));
    }
    let stripped = csv.strip_prefix('\u{feff}').unwrap_or(csv);
    let raw = payment_csv_cells(stripped)?;
    if raw.is_empty()
        || raw[0].len() != PAYMENT_IMPORT_HEADER.len()
        || raw[0]
            .iter()
            .zip(PAYMENT_IMPORT_HEADER.iter())
            .any(|(cell, head)| cell != head)
    {
        return Err(payment_csv_error(
            "Unexpected synthetic bank-result columns.".to_owned(),
        ));
    }
    if raw.len() < 2 || raw.len() > PAYMENT_IMPORT_MAX_ROWS + 1 {
        return Err(payment_csv_error(
            "Bank result must contain 1–5000 rows.".to_owned(),
        ));
    }
    let mut seen_references: Vec<&str> = Vec::new();
    let mut seen_transactions: Vec<&str> = Vec::new();
    let mut out = Vec::with_capacity(raw.len() - 1);
    for (index, cells) in raw[1..].iter().enumerate() {
        let line = index + 2;
        if cells.len() != PAYMENT_IMPORT_HEADER.len() {
            return Err(payment_csv_error(format!(
                "Bank result row {line} has the wrong number of columns."
            )));
        }
        let reference = cells[0].as_str();
        let status = cells[1].as_str();
        let confirmation_ref = cells[2].as_str();
        let bank_transaction_id = cells[3].as_str();
        let bank_version = cells[4].as_str();
        if reference.is_empty()
            || reference.trim() != reference
            || reference.chars().count() > 240
            || reference.contains(['\r', '\n', '\0'])
        {
            return Err(payment_csv_error(format!(
                "Invalid payment reference on row {line}."
            )));
        }
        if seen_references.contains(&reference) {
            return Err(payment_csv_error(format!(
                "Duplicate payment reference on row {line}."
            )));
        }
        seen_references.push(reference);
        if status != "confirmed" && status != "failed" {
            return Err(payment_csv_error(format!(
                "Invalid result status on row {line}."
            )));
        }
        if status == "failed" {
            if !confirmation_ref.is_empty()
                || !bank_transaction_id.is_empty()
                || !bank_version.is_empty()
            {
                return Err(payment_csv_error(format!(
                    "Failed row {line} cannot carry settlement evidence."
                )));
            }
            out.push(PaymentConfirmRow {
                reference: reference.to_owned(),
                status: "failed".to_owned(),
                confirmation_ref: None,
                bank_transaction_id: None,
                bank_version: None,
            });
            continue;
        }
        let version_ok = !bank_version.is_empty()
            && bank_version.bytes().all(|b| b.is_ascii_digit())
            && !bank_version.starts_with('0');
        if payment_csv_cell_bad(confirmation_ref, 160)
            || payment_csv_cell_bad(bank_transaction_id, 240)
            || !version_ok
        {
            return Err(payment_csv_error(format!(
                "Confirmed row {line} requires an exact bank transaction, version and reference."
            )));
        }
        let version: i64 = bank_version.parse().map_err(|_| {
            payment_csv_error(format!("Invalid bank transaction version on row {line}."))
        })?;
        if seen_transactions.contains(&bank_transaction_id) {
            return Err(payment_csv_error(format!(
                "Duplicate bank transaction on row {line}."
            )));
        }
        seen_transactions.push(bank_transaction_id);
        out.push(PaymentConfirmRow {
            reference: reference.to_owned(),
            status: "confirmed".to_owned(),
            confirmation_ref: Some(confirmation_ref.to_owned()),
            bank_transaction_id: Some(bank_transaction_id.to_owned()),
            bank_version: Some(version),
        });
    }
    Ok(out)
}

fn check_payment_import(req: &PaymentImport) -> Result<(), PeopleError> {
    if !query_id_ok(&req.id) {
        return Err(PeopleError::Invalid("payment batch id is required".into()));
    }
    if req.csv.is_empty() || req.csv.chars().count() > PAYMENT_IMPORT_MAX_BYTES {
        return Err(PeopleError::Invalid(
            "Paste the bank-result CSV to import.".into(),
        ));
    }
    parse_payment_import_csv(&req.csv)?;
    Ok(())
}

fn payment_import_value(req: &PaymentImport) -> Value {
    Value::Object(serde_json::Map::from_iter([(
        "csv".to_owned(),
        Value::String(req.csv.clone()),
    )]))
}

fn check_run_create(req: &RunCreate) -> Result<(), PeopleError> {
    if !query_id_ok(&req.pay_group_id) {
        return Err(PeopleError::Invalid("Choose a valid pay group.".into()));
    }
    if let Some(pack) = &req.country_pack_id {
        if !query_id_ok(pack) {
            return Err(PeopleError::Invalid("Choose a valid country pack.".into()));
        }
    }
    if !valid_date(&req.period_start) || !valid_date(&req.period_end) || !valid_date(&req.pay_date)
    {
        return Err(PeopleError::Invalid(
            "Review the period and pay date.".into(),
        ));
    }
    if req.period_end < req.period_start {
        return Err(PeopleError::Invalid(
            "Review the period and pay date.".into(),
        ));
    }
    if req.pay_date < req.period_end {
        return Err(PeopleError::Invalid(
            "Review the period and pay date.".into(),
        ));
    }
    if !currency_ok(&req.currency) {
        return Err(PeopleError::Invalid(
            "Use a three-letter currency code.".into(),
        ));
    }
    if !matches!(req.mode.as_str(), "preview" | "production") {
        return Err(PeopleError::Invalid("Choose a valid payroll mode.".into()));
    }
    Ok(())
}

fn check_run_calculate(req: &RunCalculate) -> Result<(), PeopleError> {
    if !query_id_ok(&req.id) {
        return Err(PeopleError::Invalid("payroll run id is required".into()));
    }
    Ok(())
}

fn check_run_submit_review(req: &RunSubmitReview) -> Result<(), PeopleError> {
    if !query_id_ok(&req.id) {
        return Err(PeopleError::Invalid("payroll run id is required".into()));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the payroll run before submitting it for review.".into(),
        ));
    }
    if !run_digest_ok(&req.input_digest) {
        return Err(PeopleError::Invalid(
            "Input digest must be a SHA-256 hex digest.".into(),
        ));
    }
    Ok(())
}

fn check_run_cancel(req: &RunCancel) -> Result<(), PeopleError> {
    if !query_id_ok(&req.id) {
        return Err(PeopleError::Invalid("payroll run id is required".into()));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the payroll run before cancelling it.".into(),
        ));
    }
    let reason = req.reason.trim();
    if reason.len() < 8 || reason.len() > 1000 || reason != req.reason {
        return Err(PeopleError::Invalid(
            "Review the cancellation reason before continuing.".into(),
        ));
    }
    Ok(())
}

fn check_run_post(req: &RunPost) -> Result<(), PeopleError> {
    if !query_id_ok(&req.id) {
        return Err(PeopleError::Invalid("payroll run id is required".into()));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the payroll run before posting it.".into(),
        ));
    }
    if let Some(entry_date) = &req.entry_date {
        if !valid_date(entry_date) {
            return Err(PeopleError::Invalid(
                "Review the payroll posting accounts.".into(),
            ));
        }
    }
    Ok(())
}

fn check_correction_request(req: &RunCorrectionRequest) -> Result<(), PeopleError> {
    if !query_id_ok(&req.run_id) {
        return Err(PeopleError::Invalid("payroll run id is required".into()));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the payroll run before requesting a correction.".into(),
        ));
    }
    let reason = req.reason.trim();
    if reason.len() < 3 || reason.len() > 2000 || reason != req.reason {
        return Err(PeopleError::Invalid(
            "Reason must be between 3 and 2000 characters.".into(),
        ));
    }
    if req.attachment_set_ids.len() > 20
        || req.attachment_set_ids.iter().any(|id| !query_id_ok(id))
    {
        return Err(PeopleError::Invalid(
            "Select at most 20 attachment sets.".into(),
        ));
    }
    Ok(())
}

fn check_correction_decision(req: &RunCorrectionDecision) -> Result<(), PeopleError> {
    if !query_id_ok(&req.id) {
        return Err(PeopleError::Invalid(
            "payroll correction id is required".into(),
        ));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the correction request before deciding it.".into(),
        ));
    }
    if !matches!(req.action.as_str(), "approve" | "reject" | "cancel") {
        return Err(PeopleError::Invalid(
            "Action must be approve, reject or cancel.".into(),
        ));
    }
    let reason = req.reason.trim();
    if reason.len() < 3 || reason.len() > 2000 || reason != req.reason {
        return Err(PeopleError::Invalid(
            "Reason must be between 3 and 2000 characters.".into(),
        ));
    }
    Ok(())
}

fn check_benefit_election_create(req: &BenefitElectionCreate) -> Result<(), PeopleError> {
    if !query_id_ok(&req.plan_id) || !query_id_ok(&req.window_id) {
        return Err(PeopleError::Invalid(
            "Choose the current Benefits sources.".into(),
        ));
    }
    if req.plan_version < 1 || req.window_version < 1 {
        return Err(PeopleError::Invalid(
            "Choose the current plan and window versions.".into(),
        ));
    }
    if req.dependent_ids.len() > 20 {
        return Err(PeopleError::Invalid(
            "Choose at most twenty verified dependents.".into(),
        ));
    }
    let mut seen: Vec<&str> = Vec::new();
    for id in &req.dependent_ids {
        if !query_id_ok(id) || seen.contains(&id.as_str()) {
            return Err(PeopleError::Invalid(
                "Choose valid verified dependents.".into(),
            ));
        }
        seen.push(id.as_str());
    }
    Ok(())
}

fn check_benefit_dependent_create(req: &BenefitDependentCreate) -> Result<(), PeopleError> {
    let name = req.name.trim();
    if name.is_empty() || name.chars().count() > 160 {
        return Err(PeopleError::Invalid("Enter the dependent name.".into()));
    }
    let relationship = req.relationship.trim();
    if relationship.is_empty() || relationship.chars().count() > 80 {
        return Err(PeopleError::Invalid("Enter the relationship.".into()));
    }
    if !valid_date(&req.birth_date) {
        return Err(PeopleError::Invalid("Choose the birth date.".into()));
    }
    Ok(())
}

fn check_benefit_command(req: &BenefitCommand) -> Result<(), PeopleError> {
    if !BENEFIT_ENTITIES.contains(&req.entity.as_str()) {
        return Err(PeopleError::Invalid(
            "Choose a registered Benefits record type.".into(),
        ));
    }
    if !query_id_ok(&req.id) {
        return Err(PeopleError::Invalid("benefit id is required".into()));
    }
    if !BENEFIT_ACTIONS.contains(&req.action.as_str()) {
        return Err(PeopleError::Invalid(
            "Choose a registered Benefits action.".into(),
        ));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the current Benefits record.".into(),
        ));
    }
    let reason = req.reason.trim();
    if !(3..=3000).contains(&reason.chars().count()) {
        return Err(PeopleError::Invalid(
            "Enter a reason between 3 and 3000 characters.".into(),
        ));
    }
    if let Some(reference) = &req.provider_reference {
        let reference = reference.trim();
        if !(2..=160).contains(&reference.chars().count()) {
            return Err(PeopleError::Invalid(
                "Record the provider acknowledgement reference.".into(),
            ));
        }
    }
    if req.attachment_set_ids.len() > 20 || req.attachment_set_ids.iter().any(|id| !query_id_ok(id))
    {
        return Err(PeopleError::Invalid(
            "Choose valid Benefits evidence.".into(),
        ));
    }
    Ok(())
}

pub fn clock_ok(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 5
        && bytes[2] == b':'
        && bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && bytes[3].is_ascii_digit()
        && bytes[4].is_ascii_digit()
        && value[..2].parse::<u32>().is_ok_and(|hour| hour <= 23)
        && value[3..].parse::<u32>().is_ok_and(|minute| minute <= 59)
}

pub fn valid_monday(value: &str) -> bool {
    if !valid_date(value) {
        return false;
    }
    (days_from_civil(value) + 4).rem_euclid(7) == 1
}

fn roster_capacity_of(row: &Value, key: &str) -> Option<i64> {
    int_of(row, key).filter(|value| (1..=100).contains(value))
}

fn opt_version_of(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(value) => value.as_i64().filter(|n| *n >= 1).map(Some),
    }
}

fn roster_department_of(row: &Value) -> Option<RosterDepartment> {
    Some(RosterDepartment {
        id: id_of(row)?,
        name: word_of(row, "name")?,
        branch_id: opt_id_of(row, "branch_id")?,
        branch_name: opt_text_of(row, "branch_name")?,
    })
}

fn roster_week_of(row: &Value) -> Option<RosterWeek> {
    let state = word_of(row, "state")?;
    if !matches!(state.as_str(), "draft" | "published") {
        return None;
    }
    Some(RosterWeek {
        id: id_of(row)?,
        branch_id: opt_id_of(row, "branch_id")?,
        department_id: word_of(row, "department_id")?,
        week_start: date_of(row, "week_start")?,
        timezone: word_of(row, "timezone")?,
        state,
        version: version_of(row, "version")?,
        published_by: opt_id_of(row, "published_by")?,
    })
}

fn roster_template_of(row: &Value) -> Option<RosterTemplate> {
    let start_time = req_str(row, "start_time")?;
    let end_time = req_str(row, "end_time")?;
    if !clock_ok(&start_time) || !clock_ok(&end_time) {
        return None;
    }
    Some(RosterTemplate {
        id: id_of(row)?,
        department_id: word_of(row, "department_id")?,
        name: word_of(row, "name")?,
        start_time,
        end_time,
        capacity: roster_capacity_of(row, "capacity")?,
        active: bool_of(row, "active")?,
        version: version_of(row, "version")?,
    })
}

fn roster_shift_of(row: &Value) -> Option<RosterShift> {
    let state = word_of(row, "state")?;
    let start_time = req_str(row, "start_time")?;
    let end_time = req_str(row, "end_time")?;
    let starts_at = int_of(row, "starts_at").filter(|value| *value >= 0)?;
    let ends_at = int_of(row, "ends_at").filter(|value| *value > starts_at)?;
    if !matches!(state.as_str(), "active" | "cancelled")
        || !clock_ok(&start_time)
        || !clock_ok(&end_time)
    {
        return None;
    }
    Some(RosterShift {
        id: id_of(row)?,
        week_id: word_of(row, "week_id")?,
        template_id: opt_id_of(row, "template_id")?,
        name: word_of(row, "name")?,
        local_date: date_of(row, "local_date")?,
        start_time,
        end_time,
        starts_at,
        ends_at,
        capacity: roster_capacity_of(row, "capacity")?,
        state,
        version: version_of(row, "version")?,
    })
}

fn roster_assignment_of(row: &Value) -> Option<RosterAssignment> {
    let state = word_of(row, "state")?;
    if !matches!(state.as_str(), "assigned" | "released") {
        return None;
    }
    Some(RosterAssignment {
        id: id_of(row)?,
        shift_id: word_of(row, "shift_id")?,
        person_id: word_of(row, "person_id")?,
        person_name: opt_str(row, "person_name")?,
        engagement_id: word_of(row, "engagement_id")?,
        state,
        version: version_of(row, "version")?,
    })
}

fn roster_request_of(row: &Value) -> Option<RosterRequest> {
    let kind = word_of(row, "kind")?;
    let state = word_of(row, "state")?;
    if !ROSTER_REQUEST_KINDS.contains(&kind.as_str())
        || !ROSTER_REQUEST_STATES.contains(&state.as_str())
    {
        return None;
    }
    let permitted_actions = match row.get("permittedActions") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(actions)) => actions
            .iter()
            .map(|action| action.as_str().map(str::to_owned))
            .collect::<Option<Vec<String>>>()?,
        Some(_) => return None,
    };
    Some(RosterRequest {
        id: id_of(row)?,
        department_id: word_of(row, "department_id")?,
        kind,
        requester_person_id: word_of(row, "requester_person_id")?,
        requester_name: opt_str(row, "requester_name")?,
        coworker_person_id: opt_id_of(row, "coworker_person_id")?,
        coworker_name: opt_text_of(row, "coworker_name")?,
        source_assignment_id: opt_id_of(row, "source_assignment_id")?,
        source_version: opt_version_of(row, "source_version")?,
        target_shift_id: word_of(row, "target_shift_id")?,
        target_assignment_id: opt_id_of(row, "target_assignment_id")?,
        target_version: opt_version_of(row, "target_version")?,
        state,
        reason: req_str(row, "reason")?,
        decision_note: req_str(row, "decision_note")?,
        version: version_of(row, "version")?,
        permitted_actions,
    })
}

fn roster_person_of(row: &Value) -> Option<RosterPerson> {
    Some(RosterPerson {
        person_id: word_of(row, "person_id")?,
        legal_name: opt_str(row, "legal_name")?,
        engagement_id: word_of(row, "engagement_id")?,
    })
}

fn roster_gap_of(row: &Value) -> Option<RosterGap> {
    Some(RosterGap {
        person_id: word_of(row, "person_id")?,
        legal_name: opt_str(row, "legal_name")?,
        engagement_id: word_of(row, "engagement_id")?,
        week_start: date_of(row, "week_start")?,
    })
}

fn roster_conflict_of(row: &Value) -> Option<RosterConflict> {
    Some(RosterConflict {
        shift_id: opt_id_of(row, "shiftId")?,
        person_id: opt_id_of(row, "personId")?,
        message: word_of(row, "message")?,
    })
}

fn roster_history_of(row: &Value) -> Option<RosterHistory> {
    Some(RosterHistory {
        id: id_of(row)?,
        record_id: word_of(row, "record_id")?,
        action: word_of(row, "action")?,
        reason: req_str(row, "reason")?,
        created_at: int_of(row, "created_at").filter(|value| *value >= 0)?,
        actor_name: opt_str(row, "actor_name")?,
    })
}

fn roster_purchase_of(row: &Value) -> Option<Option<RosterPurchase>> {
    match row.get("purchase") {
        None | Some(Value::Null) => Some(None),
        Some(purchase) if purchase.is_object() => {
            let revision = match purchase.get("revision") {
                Some(Value::String(value)) if !value.is_empty() => value.clone(),
                Some(Value::Number(value)) => value.to_string(),
                _ => return None,
            };
            Some(Some(RosterPurchase {
                new_work: bool_of(purchase, "newWork")?,
                settle_existing: bool_of(purchase, "settleExisting")?,
                history: bool_of(purchase, "history")?,
                revision,
            }))
        }
        Some(_) => None,
    }
}

fn roster_rows<T>(data: &Value, key: &str, parse: fn(&Value) -> Option<T>) -> Option<Vec<T>> {
    match data.get(key) {
        None | Some(Value::Null) => Some(Vec::new()),
        Some(Value::Array(rows)) => rows.iter().map(parse).collect(),
        Some(_) => None,
    }
}

fn roster_data_of(data: &Value) -> Option<RosterData> {
    let week = match data.get("week") {
        None | Some(Value::Null) => None,
        Some(row) => Some(roster_week_of(row)?),
    };
    let data = RosterData {
        as_of: int_of(data, "asOf").filter(|value| *value >= 0)?,
        departments: roster_rows(data, "departments", roster_department_of)?,
        department_id: opt_id_of(data, "departmentId")?,
        week_start: date_of(data, "weekStart")?,
        week,
        weeks: roster_rows(data, "weeks", roster_week_of)?,
        templates: roster_rows(data, "templates", roster_template_of)?,
        shifts: roster_rows(data, "shifts", roster_shift_of)?,
        assignments: roster_rows(data, "assignments", roster_assignment_of)?,
        requests: roster_rows(data, "requests", roster_request_of)?,
        people: roster_rows(data, "people", roster_person_of)?,
        history: roster_rows(data, "history", roster_history_of)?,
        conflicts: roster_rows(data, "conflicts", roster_conflict_of)?,
        coverage_gaps: roster_rows(data, "coverageGaps", roster_gap_of)?,
        self_person_id: opt_id_of(data, "selfPersonId")?,
        self_roster_required: bool_of(data, "selfRosterRequired")?,
        can_manage: bool_of(data, "canManage")?,
        can_approve: bool_of(data, "canApprove")?,
        purchase: roster_purchase_of(data)?,
    };
    roster_scope_ok(&data).then_some(data)
}

fn roster_scope_ok(data: &RosterData) -> bool {
    if !valid_monday(&data.week_start)
        || data.self_roster_required != data.self_person_id.is_some()
    {
        return false;
    }
    if !data.can_manage
        && (!data.templates.is_empty()
            || !data.people.is_empty()
            || !data.coverage_gaps.is_empty())
    {
        return false;
    }
    if data.requests.iter().any(|request| {
        let mut seen: Vec<&str> = Vec::new();
        let actions_ok = request.permitted_actions.iter().all(|action| {
            if seen.contains(&action.as_str()) {
                false
            } else {
                seen.push(action.as_str());
                ROSTER_DECISIONS.contains(&action.as_str())
            }
        });
        !actions_ok
            || (!matches!(
                request.state.as_str(),
                "pending_coworker" | "pending_manager"
            ) && !request.permitted_actions.is_empty())
    }) {
        return false;
    }
    let Some(department) = data.department_id.as_deref() else {
        return data.week.is_none()
            && data.weeks.is_empty()
            && data.templates.is_empty()
            && data.shifts.is_empty()
            && data.assignments.is_empty()
            && data.requests.is_empty()
            && data.people.is_empty()
            && data.history.is_empty()
            && data.conflicts.is_empty()
            && data.coverage_gaps.is_empty();
    };
    if !data.departments.iter().any(|item| item.id == department) {
        return false;
    }
    if !data
        .weeks
        .iter()
        .all(|week| week.department_id == department && valid_monday(&week.week_start))
    {
        return false;
    }
    match &data.week {
        Some(week) => {
            if week.department_id != department
                || week.week_start != data.week_start
                || !data.weeks.iter().any(|item| item.id == week.id)
            {
                return false;
            }
        }
        None => {
            if data
                .weeks
                .iter()
                .any(|week| week.week_start == data.week_start)
            {
                return false;
            }
        }
    }
    if !data
        .templates
        .iter()
        .all(|template| template.department_id == department)
        || !data
            .requests
            .iter()
            .all(|request| request.department_id == department)
        || !data
            .coverage_gaps
            .iter()
            .all(|gap| valid_monday(&gap.week_start))
    {
        return false;
    }
    let mut referenced: Vec<&str> = data
        .requests
        .iter()
        .map(|request| request.target_shift_id.as_str())
        .collect();
    for request in &data.requests {
        if let Some(source_id) = &request.source_assignment_id {
            if let Some(source) = data
                .assignments
                .iter()
                .find(|assignment| &assignment.id == source_id)
            {
                referenced.push(source.shift_id.as_str());
            }
        }
    }
    data.shifts.iter().all(|shift| {
        data.weeks.iter().any(|week| week.id == shift.week_id)
            || referenced.contains(&shift.id.as_str())
    }) && data
        .assignments
        .iter()
        .all(|assignment| data.shifts.iter().any(|shift| shift.id == assignment.shift_id))
        && data.conflicts.iter().all(|conflict| {
            conflict
                .shift_id
                .as_deref()
                .is_some_and(|id| data.shifts.iter().any(|shift| shift.id == id))
        })
}

fn roster_opt_id_ok(value: &Option<String>) -> bool {
    value.as_ref().is_none_or(|id| query_id_ok(id))
}

fn roster_req_id_ok(value: &Option<String>) -> bool {
    value.as_ref().is_some_and(|id| query_id_ok(id))
}

fn roster_name_ok(value: &Option<String>) -> bool {
    value
        .as_ref()
        .is_some_and(|name| (1..=80).contains(&name.trim().chars().count()))
}

fn roster_reason_ok(value: &Option<String>, min: usize) -> bool {
    match value {
        None => min == 0,
        Some(reason) => (min..=1000).contains(&reason.trim().chars().count()),
    }
}

fn check_roster_command(req: &RosterCommand) -> Result<(), PeopleError> {
    let invalid = |message: &str| PeopleError::Invalid(message.to_owned());
    match req.action.as_str() {
        "template.save" => {
            if !roster_req_id_ok(&req.department_id) {
                return Err(invalid("Choose a valid department."));
            }
            if !roster_opt_id_ok(&req.id) {
                return Err(invalid("Choose a valid template."));
            }
            if req.expected_version.is_some_and(|v| v < 1) {
                return Err(invalid("Reload the template before saving it."));
            }
            if !roster_name_ok(&req.name) {
                return Err(invalid("Enter a template name up to 80 characters."));
            }
            if !req.start_time.as_deref().is_some_and(clock_ok)
                || !req.end_time.as_deref().is_some_and(clock_ok)
            {
                return Err(invalid("Set start and end times as HH:MM."));
            }
            if !req.capacity.is_some_and(|c| (1..=100).contains(&c)) {
                return Err(invalid("Set a capacity between 1 and 100."));
            }
        }
        "week.create" => {
            if !roster_req_id_ok(&req.department_id) {
                return Err(invalid("Choose a valid department."));
            }
            if !req.week_start.as_deref().is_some_and(valid_monday) {
                return Err(invalid("Choose a valid Monday."));
            }
            if let Some(zone) = &req.timezone {
                if zone.is_empty() || zone.len() > 80 {
                    return Err(invalid("Use a valid timezone."));
                }
            }
            if !roster_opt_id_ok(&req.copy_week_id) {
                return Err(invalid("Choose a valid week to copy."));
            }
        }
        "week.publish" => {
            if !roster_req_id_ok(&req.id) {
                return Err(invalid("Choose a valid roster week."));
            }
            if !req.expected_version.is_some_and(|v| v >= 1) {
                return Err(invalid("Reload the roster week before publishing."));
            }
        }
        "shift.save" => {
            if !roster_req_id_ok(&req.week_id) {
                return Err(invalid("Choose a valid roster week."));
            }
            if !req.expected_version.is_some_and(|v| v >= 1) {
                return Err(invalid("Reload the roster week before saving."));
            }
            if !roster_opt_id_ok(&req.id) || !roster_opt_id_ok(&req.template_id) {
                return Err(invalid("Choose a valid shift or template."));
            }
            if !req.date.as_deref().is_some_and(valid_date) {
                return Err(invalid("Choose the shift date."));
            }
            if !roster_name_ok(&req.name) {
                return Err(invalid("Enter a shift name up to 80 characters."));
            }
            if !req.start_time.as_deref().is_some_and(clock_ok)
                || !req.end_time.as_deref().is_some_and(clock_ok)
            {
                return Err(invalid("Set start and end times as HH:MM."));
            }
            let capacity = req.capacity.unwrap_or(0);
            if !(1..=100).contains(&capacity) {
                return Err(invalid("Set a capacity between 1 and 100."));
            }
            if req.person_ids.len() > 100
                || req.person_ids.len() as i64 > capacity
                || req.person_ids.iter().any(|id| !query_id_ok(id))
            {
                return Err(invalid("Assign each staff member once, within capacity."));
            }
            let mut seen: Vec<&str> = Vec::new();
            if req.person_ids.iter().any(|id| {
                if seen.contains(&id.as_str()) {
                    true
                } else {
                    seen.push(id.as_str());
                    false
                }
            }) {
                return Err(invalid("Assign each staff member once, within capacity."));
            }
            if !roster_reason_ok(&req.reason, 0) {
                return Err(invalid("Keep the reason up to 1000 characters."));
            }
        }
        "shift.cancel" => {
            if !roster_req_id_ok(&req.id) {
                return Err(invalid("Choose a valid shift."));
            }
            if !req.expected_version.is_some_and(|v| v >= 1) {
                return Err(invalid("Reload the shift before cancelling."));
            }
            if !roster_reason_ok(&req.reason, 0) {
                return Err(invalid("Keep the reason up to 1000 characters."));
            }
        }
        "request.create" => {
            if !req
                .kind
                .as_deref()
                .is_some_and(|k| ROSTER_REQUEST_KINDS.contains(&k))
            {
                return Err(invalid("Choose a valid roster request kind."));
            }
            if !roster_opt_id_ok(&req.source_assignment_id)
                || !roster_opt_id_ok(&req.target_assignment_id)
            {
                return Err(invalid("Choose valid roster assignments."));
            }
            if !roster_req_id_ok(&req.target_shift_id) {
                return Err(invalid("Choose a valid target shift."));
            }
            let kind = req.kind.as_deref().unwrap_or_default();
            if kind == "extra" && req.source_assignment_id.is_some() {
                return Err(invalid("An extra shift request has no source assignment."));
            }
            if kind != "extra" && req.source_assignment_id.is_none() {
                return Err(invalid("Choose your assignment on the source shift."));
            }
            if kind == "swap" && req.target_assignment_id.is_none() {
                return Err(invalid("Choose the coworker assignment to swap into."));
            }
            if !roster_reason_ok(&req.reason, 3) {
                return Err(invalid("Enter a reason between 3 and 1000 characters."));
            }
        }
        "request.decide" => {
            if !roster_req_id_ok(&req.id) {
                return Err(invalid("Choose a valid roster request."));
            }
            if !req.expected_version.is_some_and(|v| v >= 1) {
                return Err(invalid("Reload the request before deciding."));
            }
            if !req
                .decision
                .as_deref()
                .is_some_and(|d| ROSTER_DECISIONS.contains(&d))
            {
                return Err(invalid("Choose a valid roster decision."));
            }
            if !roster_reason_ok(&req.reason, 0) {
                return Err(invalid("Keep the reason up to 1000 characters."));
            }
            if req.decision.as_deref() == Some("reject") && !roster_reason_ok(&req.reason, 3) {
                return Err(invalid("Give a reason for rejecting the request."));
            }
        }
        _ => return Err(invalid("Choose a registered roster action.")),
    }
    Ok(())
}

fn roster_trimmed(value: &Option<String>) -> String {
    value.as_deref().unwrap_or_default().trim().to_owned()
}

fn roster_command_value(req: &RosterCommand) -> Value {
    let mut out = serde_json::Map::new();
    let put_str = |out: &mut serde_json::Map<String, Value>, key: &str, value: &Option<String>| {
        if let Some(value) = value {
            out.insert(key.to_owned(), Value::String(value.clone()));
        }
    };
    let put_trimmed =
        |out: &mut serde_json::Map<String, Value>, key: &str, value: &Option<String>| {
            if value.is_some() {
                out.insert(key.to_owned(), Value::String(roster_trimmed(value)));
            }
        };
    out.insert("action".to_owned(), Value::String(req.action.clone()));
    match req.action.as_str() {
        "template.save" => {
            put_str(&mut out, "departmentId", &req.department_id);
            put_str(&mut out, "id", &req.id);
            if let Some(version) = req.expected_version {
                out.insert("expectedVersion".to_owned(), serde_json::json!(version));
            }
            put_trimmed(&mut out, "name", &req.name);
            put_str(&mut out, "startTime", &req.start_time);
            put_str(&mut out, "endTime", &req.end_time);
            if let Some(capacity) = req.capacity {
                out.insert("capacity".to_owned(), serde_json::json!(capacity));
            }
            if let Some(active) = req.active {
                out.insert("active".to_owned(), serde_json::json!(active));
            }
        }
        "week.create" => {
            put_str(&mut out, "departmentId", &req.department_id);
            put_str(&mut out, "weekStart", &req.week_start);
            put_str(&mut out, "timezone", &req.timezone);
            put_str(&mut out, "copyWeekId", &req.copy_week_id);
        }
        "week.publish" => {
            put_str(&mut out, "id", &req.id);
            if let Some(version) = req.expected_version {
                out.insert("expectedVersion".to_owned(), serde_json::json!(version));
            }
        }
        "shift.save" => {
            put_str(&mut out, "weekId", &req.week_id);
            if let Some(version) = req.expected_version {
                out.insert("expectedVersion".to_owned(), serde_json::json!(version));
            }
            put_str(&mut out, "id", &req.id);
            put_str(&mut out, "templateId", &req.template_id);
            put_str(&mut out, "date", &req.date);
            put_trimmed(&mut out, "name", &req.name);
            put_str(&mut out, "startTime", &req.start_time);
            put_str(&mut out, "endTime", &req.end_time);
            if let Some(capacity) = req.capacity {
                out.insert("capacity".to_owned(), serde_json::json!(capacity));
            }
            out.insert(
                "personIds".to_owned(),
                Value::Array(
                    req.person_ids
                        .iter()
                        .map(|id| Value::String(id.clone()))
                        .collect(),
                ),
            );
            put_trimmed(&mut out, "reason", &req.reason);
        }
        "shift.cancel" => {
            put_str(&mut out, "id", &req.id);
            if let Some(version) = req.expected_version {
                out.insert("expectedVersion".to_owned(), serde_json::json!(version));
            }
            put_trimmed(&mut out, "reason", &req.reason);
        }
        "request.create" => {
            put_str(&mut out, "kind", &req.kind);
            put_str(&mut out, "sourceAssignmentId", &req.source_assignment_id);
            put_str(&mut out, "targetShiftId", &req.target_shift_id);
            put_str(&mut out, "targetAssignmentId", &req.target_assignment_id);
            put_trimmed(&mut out, "reason", &req.reason);
        }
        "request.decide" => {
            put_str(&mut out, "id", &req.id);
            if let Some(version) = req.expected_version {
                out.insert("expectedVersion".to_owned(), serde_json::json!(version));
            }
            put_str(&mut out, "decision", &req.decision);
            put_trimmed(&mut out, "reason", &req.reason);
        }
        _ => {}
    }
    Value::Object(out)
}

fn roster_commanded_of(data: &Value, req: &RosterCommand, key: &str) -> Option<RosterCommanded> {
    let id = word_of(data, "id")?;
    let version = version_of(data, "version")?;
    let state = opt_text_of(data, "state")?.filter(|value| !value.is_empty());
    let created_id = format!("roster-{key}");
    let ok = match req.action.as_str() {
        "template.save" => {
            let want = req.id.as_deref().unwrap_or(created_id.as_str());
            state.is_none()
                && id == want
                && match (&req.id, req.expected_version) {
                    (Some(_), Some(expected)) => version == expected + 1,
                    (Some(_), None) => version >= 2,
                    (None, _) => version == 1,
                }
        }
        "week.create" => id == created_id && version == 1 && state.as_deref() == Some("draft"),
        "week.publish" => {
            id == req.id.as_deref().unwrap_or_default()
                && req.expected_version.is_some_and(|e| version == e + 1)
                && state.as_deref() == Some("published")
        }
        "shift.save" => {
            let want = req.id.as_deref().unwrap_or(created_id.as_str());
            state.is_none()
                && id == want
                && match &req.id {
                    Some(_) => version >= 2,
                    None => version == 1,
                }
        }
        "shift.cancel" => {
            id == req.id.as_deref().unwrap_or_default()
                && req.expected_version.is_some_and(|e| version == e + 1)
                && state.as_deref() == Some("cancelled")
        }
        "request.create" => {
            let want_state = if req.kind.as_deref() == Some("swap") {
                "pending_coworker"
            } else {
                "pending_manager"
            };
            id == created_id && version == 1 && state.as_deref() == Some(want_state)
        }
        "request.decide" => {
            let want_state = match req.decision.as_deref() {
                Some("accept") => "pending_manager",
                Some("approve") => "approved",
                Some("reject") => "rejected",
                Some("withdraw") => "withdrawn",
                _ => return None,
            };
            id == req.id.as_deref().unwrap_or_default()
                && req.expected_version.is_some_and(|e| version == e + 1)
                && state.as_deref() == Some(want_state)
        }
        _ => return None,
    };
    ok.then_some(RosterCommanded { id, version, state })
}

fn rel_text_ok(value: &str, min: usize, max: usize) -> bool {
    let count = value.chars().count();
    (min..=max).contains(&count)
        && value.trim() == value
        && !value.chars().any(|character| character.is_control())
}

fn rel_id_ok(value: &str) -> bool {
    rel_text_ok(value, 1, 180)
}

fn rel_email_ok(value: &str) -> bool {
    if value.chars().count() > 254 || !rel_text_ok(value, 3, 254) {
        return false;
    }
    let mut parts = value.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !local.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !value.chars().any(char::is_whitespace)
}

fn check_relationship_change(req: &RelationshipChange) -> Result<(), PeopleError> {
    if !RELATIONSHIP_OPERATIONS.contains(&req.operation.as_str()) {
        return Err(PeopleError::Invalid(
            "Choose a valid relationship change.".into(),
        ));
    }
    if req.expected_version < 0 {
        return Err(PeopleError::Invalid(
            "Reload this record before previewing.".into(),
        ));
    }
    if let Some(id) = &req.id {
        if !rel_id_ok(id) {
            return Err(PeopleError::Invalid("Choose a valid record.".into()));
        }
    }
    if !rel_text_ok(req.name.trim(), 2, 150) {
        return Err(PeopleError::Invalid(
            "Enter a name between 2 and 150 characters.".into(),
        ));
    }
    if !rel_text_ok(req.reason.trim(), 3, 1000) {
        return Err(PeopleError::Invalid(
            "Enter a reason between 3 and 1000 characters.".into(),
        ));
    }
    match req.operation.as_str() {
        "organization" => {
            if !RELATIONSHIP_ORG_KINDS.contains(&req.kind.trim()) {
                return Err(PeopleError::Invalid(
                    "Choose a valid organization kind.".into(),
                ));
            }
        }
        "team" => {
            if !rel_id_ok(req.organization_id.trim()) {
                return Err(PeopleError::Invalid("Choose a valid organization.".into()));
            }
            if let Some(department) = &req.department_id {
                if !department.trim().is_empty() && !rel_id_ok(department.trim()) {
                    return Err(PeopleError::Invalid("Choose a valid department.".into()));
                }
            }
        }
        _ => {
            if !rel_email_ok(req.email.trim()) {
                return Err(PeopleError::Invalid("Enter a valid email address.".into()));
            }
            if !rel_id_ok(req.organization_id.trim()) {
                return Err(PeopleError::Invalid("Choose a valid organization.".into()));
            }
            if let Some(team) = &req.team_id {
                if !team.trim().is_empty() && !rel_id_ok(team.trim()) {
                    return Err(PeopleError::Invalid("Choose a valid team.".into()));
                }
            }
            if let Some(sponsor) = &req.sponsor_person_id {
                if !sponsor.trim().is_empty() && !rel_id_ok(sponsor.trim()) {
                    return Err(PeopleError::Invalid("Choose a valid sponsor.".into()));
                }
            }
            if !RELATIONSHIP_SUBJECT_STATUSES.contains(&req.status.trim()) {
                return Err(PeopleError::Invalid("Choose a valid status.".into()));
            }
            if req.expires_at.is_some_and(|value| value <= 0) {
                return Err(PeopleError::Invalid("Choose a valid expiry.".into()));
            }
        }
    }
    Ok(())
}

fn relationship_change_value(req: &RelationshipChange) -> Value {
    let id = req
        .id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    match req.operation.as_str() {
        "organization" => serde_json::json!({
            "operation": "organization",
            "id": id,
            "expectedVersion": req.expected_version,
            "name": req.name.trim(),
            "kind": req.kind.trim(),
            "reason": req.reason.trim(),
        }),
        "team" => serde_json::json!({
            "operation": "team",
            "id": id,
            "expectedVersion": req.expected_version,
            "name": req.name.trim(),
            "organizationId": req.organization_id.trim(),
            "departmentId": req.department_id.as_deref().map(str::trim).filter(|value| !value.is_empty()),
            "reason": req.reason.trim(),
        }),
        _ => serde_json::json!({
            "operation": "subject",
            "id": id,
            "expectedVersion": req.expected_version,
            "name": req.name.trim(),
            "email": req.email.trim(),
            "organizationId": req.organization_id.trim(),
            "teamId": req.team_id.as_deref().map(str::trim).filter(|value| !value.is_empty()),
            "sponsorPersonId": req.sponsor_person_id.as_deref().map(str::trim).filter(|value| !value.is_empty()),
            "expiresAt": req.expires_at,
            "status": req.status.trim(),
            "reason": req.reason.trim(),
        }),
    }
}

fn valid_preview_token(token: &str) -> bool {
    let bytes = token.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => *byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

fn relationships_snapshot_of(data: &Value) -> Option<RelationshipsSnapshot> {
    let can_manage = data.get("canManage")?.as_bool()?;
    let list = |key: &str| data.get(key)?.as_array();
    let organizations = list("organizations")?
        .iter()
        .map(|row| {
            Some(RelationshipOrganization {
                id: id_of(row)?,
                name: opt_str(row, "name")?,
                kind: opt_str(row, "kind")?,
                version: row.get("version")?.as_i64()?,
            })
        })
        .collect::<Option<Vec<RelationshipOrganization>>>()?;
    let teams = list("teams")?
        .iter()
        .map(|row| {
            Some(RelationshipTeam {
                id: id_of(row)?,
                name: opt_str(row, "name")?,
                organization_id: opt_str(row, "organizationId")?,
                department_id: opt_id_of(row, "departmentId")?,
                version: row.get("version")?.as_i64()?,
            })
        })
        .collect::<Option<Vec<RelationshipTeam>>>()?;
    let units = list("units")?
        .iter()
        .map(|row| {
            Some(RelationshipUnit {
                id: id_of(row)?,
                name: opt_str(row, "name")?,
                kind: opt_str(row, "kind")?,
                branch_id: opt_id_of(row, "branchId")?,
            })
        })
        .collect::<Option<Vec<RelationshipUnit>>>()?;
    let subjects = list("subjects")?
        .iter()
        .map(|row| {
            let kind = opt_str(row, "kind")?;
            let expected_classification = match kind.as_str() {
                "internal" => "employee",
                "external" | "unclassified" => kind.as_str(),
                _ => return None,
            };
            let classification = match opt_str(row, "classification") {
                Some(value) if !value.is_empty() => value,
                _ => expected_classification.to_owned(),
            };
            if classification != expected_classification {
                return None;
            }
            let expires_at = match row.get("expiresAt") {
                None | Some(Value::Null) => None,
                Some(Value::Number(number)) => Some(number.as_i64()?),
                Some(_) => return None,
            };
            Some(RelationshipSubject {
                id: id_of(row)?,
                name: opt_str(row, "name")?,
                email: opt_str(row, "email")?,
                kind,
                classification,
                user_id: opt_id_of(row, "userId")?,
                person_id: opt_id_of(row, "personId")?,
                organization_id: opt_id_of(row, "organizationId")?,
                team_id: opt_id_of(row, "teamId")?,
                sponsor_person_id: opt_id_of(row, "sponsorPersonId")?,
                expires_at,
                status: opt_str(row, "status")?,
                version: row.get("version")?.as_i64()?,
            })
        })
        .collect::<Option<Vec<RelationshipSubject>>>()?;
    let mut seen_orgs = std::collections::HashSet::new();
    if organizations.iter().any(|row| {
        row.version < 0
            || !RELATIONSHIP_ORG_KINDS.contains(&row.kind.as_str())
            || !seen_orgs.insert(row.id.as_str())
    }) || teams.iter().any(|row| row.version < 0)
        || subjects.iter().any(|row| row.version < 0)
    {
        return None;
    }
    Some(RelationshipsSnapshot {
        can_manage,
        subjects,
        organizations,
        teams,
        units,
    })
}

fn relationship_preview_of(data: &Value, req: &RelationshipChange) -> Option<RelationshipPreview> {
    let token = req_str(data, "token")?;
    let summary = req_str(data, "summary")?;
    let expires_at = data.get("expiresAt")?.as_i64()?;
    let change = data.get("change")?;
    if !valid_preview_token(&token)
        || summary.trim().is_empty()
        || expires_at < 1
        || change != &relationship_change_value(req)
    {
        return None;
    }
    Some(RelationshipPreview {
        token,
        summary,
        operation: req.operation.clone(),
        name: req.name.trim().to_owned(),
        expected_version: req.expected_version,
        expires_at,
    })
}

fn check_relationship_apply(req: &RelationshipApply) -> Result<(), PeopleError> {
    if !RELATIONSHIP_OPERATIONS.contains(&req.operation.as_str()) {
        return Err(PeopleError::Invalid(
            "Choose a valid relationship change.".into(),
        ));
    }
    if req.expected_version < 0 {
        return Err(PeopleError::Invalid(
            "Reload this record before applying.".into(),
        ));
    }
    if !valid_preview_token(&req.token) {
        return Err(PeopleError::Invalid(
            "Preview this relationship change before applying.".into(),
        ));
    }
    Ok(())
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

fn hire_queue_row_of(row: &Value) -> Option<HireHandoffQueueRow> {
    let id = id_of(row)?;
    let offer_id = req_str(row, "offer_id")?;
    let company_id = req_str(row, "company_id")?;
    let branch_id = req_str(row, "branch_id")?;
    let candidate_id = req_str(row, "candidate_id")?;
    let application_id = req_str(row, "application_id")?;
    let currency = req_str(row, "currency")?;
    let start_date = req_str(row, "start_date")?;
    let legal_name = opt_str(row, "legal_name")?;
    let job_title = opt_str(row, "job_title")?;
    let status = opt_str(row, "status")?;
    let candidate_status = opt_str(row, "candidate_status")?;
    if !record_id_ok(&offer_id)
        || !record_id_ok(&company_id)
        || !record_id_ok(&branch_id)
        || !record_id_ok(&candidate_id)
        || !record_id_ok(&application_id)
        || !hire_code_ok(&currency, 3)
        || !valid_date(&start_date)
        || legal_name.trim().is_empty()
        || job_title.trim().is_empty()
    {
        return None;
    }
    Some(HireHandoffQueueRow {
        id,
        offer_id,
        company_id,
        branch_id,
        department_id: opt_id_of(row, "department_id")?,
        candidate_id,
        source_offer_version: int_of(row, "source_offer_version")?,
        status,
        created_at: int_of(row, "created_at")?,
        application_id,
        currency,
        base_amount_minor: int_of(row, "base_amount_minor")?,
        start_date,
        offer_version: int_of(row, "offer_version")?,
        legal_name,
        candidate_version: int_of(row, "candidate_version")?,
        candidate_status,
        job_title,
        receipt_id: opt_id_of(row, "receipt_id")?,
        person_id: opt_id_of(row, "person_id")?,
        engagement_id: opt_id_of(row, "engagement_id")?,
    })
}

fn hire_pay_group_option_of(row: &Value) -> Option<HirePayGroupOption> {
    let currency = req_str(row, "currency")?;
    let frequency = req_str(row, "frequency")?;
    let name = opt_str(row, "name")?;
    if !hire_code_ok(&currency, 3)
        || !HIRE_PAY_GROUP_FREQUENCIES.contains(&frequency.as_str())
        || name.trim().is_empty()
    {
        return None;
    }
    Some(HirePayGroupOption {
        id: id_of(row)?,
        name,
        currency,
        frequency,
    })
}

fn hire_person_match_of(row: &Value) -> Option<HirePersonMatch> {
    let version = int_of(row, "version")?;
    let status = opt_str(row, "status")?;
    let legal_name = opt_str(row, "legalName")?;
    if version < 1 || legal_name.trim().is_empty() {
        return None;
    }
    Some(HirePersonMatch {
        id: id_of(row)?,
        legal_name,
        version,
        status,
        merged_into_id: opt_id_of(row, "mergedIntoId")?,
    })
}

fn hire_receipt_of(row: &Value) -> Option<HireReceipt> {
    let source_offer_version = int_of(row, "sourceOfferVersion")?;
    let source_candidate_version = int_of(row, "sourceCandidateVersion")?;
    let created_at = int_of(row, "createdAt")?;
    if source_offer_version < 1 || source_candidate_version < 1 || created_at < 0 {
        return None;
    }
    Some(HireReceipt {
        id: id_of(row)?,
        person_id: req_str(row, "personId").filter(|value| record_id_ok(value))?,
        engagement_id: req_str(row, "engagementId").filter(|value| record_id_ok(value))?,
        compensation_id: req_str(row, "compensationId").filter(|value| record_id_ok(value))?,
        source_offer_version,
        source_candidate_version,
        created_at,
    })
}

fn hire_workspace_of(
    data: &Value,
    want_id: &str,
    want_company: Option<&str>,
) -> Option<HireWorkspace> {
    let company_id = req_str(data, "companyId")?;
    if !record_id_ok(&company_id) {
        return None;
    }
    if want_company.is_some_and(|want| company_id != want) {
        return None;
    }
    let row = data.get("handoff")?;
    let currency = req_str(row, "currency")?;
    let start_date = req_str(row, "start_date").or_else(|| req_str(row, "startDate"))?;
    let offer_version = int_of(row, "offerVersion")?;
    let candidate_version = int_of(row, "candidateVersion")?;
    let base_amount_minor = int_of(row, "baseAmountMinor")?;
    let legal_name = opt_str(row, "legalName")?;
    let email = opt_str(row, "email")?;
    let job_title = opt_str(row, "jobTitle")?;
    if id_of(row)? != want_id
        || offer_version < 1
        || candidate_version < 1
        || base_amount_minor < 0
        || !hire_code_ok(&currency, 3)
        || !valid_date(&start_date)
        || legal_name.trim().is_empty()
        || !person_email_ok(email.trim())
        || job_title.trim().is_empty()
    {
        return None;
    }
    let handoff = HireHandoffDetail {
        id: want_id.to_owned(),
        application_id: opt_id_of(row, "applicationId")?,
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
    let can_create_pay_group = match data.get("canCreatePayGroup") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(true)) => Some(true),
        Some(_) => return None,
    };
    if receipt.is_some()
        && (can_consume
            || !pay_groups.is_empty()
            || !people.is_empty()
            || can_create_pay_group.is_some())
    {
        return None;
    }
    let purchase = match data.get("purchase") {
        None | Some(Value::Null) => None,
        Some(value) if value.is_object() => Some(HirePurchase {
            new_work: bool_of(value, "newWork")?,
            settle_existing: bool_of(value, "settleExisting")?,
            history: bool_of(value, "history")?,
            revision: word_of(value, "revision")?,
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

fn check_hire_pay_group_create(req: &HirePayGroupCreate) -> Result<(), PeopleError> {
    if !record_id_ok(req.handoff_id.trim()) {
        return Err(PeopleError::Invalid("handoff id is required".into()));
    }
    if req.expected_offer_version < 1 || req.expected_candidate_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload this handoff before creating a pay group.".into(),
        ));
    }
    if !hire_text_ok(req.name.trim(), 1, 120) {
        return Err(PeopleError::Invalid(
            "Enter a pay group name between 1 and 120 characters.".into(),
        ));
    }
    if !hire_code_ok(req.country_code.trim(), 2) {
        return Err(PeopleError::Invalid(
            "Enter a two-letter country code.".into(),
        ));
    }
    if !hire_code_ok(req.currency.trim(), 3) {
        return Err(PeopleError::Invalid(
            "Enter a three-letter currency code.".into(),
        ));
    }
    if !HIRE_PAY_GROUP_FREQUENCIES.contains(&req.frequency.trim()) {
        return Err(PeopleError::Invalid("Choose a valid pay frequency.".into()));
    }
    if let Some(timezone) = &req.timezone {
        if !hire_text_ok(timezone.trim(), 1, 80) {
            return Err(PeopleError::Invalid("Enter a valid timezone.".into()));
        }
    }
    if let Some(bps) = req.overtime_multiplier_bps {
        if !(10_000..=50_000).contains(&bps) {
            return Err(PeopleError::Invalid(
                "Enter an overtime multiplier between 10000 and 50000.".into(),
            ));
        }
    }
    if let Some(method) = &req.proration_method {
        if !HIRE_PRORATION_METHODS.contains(&method.trim()) {
            return Err(PeopleError::Invalid(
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

fn check_hire_consume(req: &HireConsume) -> Result<(), PeopleError> {
    if !record_id_ok(req.handoff_id.trim()) {
        return Err(PeopleError::Invalid("handoff id is required".into()));
    }
    if req.expected_offer_version < 1 || req.expected_candidate_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload this handoff before consuming it.".into(),
        ));
    }
    if !hire_code_ok(&hire_country_of(&req.country_code), 2) {
        return Err(PeopleError::Invalid(
            "Enter a two-letter country code.".into(),
        ));
    }
    if !record_id_ok(req.pay_group_id.trim()) {
        return Err(PeopleError::Invalid("Choose a company pay group.".into()));
    }
    if let Some(person) = &req.reconcile_person_id {
        if !record_id_ok(person.trim()) {
            return Err(PeopleError::Invalid(
                "Choose a valid HR identity to reconcile.".into(),
            ));
        }
        match req.expected_person_version {
            Some(version) if version >= 1 => {}
            _ => {
                return Err(PeopleError::Invalid(
                    "Reload the HR identity before reconciling it.".into(),
                ));
            }
        }
    } else if req.expected_person_version.is_some() {
        return Err(PeopleError::Invalid(
            "Choose the HR identity to reconcile or reload this handoff.".into(),
        ));
    }
    if !hire_text_ok(req.evidence_ref.trim(), 8, 2000) {
        return Err(PeopleError::Invalid(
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
    let status = req_str(data, "status")?;
    let currency = req_str(data, "currency")?;
    if status != "active" || currency != want_currency {
        return None;
    }
    Some(HirePayGroupCreated {
        id: id_of(data)?,
        handoff_id: req_str(data, "handoffId")?,
        status,
        currency,
    })
    .filter(|created| created.handoff_id == want_handoff)
}

fn hire_consumed_of(data: &Value, want_handoff: &str) -> Option<HireConsumed> {
    let status = req_str(data, "status")?;
    let version = int_of(data, "version")?;
    let reconciled = bool_of(data, "reconciled")?;
    if status != "consumed" || version != 1 {
        return None;
    }
    Some(HireConsumed {
        id: id_of(data)?,
        handoff_id: req_str(data, "handoffId")?,
        person_id: req_str(data, "personId").filter(|value| record_id_ok(value))?,
        engagement_id: req_str(data, "engagementId").filter(|value| record_id_ok(value))?,
        compensation_id: req_str(data, "compensationId").filter(|value| record_id_ok(value))?,
        status,
        version,
        reconciled,
    })
    .filter(|done| done.handoff_id == want_handoff)
}

fn benefit_commanded_of(data: &Value, want_id: Option<&str>) -> Option<BenefitCommanded> {
    let id = id_of(data)?;
    if let Some(want) = want_id {
        if id != want {
            return None;
        }
    }
    let status = req_str(data, "status")?;
    if !BENEFIT_STATUSES.contains(&status.as_str()) {
        return None;
    }
    let version = data.get("version")?.as_i64()?;
    if version < 1 {
        return None;
    }
    Some(BenefitCommanded {
        id,
        status,
        version,
    })
}

fn trimmed_in(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&value.trim().chars().count())
}

fn either_str<'a>(row: &'a Value, first: &str, second: &str) -> Option<&'a str> {
    row.get(first)
        .and_then(Value::as_str)
        .or_else(|| row.get(second).and_then(Value::as_str))
}

fn either_opt_id(row: &Value, first: &str, second: &str) -> Option<Option<String>> {
    match either_str(row, first, second) {
        None => {
            if row.get(first).is_some() || row.get(second).is_some() {
                let present = row.get(first).or_else(|| row.get(second));
                match present {
                    Some(Value::Null) => Some(None),
                    _ => None,
                }
            } else {
                Some(None)
            }
        }
        Some(value) if value.is_empty() => None,
        Some(value) => Some(Some(value.to_owned())),
    }
}

fn advance_item_of(row: &Value) -> Option<AdvanceItem> {
    let status = req_str(row, "status")?;
    let currency = req_str(row, "currency")?;
    let first = date_of(row, "first_deduction_period")?;
    let amount_minor = minor_of(row, "amount_minor")?;
    let installments = int_of(row, "installment_count")?;
    if !matches!(
        status.as_str(),
        "pending" | "approved" | "rejected" | "cancelled" | "closed"
    ) || !currency_ok(&currency)
        || amount_minor < 1
        || !(1..=24).contains(&installments)
    {
        return None;
    }
    Some(AdvanceItem {
        id: id_of(row)?,
        engagement_id: word_of(row, "engagement_id")?,
        person_id: word_of(row, "person_id")?,
        status,
        version: version_of(row, "version")?,
        amount_minor,
        installment_count: installments,
        first_deduction_period: first,
        currency,
        reason: req_str(row, "reason").filter(|value| trimmed_in(value, 3, 2000))?,
        requested_by: word_of(row, "requested_by")?,
        legal_name: req_str(row, "legal_name").unwrap_or_default(),
        job_title: req_str(row, "job_title").unwrap_or_default(),
        pay_group_id: opt_id_of(row, "pay_group_id")?,
    })
}

fn advance_option_of(row: &Value) -> Option<AdvanceOption> {
    let currency = req_str(row, "currency")?;
    if !currency_ok(&currency) {
        return None;
    }
    Some(AdvanceOption {
        engagement_id: word_of(row, "engagement_id")?,
        legal_name: req_str(row, "legal_name").filter(|value| !value.trim().is_empty())?,
        currency,
        pay_group_id: word_of(row, "pay_group_id")?,
    })
}

fn advance_workspace_of(data: &Value) -> Option<AdvanceWorkspace> {
    let items = benefit_rows(data, "items", 1000, advance_item_of)?;
    let options = benefit_rows(data, "options", 500, advance_option_of)?;
    let Some(actor) = data.get("actor") else {
        return Some(AdvanceWorkspace {
            actor_id: String::new(),
            permissions: Vec::new(),
            items,
            options: Vec::new(),
        });
    };
    let actor_id = word_of(actor, "userId")?;
    if !record_id_ok(&actor_id) {
        return None;
    }
    let raw_permissions = actor.get("permissions")?.as_array()?;
    let mut permissions = Vec::with_capacity(raw_permissions.len());
    for entry in raw_permissions {
        let permission = entry.as_str()?;
        if !["payroll.approve", "payroll.prepare", "self.requests"].contains(&permission)
            || permissions.iter().any(|held| held == permission)
        {
            return None;
        }
        permissions.push(permission.to_owned());
    }
    Some(AdvanceWorkspace {
        actor_id,
        permissions,
        items,
        options,
    })
}

fn advance_amount_minor(value: &str) -> Option<i64> {
    let trimmed = value.trim();
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let (whole, fraction) = match trimmed.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (trimmed, ""),
    };
    if !digits(whole) || !(fraction.is_empty() || (1..=2).contains(&fraction.len()) && digits(fraction)) {
        return None;
    }
    let mut padded = fraction.to_owned();
    while padded.len() < 2 {
        padded.push('0');
    }
    let whole_minor: i128 = whole.parse().ok()?;
    let frac_minor: i128 = if padded.is_empty() { 0 } else { padded.parse().ok()? };
    let minor = whole_minor.checked_mul(100)?.checked_add(frac_minor)?;
    i64::try_from(minor).ok()
}

fn check_advance_request(req: &AdvanceRequest) -> Result<(), PeopleError> {
    if !query_id_ok(req.engagement_id.trim()) {
        return Err(PeopleError::Invalid(
            "Choose the current employee for this advance.".into(),
        ));
    }
    match advance_amount_minor(&req.amount) {
        Some(minor) if minor > 0 => {}
        _ => {
            return Err(PeopleError::Invalid(
                "Enter an advance amount greater than zero.".into(),
            ))
        }
    }
    if !(1..=24).contains(&req.installment_count) {
        return Err(PeopleError::Invalid(
            "Choose between 1 and 24 installments.".into(),
        ));
    }
    if !valid_date(&req.first_deduction_period) {
        return Err(PeopleError::Invalid(
            "Choose the first deduction period date.".into(),
        ));
    }
    let currency = req.currency.trim();
    if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err(PeopleError::Invalid(
            "Choose the three-letter payroll currency.".into(),
        ));
    }
    if !trimmed_in(&req.reason, 3, 2000) {
        return Err(PeopleError::Invalid(
            "Enter a reason between 3 and 2000 characters.".into(),
        ));
    }
    Ok(())
}

fn advance_request_value(req: &AdvanceRequest) -> Value {
    serde_json::json!({
        "engagementId": req.engagement_id.trim(),
        "amount": req.amount.trim(),
        "installmentCount": req.installment_count,
        "firstDeductionPeriod": req.first_deduction_period.trim(),
        "currency": req.currency.trim().to_uppercase(),
        "reason": req.reason.trim(),
    })
}

fn advance_requested_of(data: &Value, want_engagement: &str) -> Option<AdvanceRequested> {
    let status = req_str(data, "status")?;
    let requested = AdvanceRequested {
        id: id_of(data)?,
        engagement_id: word_of(data, "engagementId")?,
        person_id: word_of(data, "personId")?,
        status,
        version: version_of(data, "version")?,
        amount_minor: minor_of(data, "amountMinor")?,
    };
    if requested.status != "pending" || requested.engagement_id != want_engagement {
        return None;
    }
    Some(requested)
}

fn check_advance_decision(req: &AdvanceDecision) -> Result<(), PeopleError> {
    if !query_id_ok(req.id.trim()) {
        return Err(PeopleError::Invalid("advance id is required".into()));
    }
    if !ADVANCE_DECIDE_ACTIONS.contains(&req.action.trim()) {
        return Err(PeopleError::Invalid(
            "Choose approve, reject or cancel for this advance.".into(),
        ));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the current advance before deciding.".into(),
        ));
    }
    if !trimmed_in(&req.reason, 3, 2000) {
        return Err(PeopleError::Invalid(
            "Enter a reason between 3 and 2000 characters.".into(),
        ));
    }
    Ok(())
}

fn advance_decision_value(req: &AdvanceDecision) -> Value {
    serde_json::json!({
        "expectedVersion": req.expected_version,
        "action": req.action.trim(),
        "reason": req.reason.trim(),
    })
}

fn advance_decided_of(data: &Value, want_id: &str, action: &str) -> Option<AdvanceDecided> {
    let status = req_str(data, "status")?;
    let decided = AdvanceDecided {
        id: id_of(data)?,
        status,
        version: version_of(data, "version")?,
    };
    let want_status = match action {
        "approve" => "approved",
        "reject" => "rejected",
        "cancel" => "cancelled",
        _ => return None,
    };
    if decided.id != want_id || decided.status != want_status {
        return None;
    }
    Some(decided)
}

fn recovery_item_of(row: &Value) -> Option<RecoveryItem> {
    let status = req_str(row, "status")?;
    let first = date_of(row, "first_deduction_period")?;
    let amount_minor = minor_of(row, "amount_minor")?;
    let installments = int_of(row, "installment_count")?;
    if !matches!(
        status.as_str(),
        "consent_pending"
            | "review_pending"
            | "approved"
            | "rejected"
            | "cancelled"
            | "declined"
            | "recognized"
    ) || amount_minor < 1
        || !(1..=24).contains(&installments)
        || !first.ends_with("-01")
    {
        return None;
    }
    Some(RecoveryItem {
        id: id_of(row)?,
        status,
        version: version_of(row, "version")?,
        employee_user_id: word_of(row, "employee_user_id")?,
        person_id: word_of(row, "person_id")?,
        engagement_id: word_of(row, "engagement_id")?,
        requested_by: word_of(row, "requested_by")?,
        reviewed_by: opt_id_of(row, "reviewed_by")?,
        amount_minor,
        installment_count: installments,
        first_deduction_period: first,
        reason: req_str(row, "reason").filter(|value| trimmed_in(value, 10, 2000))?,
        source_ref: req_str(row, "source_ref").filter(|value| trimmed_in(value, 8, 200))?,
        original_run_id: word_of(row, "original_run_id")?,
        original_item_id: word_of(row, "original_item_id")?,
        journal_id: opt_id_of(row, "journal_id")?,
        legal_basis_ref: opt_text_of(row, "legal_basis_ref")?,
        legal_name: req_str(row, "legal_name").unwrap_or_default(),
    })
}

fn recovery_event_of(row: &Value) -> Option<RecoveryEvent> {
    Some(RecoveryEvent {
        id: id_of(row)?,
        recovery_id: word_of(row, "recovery_id")?,
    })
}

fn recovery_workspace_of(data: &Value) -> Option<RecoveryWorkspace> {
    let policy = data.get("policy")?;
    Some(RecoveryWorkspace {
        items: benefit_rows(data, "items", 1000, recovery_item_of)?,
        events: benefit_rows(data, "events", 5000, recovery_event_of)?,
        policy_version: word_of(policy, "version")?,
    })
}

fn check_recovery_request(req: &RecoveryRequest) -> Result<(), PeopleError> {
    if !query_id_ok(req.run_id.trim()) {
        return Err(PeopleError::Invalid(
            "Choose the posted payroll run for this recovery.".into(),
        ));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the current payroll run before requesting a recovery.".into(),
        ));
    }
    if !query_id_ok(req.original_item_id.trim()) {
        return Err(PeopleError::Invalid(
            "Choose the original posted payroll item to recover.".into(),
        ));
    }
    if !trimmed_in(&req.source_ref, 8, 200) {
        return Err(PeopleError::Invalid(
            "Enter a source reference between 8 and 200 characters.".into(),
        ));
    }
    if req.amount_minor < 1 {
        return Err(PeopleError::Invalid(
            "Enter a recovery amount greater than zero.".into(),
        ));
    }
    if !(1..=24).contains(&req.installment_count) {
        return Err(PeopleError::Invalid(
            "Choose between 1 and 24 installments.".into(),
        ));
    }
    if !valid_date(&req.first_deduction_period) || !req.first_deduction_period.ends_with("-01") {
        return Err(PeopleError::Invalid(
            "Choose the first day of a monthly deduction period.".into(),
        ));
    }
    if !trimmed_in(&req.reason, 10, 2000) {
        return Err(PeopleError::Invalid(
            "Enter a recovery reason between 10 and 2000 characters.".into(),
        ));
    }
    if !trimmed_in(&req.evidence_ref, 8, 2000) {
        return Err(PeopleError::Invalid(
            "Enter recovery evidence of at least 8 characters.".into(),
        ));
    }
    Ok(())
}

fn recovery_request_value(req: &RecoveryRequest) -> Value {
    serde_json::json!({
        "expectedVersion": req.expected_version,
        "originalItemId": req.original_item_id.trim(),
        "sourceRef": req.source_ref.trim(),
        "amountMinor": req.amount_minor,
        "installmentCount": req.installment_count,
        "firstDeductionPeriod": req.first_deduction_period.trim(),
        "reason": req.reason.trim(),
        "evidenceRef": req.evidence_ref.trim(),
    })
}

fn recovery_requested_of(data: &Value, want_run: &str) -> Option<RecoveryRequested> {
    let requested = RecoveryRequested {
        id: id_of(data)?,
        status: req_str(data, "status")?,
        version: version_of(data, "version")?,
        run_id: word_of(data, "runId")?,
    };
    if requested.status != "consent_pending" || requested.run_id != want_run {
        return None;
    }
    Some(requested)
}

fn check_recovery_consent(req: &RecoveryConsent) -> Result<(), PeopleError> {
    if !query_id_ok(req.id.trim()) {
        return Err(PeopleError::Invalid("recovery id is required".into()));
    }
    if !RECOVERY_CONSENT_ACTIONS.contains(&req.action.trim()) {
        return Err(PeopleError::Invalid(
            "Choose consent or decline for this recovery agreement.".into(),
        ));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the current recovery before deciding.".into(),
        ));
    }
    if !trimmed_in(&req.signed_name, 2, 200) {
        return Err(PeopleError::Invalid(
            "Enter your own current legal name between 2 and 200 characters.".into(),
        ));
    }
    if req.action.trim() == "consent" && !req.agreement_acknowledged {
        return Err(PeopleError::Invalid(
            "Acknowledge the recovery agreement amount, source and schedule.".into(),
        ));
    }
    if !trimmed_in(&req.reason, 10, 2000) {
        return Err(PeopleError::Invalid(
            "Enter a reason between 10 and 2000 characters.".into(),
        ));
    }
    Ok(())
}

fn recovery_consent_value(req: &RecoveryConsent) -> Value {
    serde_json::json!({
        "expectedVersion": req.expected_version,
        "action": req.action.trim(),
        "signedName": req.signed_name.trim(),
        "agreementAcknowledged": req.agreement_acknowledged,
        "reason": req.reason.trim(),
    })
}

fn recovery_consented_of(data: &Value, want_id: &str, action: &str) -> Option<RecoveryConsented> {
    let consented = RecoveryConsented {
        id: id_of(data)?,
        status: req_str(data, "status")?,
        version: version_of(data, "version")?,
        agreement_checksum: opt_text_of(data, "agreementChecksum")?,
    };
    let want_status = match action {
        "consent" => "review_pending",
        "decline" => "declined",
        _ => return None,
    };
    if consented.id != want_id || consented.status != want_status {
        return None;
    }
    if action == "consent"
        && consented
            .agreement_checksum
            .as_deref()
            .is_none_or(|value| value.is_empty())
    {
        return None;
    }
    Some(consented)
}

fn check_recovery_review(req: &RecoveryReview) -> Result<(), PeopleError> {
    if !query_id_ok(req.id.trim()) {
        return Err(PeopleError::Invalid("recovery id is required".into()));
    }
    if !RECOVERY_REVIEW_ACTIONS.contains(&req.action.trim()) {
        return Err(PeopleError::Invalid(
            "Choose approve, reject or cancel for this recovery.".into(),
        ));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the current recovery before reviewing.".into(),
        ));
    }
    if !trimmed_in(&req.reason, 10, 2000) {
        return Err(PeopleError::Invalid(
            "Enter a review reason between 10 and 2000 characters.".into(),
        ));
    }
    if let Some(reference) = &req.legal_basis_ref {
        if !trimmed_in(reference, 8, 2000) {
            return Err(PeopleError::Invalid(
                "Record the lawful basis reference of at least 8 characters.".into(),
            ));
        }
    }
    if req.action.trim() == "approve"
        && (req.reviewed_permissibility != Some(true) || req.legal_basis_ref.is_none())
    {
        return Err(PeopleError::Invalid(
            "Confirm reviewed permissibility and record the lawful basis before approving.".into(),
        ));
    }
    Ok(())
}

fn recovery_review_value(req: &RecoveryReview) -> Value {
    serde_json::json!({
        "expectedVersion": req.expected_version,
        "action": req.action.trim(),
        "reason": req.reason.trim(),
        "legalBasisRef": req.legal_basis_ref.as_deref().map(str::trim),
        "reviewedPermissibility": req.reviewed_permissibility,
    })
}

fn recovery_reviewed_of(data: &Value, want_id: &str, action: &str) -> Option<RecoveryReviewed> {
    let reviewed = RecoveryReviewed {
        id: id_of(data)?,
        status: req_str(data, "status")?,
        version: version_of(data, "version")?,
    };
    let want_status = match action {
        "approve" => "approved",
        "reject" => "rejected",
        "cancel" => "cancelled",
        _ => return None,
    };
    if reviewed.id != want_id || reviewed.status != want_status {
        return None;
    }
    Some(reviewed)
}

fn check_recovery_recognize(req: &RecoveryRecognize) -> Result<(), PeopleError> {
    if !query_id_ok(req.id.trim()) {
        return Err(PeopleError::Invalid("recovery id is required".into()));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the current recovery before recognition.".into(),
        ));
    }
    if !valid_date(&req.entry_date) {
        return Err(PeopleError::Invalid("Choose the recognition entry date.".into()));
    }
    if !query_id_ok(req.period_id.trim()) {
        return Err(PeopleError::Invalid("Choose the open accounting period.".into()));
    }
    if !trimmed_in(&req.reason, 10, 2000) {
        return Err(PeopleError::Invalid(
            "Enter a recognition reason between 10 and 2000 characters.".into(),
        ));
    }
    Ok(())
}

fn recovery_recognize_value(req: &RecoveryRecognize) -> Value {
    serde_json::json!({
        "expectedVersion": req.expected_version,
        "entryDate": req.entry_date.trim(),
        "periodId": req.period_id.trim(),
        "reason": req.reason.trim(),
    })
}

fn recovery_recognized_of(data: &Value, want_id: &str) -> Option<RecoveryRecognized> {
    let recognized = RecoveryRecognized {
        id: id_of(data)?,
        status: req_str(data, "status")?,
        version: version_of(data, "version")?,
        journal_id: word_of(data, "journalId")?,
        advance_id: word_of(data, "advanceId")?,
    };
    if recognized.id != want_id || recognized.status != "recognized" {
        return None;
    }
    Some(recognized)
}

fn evaluation_employee_of(row: &Value) -> Option<EvaluationEmployee> {
    let currency = req_str(row, "currency")?;
    let start = req_str(row, "startDate")?;
    if !currency_ok(&currency) || !valid_date(&start) {
        return None;
    }
    let end = opt_text_of(row, "endDate")?;
    if let Some(value) = &end {
        if !valid_date(value) {
            return None;
        }
    }
    Some(EvaluationEmployee {
        id: word_of(row, "id")?,
        person_id: word_of(row, "personId")?,
        name: req_str(row, "name").filter(|value| !value.trim().is_empty())?,
        user_id: opt_id_of(row, "userId")?,
        position_id: opt_id_of(row, "positionId")?,
        level_id: opt_id_of(row, "levelId")?,
        job_title: req_str(row, "jobTitle").unwrap_or_default(),
        department: opt_text_of(row, "department")?,
        currency,
        start_date: start,
        end_date: end,
        version: version_of(row, "version")?,
    })
}

fn evaluation_assessment_of(row: &Value) -> Option<EvaluationAssessment> {
    let status = req_str(row, "status")?;
    let start = date_of(row, "period_start")?;
    let end = date_of(row, "period_end")?;
    if !matches!(
        status.as_str(),
        "draft" | "submitted" | "calibrating" | "confirmed"
    ) || end < start
    {
        return None;
    }
    Some(EvaluationAssessment {
        id: id_of(row)?,
        engagement_id: word_of(row, "engagement_id")?,
        cycle_id: word_of(row, "cycle_id")?,
        role_id: word_of(row, "role_id")?,
        role_version: version_of(row, "role_version")?,
        period_start: start,
        period_end: end,
        status,
        version: version_of(row, "version")?,
        created_by: word_of(row, "created_by")?,
        reviewed_by: opt_id_of(row, "reviewed_by")?,
        confirmed_by: opt_id_of(row, "confirmed_by")?,
    })
}

fn evaluation_workspace_assessment_of(row: &Value) -> Option<EvaluationAssessment> {
    let status = req_str(row, "status")?;
    let start = req_str(row, "periodStart")?;
    let end = req_str(row, "periodEnd")?;
    if !matches!(
        status.as_str(),
        "draft" | "submitted" | "calibrating" | "confirmed"
    ) || !valid_date(&start)
        || !valid_date(&end)
        || end < start
    {
        return None;
    }
    Some(EvaluationAssessment {
        id: id_of(row)?,
        engagement_id: String::new(),
        cycle_id: word_of(row, "cycleId")?,
        role_id: String::new(),
        role_version: 0,
        period_start: start,
        period_end: end,
        status,
        version: version_of(row, "version")?,
        created_by: word_of(row, "createdBy")?,
        reviewed_by: opt_id_of(row, "reviewedBy")?,
        confirmed_by: opt_id_of(row, "confirmedBy")?,
    })
}

fn evaluation_row_of(row: &Value) -> Option<EvaluationRow> {
    let role_ref = row.get("roleRef");
    let (role_ref_id, role_ref_version) = match role_ref {
        None | Some(Value::Null) => (None, None),
        Some(value) => (Some(word_of(value, "id")?), Some(version_of(value, "version")?)),
    };
    let assessment = match row.get("assessment")? {
        Value::Null => None,
        value => Some(evaluation_workspace_assessment_of(value)?),
    };
    Some(EvaluationRow {
        key: word_of(row, "key")?,
        employee: evaluation_employee_of(row.get("employee")?)?,
        assessment,
        role_ref_id,
        role_ref_version,
    })
}

fn evaluation_workspace_of(data: &Value) -> Option<EvaluationWorkspace> {
    Some(EvaluationWorkspace {
        rows: benefit_rows(data, "rows", 1000, evaluation_row_of)?,
        cycle_id: opt_id_of(data, "cycleId")?,
        actor_id: word_of(data, "actorId")?,
        can_write: bool_of(data, "canWrite")?,
        can_configure: bool_of(data, "canConfigure")?,
        can_confirm: bool_of(data, "canConfirm")?,
        can_compensation: bool_of(data, "canCompensation")?,
        can_approve_compensation: bool_of(data, "canApproveCompensation")?,
    })
}

fn evaluation_graph_row_of(row: &Value) -> Option<EvaluationGraphRow> {
    let employee = evaluation_employee_of(row.get("employee")?)?;
    let metrics = row.get("metrics")?;
    let fit = opt_num(metrics, "fit")?;
    let performance = opt_num(metrics, "performance")?;
    let difficulty = opt_num(metrics, "difficulty")?;
    let responsibility = opt_num(metrics, "responsibility")?;
    let coverage = num_of(metrics, "coverage")?;
    let conclusion = req_str(metrics, "conclusion")?;
    if !matches!(
        conclusion.as_str(),
        "unassessed" | "insufficient_evidence" | "meets_role" | "confirmed_gap"
    ) || !coverage.is_finite()
        || coverage < 0.0
        || coverage > 100.0
    {
        return None;
    }
    let comp = row.get("compensation");
    let (compa_ratio, comp_missing) = match comp {
        None | Some(Value::Null) => (None, None),
        Some(value) => {
            let cm = value.get("metrics")?;
            let missing = opt_text_of(cm, "missing")?;
            (opt_num(cm, "compaRatio")?, missing)
        }
    };
    let status = match row.get("assessment")? {
        Value::Null => None,
        value => Some(req_str(value, "status")?),
    };
    Some(EvaluationGraphRow {
        key: word_of(row, "key")?,
        name: employee.name.clone(),
        job_title: employee.job_title.clone(),
        department: employee.department.clone(),
        status,
        fit,
        performance,
        difficulty,
        responsibility,
        coverage,
        conclusion,
        compa_ratio,
        comp_missing,
    })
}

fn evaluation_graph_of(data: &Value) -> Option<EvaluationGraphWorkspace> {
    Some(EvaluationGraphWorkspace {
        rows: benefit_rows(data, "rows", 1000, evaluation_graph_row_of)?,
        can_compensation: bool_of(data, "canCompensation")?,
    })
}

fn evaluation_score_of(row: &Value, key: &str) -> Option<i64> {
    let value = int_of(row, key)?;
    if (1..=5).contains(&value) {
        Some(value)
    } else {
        None
    }
}

fn evaluation_text_of(row: &Value, key: &str) -> Option<String> {
    req_str(row, key).filter(|value| !value.trim().is_empty())
}

fn evaluation_ref_of(row: &Value, key: &str) -> Option<(String, i64)> {
    let value = row.get(key)?;
    Some((word_of(value, "id")?, version_of(value, "version")?))
}

fn evaluation_skill_definition(data: &Value) -> Option<EvaluationSkillDefinition> {
    let category = req_str(data, "category")?;
    let behaviors = data.get("behaviors")?.as_array()?;
    if !EVALUATION_SKILL_CATEGORIES.contains(&category.as_str()) || behaviors.len() != 5 {
        return None;
    }
    let mut texts = Vec::with_capacity(behaviors.len());
    for behavior in behaviors {
        texts.push(
            behavior
                .as_str()
                .filter(|value| !value.trim().is_empty())
                .map(str::to_owned)?,
        );
    }
    Some(EvaluationSkillDefinition {
        name: evaluation_text_of(data, "name")?,
        category,
        behaviors: texts,
        confirmed: bool_of(data, "confirmed")?,
    })
}

fn evaluation_role_requirement_of(row: &Value) -> Option<EvaluationRoleRequirement> {
    let (skill_id, skill_version) = evaluation_ref_of(row, "skill")?;
    let level = evaluation_score_of(row, "level")?;
    let weight = num_of(row, "weight")?;
    if !weight.is_finite() || weight <= 0.0 || weight > 100.0 {
        return None;
    }
    Some(EvaluationRoleRequirement {
        skill_id,
        skill_version,
        level,
        weight,
        critical: bool_of(row, "critical")?,
    })
}

fn evaluation_role_definition(data: &Value) -> Option<EvaluationRoleDefinition> {
    let requirements = data.get("requirements")?.as_array()?;
    if requirements.is_empty() || requirements.len() > 100 {
        return None;
    }
    let parsed: Vec<EvaluationRoleRequirement> = requirements
        .iter()
        .map(evaluation_role_requirement_of)
        .collect::<Option<Vec<_>>>()?;
    if parsed
        .iter()
        .enumerate()
        .any(|(index, item)| parsed[..index].iter().any(|seen| seen.skill_id == item.skill_id))
    {
        return None;
    }
    Some(EvaluationRoleDefinition {
        name: evaluation_text_of(data, "name")?,
        position_id: word_of(data, "positionId")?,
        level_id: word_of(data, "levelId")?,
        family: evaluation_text_of(data, "family")?,
        location: evaluation_text_of(data, "location")?,
        requirements: parsed,
        difficulty: evaluation_score_of(data, "difficulty")?,
        autonomy: evaluation_score_of(data, "autonomy")?,
        impact: evaluation_score_of(data, "impact")?,
        responsibility: evaluation_score_of(data, "responsibility")?,
        description: evaluation_text_of(data, "description")?,
        confirmed: bool_of(data, "confirmed")?,
    })
}

fn evaluation_policy_definition(
    data: &Value,
    can_compensation: bool,
) -> Option<EvaluationPolicyDefinition> {
    let weights = data.get("weights")?;
    let results = num_of(weights, "results")?;
    let quality = num_of(weights, "quality")?;
    let collaboration = num_of(weights, "collaboration")?;
    let fit_threshold = num_of(data, "fitThreshold")?;
    let coverage_threshold = num_of(data, "coverageThreshold")?;
    let market_max_age_days = int_of(data, "marketMaxAgeDays")?;
    let in_range = |value: f64, low: f64, high: f64| value.is_finite() && (low..=high).contains(&value);
    if !in_range(results, 0.0, 100.0)
        || !in_range(quality, 0.0, 100.0)
        || !in_range(collaboration, 0.0, 100.0)
        || (results + quality + collaboration - 100.0).abs() >= 0.001
        || !in_range(fit_threshold, 1.0, 100.0)
        || !in_range(coverage_threshold, 1.0, 100.0)
        || !(1..=1095).contains(&market_max_age_days)
    {
        return None;
    }
    let (max_raise_percent, compensation_rule) = if can_compensation {
        let raise = num_of(data, "maxRaisePercent")?;
        if !in_range(raise, 0.0, 100.0) {
            return None;
        }
        (Some(raise), Some(evaluation_text_of(data, "compensationRule")?))
    } else {
        (None, None)
    };
    let ai_enabled = match data.get("aiEnabled") {
        None | Some(Value::Null) => false,
        Some(value) => value.as_bool()?,
    };
    Some(EvaluationPolicyDefinition {
        name: evaluation_text_of(data, "name")?,
        weights_results: results,
        weights_quality: quality,
        weights_collaboration: collaboration,
        fit_threshold,
        coverage_threshold,
        outperform_threshold: evaluation_score_of(data, "outperformThreshold")?,
        market_max_age_days,
        max_raise_percent,
        compensation_rule,
        ai_enabled,
        confirmed: bool_of(data, "confirmed")?,
    })
}

fn evaluation_money_range(data: &Value) -> Option<(i64, i64, i64)> {
    let minimum = minor_of(data, "minimumMinor")?;
    let midpoint = int_of(data, "midpointMinor")?;
    let maximum = int_of(data, "maximumMinor")?;
    if midpoint <= 0 || maximum <= 0 || minimum > midpoint || midpoint > maximum {
        return None;
    }
    Some((minimum, midpoint, maximum))
}

fn evaluation_benchmark_definition(data: &Value) -> Option<EvaluationBenchmarkDefinition> {
    let currency = req_str(data, "currency")?;
    let observed_on = date_of(data, "observedOn")?;
    let valid_until = date_of(data, "validUntil")?;
    let (minimum_minor, midpoint_minor, maximum_minor) = evaluation_money_range(data)?;
    if !currency_ok(&currency)
        || req_str(data, "basis").as_deref() != Some("monthly_fte")
        || valid_until < observed_on
    {
        return None;
    }
    Some(EvaluationBenchmarkDefinition {
        name: evaluation_text_of(data, "name")?,
        family: evaluation_text_of(data, "family")?,
        level_id: word_of(data, "levelId")?,
        location: evaluation_text_of(data, "location")?,
        currency,
        source: evaluation_text_of(data, "source")?,
        observed_on,
        valid_until,
        basis: "monthly_fte".to_owned(),
        minimum_minor,
        midpoint_minor,
        maximum_minor,
        confirmed: bool_of(data, "confirmed")?,
    })
}

fn evaluation_band_definition(data: &Value) -> Option<EvaluationBandDefinition> {
    let currency = req_str(data, "currency")?;
    let effective_from = date_of(data, "effectiveFrom")?;
    let effective_to = date_of(data, "effectiveTo")?;
    let (minimum_minor, midpoint_minor, maximum_minor) = evaluation_money_range(data)?;
    if !currency_ok(&currency)
        || req_str(data, "basis").as_deref() != Some("monthly_fte")
        || effective_to < effective_from
    {
        return None;
    }
    let (benchmark_id, benchmark_version) = match data.get("benchmark") {
        None | Some(Value::Null) => (None, None),
        Some(value) => {
            let (id, version) = evaluation_ref_of(
                &serde_json::json!({ "benchmark": value }),
                "benchmark",
            )?;
            (Some(id), Some(version))
        }
    };
    Some(EvaluationBandDefinition {
        name: evaluation_text_of(data, "name")?,
        family: evaluation_text_of(data, "family")?,
        level_id: word_of(data, "levelId")?,
        location: evaluation_text_of(data, "location")?,
        currency,
        basis: "monthly_fte".to_owned(),
        minimum_minor,
        midpoint_minor,
        maximum_minor,
        effective_from,
        effective_to,
        benchmark_id,
        benchmark_version,
        confirmed: bool_of(data, "confirmed")?,
    })
}

fn evaluation_cycle_definition(data: &Value) -> Option<EvaluationCycleDefinition> {
    let year = int_of(data, "year")?;
    let status = req_str(data, "status")?;
    let (policy_id, policy_version) = evaluation_ref_of(data, "policy")?;
    if !(2020..=2200).contains(&year) || !EVALUATION_CYCLE_STATUSES.contains(&status.as_str()) {
        return None;
    }
    Some(EvaluationCycleDefinition {
        name: evaluation_text_of(data, "name")?,
        year,
        policy_id,
        policy_version,
        status,
        confirmed: bool_of(data, "confirmed")?,
    })
}

fn evaluation_definition_of(
    row: &Value,
    can_compensation: bool,
) -> Option<EvaluationDefinition> {
    let kind = req_str(row, "kind")?;
    if !EVALUATION_DEFINITION_KINDS.contains(&kind.as_str()) {
        return None;
    }
    let data = row.get("data")?;
    let parsed = match kind.as_str() {
        "skill" => EvaluationDefinitionData::Skill(evaluation_skill_definition(data)?),
        "role" => EvaluationDefinitionData::Role(evaluation_role_definition(data)?),
        "policy" => {
            EvaluationDefinitionData::Policy(evaluation_policy_definition(data, can_compensation)?)
        }
        "benchmark" => {
            EvaluationDefinitionData::Benchmark(evaluation_benchmark_definition(data)?)
        }
        "band" => EvaluationDefinitionData::Band(evaluation_band_definition(data)?),
        _ => EvaluationDefinitionData::Cycle(evaluation_cycle_definition(data)?),
    };
    Some(EvaluationDefinition {
        id: word_of(row, "id")?,
        kind,
        version: version_of(row, "version")?,
        updated_at: stamp_of(row, "updatedAt")?,
        data: parsed,
    })
}

fn evaluation_definitions_of(data: &Value) -> Option<EvaluationDefinitionsWorkspace> {
    let can_compensation = bool_of(data, "canCompensation")?;
    let can_configure = bool_of(data, "canConfigure")?;
    let can_evidence_files = match data.get("canEvidenceFiles") {
        None | Some(Value::Null) => false,
        Some(value) => value.as_bool()?,
    };
    let raw = data.get("definitions")?.as_array()?;
    if raw.len() > 1000 {
        return None;
    }
    let parsed: Vec<EvaluationDefinition> = raw
        .iter()
        .map(|row| evaluation_definition_of(row, can_compensation))
        .collect::<Option<Vec<_>>>()?;
    if parsed.iter().enumerate().any(|(index, item)| {
        parsed[..index]
            .iter()
            .any(|seen| seen.id == item.id && seen.kind == item.kind && seen.version == item.version)
    }) {
        return None;
    }
    let definitions: Vec<EvaluationDefinition> = if can_compensation {
        parsed
    } else {
        parsed
            .into_iter()
            .filter(|definition| !matches!(definition.kind.as_str(), "band" | "benchmark"))
            .collect()
    };
    let (purchase_new_work, purchase_settle_existing) = match data.get("purchase") {
        None | Some(Value::Null) => (None, None),
        Some(value) => (
            Some(bool_of(value, "newWork")?),
            Some(bool_of(value, "settleExisting")?),
        ),
    };
    Some(EvaluationDefinitionsWorkspace {
        definitions,
        cycle_id: opt_id_of(data, "cycleId")?,
        can_configure,
        can_compensation,
        can_evidence_files,
        purchase_new_work,
        purchase_settle_existing,
    })
}

fn payroll_month_row_of(row: &Value) -> Option<PayrollMonthRow> {
    let pay_month = req_str(row, "pay_month")?;
    let currency = req_str(row, "currency")?;
    if !payroll_month_ok(&pay_month) || !currency_ok(&currency) {
        return None;
    }
    Some(PayrollMonthRow {
        pay_month,
        currency,
        run_count: int_of(row, "run_count")?,
        headcount: int_of(row, "headcount")?,
        gross_minor: int_of(row, "gross_minor")?,
        deductions_minor: int_of(row, "deductions_minor")?,
        employer_cost_minor: int_of(row, "employer_cost_minor")?,
        net_minor: int_of(row, "net_minor")?,
    })
}

fn payroll_months_of(data: &Value) -> Option<Vec<PayrollMonthRow>> {
    let rows = match data {
        Value::Array(values) => values,
        _ => data.get("rows").and_then(Value::as_array)?,
    };
    if rows.len() > 100 {
        return None;
    }
    rows.iter().map(payroll_month_row_of).collect()
}

fn access_node_of(row: &Value) -> Option<AccessNode> {
    Some(AccessNode {
        id: word_of(row, "id")?,
        parent_id: opt_id_of(row, "parentId")?,
        kind: req_str(row, "kind")?,
        label: req_str(row, "label")?,
        source: req_str(row, "source")?,
        status: req_str(row, "status")?,
        child_count: int_of(row, "childCount").unwrap_or(0),
    })
}

fn access_role_of(row: &Value) -> Option<AccessRoleRow> {
    Some(AccessRoleRow {
        id: word_of(row, "id")?,
        name: req_str(row, "name")?,
    })
}

fn access_metadata_of(data: &Value) -> Option<AccessMetadata> {
    let meta = AccessMetadata {
        tree: benefit_rows(data, "tree", 5000, access_node_of)?,
        root: word_of(data, "root")?,
        full_directory: bool_of(data, "fullDirectory")?,
        can_manage: bool_of(data, "canManage")?,
        current_user_id: word_of(data, "currentUserId")?,
        roles: benefit_rows(data, "roles", 500, access_role_of)?,
        scope_kind: req_str(data, "scopeKind")?,
        scope_node_id: opt_id_of(data, "scopeNodeId")?,
    };
    if meta.tree.is_empty() || !meta.tree.iter().any(|node| node.id == meta.root) {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    if meta.tree.iter().any(|node| !seen.insert(node.id.as_str())) {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    if meta.roles.iter().any(|role| !seen.insert(role.id.as_str())) {
        return None;
    }
    Some(meta)
}

fn access_entry_of(row: &Value) -> Option<AccessEntry> {
    let kind = req_str(row, "kind")?;
    if !matches!(kind.as_str(), "person" | "identity" | "group") {
        return None;
    }
    let nodes = match row.get("nodes") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(values)) => {
            let mut out = Vec::with_capacity(values.len());
            for value in values {
                let Some(value) = value.as_str().filter(|value| !value.is_empty()) else {
                    return None;
                };
                out.push(value.to_owned());
            }
            out
        }
        Some(_) => return None,
    };
    Some(AccessEntry {
        id: word_of(row, "id")?,
        kind,
        label: req_str(row, "label")?,
        email: opt_text_of(row, "email")?,
        user_id: opt_id_of(row, "userId")?,
        person_id: opt_id_of(row, "personId")?,
        connection_id: opt_id_of(row, "connectionId")?,
        external_id: opt_text_of(row, "externalId")?,
        source: req_str(row, "source")?,
        status: req_str(row, "status")?,
        account: req_str(row, "account")?,
        sync: req_str(row, "sync")?,
        access_status: opt_text_of(row, "accessStatus")?,
        nodes,
    })
}

fn access_page_of(data: &Value) -> Option<AccessEntriesPage> {
    let total = int_of(data, "total")?;
    if total < 0 {
        return None;
    }
    let page = AccessEntriesPage {
        items: benefit_rows(data, "items", 30, access_entry_of)?,
        total,
        next_cursor: opt_text_of(data, "nextCursor")?,
    };
    if total < page.items.len() as i64
        || page.items.iter().any(|item| item.nodes.is_empty())
        || page
            .items
            .windows(2)
            .any(|pair| pair[0].id >= pair[1].id)
    {
        return None;
    }
    if let Some(cursor) = &page.next_cursor
        && (cursor.is_empty() || page.items.len() != 30 || page.total <= 30)
    {
        return None;
    }
    Some(page)
}

fn access_assignment_of(row: &Value) -> Option<AccessAssignmentRow> {
    Some(AccessAssignmentRow {
        id: word_of(row, "id")?,
        role: req_str(row, "role")?,
        scope_kind: req_str(row, "scope_kind")?,
        scope_node_id: opt_id_of(row, "scope_node_id")?,
        active: bool_of(row, "active")?,
    })
}

fn access_membership_of(row: &Value) -> Option<AccessMembershipRow> {
    Some(AccessMembershipRow {
        connection_id: opt_id_of(row, "connectionId")?,
        group_id: req_str(row, "groupId")?,
        label: req_str(row, "label")?,
    })
}

fn access_rows_len(data: &Value, key: &str) -> Option<usize> {
    match data.get(key) {
        None | Some(Value::Null) => Some(0),
        Some(Value::Array(rows)) => Some(rows.len()),
        Some(_) => None,
    }
}

fn access_detail_of(data: &Value, want_id: &str) -> Option<AccessDetail> {
    let entry = access_entry_of(data.get("entry")?)?;
    if entry.id != want_id {
        return None;
    }
    Some(AccessDetail {
        entry,
        assignments: benefit_rows(data, "assignments", 500, access_assignment_of)?,
        memberships: benefit_rows(data, "memberships", 1000, access_membership_of)?,
        linked: benefit_rows(data, "linked", 500, access_entry_of)?,
        group_edge_count: access_rows_len(data, "groups")?,
        mapping_count: access_rows_len(data, "mappings")?,
    })
}

fn access_comparison_of(data: &Value) -> Option<AccessComparison> {
    Some(AccessComparison {
        assignments: benefit_rows(data, "assignments", 4, access_assignment_of)?,
        decision_count: access_rows_len(data, "decisions")?,
    })
}

fn evaluation_evidence_of(row: &Value) -> Option<EvaluationEvidence> {
    let source_type = req_str(row, "source_type")?;
    let observed = date_of(row, "observed_on")?;
    if !EVALUATION_EVIDENCE_SOURCES.contains(&source_type.as_str()) {
        return None;
    }
    Some(EvaluationEvidence {
        id: id_of(row)?,
        source_type,
        source_id: opt_id_of(row, "source_id")?,
        description: req_str(row, "description")?,
        observed_on: observed,
        created_by: word_of(row, "created_by")?,
        created_at: stamp_of(row, "created_at")?,
    })
}

fn evaluation_history_of(row: &Value) -> Option<EvaluationHistory> {
    Some(EvaluationHistory {
        version: version_of(row, "version")?,
        status: req_str(row, "status")?,
        actor_id: word_of(row, "actor_id")?,
        reason: req_str(row, "reason").unwrap_or_default(),
        created_at: stamp_of(row, "created_at")?,
    })
}

fn evaluation_detail_of(data: &Value, want_id: &str) -> Option<EvaluationDetail> {
    let assessment = evaluation_assessment_of(data.get("assessment")?)?;
    if assessment.id != want_id {
        return None;
    }
    Some(EvaluationDetail {
        assessment,
        evidence: benefit_rows(data, "evidence", 500, evaluation_evidence_of)?,
        history: benefit_rows(data, "history", 500, evaluation_history_of)?,
    })
}

fn check_evaluation_create(req: &EvaluationCreate) -> Result<(), PeopleError> {
    if !query_id_ok(req.engagement_id.trim())
        || !query_id_ok(req.cycle_id.trim())
        || !query_id_ok(req.role_id.trim())
    {
        return Err(PeopleError::Invalid(
            "Choose the current employee, cycle and role.".into(),
        ));
    }
    if req.role_version < 1 {
        return Err(PeopleError::Invalid("Choose the current role version.".into()));
    }
    if !valid_date(&req.period_start) || !valid_date(&req.period_end) {
        return Err(PeopleError::Invalid("Choose the assessment period dates.".into()));
    }
    if req.period_end.as_str() < req.period_start.as_str() {
        return Err(PeopleError::Invalid(
            "The assessment period end must be on or after its start.".into(),
        ));
    }
    if !trimmed_in(&req.reason, 3, 4000) {
        return Err(PeopleError::Invalid(
            "Enter a reason between 3 and 4000 characters.".into(),
        ));
    }
    Ok(())
}

fn evaluation_create_value(req: &EvaluationCreate) -> Value {
    serde_json::json!({
        "engagementId": req.engagement_id.trim(),
        "cycleId": req.cycle_id.trim(),
        "role": {"id": req.role_id.trim(), "version": req.role_version},
        "periodStart": req.period_start.trim(),
        "periodEnd": req.period_end.trim(),
        "reason": req.reason.trim(),
    })
}

fn evaluation_created_of(data: &Value, want_id: Option<&str>) -> Option<EvaluationCreated> {
    let created = EvaluationCreated {
        id: id_of(data)?,
        status: req_str(data, "status")?,
        version: version_of(data, "version")?,
    };
    if !matches!(created.status.as_str(), "draft" | "submitted" | "calibrating" | "confirmed")
        || want_id.is_some_and(|want| created.id != want)
    {
        return None;
    }
    Some(created)
}

fn check_evaluation_transition(req: &EvaluationTransition) -> Result<(), PeopleError> {
    if !query_id_ok(req.id.trim()) {
        return Err(PeopleError::Invalid("assessment id is required".into()));
    }
    if !EVALUATION_TRANSITIONS.contains(&req.action.trim()) {
        return Err(PeopleError::Invalid(
            "Choose submit, calibrate, confirm or reopen for this assessment.".into(),
        ));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the current assessment before changing its step.".into(),
        ));
    }
    if !trimmed_in(&req.reason, 3, 4000) {
        return Err(PeopleError::Invalid(
            "Enter a reason between 3 and 4000 characters.".into(),
        ));
    }
    Ok(())
}

fn evaluation_transition_value(req: &EvaluationTransition) -> Value {
    serde_json::json!({
        "action": req.action.trim(),
        "expectedVersion": req.expected_version,
        "reason": req.reason.trim(),
    })
}

fn check_evaluation_evidence(req: &EvaluationEvidenceAdd) -> Result<(), PeopleError> {
    if !query_id_ok(req.id.trim()) {
        return Err(PeopleError::Invalid("assessment id is required".into()));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the current assessment before adding evidence.".into(),
        ));
    }
    let source = req.source_type.trim();
    if !EVALUATION_EVIDENCE_SOURCES.contains(&source) {
        return Err(PeopleError::Invalid(
            "Choose the evidence source type.".into(),
        ));
    }
    if matches!(source, "task" | "project" | "learning" | "file")
        && req.source_id.as_deref().is_none_or(|value| !query_id_ok(value.trim()))
    {
        return Err(PeopleError::Invalid(
            "Choose the source record for this evidence.".into(),
        ));
    }
    if !trimmed_in(&req.description, 3, 4000) {
        return Err(PeopleError::Invalid(
            "Describe the evidence in 3 to 4000 characters.".into(),
        ));
    }
    if !valid_date(&req.observed_on) {
        return Err(PeopleError::Invalid("Choose the observed date.".into()));
    }
    Ok(())
}

fn evaluation_evidence_value(req: &EvaluationEvidenceAdd) -> Value {
    serde_json::json!({
        "expectedVersion": req.expected_version,
        "sourceType": req.source_type.trim(),
        "sourceId": req.source_id.as_deref().map(str::trim),
        "description": req.description.trim(),
        "observedOn": req.observed_on.trim(),
    })
}

fn evaluation_evidence_added_of(
    data: &Value,
    want_assessment_version: i64,
) -> Option<EvaluationEvidenceAdded> {
    let added = EvaluationEvidenceAdded {
        id: id_of(data)?,
        assessment_version: version_of(data, "assessmentVersion")?,
    };
    if added.assessment_version != want_assessment_version {
        return None;
    }
    Some(added)
}

fn hr_topics_of(data: &Value) -> Option<Vec<String>> {
    let rows = data.get("topics")?.as_array()?;
    if rows.len() > HR_TOPICS.len() {
        return None;
    }
    let mut topics: Vec<String> = Vec::new();
    for row in rows {
        let topic = row.as_str()?;
        if !HR_TOPICS.contains(&topic) || topics.iter().any(|seen| seen == topic) {
            return None;
        }
        topics.push(topic.to_owned());
    }
    Some(topics)
}

fn hr_topic_key(topic: &str) -> Option<&'static str> {
    Some(match topic {
        "levels" => "levels",
        "leave" | "calendars" => "holidays",
        "pay-groups" => "groups",
        "templates" => "templates",
        "lifecycle" => "owners",
        _ => return None,
    })
}

fn hr_topic_row_of(row: &Value) -> Option<HrTopicRow> {
    let label = ["name", "title", "display_name", "label", "code"]
        .iter()
        .find_map(|key| req_str(row, key).filter(|value| !value.trim().is_empty()))
        .or_else(|| req_str(row, "engagement_id"))?;
    let sub = ["holiday_date", "status", "kind", "currency"]
        .iter()
        .find_map(|key| req_str(row, key).filter(|value| !value.trim().is_empty()))
        .unwrap_or_default();
    Some(HrTopicRow {
        id: id_of(row)?,
        label,
        sub,
    })
}

fn hr_topic_data_of(data: &Value, want_topic: &str) -> Option<HrTopicData> {
    if req_str(data, "topic").as_deref() != Some(want_topic) {
        return None;
    }
    if want_topic == "lifecycle" && !data.get("settings")?.is_object() {
        return None;
    }
    Some(HrTopicData {
        topic: want_topic.to_owned(),
        rows: benefit_rows(data, hr_topic_key(want_topic)?, 1000, hr_topic_row_of)?,
    })
}

fn staff_level_of(row: &Value) -> Option<StaffLevel> {
    let code = req_str(row, "code").filter(|value| !value.trim().is_empty())?;
    let name = req_str(row, "name").filter(|value| !value.trim().is_empty())?;
    let rank = int_of(row, "rank").filter(|value| (-10000..=10000).contains(value))?;
    let level_number = match row.get("level_number")? {
        Value::Null => None,
        Value::Number(value) => Some(value.as_i64().filter(|v| (1..=6).contains(v))?),
        _ => return None,
    };
    let active = match row.get("active")? {
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_i64()? != 0,
        _ => return None,
    };
    Some(StaffLevel {
        id: id_of(row)?,
        code,
        name,
        rank,
        level_number,
        active,
        version: int_of(row, "version").filter(|value| *value >= 0)?,
    })
}

fn days_of(row: &Value, key: &str) -> Option<f64> {
    row.get(key)?
        .as_f64()
        .filter(|value| value.is_finite() && (0.0..=365.0).contains(value))
}

fn level_leave_default_of(row: &Value) -> Option<LevelLeaveDefault> {
    Some(LevelLeaveDefault {
        level_id: word_of(row, "level_id")?,
        version: version_of(row, "version")?,
        annual_days: days_of(row, "annual_days")?,
        sick_days: days_of(row, "sick_days")?,
    })
}

fn levels_data_of(data: &Value) -> Option<LevelsData> {
    if req_str(data, "topic").as_deref() != Some("levels") {
        return None;
    }
    Some(LevelsData {
        levels: benefit_rows(data, "levels", 1000, staff_level_of)?,
        defaults: benefit_rows(data, "defaults", 1000, level_leave_default_of)?,
    })
}

fn check_staff_level_save(req: &StaffLevelSave) -> Result<(), PeopleError> {
    if let Some(id) = req.id.as_deref() {
        if !query_id_ok(id.trim()) {
            return Err(PeopleError::Invalid("staff level id is required".into()));
        }
    } else if req.expected_version != 0 {
        return Err(PeopleError::Invalid(
            "A new staff level starts at version 0.".into(),
        ));
    }
    let code = req.code.trim();
    if code.is_empty()
        || code.chars().count() > 30
        || !code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(PeopleError::Invalid("Review the staff level code.".into()));
    }
    if !trimmed_in(&req.name, 1, 100) {
        return Err(PeopleError::Invalid("Review the staff level name.".into()));
    }
    if !(-10000..=10000).contains(&req.rank) {
        return Err(PeopleError::Invalid("Review the staff level rank.".into()));
    }
    if req.level_number.is_some_and(|v| !(1..=6).contains(&v)) {
        return Err(PeopleError::Invalid(
            "Review the staff level number.".into(),
        ));
    }
    if req.expected_version < 0 {
        return Err(PeopleError::Invalid(
            "Review the staff level version.".into(),
        ));
    }
    Ok(())
}

fn staff_level_value(req: &StaffLevelSave) -> Value {
    let mut body = serde_json::json!({
        "code": req.code.trim(),
        "name": req.name.trim(),
        "rank": req.rank,
        "active": req.active,
        "expectedVersion": req.expected_version,
    });
    if let Some(level_number) = req.level_number {
        body["levelNumber"] = serde_json::json!(level_number);
    }
    body
}

fn staff_level_saved_of(
    data: &Value,
    want_operation: &str,
    want_id: Option<&str>,
    want_version: i64,
) -> Option<StaffLevelSaved> {
    let saved = StaffLevelSaved {
        id: id_of(data)?,
        operation: req_str(data, "operation")?,
        version: version_of(data, "version")?,
    };
    if saved.operation != want_operation
        || saved.version != want_version
        || want_id.is_some_and(|id| saved.id != id)
    {
        return None;
    }
    Some(saved)
}

fn check_level_leave_save(req: &LevelLeaveSave) -> Result<(), PeopleError> {
    if !query_id_ok(req.level_id.trim()) {
        return Err(PeopleError::Invalid("staff level id is required".into()));
    }
    if !req.annual_days.is_finite() || !(0.0..=365.0).contains(&req.annual_days) {
        return Err(PeopleError::Invalid("Review the annual leave days.".into()));
    }
    if !req.sick_days.is_finite() || !(0.0..=365.0).contains(&req.sick_days) {
        return Err(PeopleError::Invalid("Review the sick leave days.".into()));
    }
    if req.expected_version < 0 {
        return Err(PeopleError::Invalid(
            "Review the level leave default version.".into(),
        ));
    }
    Ok(())
}

fn level_leave_saved_of(data: &Value, key: &str, want_version: i64) -> Option<LevelLeaveSaved> {
    let saved = LevelLeaveSaved {
        id: id_of(data)?,
        version: version_of(data, "version")?,
        policy_version_id: word_of(data, "policyVersionId")?,
    };
    if saved.id != format!("level-leave-{key}") || saved.version != want_version {
        return None;
    }
    Some(saved)
}

fn staff_levels_installed_of(data: &Value) -> Option<StaffLevelsInstalled> {
    Some(StaffLevelsInstalled { id: id_of(data)? })
}

fn lifecycle_case_of(row: &Value) -> Option<LifecycleCase> {
    let kind = req_str(row, "kind")?;
    if !matches!(kind.as_str(), "onboarding" | "transfer" | "offboarding" | "suspend") {
        return None;
    }
    Some(LifecycleCase {
        id: id_of(row)?,
        kind,
        status: word_of(row, "status")?,
        version: version_of(row, "version")?,
        person_id: word_of(row, "person_id")?,
        engagement_id: word_of(row, "engagement_id")?,
        effective_at: int_of(row, "effective_at").filter(|value| *value > 0)?,
        departure_reason: opt_text_of(row, "departure_reason")?,
        cutoff_effective: bool_of(row, "cutoffEffective")?,
    })
}

fn lifecycle_task_of(row: &Value) -> Option<LifecycleTask> {
    Some(LifecycleTask {
        id: id_of(row)?,
        position_id: opt_id_of(row, "position_id")?,
        case_id: opt_id_of(row, "case_id")?,
        clearance_type: opt_text_of(row, "clearance_type")?,
        title: req_str(row, "title").filter(|value| !value.trim().is_empty())?,
        status: word_of(row, "status")?,
        version: version_of(row, "version")?,
    })
}

fn lifecycle_position_of(row: &Value) -> Option<LifecyclePosition> {
    let active = match row.get("active")? {
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_i64()? != 0,
        _ => return None,
    };
    Some(LifecyclePosition {
        id: id_of(row)?,
        title: req_str(row, "title").filter(|value| !value.trim().is_empty())?,
        version: int_of(row, "version").filter(|value| *value >= 0)?,
        package_id: opt_id_of(row, "package_id")?,
        branch_id: opt_id_of(row, "branch_id")?,
        department_id: opt_id_of(row, "department_id")?,
        level_id: opt_id_of(row, "level_id")?,
        active,
    })
}

fn lifecycle_node_of(row: &Value) -> Option<LifecycleNode> {
    Some(LifecycleNode {
        id: id_of(row)?,
        name: req_str(row, "name").filter(|value| !value.trim().is_empty())?,
        kind: word_of(row, "kind")?,
    })
}

fn lifecycle_roster_of(row: &Value) -> Option<LifecycleRoster> {
    Some(LifecycleRoster {
        person_id: id_of(row)?,
        name: req_str(row, "name").filter(|value| !value.trim().is_empty())?,
        engagement_id: either_opt_id(row, "engagementId", "engagement_id")?,
        position_id: either_opt_id(row, "positionId", "position_id")?,
        manager_person_id: either_opt_id(row, "managerPersonId", "manager_person_id")?,
        status: word_of(row, "status")?,
    })
}

fn lifecycle_owner_of(row: &Value) -> Option<LifecycleOwner> {
    Some(LifecycleOwner {
        id: id_of(row)?,
        name: req_str(row, "name").filter(|value| !value.trim().is_empty())?,
        payroll: bool_of(row, "payroll")?,
        finance: bool_of(row, "finance")?,
        equipment: bool_of(row, "equipment")?,
    })
}

fn lifecycle_task_list_of(row: &Value, key: &str) -> Option<Vec<String>> {
    let items = row.get(key)?.as_array()?;
    if items.len() > 30 {
        return None;
    }
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let text = item.as_str()?;
        if !(2..=300).contains(&text.chars().count()) {
            return None;
        }
        out.push(text.to_owned());
    }
    Some(out)
}

fn lifecycle_settings_of(data: &Value) -> Option<LifecycleSettings> {
    match data.get("settings") {
        None | Some(Value::Null) => Some(LifecycleSettings::default()),
        Some(row) if row.is_object() => Some(LifecycleSettings {
            version: int_of(row, "version").filter(|value| *value >= 0)?,
            it_assignee_id: opt_id_of(row, "itAssigneeId")?,
            onboarding_tasks: lifecycle_task_list_of(row, "onboardingTasks")?,
            offboarding_tasks: lifecycle_task_list_of(row, "offboardingTasks")?,
        }),
        Some(_) => None,
    }
}

fn lifecycle_purchase_of(data: &Value) -> Option<Option<LifecyclePurchase>> {
    let purchases = match data.get("purchases") {
        None | Some(Value::Null) => return Some(None),
        Some(value) if value.is_object() => value,
        Some(_) => return None,
    };
    match purchases.get("lifecycle") {
        None | Some(Value::Null) => Some(None),
        Some(controls) if controls.is_object() => {
            let revision = match controls.get("revision") {
                Some(Value::String(value)) if !value.is_empty() => value.clone(),
                Some(Value::Number(value)) => value.to_string(),
                _ => return None,
            };
            Some(Some(LifecyclePurchase {
                new_work: bool_of(controls, "newWork")?,
                settle_existing: bool_of(controls, "settleExisting")?,
                history: bool_of(controls, "history")?,
                revision,
            }))
        }
        Some(_) => None,
    }
}

fn lifecycle_data_of(data: &Value) -> Option<LifecycleData> {
    Some(LifecycleData {
        cases: benefit_rows(data, "cases", 1000, lifecycle_case_of)?,
        tasks: benefit_rows(data, "tasks", 1000, lifecycle_task_of)?,
        positions: benefit_rows(data, "positions", 1000, lifecycle_position_of)?,
        nodes: benefit_rows(data, "nodes", 500, lifecycle_node_of)?,
        roster: benefit_rows(data, "roster", 2000, lifecycle_roster_of)?,
        clearance_owners: benefit_rows(data, "clearanceOwners", 200, lifecycle_owner_of)?,
        can_prepare: bool_of(data, "canPrepare")?,
        can_manage: bool_of(data, "canManage")?,
        can_review: bool_of(data, "canReview")?,
        settings: lifecycle_settings_of(data)?,
        purchase: lifecycle_purchase_of(data)?,
    })
}

fn check_lifecycle_task_complete(req: &LifecycleTaskComplete) -> Result<(), PeopleError> {
    if !query_id_ok(req.id.trim()) {
        return Err(PeopleError::Invalid("task id is required".into()));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the current clearance task before completing it.".into(),
        ));
    }
    Ok(())
}

fn lifecycle_task_done_of(data: &Value, want_id: &str) -> Option<LifecycleTaskDone> {
    let mut warnings = Vec::new();
    if let Some(rows) = data.get("warnings") {
        for row in rows.as_array()? {
            warnings.push(row.as_str()?.to_owned());
        }
    }
    let done = LifecycleTaskDone {
        id: id_of(data)?,
        status: word_of(data, "status")?,
        version: version_of(data, "version")?,
        warnings,
    };
    if done.id != want_id {
        return None;
    }
    Some(done)
}

fn check_lifecycle_settings_task_list(tasks: &[String]) -> Result<(), PeopleError> {
    if tasks.len() > 30 {
        return Err(PeopleError::Invalid(
            "Use at most 30 lifecycle handoff tasks per list.".into(),
        ));
    }
    if tasks
        .iter()
        .any(|task| !(2..=300).contains(&task.trim().chars().count()))
    {
        return Err(PeopleError::Invalid(
            "Each lifecycle handoff task needs between 2 and 300 characters.".into(),
        ));
    }
    Ok(())
}

fn check_lifecycle_settings_save(req: &LifecycleSettingsSave) -> Result<(), PeopleError> {
    if req.expected_version < 0 {
        return Err(PeopleError::Invalid(
            "Reload the current lifecycle settings before saving.".into(),
        ));
    }
    if let Some(assignee) = &req.it_assignee_id {
        if assignee.trim().is_empty() {
            return Err(PeopleError::Invalid(
                "Choose the IT owner, or leave the IT queue unassigned.".into(),
            ));
        }
    }
    check_lifecycle_settings_task_list(&req.onboarding_tasks)?;
    check_lifecycle_settings_task_list(&req.offboarding_tasks)?;
    Ok(())
}

fn check_lifecycle_rehire(req: &LifecycleRehire) -> Result<(), PeopleError> {
    if !query_id_ok(req.person_id.trim())
        || !query_id_ok(req.engagement_id.trim())
        || !query_id_ok(req.position_id.trim())
    {
        return Err(PeopleError::Invalid(
            "Choose the ended engagement and a current position to rehire.".into(),
        ));
    }
    if !valid_date(req.start_date.trim()) {
        return Err(PeopleError::Invalid(
            "Enter the rehire start date as YYYY-MM-DD.".into(),
        ));
    }
    if !trimmed_in(&req.reason, 3, 1000) {
        return Err(PeopleError::Invalid(
            "Enter a rehire reason between 3 and 1000 characters.".into(),
        ));
    }
    Ok(())
}

fn check_lifecycle_cancel(req: &LifecycleCancel) -> Result<(), PeopleError> {
    if !query_id_ok(req.id.trim()) {
        return Err(PeopleError::Invalid("case id is required".into()));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the current lifecycle case before cancelling it.".into(),
        ));
    }
    Ok(())
}

fn lifecycle_settings_saved_of(data: &Value) -> Option<LifecycleSettingsSaved> {
    Some(LifecycleSettingsSaved {
        version: version_of(data, "version")?,
    })
}

fn lifecycle_rehire_created_of(
    data: &Value,
    want_person: &str,
    want_key: &str,
) -> Option<LifecycleRehireCreated> {
    let created = LifecycleRehireCreated {
        id: id_of(data)?,
        person_id: word_of(data, "personId")?,
        status: word_of(data, "status")?,
    };
    if created.person_id != want_person.trim()
        || created.status != "onboarding"
        || created.id != format!("eng-rehire-{want_key}")
    {
        return None;
    }
    Some(created)
}

fn lifecycle_cancelled_of(data: &Value, want_id: &str) -> Option<LifecycleCancelled> {
    let cancelled = LifecycleCancelled {
        id: id_of(data)?,
        status: word_of(data, "status")?,
    };
    if cancelled.id != want_id.trim() || cancelled.status != "cancelled" {
        return None;
    }
    Some(cancelled)
}

fn opt_id_ok(value: &Option<String>) -> bool {
    match value {
        None => true,
        Some(text) => query_id_ok(text.trim()),
    }
}

fn check_lifecycle_input(req: &LifecycleInput) -> Result<(), PeopleError> {
    if let Some(id) = &req.id {
        if !query_id_ok(id.trim()) {
            return Err(PeopleError::Invalid(
                "Choose a current case from the list to edit it.".into(),
            ));
        }
    }
    if req.expected_version < 0 {
        return Err(PeopleError::Invalid(
            "Reload the current case before editing it.".into(),
        ));
    }
    if !LIFECYCLE_KINDS.contains(&req.kind.trim()) {
        return Err(PeopleError::Invalid("Choose a lifecycle case type.".into()));
    }
    if !query_id_ok(req.person_id.trim()) || !query_id_ok(req.engagement_id.trim()) {
        return Err(PeopleError::Invalid(
            "Choose the current employee and engagement.".into(),
        ));
    }
    if !opt_id_ok(&req.position_id) || !opt_id_ok(&req.manager_person_id) {
        return Err(PeopleError::Invalid(
            "Choose a valid position and manager, or leave them empty.".into(),
        ));
    }
    if req.effective_at < 1 {
        return Err(PeopleError::Invalid(
            "Choose a future effective time for this case.".into(),
        ));
    }
    let departure = req.departure_reason.trim();
    if !LIFECYCLE_DEPARTURE_REASONS.contains(&departure) {
        return Err(PeopleError::Invalid("Choose a departure reason.".into()));
    }
    if departure == "retirement" && req.kind.trim() != "offboarding" {
        return Err(PeopleError::Invalid("Retirement uses offboarding.".into()));
    }
    if !batch_timezone_ok(req.timezone.trim()) {
        return Err(PeopleError::Invalid("Choose a valid timezone.".into()));
    }
    if !opt_id_ok(&req.clearance_owners.equipment)
        || !opt_id_ok(&req.clearance_owners.payroll)
        || !opt_id_ok(&req.clearance_owners.finance)
    {
        return Err(PeopleError::Invalid(
            "Choose clearance owners from the current list, or leave them empty.".into(),
        ));
    }
    if let Some(last) = &req.last_working_date {
        if !valid_date(last.trim()) {
            return Err(PeopleError::Invalid(
                "Enter the last working date as YYYY-MM-DD.".into(),
            ));
        }
    }
    if !trimmed_in(&req.reason, 3, 1000) {
        return Err(PeopleError::Invalid(
            "Enter a case reason between 3 and 1000 characters.".into(),
        ));
    }
    Ok(())
}

fn check_lifecycle_save(req: &LifecycleInput) -> Result<(), PeopleError> {
    check_lifecycle_input(req)?;
    if req.kind.trim() == "offboarding" && req.last_working_date.is_none() {
        return Err(PeopleError::Invalid(
            "Specify the last working date.".into(),
        ));
    }
    Ok(())
}

fn lifecycle_opt_id(value: &Option<String>) -> Value {
    match value {
        Some(text) => Value::String(text.trim().to_owned()),
        None => Value::Null,
    }
}

fn lifecycle_input_value(
    req: &LifecycleInput,
    token: Option<&str>,
    supersede: Option<&BatchSupersede>,
) -> Value {
    let mut body = serde_json::json!({
        "expectedVersion": req.expected_version,
        "kind": req.kind.trim(),
        "personId": req.person_id.trim(),
        "engagementId": req.engagement_id.trim(),
        "positionId": lifecycle_opt_id(&req.position_id),
        "managerPersonId": lifecycle_opt_id(&req.manager_person_id),
        "acceptRecommendedPay": req.accept_recommended_pay,
        "acceptRecommendedLeave": req.accept_recommended_leave,
        "effectiveAt": req.effective_at,
        "departureReason": req.departure_reason.trim(),
        "timezone": req.timezone.trim(),
        "clearanceOwners": {
            "equipment": lifecycle_opt_id(&req.clearance_owners.equipment),
            "payroll": lifecycle_opt_id(&req.clearance_owners.payroll),
            "finance": lifecycle_opt_id(&req.clearance_owners.finance),
        },
        "lastWorkingDate": lifecycle_opt_id(&req.last_working_date),
        "reason": req.reason.trim(),
    });
    if let Some(id) = &req.id {
        body["id"] = Value::String(id.trim().to_owned());
    }
    if let Some(token) = token {
        body["previewToken"] = Value::String(token.trim().to_owned());
    }
    if let Some(supersede) = supersede {
        body["supersedeLegacyCase"] = serde_json::json!({
            "id": supersede.id.trim(),
            "expectedVersion": supersede.expected_version,
        });
    }
    body
}

fn lifecycle_strings_of(row: &Value, key: &str) -> Option<Vec<String>> {
    let mut values = Vec::new();
    for value in row.get(key)?.as_array()? {
        values.push(value.as_str()?.to_owned());
    }
    Some(values)
}

fn lifecycle_recommendation_of(row: &Value) -> Option<Option<LifecycleRecommendation>> {
    match row.get("recommendation") {
        None | Some(Value::Null) => Some(None),
        Some(value) => {
            let monthly = match value.get("monthlyAmountMinor") {
                None | Some(Value::Null) => None,
                Some(number) => Some(number.as_i64()?),
            };
            Some(Some(LifecycleRecommendation {
                level_name: opt_text_of(value, "levelName")?,
                currency: opt_text_of(value, "currency")?,
                monthly_amount_minor: monthly,
                annual_days: opt_text_of(value, "annualDays")?,
                sick_days: opt_text_of(value, "sickDays")?,
            }))
        }
    }
}

fn lifecycle_legacy_of(row: &Value) -> Option<Option<LifecycleLegacyCase>> {
    match row.get("legacyCaseToSupersede") {
        None | Some(Value::Null) => Some(None),
        Some(value) => Some(Some(LifecycleLegacyCase {
            id: id_of(value)?,
            version: version_of(value, "version")?,
            status: word_of(value, "status")?,
            kind: word_of(value, "kind")?,
            effective_at: int_of(value, "effectiveAt").filter(|value| *value >= 1)?,
        })),
    }
}

fn lifecycle_preview_of(data: &Value) -> Option<LifecyclePreview> {
    let token = word_of(data, "token")?;
    if token.chars().count() != 64 {
        return None;
    }
    let ready = bool_of(data, "ready")?;
    let blockers = lifecycle_strings_of(data, "blockers")?;
    if ready && !blockers.is_empty() {
        return None;
    }
    if !ready && blockers.is_empty() {
        return None;
    }
    Some(LifecyclePreview {
        recommendation: lifecycle_recommendation_of(data)?,
        token,
        ready,
        blockers,
        legacy_case_to_supersede: lifecycle_legacy_of(data)?,
        definition: match data.get("definition") {
            None | Some(Value::Null) => None,
            Some(value) => Some(value.clone()),
        },
        removed: lifecycle_strings_of(data, "removed")?,
        added: lifecycle_strings_of(data, "added")?,
        accounts: lifecycle_strings_of(data, "accounts")?,
        affected_positions: lifecycle_strings_of(data, "affectedPositions")?,
        affected_people: lifecycle_strings_of(data, "affectedPeople")?,
        affected_computers: lifecycle_strings_of(data, "affectedComputers")?,
    })
}

fn lifecycle_saved_of(data: &Value, want_id: Option<&str>) -> Option<LifecycleSaved> {
    let saved = LifecycleSaved {
        id: id_of(data)?,
        version: version_of(data, "version")?,
        status: word_of(data, "status")?,
    };
    if let Some(want) = want_id {
        if saved.id != want.trim() {
            return None;
        }
    }
    Some(saved)
}

fn lifecycle_suffix(placement_only: bool, action: &str) -> String {
    if placement_only {
        format!("/people/lifecycle/placements/{action}")
    } else {
        format!("/people/lifecycle/cases/{action}")
    }
}

fn batch_timezone_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 80
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '+' | '/'))
}

fn check_batch_move(req: &BatchMoveInput) -> Result<(), PeopleError> {
    if req.effective_at < 1 {
        return Err(PeopleError::Invalid(
            "Choose a future effective time for these moves.".into(),
        ));
    }
    if !batch_timezone_ok(req.timezone.trim()) {
        return Err(PeopleError::Invalid("Choose a valid timezone.".into()));
    }
    if !trimmed_in(&req.reason, 3, 1000) {
        return Err(PeopleError::Invalid(
            "Enter a move reason between 3 and 1000 characters.".into(),
        ));
    }
    if req.items.is_empty() || req.items.len() > 20 {
        return Err(PeopleError::Invalid(
            "Choose between 1 and 20 employees for this batch.".into(),
        ));
    }
    let mut seen: Vec<&str> = Vec::new();
    for item in &req.items {
        if !query_id_ok(item.engagement_id.trim()) || !query_id_ok(item.position_id.trim()) {
            return Err(PeopleError::Invalid(
                "Choose the current employee and target position.".into(),
            ));
        }
        if seen.contains(&item.engagement_id.trim()) {
            return Err(PeopleError::Invalid("Choose each employee once.".into()));
        }
        seen.push(item.engagement_id.trim());
        if let Some(manager) = &item.manager_person_id {
            if !query_id_ok(manager.trim()) {
                return Err(PeopleError::Invalid(
                    "Choose a valid manager or leave the manager unchanged.".into(),
                ));
            }
        }
        if let Some(supersede) = &item.supersede {
            if !query_id_ok(supersede.id.trim()) || supersede.expected_version < 1 {
                return Err(PeopleError::Invalid(
                    "Reload the older case before confirming its supersede.".into(),
                ));
            }
        }
    }
    Ok(())
}

fn batch_move_value(req: &BatchMoveInput, token: Option<&str>) -> Value {
    let mut items = Vec::new();
    for item in &req.items {
        let mut row = serde_json::json!({
            "engagementId": item.engagement_id.trim(),
            "positionId": item.position_id.trim(),
            "managerPersonId": item.manager_person_id.as_deref().map(str::trim),
            "acceptRecommendedLeave": item.accept_recommended_leave,
        });
        if let Some(supersede) = &item.supersede {
            row["supersedeLegacyCase"] = serde_json::json!({
                "id": supersede.id.trim(),
                "expectedVersion": supersede.expected_version,
            });
        }
        items.push(row);
    }
    let mut body = serde_json::json!({
        "effectiveAt": req.effective_at,
        "timezone": req.timezone.trim(),
        "reason": req.reason.trim(),
        "items": items,
    });
    if let Some(token) = token {
        body["previewToken"] = Value::String(token.to_owned());
    }
    body
}

fn batch_item_preview_of(row: &Value) -> Option<BatchItemPreview> {
    let mut blockers = Vec::new();
    for blocker in row.get("blockers")?.as_array()? {
        blockers.push(blocker.as_str()?.to_owned());
    }
    Some(BatchItemPreview {
        engagement_id: word_of(row, "engagementId")?,
        ready: bool_of(row, "ready")?,
        blockers,
        affected_people: match row.get("affectedPeople") {
            None | Some(Value::Null) => None,
            Some(value) => Some(value.as_u64()?.try_into().ok()?),
        },
    })
}

fn batch_move_preview_of(data: &Value) -> Option<BatchMovePreview> {
    let ready = bool_of(data, "ready")?;
    let token = opt_text_of(data, "token")?;
    if ready && token.as_deref().is_none_or(|value| value.chars().count() != 64) {
        return None;
    }
    Some(BatchMovePreview {
        ready,
        token,
        items: benefit_rows(data, "items", 20, batch_item_preview_of)?,
    })
}

fn batch_move_submitted_of(data: &Value, want_count: usize) -> Option<BatchMoveSubmitted> {
    let mut ids = Vec::new();
    for row in data.get("ids")?.as_array()? {
        let id = row.as_str()?;
        if id.is_empty() {
            return None;
        }
        ids.push(id.to_owned());
    }
    let count = int_of(data, "count")?;
    if count < 0 || count as usize != ids.len() || ids.len() != want_count {
        return None;
    }
    Some(BatchMoveSubmitted { ids, count })
}

fn payroll_summary_of(data: &Value) -> Option<PayrollSummary> {
    let summary = PayrollSummary {
        people: int_of(data, "people")?,
        active: int_of(data, "active")?,
        contractors: int_of(data, "contractors")?,
        payroll_runs: int_of(data, "payrollRuns")?,
        pending_leave: int_of(data, "pendingLeave")?,
    };
    if [summary.people, summary.active, summary.contractors, summary.payroll_runs, summary.pending_leave]
        .iter()
        .any(|value| *value < 0)
    {
        return None;
    }
    Some(summary)
}

fn named_row_of(row: &Value) -> Option<NamedRow> {
    let label = ["name", "legal_name", "display_name", "title", "code", "engagement_id", "employee_name"]
        .iter()
        .find_map(|key| req_str(row, key).filter(|value| !value.trim().is_empty()))
        .unwrap_or_else(|| req_str(row, "id").unwrap_or_default());
    if label.trim().is_empty() {
        return None;
    }
    Some(NamedRow {
        id: id_of(row)?,
        label,
    })
}

fn posting_options_of(data: &Value) -> Option<PostingOptions> {
    Some(PostingOptions {
        charts: benefit_rows(data, "charts", 500, named_row_of)?,
        periods: benefit_rows(data, "periods", 500, named_row_of)?,
        accounts: benefit_rows(data, "accounts", 1000, named_row_of)?,
        mappings: benefit_rows(data, "mappings", 500, named_row_of)?,
        groups: benefit_rows(data, "groups", 500, named_row_of)?,
    })
}

fn thai_profile_row_of(row: &Value) -> Option<ThaiProfileRow> {
    let tax_year = int_of(row, "tax_year")?;
    let status = req_str(row, "status")?;
    if !(2000..=2200).contains(&tax_year) || !THAI_PROFILE_STATUSES.contains(&status.as_str()) {
        return None;
    }
    Some(ThaiProfileRow {
        id: id_of(row)?,
        engagement_id: word_of(row, "engagement_id")?,
        tax_year,
        effective_from: date_of(row, "effective_from")?,
        effective_to: date_of(row, "effective_to")?,
        status,
        version: version_of(row, "version")?,
        created_by: word_of(row, "created_by")?,
    })
}

fn thai_employee_row_of(row: &Value) -> Option<ThaiEmployeeRow> {
    Some(ThaiEmployeeRow {
        id: id_of(row)?,
        version: version_of(row, "version")?,
        status: word_of(row, "status")?,
        legal_name: req_str(row, "legal_name").filter(|value| !value.trim().is_empty())?,
    })
}

fn thai_configuration_of(data: &Value) -> Option<ThaiConfiguration> {
    Some(ThaiConfiguration {
        profiles: benefit_rows(data, "profiles", 1000, thai_profile_row_of)?,
        employees: benefit_rows(data, "employees", 1000, thai_employee_row_of)?,
    })
}

const THAI_MINOR_MAX: i64 = 9_007_199_254_740_991;

fn check_thai_minor(value: i64) -> Result<(), PeopleError> {
    if !(0..=THAI_MINOR_MAX).contains(&value) {
        return Err(PeopleError::Invalid(
            "Field must be a nonnegative integer amount.".into(),
        ));
    }
    Ok(())
}

fn check_thai_profile_create(req: &ThaiProfileCreate) -> Result<(), PeopleError> {
    if !query_id_ok(req.engagement_id.trim()) {
        return Err(PeopleError::Invalid("engagementId is required.".into()));
    }
    if req.expected_engagement_version < 1 {
        return Err(PeopleError::Invalid(
            "expectedEngagementVersion must be a positive integer.".into(),
        ));
    }
    if !(2000..=2200).contains(&req.tax_year) {
        return Err(PeopleError::Invalid(
            "taxYear must be an integer from 2000 to 2200.".into(),
        ));
    }
    for value in [
        req.effective_from.trim(),
        req.effective_to.trim(),
        req.opening_through_date.trim(),
    ] {
        if !valid_date(value) {
            return Err(PeopleError::Invalid("Field must be a valid date.".into()));
        }
    }
    if !(1..=12).contains(&req.scheduled_pays_in_year) {
        return Err(PeopleError::Invalid(
            "scheduledPaysInYear must be an integer from 1 to 12.".into(),
        ));
    }
    for value in [
        req.verified_annual_deductions_minor,
        req.opening_taxable_minor,
        req.opening_irregular_minor,
        req.opening_withheld_minor,
    ] {
        check_thai_minor(value)?;
    }
    if let Some(evidence) = &req.social_security_exemption_evidence {
        let count = evidence.trim().chars().count();
        if count < 3 {
            return Err(PeopleError::Invalid("Field is too short.".into()));
        }
        if count > 2000 {
            return Err(PeopleError::Invalid("Field is too long.".into()));
        }
    }
    if !trimmed_in(&req.evidence_ref, 8, 2000) {
        return Err(PeopleError::Invalid(
            "Evidence reference must be between 8 and 2000 characters.".into(),
        ));
    }
    let year = req.tax_year.to_string();
    let from = req.effective_from.trim();
    let to = req.effective_to.trim();
    if from > to
        || !from.starts_with(&year)
        || !to.starts_with(&year)
        || req.opening_through_date.trim() >= from
        || req.opening_irregular_minor > req.opening_taxable_minor
    {
        return Err(PeopleError::Invalid(
            "Use an evidence interval within one tax year and opening YTD ending before it."
                .into(),
        ));
    }
    if !req.social_security_eligible && req.social_security_exemption_evidence.is_none() {
        return Err(PeopleError::Invalid(
            "Record the verified Section 33 exemption evidence.".into(),
        ));
    }
    Ok(())
}

fn thai_profile_create_value(req: &ThaiProfileCreate) -> Value {
    let mut value = serde_json::json!({
        "engagementId": req.engagement_id.trim(),
        "expectedEngagementVersion": req.expected_engagement_version,
        "taxYear": req.tax_year,
        "effectiveFrom": req.effective_from.trim(),
        "effectiveTo": req.effective_to.trim(),
        "verifiedAnnualDeductionsMinor": req.verified_annual_deductions_minor,
        "scheduledPaysInYear": req.scheduled_pays_in_year,
        "socialSecurityEligible": req.social_security_eligible,
        "openingThroughDate": req.opening_through_date.trim(),
        "openingTaxableMinor": req.opening_taxable_minor,
        "openingIrregularMinor": req.opening_irregular_minor,
        "openingWithheldMinor": req.opening_withheld_minor,
        "priorIncomeComplete": req.prior_income_complete,
        "evidenceRef": req.evidence_ref.trim(),
    });
    if let Some(evidence) = &req.social_security_exemption_evidence {
        value["socialSecurityExemptionEvidence"] = Value::String(evidence.trim().to_owned());
    }
    value
}

fn thai_profile_created_of(data: &Value, expected_id: &str) -> Option<ThaiProfileCreated> {
    let done = ThaiProfileCreated {
        id: id_of(data)?,
        status: req_str(data, "status")?,
        version: version_of(data, "version")?,
    };
    if done.id != expected_id || done.status != "draft" || done.version != 1 {
        return None;
    }
    Some(done)
}

fn check_thai_profile_decision(req: &ThaiProfileDecision) -> Result<(), PeopleError> {
    if !query_id_ok(req.id.trim()) {
        return Err(PeopleError::Invalid("profile id is required".into()));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "expectedVersion must be a positive integer.".into(),
        ));
    }
    if !THAI_PROFILE_DECIDE_ACTIONS.contains(&req.action.trim()) {
        return Err(PeopleError::Invalid(
            "action must be one of approve, supersede.".into(),
        ));
    }
    if !trimmed_in(&req.reason, 8, 2000) {
        return Err(PeopleError::Invalid(
            "Decision reason must be between 8 and 2000 characters.".into(),
        ));
    }
    Ok(())
}

fn thai_profile_decision_value(req: &ThaiProfileDecision) -> Value {
    serde_json::json!({
        "expectedVersion": req.expected_version,
        "action": req.action.trim(),
        "reason": req.reason.trim(),
    })
}

fn mapping_group_of(row: &Value) -> Option<MappingGroup> {
    let currency = req_str(row, "currency")?;
    if !currency_ok(&currency) {
        return None;
    }
    Some(MappingGroup {
        id: id_of(row)?,
        name: req_str(row, "name").filter(|value| !value.trim().is_empty())?,
        currency,
    })
}

fn mapping_chart_of(row: &Value) -> Option<MappingChart> {
    let base_currency = req_str(row, "base_currency")?;
    if !currency_ok(&base_currency) {
        return None;
    }
    Some(MappingChart {
        id: id_of(row)?,
        name: req_str(row, "name").filter(|value| !value.trim().is_empty())?,
        base_currency,
    })
}

fn mapping_account_of(row: &Value) -> Option<MappingAccount> {
    let category = req_str(row, "category")?;
    let currency = req_str(row, "currency")?;
    if !matches!(category.as_str(), "asset" | "liability" | "expense") || !currency_ok(&currency) {
        return None;
    }
    Some(MappingAccount {
        id: id_of(row)?,
        chart_id: word_of(row, "chart_id")?,
        code: req_str(row, "code").filter(|value| !value.trim().is_empty())?,
        name: req_str(row, "name").filter(|value| !value.trim().is_empty())?,
        category,
        currency,
    })
}

fn payroll_mapping_row_of(row: &Value) -> Option<PayrollMappingRow> {
    let status = req_str(row, "status")?;
    if !matches!(status.as_str(), "draft" | "approved") {
        return None;
    }
    Some(PayrollMappingRow {
        id: id_of(row)?,
        pay_group_id: word_of(row, "pay_group_id")?,
        chart_id: word_of(row, "chart_id")?,
        status,
        version: version_of(row, "version")?,
        created_by: word_of(row, "created_by")?,
        approved_by: opt_id_of(row, "approved_by")?,
    })
}

fn mapping_workspace_of(data: &Value) -> Option<MappingWorkspace> {
    let workspace = MappingWorkspace {
        groups: benefit_rows(data, "groups", 500, mapping_group_of)?,
        charts: benefit_rows(data, "charts", 500, mapping_chart_of)?,
        accounts: benefit_rows(data, "accounts", 1000, mapping_account_of)?,
        mappings: benefit_rows(data, "mappings", 500, payroll_mapping_row_of)?,
    };
    if workspace.accounts.iter().any(|account| {
        !workspace
            .charts
            .iter()
            .any(|chart| chart.id == account.chart_id)
    }) {
        return None;
    }
    if workspace.mappings.iter().any(|mapping| {
        !workspace
            .groups
            .iter()
            .any(|group| group.id == mapping.pay_group_id)
            || !workspace
                .charts
                .iter()
                .any(|chart| chart.id == mapping.chart_id)
    }) {
        return None;
    }
    Some(workspace)
}

fn cost_assignment_row_of(row: &Value) -> Option<CostAssignmentRow> {
    let effective_from = date_of(row, "effective_from")?;
    Some(CostAssignmentRow {
        id: id_of(row)?,
        effective_from: effective_from.clone(),
        effective_to: eff_to_of(row, "effective_to", &effective_from)?,
        branch_id: opt_id_of(row, "branch_id")?,
        department_id: opt_id_of(row, "department_id")?,
        evidence_status: word_of(row, "evidence_status")?,
        source: word_of(row, "source")?,
        version: version_of(row, "version")?,
        evidence_ref: opt_text_of(row, "evidence_ref")?,
        verified_by: opt_id_of(row, "verified_by")?,
    })
}

fn cost_assignments_of(data: &Value) -> Option<Vec<CostAssignmentRow>> {
    let rows = data.as_array()?;
    if rows.len() > 500 {
        return None;
    }
    rows.iter().map(cost_assignment_row_of).collect()
}

fn check_account_mapping_save(req: &AccountMappingSave) -> Result<(), PeopleError> {
    if !query_id_ok(req.pay_group_id.trim()) {
        return Err(PeopleError::Invalid("pay group id is required".into()));
    }
    let mut seen: Vec<&str> = Vec::new();
    for (field, value) in &req.accounts {
        let field = field.trim();
        if !MAPPING_ACCOUNT_FIELDS.contains(&field) || seen.contains(&field) {
            return Err(PeopleError::Invalid(
                "Use the exact payroll account-mapping fields.".into(),
            ));
        }
        seen.push(field);
        if !query_id_ok(value.trim()) {
            return Err(PeopleError::Invalid(
                "Every mapped account must be an active account id.".into(),
            ));
        }
    }
    for required in ["chartId", "expenseAccountId", "netPayableAccountId"] {
        if !seen.contains(&required) {
            return Err(PeopleError::Invalid(
                "Chart, expense and net payable accounts are required.".into(),
            ));
        }
    }
    Ok(())
}

fn account_mapping_save_value(req: &AccountMappingSave) -> Value {
    let mut map = serde_json::Map::new();
    for field in MAPPING_ACCOUNT_FIELDS {
        if let Some((_, value)) = req
            .accounts
            .iter()
            .find(|(seen, _)| seen.trim() == field)
        {
            map.insert(
                field.to_owned(),
                Value::String(value.trim().to_owned()),
            );
        }
    }
    Value::Object(map)
}

fn account_mapping_saved_of(
    data: &Value,
    req: &AccountMappingSave,
    key: &str,
) -> Option<AccountMappingSaved> {
    let done = AccountMappingSaved {
        id: id_of(data)?,
        pay_group_id: req_str(data, "payGroupId")?,
        status: req_str(data, "status")?,
        version: version_of(data, "version")?,
    };
    if done.id != format!("payroll-mapping-{key}")
        || done.pay_group_id != req.pay_group_id.trim()
        || done.status != "draft"
        || done.version != 1
    {
        return None;
    }
    Some(done)
}

fn check_account_mapping_approve(req: &AccountMappingApprove) -> Result<(), PeopleError> {
    if !query_id_ok(req.id.trim()) {
        return Err(PeopleError::Invalid("mapping id is required".into()));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "expectedVersion must be a positive integer.".into(),
        ));
    }
    Ok(())
}

fn account_mapping_approved_of(
    data: &Value,
    req: &AccountMappingApprove,
) -> Option<AccountMappingApproved> {
    let done = AccountMappingApproved {
        id: id_of(data)?,
        status: req_str(data, "status")?,
        version: version_of(data, "version")?,
    };
    if done.id != req.id.trim()
        || done.status != "approved"
        || done.version != req.expected_version + 1
    {
        return None;
    }
    Some(done)
}

fn check_cost_assignment_verify(req: &CostAssignmentVerify) -> Result<(), PeopleError> {
    if !query_id_ok(req.id.trim()) {
        return Err(PeopleError::Invalid(
            "cost assignment id is required".into(),
        ));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "expectedVersion must be a positive integer.".into(),
        ));
    }
    if !trimmed_in(&req.evidence_ref, 8, 500) {
        return Err(PeopleError::Invalid(
            "Evidence reference must be between 8 and 500 characters.".into(),
        ));
    }
    Ok(())
}

fn cost_assignment_verified_of(
    data: &Value,
    req: &CostAssignmentVerify,
) -> Option<CostAssignmentVerified> {
    let done = CostAssignmentVerified {
        id: id_of(data)?,
        status: req_str(data, "status")?,
        version: version_of(data, "version")?,
    };
    if done.id != req.id.trim()
        || done.status != "verified"
        || done.version != req.expected_version + 1
    {
        return None;
    }
    Some(done)
}

fn core_amount_ok(value: &str) -> bool {
    let (whole, frac) = match value.split_once('.') {
        Some((whole, frac)) => (whole, Some(frac)),
        None => (value, None),
    };
    if whole.is_empty() || !whole.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    if let Some(frac) = frac {
        if frac.is_empty()
            || frac.len() > 6
            || !frac.bytes().all(|byte| byte.is_ascii_digit())
        {
            return false;
        }
        if frac.len() > 2 && frac[2..].bytes().any(|byte| byte != b'0') {
            return false;
        }
    }
    let mut frac2 = frac.unwrap_or_default().to_owned();
    frac2.truncate(2);
    while frac2.len() < 2 {
        frac2.push('0');
    }
    let Ok(whole_units) = whole.parse::<i128>() else {
        return false;
    };
    let Ok(frac_units) = frac2.parse::<i128>() else {
        return false;
    };
    whole_units * 100 + frac_units <= 9_007_199_254_740_991
}

fn core_opt_id_ok(value: &Option<String>) -> bool {
    match value {
        Some(text) => query_id_ok(text.trim()),
        None => true,
    }
}

fn core_country_ok(value: &str) -> bool {
    value.len() == 2 && value.bytes().all(|byte| byte.is_ascii_uppercase())
}

fn check_engagement_create(req: &EngagementCreate) -> Result<(), PeopleError> {
    if !query_id_ok(req.person_id.trim()) {
        return Err(PeopleError::Invalid("person id is required".into()));
    }
    if !core_opt_id_ok(&req.branch_id)
        || !core_opt_id_ok(&req.department_id)
        || !core_opt_id_ok(&req.manager_person_id)
        || !core_opt_id_ok(&req.pay_group_id)
    {
        return Err(PeopleError::Invalid(
            "Branch, department, manager and pay group must be record ids.".into(),
        ));
    }
    if !ENGAGEMENT_WORKER_TYPES.contains(&req.worker_type.trim()) {
        return Err(PeopleError::Invalid(
            "workerType must be one of employee, contractor.".into(),
        ));
    }
    if !ENGAGEMENT_EMPLOYMENT_TYPES.contains(&req.employment_type.trim()) {
        return Err(PeopleError::Invalid(
            "employmentType must be one of salaried, daily, hourly, shift, contractor.".into(),
        ));
    }
    if req.worker_type.trim() == "employee" && req.employment_type.trim() == "contractor" {
        return Err(PeopleError::Invalid(
            "Employee engagements cannot use contractor employment type.".into(),
        ));
    }
    if !valid_date(req.start_date.trim()) {
        return Err(PeopleError::Invalid(
            "startDate must be a valid YYYY-MM-DD date.".into(),
        ));
    }
    if let Some(end) = &req.end_date {
        if !valid_date(end.trim()) {
            return Err(PeopleError::Invalid(
                "endDate must be a valid YYYY-MM-DD date.".into(),
            ));
        }
        if end.trim() < req.start_date.trim() {
            return Err(PeopleError::Invalid(
                "End date must be on or after start date.".into(),
            ));
        }
    }
    if !trimmed_in(&req.job_title, 1, 160) {
        return Err(PeopleError::Invalid(
            "jobTitle must contain between 1 and 160 characters.".into(),
        ));
    }
    if !currency_ok(req.currency.trim()) {
        return Err(PeopleError::Invalid(
            "currency must contain exactly 3 character(s).".into(),
        ));
    }
    Ok(())
}

fn engagement_create_value(req: &EngagementCreate) -> Value {
    let opt = |value: &Option<String>| -> Value {
        match value {
            Some(text) => Value::String(text.trim().to_owned()),
            None => Value::Null,
        }
    };
    serde_json::json!({
        "personId": req.person_id.trim(),
        "branchId": opt(&req.branch_id),
        "departmentId": opt(&req.department_id),
        "workerType": req.worker_type.trim(),
        "employmentType": req.employment_type.trim(),
        "startDate": req.start_date.trim(),
        "endDate": opt(&req.end_date),
        "managerPersonId": opt(&req.manager_person_id),
        "jobTitle": req.job_title.trim(),
        "currency": req.currency.trim(),
        "payGroupId": opt(&req.pay_group_id),
    })
}

fn engagement_created_of(data: &Value, req: &EngagementCreate) -> Option<EngagementCreated> {
    let done = EngagementCreated {
        id: id_of(data)?,
        person_id: req_str(data, "personId")?,
        status: req_str(data, "status")?,
        version: version_of(data, "version")?,
    };
    if !record_id_ok(&done.id)
        || done.person_id != req.person_id.trim()
        || done.status != "onboarding"
        || done.version != 1
    {
        return None;
    }
    Some(done)
}

fn check_engagement_pay_group_assign(
    req: &EngagementPayGroupAssign,
) -> Result<(), PeopleError> {
    if !query_id_ok(req.id.trim()) {
        return Err(PeopleError::Invalid("engagement id is required".into()));
    }
    if !core_opt_id_ok(&req.pay_group_id) {
        return Err(PeopleError::Invalid("pay group must be a record id.".into()));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "expectedVersion must be a positive integer.".into(),
        ));
    }
    Ok(())
}

fn engagement_pay_group_assigned_of(
    data: &Value,
    req: &EngagementPayGroupAssign,
) -> Option<EngagementPayGroupAssigned> {
    let done = EngagementPayGroupAssigned {
        id: id_of(data)?,
        version: version_of(data, "version")?,
    };
    if done.id != req.id.trim() || done.version != req.expected_version + 1 {
        return None;
    }
    Some(done)
}

fn check_engagement_transition(req: &EngagementTransition) -> Result<(), PeopleError> {
    if !query_id_ok(req.id.trim()) {
        return Err(PeopleError::Invalid("engagement id is required".into()));
    }
    if !ENGAGEMENT_TRANSITION_STATUSES.contains(&req.status.trim()) {
        return Err(PeopleError::Invalid(
            "status must be one of active, suspended, ended.".into(),
        ));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "expectedVersion must be a positive integer.".into(),
        ));
    }
    match &req.end_date {
        Some(end) => {
            if !valid_date(end.trim()) {
                return Err(PeopleError::Invalid(
                    "endDate must be a valid YYYY-MM-DD date.".into(),
                ));
            }
        }
        None => {
            if req.status.trim() == "ended" {
                return Err(PeopleError::Invalid(
                    "Enter the final date of engagement.".into(),
                ));
            }
        }
    }
    Ok(())
}

fn engagement_transitioned_of(
    data: &Value,
    req: &EngagementTransition,
) -> Option<EngagementTransitioned> {
    let done = EngagementTransitioned {
        id: id_of(data)?,
        status: req_str(data, "status")?,
        version: version_of(data, "version")?,
    };
    if done.id != req.id.trim()
        || done.status != req.status.trim()
        || done.version != req.expected_version + 1
    {
        return None;
    }
    Some(done)
}

fn check_compensation_create(req: &CompensationCreate) -> Result<(), PeopleError> {
    if !query_id_ok(req.engagement_id.trim()) {
        return Err(PeopleError::Invalid("engagement id is required".into()));
    }
    if !COMPENSATION_PAY_FREQUENCIES.contains(&req.pay_frequency.trim()) {
        return Err(PeopleError::Invalid(
            "payFrequency must be one of weekly, fortnightly, semimonthly, monthly, off_cycle."
                .into(),
        ));
    }
    if !valid_date(req.effective_from.trim()) {
        return Err(PeopleError::Invalid(
            "effectiveFrom must be a valid YYYY-MM-DD date.".into(),
        ));
    }
    if let Some(end) = &req.effective_to {
        if !valid_date(end.trim()) {
            return Err(PeopleError::Invalid(
                "effectiveTo must be a valid YYYY-MM-DD date.".into(),
            ));
        }
        if end.trim() < req.effective_from.trim() {
            return Err(PeopleError::Invalid(
                "Effective end must follow the start date.".into(),
            ));
        }
    }
    for amount in [&req.base_amount, &req.hourly_rate, &req.daily_rate] {
        if !core_amount_ok(amount.trim()) {
            return Err(PeopleError::Invalid(
                "Money supports at most 2 decimal places.".into(),
            ));
        }
    }
    if !req.standard_daily_hours.is_finite()
        || req.standard_daily_hours <= 0.0
        || req.standard_daily_hours > 24.0
    {
        return Err(PeopleError::Invalid(
            "standardDailyHours must be positive and at most 24.".into(),
        ));
    }
    if !req.expected_hours.is_finite() || req.expected_hours < 0.0 || req.expected_hours > 744.0 {
        return Err(PeopleError::Invalid(
            "expectedHours must be between 0 and 744.".into(),
        ));
    }
    if !currency_ok(req.currency.trim()) {
        return Err(PeopleError::Invalid(
            "currency must contain exactly 3 character(s).".into(),
        ));
    }
    if req.components.len() > 50 {
        return Err(PeopleError::Invalid(
            "components must contain at most 50 item(s).".into(),
        ));
    }
    let mut seen: Vec<&str> = Vec::new();
    for component in &req.components {
        let code = component.code.trim();
        if code.is_empty() || code.chars().count() > 80 {
            return Err(PeopleError::Invalid(
                "code must contain between 1 and 80 character(s).".into(),
            ));
        }
        if seen.contains(&code) {
            return Err(PeopleError::Invalid(
                "Each compensation component needs a distinct code.".into(),
            ));
        }
        seen.push(code);
        if !trimmed_in(&component.label, 1, 160) {
            return Err(PeopleError::Invalid(
                "label must contain between 1 and 160 character(s).".into(),
            ));
        }
        if !COMPENSATION_COMPONENT_KINDS.contains(&component.kind.trim()) {
            return Err(PeopleError::Invalid(
                "kind must be one of earning, deduction, employer.".into(),
            ));
        }
        if !core_amount_ok(component.amount.trim()) {
            return Err(PeopleError::Invalid(
                "amount must be a decimal string with at most 2 decimal places.".into(),
            ));
        }
        if let Some(timing) = &component.income_timing {
            if !matches!(
                timing.trim(),
                "regular" | "irregular" | "non_taxable"
            ) {
                return Err(PeopleError::Invalid(
                    "incomeTiming must be one of regular, irregular, non_taxable.".into(),
                ));
            }
        }
    }
    Ok(())
}

fn compensation_create_value(req: &CompensationCreate) -> Value {
    let components: Vec<Value> = req
        .components
        .iter()
        .map(|component| {
            let mut map = serde_json::json!({
                "code": component.code.trim(),
                "label": component.label.trim(),
                "kind": component.kind.trim(),
                "amount": component.amount.trim(),
                "taxable": component.taxable,
            });
            if let Some(timing) = &component.income_timing {
                map["incomeTiming"] = Value::String(timing.trim().to_owned());
            }
            if let Some(wage) = component.social_security_wage {
                map["socialSecurityWage"] = Value::Bool(wage);
            }
            map
        })
        .collect();
    serde_json::json!({
        "engagementId": req.engagement_id.trim(),
        "effectiveFrom": req.effective_from.trim(),
        "effectiveTo": match &req.effective_to {
            Some(value) => Value::String(value.trim().to_owned()),
            None => Value::Null,
        },
        "payFrequency": req.pay_frequency.trim(),
        "baseAmount": req.base_amount.trim(),
        "hourlyRate": req.hourly_rate.trim(),
        "dailyRate": req.daily_rate.trim(),
        "standardDailyHours": req.standard_daily_hours,
        "expectedHours": req.expected_hours,
        "currency": req.currency.trim(),
        "components": components,
    })
}

fn compensation_created_of(
    data: &Value,
    key: &str,
) -> Option<CompensationCreated> {
    let done = CompensationCreated {
        id: id_of(data)?,
        status: req_str(data, "status")?,
        version: version_of(data, "version")?,
    };
    if done.id != format!("comp-{key}") || done.status != "draft" || done.version != 1 {
        return None;
    }
    Some(done)
}

fn check_compensation_transition(req: &CompensationTransition) -> Result<(), PeopleError> {
    if !query_id_ok(req.id.trim()) {
        return Err(PeopleError::Invalid(
            "compensation id is required".into(),
        ));
    }
    if !COMPENSATION_TRANSITION_STATUSES.contains(&req.status.trim()) {
        return Err(PeopleError::Invalid(
            "status must be one of approved, superseded.".into(),
        ));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "expectedVersion must be a positive integer.".into(),
        ));
    }
    Ok(())
}

fn compensation_transitioned_of(
    data: &Value,
    req: &CompensationTransition,
) -> Option<CompensationTransitioned> {
    let done = CompensationTransitioned {
        id: id_of(data)?,
        status: req_str(data, "status")?,
        version: version_of(data, "version")?,
    };
    if done.id != req.id.trim()
        || done.status != req.status.trim()
        || done.version != req.expected_version + 1
    {
        return None;
    }
    Some(done)
}

fn check_pay_group_create(req: &PayGroupCreate) -> Result<(), PeopleError> {
    if !trimmed_in(&req.name, 1, 120) {
        return Err(PeopleError::Invalid(
            "name must contain between 1 and 120 characters.".into(),
        ));
    }
    if !core_country_ok(req.country_code.trim()) {
        return Err(PeopleError::Invalid(
            "countryCode must contain exactly 2 character(s).".into(),
        ));
    }
    if !currency_ok(req.currency.trim()) {
        return Err(PeopleError::Invalid(
            "currency must contain exactly 3 character(s).".into(),
        ));
    }
    if !CORE_PAY_GROUP_FREQUENCIES.contains(&req.frequency.trim()) {
        return Err(PeopleError::Invalid(
            "frequency must be one of weekly, fortnightly, semimonthly, monthly.".into(),
        ));
    }
    if !trimmed_in(&req.timezone, 1, 80) {
        return Err(PeopleError::Invalid(
            "timezone must contain between 1 and 80 character(s).".into(),
        ));
    }
    if !(10_000..=50_000).contains(&req.overtime_multiplier_bps) {
        return Err(PeopleError::Invalid(
            "overtimeMultiplierBps must be an integer between 10000 and 50000.".into(),
        ));
    }
    if !CORE_PAY_GROUP_PRORATIONS.contains(&req.proration_method.trim()) {
        return Err(PeopleError::Invalid(
            "prorationMethod must be one of calendar_days, none.".into(),
        ));
    }
    Ok(())
}

fn pay_group_created_of(data: &Value, req: &PayGroupCreate) -> Option<PayGroupCreated> {
    let done = PayGroupCreated {
        id: id_of(data)?,
        name: req_str(data, "name")?,
        country_code: req_str(data, "countryCode")?,
        currency: req_str(data, "currency")?,
        frequency: req_str(data, "frequency")?,
        timezone: req_str(data, "timezone")?,
        overtime_multiplier_bps: int_of(data, "overtimeMultiplierBps")?,
        proration_method: req_str(data, "prorationMethod")?,
        status: req_str(data, "status")?,
    };
    if !record_id_ok(&done.id)
        || done.name != req.name.trim()
        || done.country_code != req.country_code.trim()
        || done.currency != req.currency.trim()
        || done.frequency != req.frequency.trim()
        || done.timezone != req.timezone.trim()
        || done.overtime_multiplier_bps != req.overtime_multiplier_bps
        || done.proration_method != req.proration_method.trim()
        || done.status != "active"
    {
        return None;
    }
    Some(done)
}

fn thai_profile_decided_of(data: &Value, req: &ThaiProfileDecision) -> Option<ThaiProfileDecided> {
    let wanted = if req.action.trim() == "approve" {
        "approved"
    } else {
        "superseded"
    };
    let done = ThaiProfileDecided {
        id: id_of(data)?,
        status: req_str(data, "status")?,
        version: version_of(data, "version")?,
    };
    if done.id != req.id.trim()
        || done.status != wanted
        || done.version != req.expected_version + 1
    {
        return None;
    }
    Some(done)
}

fn posting_group_of(row: &Value) -> Option<PostingGroup> {
    let currency = req_str(row, "currency")?;
    let status = word_of(row, "status")?;
    if !currency_ok(&currency) || !POSTING_GROUP_STATUSES.contains(&status.as_str()) {
        return None;
    }
    Some(PostingGroup {
        id: id_of(row)?,
        name: req_str(row, "name").filter(|value| !value.trim().is_empty())?,
        currency,
        status,
    })
}

fn posting_chart_of(row: &Value) -> Option<PostingChart> {
    let currency = req_str(row, "baseCurrency")?;
    if !currency_ok(&currency) {
        return None;
    }
    Some(PostingChart {
        id: id_of(row)?,
        name: req_str(row, "name").filter(|value| !value.trim().is_empty())?,
        base_currency: currency,
    })
}

fn posting_account_of(row: &Value) -> Option<PostingAccount> {
    let category = req_str(row, "category")?;
    let currency = req_str(row, "currency")?;
    if !POSTING_ACCOUNT_CATEGORIES.contains(&category.as_str()) || !currency_ok(&currency) {
        return None;
    }
    Some(PostingAccount {
        id: id_of(row)?,
        chart_id: word_of(row, "chartId")?,
        code: req_str(row, "code").filter(|value| !value.trim().is_empty())?,
        name: req_str(row, "name").filter(|value| !value.trim().is_empty())?,
        category,
        currency,
        control_kind: word_of(row, "controlKind")?,
    })
}

fn posting_period_of(row: &Value) -> Option<PostingPeriod> {
    let start = date_of(row, "startDate")?;
    let end = date_of(row, "endDate")?;
    if end < start || word_of(row, "state").as_deref() != Some("open") {
        return None;
    }
    Some(PostingPeriod {
        id: id_of(row)?,
        name: req_str(row, "name").filter(|value| !value.trim().is_empty())?,
        start_date: start,
        end_date: end,
        state: word_of(row, "state")?,
        version: minor_of(row, "version")?,
    })
}

fn posting_rate_of(row: &Value) -> Option<PostingRate> {
    let currency = req_str(row, "currency")?;
    if !currency_ok(&currency) || !valid_rate_text(&req_str(row, "currencyPerUsd")?) {
        return None;
    }
    Some(PostingRate {
        id: id_of(row)?,
        currency,
        effective_date: date_of(row, "effectiveDate")?,
        currency_per_usd: req_str(row, "currencyPerUsd")?,
        confirmed_at: stamp_of(row, "confirmedAt")?,
    })
}

fn posting_view_of(data: &Value) -> Option<PostingView> {
    let selection = match data.get("selection")? {
        Value::Null => None,
        value => Some(posting_group_of(value)?),
    };
    let context_key = opt_text_of(data, "contextKey")?;
    if let Some(key) = &context_key {
        if !work_context_ok(key) {
            return None;
        }
    }
    let unavailable_reason = opt_text_of(data, "unavailableReason")?;
    if unavailable_reason
        .as_deref()
        .is_some_and(|reason| !POSTING_UNAVAILABLE_REASONS.contains(&reason))
    {
        return None;
    }
    let view = PostingView {
        company_id: word_of(data, "companyId")?,
        available: bool_of(data, "available")?,
        context_key,
        selection,
        groups: benefit_rows(data, "groups", 500, posting_group_of)?,
        can_create_chart: bool_of(data, "canCreateChart")?,
        can_create_account: bool_of(data, "canCreateAccount")?,
        can_create_period: bool_of(data, "canCreatePeriod")?,
        can_confirm_rate: bool_of(data, "canConfirmRate")?,
        charts: benefit_rows(data, "charts", 500, posting_chart_of)?,
        accounts: benefit_rows(data, "accounts", 1000, posting_account_of)?,
        periods: benefit_rows(data, "periods", 500, posting_period_of)?,
        rates: benefit_rows(data, "rates", 500, posting_rate_of)?,
        unavailable_reason,
    };
    let any_can = view.can_create_chart
        || view.can_create_account
        || view.can_create_period
        || view.can_confirm_rate;
    if any_can && view.unavailable_reason.is_some() {
        return None;
    }
    if !view.available {
        if view.context_key.is_some()
            || view.selection.is_some()
            || any_can
            || !view.groups.is_empty()
            || !view.charts.is_empty()
            || !view.accounts.is_empty()
            || !view.periods.is_empty()
            || !view.rates.is_empty()
        {
            return None;
        }
    } else if view.selection.is_none() {
        if view.context_key.is_some()
            || any_can
            || !view.charts.is_empty()
            || !view.accounts.is_empty()
            || !view.periods.is_empty()
            || !view.rates.is_empty()
        {
            return None;
        }
    } else if view.selection.is_some() && any_can && view.context_key.is_none() {
        return None;
    }
    Some(view)
}

fn posting_envelope_ok(pay_group_id: &str, context_key: &str) -> Result<(), PeopleError> {
    if !query_id_ok(pay_group_id.trim()) {
        return Err(PeopleError::Invalid(
            "Choose the current pay group for posting setup.".into(),
        ));
    }
    if !work_context_ok(context_key.trim()) {
        return Err(PeopleError::Invalid(
            "Reload posting setup before creating records.".into(),
        ));
    }
    Ok(())
}

fn posting_envelope(pay_group_id: &str, context_key: &str, input: Value) -> Value {
    serde_json::json!({
        "payGroupId": pay_group_id.trim(),
        "expectedVersion": 0,
        "contextKey": context_key.trim(),
        "input": input,
    })
}

fn check_posting_chart(req: &PostingChartCreate) -> Result<(), PeopleError> {
    posting_envelope_ok(&req.pay_group_id, &req.context_key)?;
    if !trimmed_in(&req.name, 1, 160) {
        return Err(PeopleError::Invalid(
            "Enter a chart name between 1 and 160 characters.".into(),
        ));
    }
    let currency = req.base_currency.trim();
    if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err(PeopleError::Invalid(
            "Choose the three-letter chart base currency.".into(),
        ));
    }
    if req.accounting_basis.trim().chars().count() > 40 {
        return Err(PeopleError::Invalid(
            "Keep the accounting basis within 40 characters.".into(),
        ));
    }
    Ok(())
}

fn posting_chart_value(req: &PostingChartCreate) -> Value {
    posting_envelope(
        &req.pay_group_id,
        &req.context_key,
        serde_json::json!({
            "name": req.name.trim(),
            "baseCurrency": req.base_currency.trim().to_uppercase(),
            "accountingBasis": req.accounting_basis.trim(),
        }),
    )
}

fn posting_chart_created_of(data: &Value) -> Option<PostingChartCreated> {
    let currency = req_str(data, "baseCurrency")?;
    if !currency_ok(&currency) || int_of(data, "version") != Some(1) {
        return None;
    }
    Some(PostingChartCreated {
        id: id_of(data)?,
        name: req_str(data, "name").filter(|value| !value.trim().is_empty())?,
        base_currency: currency,
        accounting_basis: req_str(data, "accountingBasis").unwrap_or_default(),
        version: version_of(data, "version")?,
    })
}

fn check_posting_account(req: &PostingAccountCreate) -> Result<(), PeopleError> {
    posting_envelope_ok(&req.pay_group_id, &req.context_key)?;
    if !query_id_ok(req.chart_id.trim()) {
        return Err(PeopleError::Invalid("Choose the chart for this account.".into()));
    }
    if !trimmed_in(&req.code, 1, 40) || !trimmed_in(&req.name, 1, 160) {
        return Err(PeopleError::Invalid(
            "Enter an account code and name within the shown limits.".into(),
        ));
    }
    if !POSTING_ACCOUNT_CATEGORIES.contains(&req.category.trim()) {
        return Err(PeopleError::Invalid(
            "Choose asset, liability or expense for this account.".into(),
        ));
    }
    if let Some(parent) = &req.parent_id {
        if parent.trim().chars().count() > 128 {
            return Err(PeopleError::Invalid(
                "Choose a shorter parent account reference.".into(),
            ));
        }
    }
    if let Some(currency) = &req.currency {
        let currency = currency.trim();
        if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_alphabetic()) {
            return Err(PeopleError::Invalid(
                "Choose the three-letter account currency.".into(),
            ));
        }
    }
    let kind = req.control_kind.trim();
    if !matches!(kind, "none" | "bank") {
        return Err(PeopleError::Invalid("Choose the account control kind.".into()));
    }
    if kind == "bank" && req.category.trim() != "asset" {
        return Err(PeopleError::Invalid(
            "A bank account must be an asset account.".into(),
        ));
    }
    if kind == "none" && req.is_control {
        return Err(PeopleError::Invalid(
            "Use an ordinary non-control account or choose a control kind.".into(),
        ));
    }
    Ok(())
}

fn posting_account_value(req: &PostingAccountCreate) -> Value {
    let mut input = serde_json::json!({
        "chartId": req.chart_id.trim(),
        "code": req.code.trim(),
        "name": req.name.trim(),
        "category": req.category.trim(),
        "isControl": req.is_control,
        "controlKind": req.control_kind.trim(),
    });
    if let Some(parent) = &req.parent_id {
        input["parentId"] = Value::String(parent.trim().to_owned());
    }
    if let Some(currency) = &req.currency {
        input["currency"] = Value::String(currency.trim().to_uppercase());
    }
    posting_envelope(&req.pay_group_id, &req.context_key, input)
}

fn posting_account_created_of(data: &Value) -> Option<PostingAccountCreated> {
    let currency = req_str(data, "currency")?;
    let category = req_str(data, "category")?;
    let control_kind = word_of(data, "controlKind")?;
    let is_control = bool_of(data, "isControl")?;
    if !currency_ok(&currency)
        || !POSTING_ACCOUNT_CATEGORIES.contains(&category.as_str())
        || !POSTING_CONTROL_KINDS.contains(&control_kind.as_str())
        || int_of(data, "version") != Some(1)
        || (control_kind == "bank" && category != "asset")
        || (control_kind == "none" && is_control)
    {
        return None;
    }
    Some(PostingAccountCreated {
        id: id_of(data)?,
        chart_id: word_of(data, "chartId")?,
        code: req_str(data, "code")?,
        name: req_str(data, "name").filter(|value| !value.trim().is_empty())?,
        category,
        currency,
        is_control: bool_of(data, "isControl")?,
        control_kind: word_of(data, "controlKind")?,
        version: version_of(data, "version")?,
    })
}

fn check_posting_period(req: &PostingPeriodCreate) -> Result<(), PeopleError> {
    posting_envelope_ok(&req.pay_group_id, &req.context_key)?;
    if !trimmed_in(&req.name, 1, 100) {
        return Err(PeopleError::Invalid(
            "Enter a period name between 1 and 100 characters.".into(),
        ));
    }
    if !valid_date(&req.start_date) || !valid_date(&req.end_date) {
        return Err(PeopleError::Invalid("Choose the period start and end dates.".into()));
    }
    if req.end_date.as_str() < req.start_date.as_str() {
        return Err(PeopleError::Invalid(
            "The period end must be on or after its start.".into(),
        ));
    }
    Ok(())
}

fn posting_period_value(req: &PostingPeriodCreate) -> Value {
    posting_envelope(
        &req.pay_group_id,
        &req.context_key,
        serde_json::json!({
            "name": req.name.trim(),
            "startDate": req.start_date.trim(),
            "endDate": req.end_date.trim(),
        }),
    )
}

fn posting_period_created_of(data: &Value) -> Option<PostingPeriodCreated> {
    let start = date_of(data, "startDate")?;
    let end = date_of(data, "endDate")?;
    if end < start
        || word_of(data, "state").as_deref() != Some("open")
        || int_of(data, "version") != Some(0)
    {
        return None;
    }
    Some(PostingPeriodCreated {
        id: id_of(data)?,
        name: req_str(data, "name").filter(|value| !value.trim().is_empty())?,
        start_date: start,
        end_date: end,
        state: word_of(data, "state")?,
        version: minor_of(data, "version")?,
    })
}

fn valid_rate_text(value: &str) -> bool {
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    (1..=20).contains(&whole.len())
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && match fraction {
            None => true,
            Some(fraction) => {
                (1..=18).contains(&fraction.len())
                    && fraction.bytes().all(|byte| byte.is_ascii_digit())
            }
        }
}

fn check_posting_rate(req: &PostingRateCreate) -> Result<(), PeopleError> {
    posting_envelope_ok(&req.pay_group_id, &req.context_key)?;
    let currency = req.currency.trim();
    if currency.len() != 3
        || !currency.bytes().all(|byte| byte.is_ascii_uppercase())
        || currency == "USD"
    {
        return Err(PeopleError::Invalid(
            "Choose a non-USD three-letter rate currency.".into(),
        ));
    }
    if !valid_date(&req.effective_date) {
        return Err(PeopleError::Invalid("Choose the rate effective date.".into()));
    }
    if !valid_rate_text(req.currency_per_usd.trim()) {
        return Err(PeopleError::Invalid(
            "Enter the currency-per-USD rate as a plain decimal.".into(),
        ));
    }
    if req.note.trim().chars().count() > 500 {
        return Err(PeopleError::Invalid("Keep the rate note within 500 characters.".into()));
    }
    Ok(())
}

fn posting_rate_value(req: &PostingRateCreate) -> Value {
    posting_envelope(
        &req.pay_group_id,
        &req.context_key,
        serde_json::json!({
            "currency": req.currency.trim(),
            "effectiveDate": req.effective_date.trim(),
            "currencyPerUsd": req.currency_per_usd.trim(),
            "note": req.note.trim(),
        }),
    )
}

fn posting_rate_created_of(data: &Value) -> Option<PostingRateCreated> {
    if !valid_rate_text(&req_str(data, "currencyPerUsd")?) {
        return None;
    }
    Some(PostingRateCreated {
        id: id_of(data)?,
        currency: req_str(data, "currency").filter(|value| currency_ok(value))?,
        effective_date: date_of(data, "effectiveDate")?,
        currency_per_usd: req_str(data, "currencyPerUsd")?,
        confirmed_at: stamp_of(data, "confirmedAt")?,
    })
}

fn explorer_detail_of(data: &Value, want_kind: &str, want_id: &str, want_tab: &str) -> Option<ExplorerDetail> {
    let selection = data.get("selection")?;
    let tab = req_str(data, "tab")?;
    if req_str(selection, "kind").as_deref() != Some(want_kind)
        || req_str(selection, "id").as_deref() != Some(want_id)
        || !tab.eq_ignore_ascii_case(want_tab)
    {
        return None;
    }
    let mut tabs = Vec::new();
    for entry in data.get("tabs")?.as_array()? {
        let entry = entry.as_str()?;
        if entry.is_empty() || tabs.iter().any(|seen: &String| seen == entry) {
            return None;
        }
        tabs.push(entry.to_owned());
    }
    if !tabs.iter().any(|entry| entry == &tab) {
        return None;
    }
    Some(ExplorerDetail {
        kind: want_kind.to_owned(),
        id: want_id.to_owned(),
        tab,
        tabs,
    })
}

fn country_pack_formats(row: &Value) -> Option<Vec<String>> {
    let items = row.get("export_formats_json")?.as_array()?;
    if items.len() > 20 {
        return None;
    }
    let mut out = Vec::new();
    for item in items {
        let text = item.as_str()?;
        if text.chars().count() > 80 {
            return None;
        }
        out.push(text.to_owned());
    }
    Some(out)
}

fn country_pack_of(row: &Value) -> Option<CountryPack> {
    let country_code = req_str(row, "country_code")?;
    if country_code.len() != 2
        || !country_code.bytes().all(|byte| byte.is_ascii_alphabetic())
        || country_code != country_code.to_ascii_uppercase()
    {
        return None;
    }
    let version = req_str(row, "version")?;
    if !trimmed_in(&version, 1, 40) || version.trim() != version {
        return None;
    }
    let status = req_str(row, "status")?;
    if !matches!(status.as_str(), "testing" | "validated" | "active" | "superseded") {
        return None;
    }
    let effective_from = match opt_text_of(row, "effective_from")? {
        None => None,
        Some(value) if valid_date(&value) => Some(value),
        Some(_) => return None,
    };
    let effective_to = match (&effective_from, opt_text_of(row, "effective_to")?) {
        (_, None) => None,
        (Some(from), Some(value)) if valid_date(&value) && value.as_str() >= from.as_str() => {
            Some(value)
        }
        (None, Some(value)) if valid_date(&value) => Some(value),
        _ => return None,
    };
    let source_digest = match opt_text_of(row, "source_digest")? {
        None => None,
        Some(value)
            if value.len() == 64
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)) =>
        {
            Some(value)
        }
        Some(_) => return None,
    };
    let updated_at = req_str(row, "updated_at")?;
    if updated_at.trim().is_empty() {
        return None;
    }
    Some(CountryPack {
        id: id_of(row)?,
        country_code,
        version,
        status,
        effective_from,
        effective_to,
        adapter_id: opt_id_of(row, "adapter_id")?,
        source_digest,
        record_version: version_of(row, "record_version")?,
        export_formats: country_pack_formats(row)?,
        validated_by: opt_id_of(row, "validated_by")?,
        updated_at,
    })
}

fn check_country_pack_create(req: &CountryPackCreate) -> Result<(), PeopleError> {
    let country = req.country_code.trim();
    if country.chars().count() != 2 || !country.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err(PeopleError::Invalid(
            "Use a two-letter country code.".into(),
        ));
    }
    if !trimmed_in(&req.version, 1, 40) {
        return Err(PeopleError::Invalid(
            "Enter a pack version between 1 and 40 characters.".into(),
        ));
    }
    if !req.rules.is_object() {
        return Err(PeopleError::Invalid(
            "Pack rules must be a JSON object.".into(),
        ));
    }
    if req.export_formats.len() > 20
        || req
            .export_formats
            .iter()
            .any(|item| item.chars().count() > 80)
    {
        return Err(PeopleError::Invalid(
            "Use at most 20 export formats of at most 80 characters.".into(),
        ));
    }
    Ok(())
}

fn country_pack_create_value(req: &CountryPackCreate) -> Value {
    serde_json::json!({
        "countryCode": req.country_code.trim().to_ascii_uppercase(),
        "version": req.version.trim(),
        "rules": req.rules,
        "exportFormats": req.export_formats,
    })
}

fn country_pack_created_of(data: &Value, req: &CountryPackCreate) -> Option<CountryPackCreated> {
    let created = CountryPackCreated {
        id: id_of(data)?,
        country_code: req_str(data, "countryCode")?,
        version: req_str(data, "version")?,
        status: req_str(data, "status")?,
        record_version: version_of(data, "recordVersion")?,
        adapter_id: opt_id_of(data, "adapterId")?,
    };
    if created.country_code != req.country_code.trim().to_ascii_uppercase()
        || created.version != req.version.trim()
        || created.status != "testing"
        || created.record_version != 1
    {
        return None;
    }
    Some(created)
}

fn check_country_pack_transition(req: &CountryPackTransition) -> Result<(), PeopleError> {
    if !query_id_ok(req.id.trim()) {
        return Err(PeopleError::Invalid("country pack id is required".into()));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the current country pack before deciding.".into(),
        ));
    }
    if !matches!(req.status.trim(), "validated" | "active" | "superseded") {
        return Err(PeopleError::Invalid(
            "Choose validated, active or superseded for this pack.".into(),
        ));
    }
    if !trimmed_in(&req.proof, 1, 2000) {
        return Err(PeopleError::Invalid(
            "Enter proof between 1 and 2000 characters.".into(),
        ));
    }
    Ok(())
}

fn country_pack_transition_value(req: &CountryPackTransition) -> Value {
    serde_json::json!({
        "expectedVersion": req.expected_version,
        "status": req.status.trim(),
        "proof": req.proof.trim(),
    })
}

fn country_pack_transitioned_of(
    data: &Value,
    req: &CountryPackTransition,
) -> Option<CountryPackTransitioned> {
    let done = CountryPackTransitioned {
        id: id_of(data)?,
        status: req_str(data, "status")?,
        record_version: version_of(data, "recordVersion")?,
    };
    if done.id != req.id.trim()
        || done.status != req.status.trim()
        || done.record_version != req.expected_version + 1
    {
        return None;
    }
    Some(done)
}

fn holding_template_key_ok(value: &str) -> bool {
    let mut bytes = value.bytes();
    matches!(bytes.next(), Some(byte) if byte.is_ascii_lowercase())
        && (2..=61).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-')
}

fn holding_template_id180(value: &str) -> bool {
    (1..=180).contains(&value.chars().count())
}

fn holding_template_tasks_of(row: &Value, key: &str) -> Option<Vec<String>> {
    let items = row.get(key)?.as_array()?;
    if items.len() > 50 {
        return None;
    }
    let mut tasks = Vec::with_capacity(items.len());
    for item in items {
        let text = item.as_str()?.trim();
        if !(2..=300).contains(&text.chars().count()) {
            return None;
        }
        tasks.push(text.to_owned());
    }
    Some(tasks)
}

fn holding_template_bool_of(row: &Value, key: &str) -> Option<bool> {
    match row.get(key) {
        None => Some(false),
        Some(Value::Bool(value)) => Some(*value),
        _ => None,
    }
}

fn holding_template_roles_of(row: &Value, key: &str) -> Option<Option<Vec<String>>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::Array(items)) => {
            if items.len() > 100 {
                return None;
            }
            let mut roles = Vec::with_capacity(items.len());
            for item in items {
                let text = item.as_str()?;
                if !holding_template_id180(text) {
                    return None;
                }
                roles.push(text.to_owned());
            }
            Some(Some(roles))
        }
        _ => None,
    }
}

fn holding_template_field_of(row: &Value) -> Option<HoldingTemplateField> {
    let label = req_str(row, "label")?.trim().to_owned();
    if !(2..=100).contains(&label.chars().count()) {
        return None;
    }
    let help = match row.get("help") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(value)) if value.chars().count() <= 500 => value.clone(),
        _ => return None,
    };
    let target = req_str(row, "target")?;
    if !HOLDING_TEMPLATE_FIELD_TARGETS.contains(&target.as_str()) {
        return None;
    }
    let field_type = req_str(row, "type")?;
    if !HOLDING_TEMPLATE_FIELD_TYPES.contains(&field_type.as_str()) {
        return None;
    }
    let required = holding_template_bool_of(row, "required")?;
    let options = match row.get("options") {
        None => Vec::new(),
        Some(Value::Array(items)) => {
            if items.len() > 100 {
                return None;
            }
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let text = item.as_str()?.trim();
                if !(1..=100).contains(&text.chars().count()) {
                    return None;
                }
                out.push(text.to_owned());
            }
            out
        }
        _ => return None,
    };
    let archived = holding_template_bool_of(row, "archived")?;
    let owner_role = match row.get("ownerRole") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if holding_template_id180(value) => Some(value.clone()),
        _ => return None,
    };
    let read_roles = holding_template_roles_of(row, "readRoles")?;
    let write_roles = holding_template_roles_of(row, "writeRoles")?;
    let branch_override = match row.get("branchOverride") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(value)) => Some(*value),
        _ => return None,
    };
    let key = req_str(row, "key")?;
    if !holding_template_key_ok(&key) {
        return None;
    }
    if field_type.ends_with("select") {
        let mut seen = std::collections::BTreeSet::new();
        if options.is_empty() || options.iter().any(|option| !seen.insert(option.clone())) {
            return None;
        }
    }
    if let (Some(read), Some(write)) = (&read_roles, &write_roles)
        && !read.is_empty()
        && write.iter().any(|role| !read.contains(role))
    {
        return None;
    }
    Some(HoldingTemplateField {
        key,
        label,
        help,
        target,
        field_type,
        required,
        options,
        archived,
        owner_role,
        read_roles,
        write_roles,
        branch_override,
    })
}

fn holding_template_definition_of(value: &Value) -> Option<HoldingTemplateDefinition> {
    let onboarding_tasks = holding_template_tasks_of(value, "onboardingTasks")?;
    let offboarding_tasks = holding_template_tasks_of(value, "offboardingTasks")?;
    let items = value.get("attributes")?.as_array()?;
    if items.len() > 50 {
        return None;
    }
    let mut attributes = Vec::with_capacity(items.len());
    for item in items {
        attributes.push(holding_template_field_of(item)?);
    }
    let mut keys = std::collections::BTreeSet::new();
    if attributes.iter().any(|field| !keys.insert(field.key.clone())) {
        return None;
    }
    Some(HoldingTemplateDefinition {
        onboarding_tasks,
        offboarding_tasks,
        attributes,
    })
}

fn holding_template_of(row: &Value) -> Option<HoldingTemplate> {
    let name = req_str(row, "name")?.trim().to_owned();
    if !(2..=120).contains(&name.chars().count()) {
        return None;
    }
    let adopted_version = match row.get("adoptedVersion") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let version = value.as_i64()?;
            if version < 1 {
                return None;
            }
            Some(version)
        }
    };
    Some(HoldingTemplate {
        id: id_of(row)?,
        name,
        version: version_of(row, "version")?,
        definition: holding_template_definition_of(row.get("definition")?)?,
        adopted_version,
    })
}

fn holding_templates_of(holding: &Value) -> Option<HoldingTemplatesData> {
    Some(HoldingTemplatesData {
        templates: benefit_rows(holding, "templates", 1000, holding_template_of)?,
        can_publish: bool_of(holding, "canPublish")?,
        can_adopt: bool_of(holding, "canAdopt")?,
    })
}

fn holding_template_tasks_ok(tasks: &[String]) -> bool {
    tasks.len() <= 50
        && tasks
            .iter()
            .all(|task| (2..=300).contains(&task.trim().chars().count()))
}

fn holding_template_field_ok(field: &HoldingTemplateField) -> bool {
    if !holding_template_key_ok(&field.key)
        || !(2..=100).contains(&field.label.trim().chars().count())
        || field.help.chars().count() > 500
        || !HOLDING_TEMPLATE_FIELD_TARGETS.contains(&field.target.as_str())
        || !HOLDING_TEMPLATE_FIELD_TYPES.contains(&field.field_type.as_str())
        || field.options.len() > 100
        || field
            .options
            .iter()
            .any(|option| !(1..=100).contains(&option.trim().chars().count()))
        || field
            .owner_role
            .as_ref()
            .is_some_and(|role| !holding_template_id180(role))
        || field
            .read_roles
            .as_ref()
            .is_some_and(|roles| roles.len() > 100 || roles.iter().any(|role| !holding_template_id180(role)))
        || field
            .write_roles
            .as_ref()
            .is_some_and(|roles| roles.len() > 100 || roles.iter().any(|role| !holding_template_id180(role)))
    {
        return false;
    }
    if field.field_type.ends_with("select") {
        let mut seen = std::collections::BTreeSet::new();
        if field.options.is_empty()
            || field
                .options
                .iter()
                .map(|option| option.trim())
                .any(|option| !seen.insert(option.to_owned()))
        {
            return false;
        }
    }
    if let (Some(read), Some(write)) = (&field.read_roles, &field.write_roles)
        && !read.is_empty()
        && write.iter().any(|role| !read.contains(role))
    {
        return false;
    }
    true
}

fn check_holding_template_publish(req: &HoldingTemplatePublish) -> Result<(), PeopleError> {
    if let Some(id) = &req.id {
        if !holding_template_id180(id.trim()) {
            return Err(PeopleError::Invalid("template id is required".into()));
        }
        if req.expected_version < 1 {
            return Err(PeopleError::Invalid(
                "Reload the current template before publishing.".into(),
            ));
        }
    } else if req.expected_version != 0 {
        return Err(PeopleError::Invalid(
            "Reload the current template before publishing.".into(),
        ));
    }
    if !trimmed_in(&req.name, 2, 120) {
        return Err(PeopleError::Invalid(
            "Enter a template name between 2 and 120 characters.".into(),
        ));
    }
    if !trimmed_in(&req.reason, 3, 1000) {
        return Err(PeopleError::Invalid(
            "Enter a publish reason between 3 and 1000 characters.".into(),
        ));
    }
    if !holding_template_tasks_ok(&req.definition.onboarding_tasks)
        || !holding_template_tasks_ok(&req.definition.offboarding_tasks)
    {
        return Err(PeopleError::Invalid(
            "Use onboarding and offboarding tasks of 2 to 300 characters, at most 50 each.".into(),
        ));
    }
    if req.definition.attributes.len() > 50
        || req
            .definition
            .attributes
            .iter()
            .any(|field| !holding_template_field_ok(field))
    {
        return Err(PeopleError::Invalid(
            "Review the shared template fields before publishing.".into(),
        ));
    }
    let mut keys = std::collections::BTreeSet::new();
    if req
        .definition
        .attributes
        .iter()
        .any(|field| !keys.insert(field.key.clone()))
    {
        return Err(PeopleError::Invalid(
            "Review the shared template fields before publishing.".into(),
        ));
    }
    Ok(())
}

fn holding_template_field_value(field: &HoldingTemplateField) -> Value {
    serde_json::json!({
        "label": field.label.trim(),
        "help": field.help,
        "target": field.target.trim(),
        "type": field.field_type.trim(),
        "required": field.required,
        "options": field.options.iter().map(|option| option.trim()).collect::<Vec<_>>(),
        "archived": field.archived,
        "ownerRole": field.owner_role,
        "readRoles": field.read_roles,
        "writeRoles": field.write_roles,
        "branchOverride": field.branch_override,
        "key": field.key.trim(),
    })
}

fn holding_template_publish_value(req: &HoldingTemplatePublish) -> Value {
    serde_json::json!({
        "id": req.id.as_deref().map(str::trim),
        "expectedVersion": req.expected_version,
        "name": req.name.trim(),
        "definition": {
            "onboardingTasks": req.definition.onboarding_tasks.iter().map(|task| task.trim()).collect::<Vec<_>>(),
            "offboardingTasks": req.definition.offboarding_tasks.iter().map(|task| task.trim()).collect::<Vec<_>>(),
            "attributes": req.definition.attributes.iter().map(holding_template_field_value).collect::<Vec<_>>(),
        },
        "reason": req.reason.trim(),
    })
}

fn holding_template_published_of(
    data: &Value,
    req: &HoldingTemplatePublish,
) -> Option<HoldingTemplatePublished> {
    let done = HoldingTemplatePublished {
        id: id_of(data)?,
        version: version_of(data, "version")?,
    };
    if done.version != req.expected_version + 1 {
        return None;
    }
    if let Some(want) = &req.id
        && done.id != want.trim()
    {
        return None;
    }
    Some(done)
}

fn check_holding_template_preview(req: &HoldingTemplatePreview) -> Result<(), PeopleError> {
    if !holding_template_id180(req.template_id.trim()) {
        return Err(PeopleError::Invalid("template id is required".into()));
    }
    if req.revision < 1 {
        return Err(PeopleError::Invalid(
            "Reload the current template before previewing.".into(),
        ));
    }
    if !trimmed_in(&req.reason, 3, 1000) {
        return Err(PeopleError::Invalid(
            "Enter a preview reason between 3 and 1000 characters.".into(),
        ));
    }
    Ok(())
}

fn holding_template_preview_value(req: &HoldingTemplatePreview) -> Value {
    serde_json::json!({
        "templateId": req.template_id.trim(),
        "revision": req.revision,
        "reason": req.reason.trim(),
    })
}

fn check_holding_template_adopt(req: &HoldingTemplateAdopt) -> Result<(), PeopleError> {
    if !holding_template_id180(req.template_id.trim()) {
        return Err(PeopleError::Invalid("template id is required".into()));
    }
    if req.revision < 1 {
        return Err(PeopleError::Invalid(
            "Reload the current template before adopting.".into(),
        ));
    }
    if !trimmed_in(&req.reason, 3, 1000) {
        return Err(PeopleError::Invalid(
            "Enter an adopt reason between 3 and 1000 characters.".into(),
        ));
    }
    if !run_digest_ok(req.preview_token.trim()) {
        return Err(PeopleError::Invalid(
            "Preview this template again before adopting.".into(),
        ));
    }
    Ok(())
}

fn holding_template_adopt_value(req: &HoldingTemplateAdopt) -> Value {
    serde_json::json!({
        "templateId": req.template_id.trim(),
        "revision": req.revision,
        "reason": req.reason.trim(),
        "previewToken": req.preview_token.trim(),
    })
}

fn holding_template_strings_of(row: &Value, key: &str) -> Option<Vec<String>> {
    let items = row.get(key)?.as_array()?;
    if items.len() > 1000 {
        return None;
    }
    items
        .iter()
        .map(|item| item.as_str().map(str::to_owned))
        .collect()
}

fn holding_template_adopted_of(data: &Value) -> Option<HoldingTemplateAdopted> {
    let token = req_str(data, "previewToken")?;
    if !run_digest_ok(token.trim()) {
        return None;
    }
    let message = req_str(data, "message")?;
    if message.trim().is_empty() || message.trim().chars().count() > 1000 {
        return None;
    }
    Some(HoldingTemplateAdopted {
        preview_token: token.trim().to_owned(),
        onboarding_tasks: holding_template_strings_of(data, "onboardingTasks")?,
        offboarding_tasks: holding_template_strings_of(data, "offboardingTasks")?,
        attributes: holding_template_strings_of(data, "attributes")?,
        message: message.trim().to_owned(),
    })
}

fn time_id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || byte == b'-'
                || byte == b'_'
                || byte == b'.'
                || byte == b':'
        })
}

fn check_time_hours(regular: f64, overtime: f64) -> Result<(), PeopleError> {
    for hours in [regular, overtime] {
        if !hours.is_finite() || !(0.0..=24.0).contains(&hours) {
            return Err(PeopleError::Invalid(
                "Use the exact time-entry fields with valid values.".into(),
            ));
        }
    }
    let total = regular + overtime;
    if total <= 0.0 || total > 24.0 {
        return Err(PeopleError::Invalid(
            "Enter a positive total of at most 24 hours per day.".into(),
        ));
    }
    Ok(())
}

fn check_time_work(
    work_date: &str,
    note: &str,
    regular: f64,
    overtime: f64,
) -> Result<(), PeopleError> {
    if !valid_date(work_date.trim()) {
        return Err(PeopleError::Invalid(
            "Use the exact time-entry fields with valid values.".into(),
        ));
    }
    if note.chars().count() > 500 {
        return Err(PeopleError::Invalid(
            "Use the exact time-entry fields with valid values.".into(),
        ));
    }
    check_time_hours(regular, overtime)
}

fn check_time_entry_create(req: &TimeEntryCreate) -> Result<(), PeopleError> {
    if !time_id_ok(req.engagement_id.trim()) {
        return Err(PeopleError::Invalid(
            "Use the exact time-entry fields with valid values.".into(),
        ));
    }
    check_time_work(
        &req.work_date,
        &req.note,
        req.regular_hours,
        req.overtime_hours,
    )
}

fn time_entry_create_value(req: &TimeEntryCreate) -> Value {
    serde_json::json!({
        "engagementId": req.engagement_id.trim(),
        "workDate": req.work_date.trim(),
        "regularHours": req.regular_hours,
        "overtimeHours": req.overtime_hours,
        "note": req.note.trim(),
    })
}

fn check_time_entry_update(req: &TimeEntryUpdate) -> Result<(), PeopleError> {
    if !time_id_ok(req.id.trim()) {
        return Err(PeopleError::Invalid(
            "Use the exact time-entry fields with valid values.".into(),
        ));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the current time entry before saving.".into(),
        ));
    }
    if req.attachment_set_ids.len() > 20
        || req
            .attachment_set_ids
            .iter()
            .any(|item| item.trim().is_empty())
    {
        return Err(PeopleError::Invalid(
            "Use the exact time-entry fields with valid values.".into(),
        ));
    }
    check_time_work(
        &req.work_date,
        &req.note,
        req.regular_hours,
        req.overtime_hours,
    )
}

fn time_entry_update_value(req: &TimeEntryUpdate) -> Value {
    serde_json::json!({
        "workDate": req.work_date.trim(),
        "regularHours": req.regular_hours,
        "overtimeHours": req.overtime_hours,
        "note": req.note.trim(),
        "expectedVersion": req.expected_version,
        "attachmentSetIds": req
            .attachment_set_ids
            .iter()
            .map(|item| item.trim())
            .collect::<Vec<_>>(),
    })
}

fn check_time_entry_review(req: &TimeEntryReview) -> Result<(), PeopleError> {
    if !time_id_ok(req.id.trim()) {
        return Err(PeopleError::Invalid("time entry id is required".into()));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the current time entry before deciding.".into(),
        ));
    }
    if !trimmed_in(&req.reason, 3, 500) {
        return Err(PeopleError::Invalid(
            "String must contain at least 3 character(s)".into(),
        ));
    }
    Ok(())
}

fn time_entry_review_value(req: &TimeEntryReview) -> Value {
    serde_json::json!({
        "expectedVersion": req.expected_version,
        "reason": req.reason.trim(),
    })
}

fn check_time_entry_approve(req: &TimeEntryApprove) -> Result<(), PeopleError> {
    if !time_id_ok(req.id.trim()) {
        return Err(PeopleError::Invalid("time entry id is required".into()));
    }
    if req.expected_version < 1 {
        return Err(PeopleError::Invalid(
            "Reload the current time entry before deciding.".into(),
        ));
    }
    Ok(())
}

fn time_entry_commanded_of(
    data: &Value,
    want: Option<(&str, i64)>,
    want_status: &str,
) -> Option<TimeEntryCommanded> {
    let commanded = TimeEntryCommanded {
        id: id_of(data)?,
        status: req_str(data, "status")?,
        version: version_of(data, "version")?,
    };
    if commanded.status != want_status {
        return None;
    }
    if let Some((want_id, want_version)) = want {
        if commanded.id != want_id || commanded.version != want_version {
            return None;
        }
    }
    Some(commanded)
}

fn product_entry_choices_of(
    data: &Value,
    user_id: Option<&str>,
) -> Result<Vec<ProductEntryChoice>, PeopleError> {
    let malformed = || PeopleError::Unavailable("malformed product entry choices".into());
    if user_id.is_some_and(|expected| {
        data.get("user")
            .and_then(|user| user.get("id"))
            .and_then(Value::as_str)
            != Some(expected)
    }) {
        return Err(PeopleError::Unavailable(
            "product entry user mismatch".into(),
        ));
    }
    let rows = data
        .get("workspaces")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if rows.len() > 1000 {
        return Err(malformed());
    }
    let mut choices = Vec::new();
    for row in rows {
        let product_id = req_str(row, "productId").ok_or_else(malformed)?;
        if product_id != "people" {
            continue;
        }
        choices.push(ProductEntryChoice {
            product_id,
            href: req_str(row, "key").ok_or_else(malformed)?,
            holding_slug: row
                .get("scope")
                .and_then(|scope| scope.get("holdingSlug"))
                .and_then(Value::as_str)
                .ok_or_else(malformed)?
                .to_owned(),
        });
    }
    Ok(choices)
}

impl<T: Transport + Send + Sync> PeoplePort for HttpPeoplePort<T> {
    fn scope_stamp(&self) -> String {
        let headers = self.send_headers();
        let base = if self.context.is_none() {
            let mut stamp = String::new();
            stamp.push_str(&self.slug.len().to_string());
            stamp.push(':');
            stamp.push_str(&self.slug);
            stamp.push(';');
            for name in CTX_HEADERS
                .iter()
                .chain(std::iter::once(&"x-erpx-context-user"))
            {
                match headers
                    .iter()
                    .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
                    .map(|(_, value)| value.as_str())
                {
                    Some(value) => {
                        stamp.push_str(&value.len().to_string());
                        stamp.push(':');
                        stamp.push_str(value);
                        stamp.push(';');
                    }
                    None => stamp.push_str("-;"),
                }
            }
            stamp
        } else {
            format!(
                "{}\u{1f}{}",
                self.slug,
                ContextIdentity::stamp_with_user(&self.context, self.context_user.as_deref())
            )
        };
        ContextIdentity::stamp_with_selector(&base, &headers)
    }

    fn product_entry_choices<'a>(&'a self) -> Fut<'a, Vec<ProductEntryChoice>> {
        Box::pin(async move {
            let reply = self.get_product_entry()?;
            let data = data_of(&reply.body)?;
            product_entry_choices_of(&data, self.context_user.as_deref())
        })
    }

    fn account_continue_href<'a>(
        &'a self,
        req: &'a AccountContinueRequest,
    ) -> Fut<'a, String> {
        Box::pin(async move { account_continue_href(req) })
    }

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
            let Some(raw) = self.person_raw(id)? else {
                return Ok(None);
            };
            let person = person_detail_of(&raw)
                .ok_or_else(|| PeopleError::Unavailable("malformed person".into()))?;
            if person.id != id {
                return Err(PeopleError::Unavailable("person id mismatch".into()));
            }
            Ok(Some(person))
        })
    }

    fn get_person_profile<'a>(&'a self, person_id: &'a str) -> Fut<'a, PersonProfile> {
        Box::pin(async move {
            let Some(raw) = self.person_raw(person_id)? else {
                return Err(PeopleError::NotFound);
            };
            if id_of(&raw).as_deref() != Some(person_id) {
                return Err(PeopleError::Unavailable("person id mismatch".into()));
            }
            let engagement_id = req_str(&raw, "engagement_id")
                .filter(|value| query_id_ok(value))
                .ok_or_else(|| PeopleError::Unavailable("missing engagement".into()))?;
            let archived = req_str(&raw, "status").as_deref() == Some("archived")
                || req_str(&raw, "engagement_status").as_deref() == Some("ended");
            let mut suffix =
                format!("/people/explorer-detail?kind=person&id={engagement_id}&tab=Profile");
            if archived {
                suffix.push_str("&archived=true");
            }
            let Some(reply) = self.get_opt(&suffix, &["EXPLORER_ITEM_NOT_FOUND"])? else {
                return Err(PeopleError::NotFound);
            };
            let data = data_of(&reply.body)?;
            person_profile_of(&data, person_id, &engagement_id)
                .ok_or_else(|| PeopleError::Unavailable("malformed person profile".into()))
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
            let entry = match run_of(raw) {
                Some(entry) if entry.net_minor.is_some() => entry,
                Some(mut entry) => {
                    if let Some(net) = batch_net_of(&data, id, &entry.currency) {
                        entry.net_minor = Some(net);
                    }
                    entry
                }
                None => {
                    let currency = req_str(raw, "currency")
                        .ok_or_else(|| PeopleError::Unavailable("malformed run".into()))?;
                    let net = batch_net_of(&data, id, &currency)
                        .ok_or_else(|| PeopleError::Unavailable("malformed run".into()))?;
                    let Some(object) = raw.as_object() else {
                        return Err(PeopleError::Unavailable("malformed run".into()));
                    };
                    let mut patched = object.clone();
                    patched.insert("net_payable_minor".to_owned(), Value::Number(net.into()));
                    run_of(&Value::Object(patched))
                        .ok_or_else(|| PeopleError::Unavailable("malformed run".into()))?
                }
            };
            if entry.id != id {
                return Err(PeopleError::Unavailable("run id mismatch".into()));
            }
            let company = self.context.as_ref().map(|context| context.company());
            if !run_ctx_ok(&reply.body, raw, company, false) {
                return Err(PeopleError::Unavailable("run context mismatch".into()));
            }
            Ok(Some(entry))
        })
    }

    fn get_leave_summary<'a>(&'a self) -> Fut<'a, LeaveSummary> {
        Box::pin(async move {
            let reply = self.get("/leave/summary")?;
            let data = data_of(&reply.body)?;
            leave_summary_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed leave summary".into()))
        })
    }

    fn preview_leave<'a>(&'a self, req: &'a LeavePreviewRequest) -> Fut<'a, LeavePreview> {
        Box::pin(async move {
            check_leave_dates(
                &req.leave_type_id,
                &req.start_date,
                &req.end_date,
                &req.start_segment,
                &req.end_segment,
            )?;
            let body = serde_json::json!({
                "leaveTypeId": req.leave_type_id,
                "startDate": req.start_date,
                "endDate": req.end_date,
                "startSegment": req.start_segment,
                "endSegment": req.end_segment,
            })
            .to_string();
            let reply = self.post("/leave-requests/preview", &body, None)?;
            let data = data_of(&reply.body)?;
            leave_preview_of(&data, req)
                .ok_or_else(|| PeopleError::Unavailable("malformed leave preview".into()))
        })
    }

    fn create_leave<'a>(&'a self, req: &'a LeaveCreate, key: &'a str) -> Fut<'a, LeaveCreated> {
        Box::pin(async move {
            check_leave_dates(
                &req.leave_type_id,
                &req.start_date,
                &req.end_date,
                &req.start_segment,
                &req.end_segment,
            )?;
            if !(1..=365).contains(&req.days) {
                return Err(PeopleError::Invalid("Use a valid day count.".into()));
            }
            if !req.calculated_units.is_finite()
                || req.calculated_units <= 0.0
                || req.calculated_units > 365.0
            {
                return Err(PeopleError::Invalid("Use a valid day count.".into()));
            }
            if req.policy_version_id.trim().is_empty() || req.policy_version_id.len() > 180 {
                return Err(PeopleError::Invalid(
                    "Review the calculation before sending.".into(),
                ));
            }
            if !req.evidence.is_object() {
                return Err(PeopleError::Invalid(
                    "Review the calculation before sending.".into(),
                ));
            }
            if req.handover_note.chars().count() > 2048 {
                return Err(PeopleError::Invalid("Handover note is too long.".into()));
            }
            let body = serde_json::json!({
                "leaveTypeId": req.leave_type_id,
                "startDate": req.start_date,
                "endDate": req.end_date,
                "startSegment": req.start_segment,
                "endSegment": req.end_segment,
                "handoverNote": req.handover_note,
                "days": req.days,
                "calculatedUnits": req.calculated_units,
                "policyVersionId": req.policy_version_id,
                "evidencePolicy": req.evidence,
                "submit": req.submit,
                "saveOnly": !req.submit,
            })
            .to_string();
            let reply = self.post("/leave-requests", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let want_id = format!("leave-{key}");
            let want_state = if req.submit {
                "pending_approval"
            } else {
                "draft"
            };
            let Some((state, cancellation_state)) = leave_write_of(&data, &want_id, 1) else {
                return Err(PeopleError::Unavailable("malformed leave result".into()));
            };
            if state != want_state || cancellation_state.is_some() {
                return Err(PeopleError::Unavailable("malformed leave result".into()));
            }
            Ok(LeaveCreated {
                id: want_id,
                state,
                version: 1,
            })
        })
    }

    fn get_leave<'a>(&'a self, id: &'a str) -> Fut<'a, LeaveDetail> {
        Box::pin(async move {
            if !query_id_ok(id) {
                return Err(PeopleError::Invalid("leave id is required".into()));
            }
            let suffix = format!("/leave-requests/{}", escape(id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            leave_detail_of(&data, id)
                .ok_or_else(|| PeopleError::Unavailable("malformed leave detail".into()))
        })
    }

    fn cancel_leave<'a>(&'a self, req: &'a LeaveCancel, key: &'a str) -> Fut<'a, LeaveCancelled> {
        Box::pin(async move {
            if !query_id_ok(&req.id) {
                return Err(PeopleError::Invalid("leave id is required".into()));
            }
            if req.expected_version < 1 {
                return Err(PeopleError::Invalid(
                    "Reload this request before cancelling.".into(),
                ));
            }
            if req.reason.encode_utf16().count() > 2048 {
                return Err(PeopleError::Invalid("Reason is too long.".into()));
            }
            let body = serde_json::json!({
                "action": "cancel",
                "expectedVersion": req.expected_version,
                "note": req.reason,
            })
            .to_string();
            let suffix = format!("/leave-requests/{}/transition", escape(&req.id));
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let Some((state, cancellation_state)) =
                leave_write_of(&data, &req.id, req.expected_version + 1)
            else {
                return Err(PeopleError::Unavailable("malformed cancel result".into()));
            };
            let paired = (state == "approved"
                && cancellation_state.as_deref() == Some("pending_review"))
                || (state == "cancelled" && cancellation_state.is_none());
            if !paired {
                return Err(PeopleError::Unavailable("malformed cancel result".into()));
            }
            Ok(LeaveCancelled {
                id: req.id.clone(),
                state,
                cancellation_state,
                version: req.expected_version + 1,
            })
        })
    }

    fn decide_leave<'a>(&'a self, req: &'a LeaveCommand, key: &'a str) -> Fut<'a, LeaveCommanded> {
        Box::pin(async move {
            if !query_id_ok(&req.id) {
                return Err(PeopleError::Invalid("leave id is required".into()));
            }
            if !LEAVE_DECIDE_ACTIONS.contains(&req.action.as_str()) {
                return Err(PeopleError::Invalid("Choose a valid action.".into()));
            }
            if req.expected_version < 1 {
                return Err(PeopleError::Invalid(
                    "Reload this request before acting.".into(),
                ));
            }
            if req.note.encode_utf16().count() > 2048 {
                return Err(PeopleError::Invalid("Note is too long.".into()));
            }
            let (suffix, body) = match req.action.as_str() {
                "approve" | "override_approve" => (
                    format!("/leave-requests/{}/approve", escape(&req.id)),
                    serde_json::json!({
                        "expectedVersion": req.expected_version,
                        "note": req.note,
                        "override": req.action == "override_approve",
                    })
                    .to_string(),
                ),
                "reject" | "override_reject" => (
                    format!("/leave-requests/{}/transition", escape(&req.id)),
                    serde_json::json!({
                        "action": "reject",
                        "expectedVersion": req.expected_version,
                        "note": req.note,
                        "override": req.action == "override_reject",
                    })
                    .to_string(),
                ),
                "approve_cancellation" | "reject_cancellation" => (
                    format!("/leave-requests/{}/cancellation-review", escape(&req.id)),
                    serde_json::json!({
                        "decision": if req.action == "approve_cancellation" {
                            "approve"
                        } else {
                            "reject"
                        },
                        "expectedVersion": req.expected_version,
                        "note": req.note,
                    })
                    .to_string(),
                ),
                _ => {
                    return Err(PeopleError::Invalid("Choose a valid action.".into()));
                }
            };
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let Some((state, cancellation_state)) =
                leave_write_of(&data, &req.id, req.expected_version + 1)
            else {
                return Err(PeopleError::Unavailable("malformed decision result".into()));
            };
            let paired = match req.action.as_str() {
                "approve" | "override_approve" => {
                    cancellation_state.is_none()
                        && matches!(state.as_str(), "approved" | "pending_approval")
                }
                "reject" | "override_reject" => {
                    cancellation_state.is_none() && state == "rejected"
                }
                "approve_cancellation" => matches!(
                    (state.as_str(), cancellation_state.as_deref()),
                    ("cancelled", Some("approved")) | ("approved", Some("pending_review"))
                ),
                "reject_cancellation" => {
                    state == "approved" && cancellation_state.as_deref() == Some("rejected")
                }
                _ => false,
            };
            if !paired {
                return Err(PeopleError::Unavailable("malformed decision result".into()));
            }
            Ok(LeaveCommanded {
                id: req.id.clone(),
                state,
                cancellation_state,
                version: req.expected_version + 1,
            })
        })
    }

    fn submit_leave<'a>(
        &'a self,
        req: &'a LeaveSubmit,
        key: &'a str,
    ) -> Fut<'a, LeaveCommanded> {
        Box::pin(async move {
            if !query_id_ok(&req.id) {
                return Err(PeopleError::Invalid("leave id is required".into()));
            }
            if req.expected_version < 1 {
                return Err(PeopleError::Invalid(
                    "Reload this request before submitting.".into(),
                ));
            }
            if !valid_date(&req.start_date) {
                return Err(PeopleError::Invalid("Use valid leave dates.".into()));
            }
            if let Some(end) = &req.end_date {
                if !valid_date(end) || end < &req.start_date {
                    return Err(PeopleError::Invalid("Use valid leave dates.".into()));
                }
            }
            if !(1..=365).contains(&req.days) {
                return Err(PeopleError::Invalid("Use a valid day count.".into()));
            }
            if let Some(units) = req.calculated_units {
                if !units.is_finite() || units <= 0.0 || units > 365.0 {
                    return Err(PeopleError::Invalid("Use a valid day count.".into()));
                }
            }
            if req.handover_note.encode_utf16().count() > 2048 {
                return Err(PeopleError::Invalid("Handover note is too long.".into()));
            }
            let mut value = serde_json::json!({
                "startDate": req.start_date,
                "days": req.days,
                "handoverNote": req.handover_note,
                "expectedVersion": req.expected_version,
                "saveOnly": false,
            });
            if let Some(end) = &req.end_date {
                value["endDate"] = serde_json::json!(end);
            }
            if let Some(units) = req.calculated_units {
                value["calculatedUnits"] = serde_json::json!(units);
            }
            let body = value.to_string();
            let suffix = format!("/leave-requests/{}", escape(&req.id));
            let reply = self.patch(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let Some((state, cancellation_state)) =
                leave_write_of(&data, &req.id, req.expected_version + 1)
            else {
                return Err(PeopleError::Unavailable("malformed submit result".into()));
            };
            if state != "pending_approval" || cancellation_state.is_some() {
                return Err(PeopleError::Unavailable("malformed submit result".into()));
            }
            Ok(LeaveCommanded {
                id: req.id.clone(),
                state,
                cancellation_state,
                version: req.expected_version + 1,
            })
        })
    }

    fn get_leave_admin<'a>(&'a self) -> Fut<'a, LeaveAdminData> {
        Box::pin(async move {
            let reply = self.get("/leave/admin")?;
            let data = data_of(&reply.body)?;
            leave_admin_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed leave administration".into()))
        })
    }

    fn create_leave_calendar<'a>(
        &'a self,
        req: &'a LeaveCalendarCreate,
        key: &'a str,
    ) -> Fut<'a, LeaveAdminCreated> {
        Box::pin(async move {
            check_leave_calendar_create(req)?;
            let body = leave_calendar_create_value(req).to_string();
            let reply = self.post("/leave/admin", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            leave_admin_created_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed leave calendar result".into()))
        })
    }

    fn create_leave_holiday<'a>(
        &'a self,
        req: &'a LeaveHolidayCreate,
        key: &'a str,
    ) -> Fut<'a, LeaveAdminCreated> {
        Box::pin(async move {
            check_leave_holiday_create(req)?;
            let body = leave_holiday_create_value(req).to_string();
            let reply = self.post("/leave/admin", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            leave_admin_created_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed leave holiday result".into()))
        })
    }

    fn get_leave_settings<'a>(&'a self) -> Fut<'a, LeaveSettingsData> {
        Box::pin(async move {
            let reply = self.get("/people/hr-settings?topic=leave")?;
            let data = data_of(&reply.body)?;
            leave_settings_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed leave settings".into()))
        })
    }

    fn create_leave_type<'a>(
        &'a self,
        req: &'a LeaveTypeCreate,
        key: &'a str,
    ) -> Fut<'a, LeaveAdminCreated> {
        Box::pin(async move {
            check_leave_type_create(req)?;
            let body = leave_type_create_value(req).to_string();
            let reply = self.post("/leave/admin", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            leave_admin_created_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed leave type result".into()))
        })
    }

    fn create_leave_policy<'a>(
        &'a self,
        req: &'a LeavePolicyCreate,
        key: &'a str,
    ) -> Fut<'a, LeaveAdminCreated> {
        Box::pin(async move {
            check_leave_policy_create(req)?;
            let body = leave_policy_create_value(req).to_string();
            let reply = self.post("/leave/admin", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            leave_admin_created_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed leave policy result".into()))
        })
    }

    fn assign_leave_policy<'a>(
        &'a self,
        req: &'a LeaveAssignmentCreate,
        key: &'a str,
    ) -> Fut<'a, LeaveAdminCreated> {
        Box::pin(async move {
            check_leave_assignment_create(req)?;
            let body = leave_assignment_create_value(req).to_string();
            let reply = self.post("/leave/admin", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            leave_admin_created_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed leave assignment result".into()))
        })
    }

    fn end_leave_assignment<'a>(
        &'a self,
        req: &'a LeaveAssignmentEnd,
        key: &'a str,
    ) -> Fut<'a, LeaveAdminCreated> {
        Box::pin(async move {
            check_leave_assignment_end(req)?;
            let body = leave_assignment_end_value(req).to_string();
            let reply = self.post("/leave/admin", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            leave_admin_created_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed leave assignment end result".into()))
        })
    }

    fn record_leave_adjustment<'a>(
        &'a self,
        req: &'a LeaveAdjustmentCreate,
        key: &'a str,
    ) -> Fut<'a, LeaveAdminCreated> {
        Box::pin(async move {
            check_leave_adjustment_create(req)?;
            let body = leave_adjustment_create_value(req).to_string();
            let reply = self.post("/leave/admin", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            leave_admin_created_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed leave adjustment result".into()))
        })
    }

    fn list_overtime<'a>(&'a self) -> Fut<'a, OvertimePage> {
        Box::pin(async move {
            let reply = self.get("/overtime-requests")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "overtime")?
                .iter()
                .map(|row| {
                    overtime_item_of(row)
                        .ok_or_else(|| PeopleError::Unavailable("malformed overtime row".into()))
                })
                .collect::<Result<Vec<OvertimeItem>, PeopleError>>()?;
            Ok(OvertimePage { items })
        })
    }

    fn get_overtime<'a>(&'a self, id: &'a str) -> Fut<'a, OvertimeItem> {
        Box::pin(async move {
            if !query_id_ok(id) {
                return Err(PeopleError::Invalid("overtime id is required".into()));
            }
            let suffix = format!("/overtime-requests/{}", escape(id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let item = overtime_item_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed overtime detail".into()))?;
            if item.id != id {
                return Err(PeopleError::Unavailable("overtime id mismatch".into()));
            }
            Ok(item)
        })
    }

    fn preview_overtime<'a>(&'a self, req: &'a OvertimePreviewRequest) -> Fut<'a, OvertimePreview> {
        Box::pin(async move {
            check_overtime_details(&req.details)?;
            if let Some(exclude) = &req.id {
                if !query_id_ok(exclude) {
                    return Err(PeopleError::Invalid("overtime id is required".into()));
                }
            }
            let mut value = serde_json::from_str::<Value>(&overtime_body(&req.details))
                .map_err(|error| PeopleError::Unavailable(error.to_string()))?;
            value["actual"] = Value::Bool(req.actual);
            value["id"] = match &req.id {
                Some(exclude) => Value::String(exclude.clone()),
                None => Value::Null,
            };
            let reply = self.post("/overtime-requests/preview", &value.to_string(), None)?;
            let data = data_of(&reply.body)?;
            overtime_preview_of(&data, req)
                .ok_or_else(|| PeopleError::Unavailable("malformed overtime preview".into()))
        })
    }

    fn create_overtime<'a>(
        &'a self,
        details: &'a OvertimeDetails,
        key: &'a str,
    ) -> Fut<'a, OvertimeCreated> {
        Box::pin(async move {
            check_overtime_details(details)?;
            let reply = self.post("/overtime-requests", &overtime_body(details), Some(key))?;
            let data = data_of(&reply.body)?;
            let created = OvertimeCreated {
                id: req_str(&data, "id").unwrap_or_default(),
                state: req_str(&data, "state").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
            };
            if created.id.trim().is_empty()
                || created.state.trim().is_empty()
                || created.version < 1
            {
                return Err(PeopleError::Unavailable("malformed overtime result".into()));
            }
            Ok(created)
        })
    }

    fn command_overtime<'a>(
        &'a self,
        req: &'a OvertimeCommand,
        key: &'a str,
    ) -> Fut<'a, OvertimeCommanded> {
        Box::pin(async move {
            if !query_id_ok(&req.id) {
                return Err(PeopleError::Invalid("overtime id is required".into()));
            }
            if !OVERTIME_ACTIONS.contains(&req.action.as_str()) {
                return Err(PeopleError::Invalid("Choose a valid action.".into()));
            }
            if req.expected_version < 1 {
                return Err(PeopleError::Invalid(
                    "Reload this request before acting.".into(),
                ));
            }
            if req.note.trim().len() > 2048 {
                return Err(PeopleError::Invalid("Note is too long.".into()));
            }
            if let Some(details) = &req.details {
                check_overtime_details(details)?;
            }
            let mut value = serde_json::json!({
                "action": req.action,
                "expectedVersion": req.expected_version,
                "note": req.note,
                "override": req.override_decision,
            });
            if let Some(details) = &req.details {
                value["details"] =
                    serde_json::from_str(&overtime_body(details)).unwrap_or(Value::Null);
            }
            let suffix = format!("/overtime-requests/{}", escape(&req.id));
            let reply = self.post(&suffix, &value.to_string(), Some(key))?;
            let data = data_of(&reply.body)?;
            let commanded = OvertimeCommanded {
                id: req_str(&data, "id").unwrap_or_default(),
                state: req_str(&data, "state").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
            };
            if commanded.id != req.id
                || commanded.state.trim().is_empty()
                || commanded.version != req.expected_version + 1
            {
                return Err(PeopleError::Unavailable("malformed overtime result".into()));
            }
            Ok(commanded)
        })
    }

    fn list_payslips<'a>(&'a self) -> Fut<'a, PayslipPage> {
        Box::pin(async move {
            let reply = self.get("/people/payroll/payslips")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "payslips")?
                .iter()
                .map(|row| {
                    payslip_item_of(row)
                        .ok_or_else(|| PeopleError::Unavailable("malformed payslip row".into()))
                })
                .collect::<Result<Vec<PayslipItem>, PeopleError>>()?;
            Ok(PayslipPage { items })
        })
    }

    fn list_run_payslips<'a>(&'a self, run_id: &'a str) -> Fut<'a, PayslipPage> {
        Box::pin(async move {
            if !query_id_ok(run_id) {
                return Err(PeopleError::Invalid("payroll run id is required".into()));
            }
            let suffix = format!("/people/payroll/runs/{}/payslips", escape(run_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "payslips")?
                .iter()
                .map(|row| {
                    payslip_item_of(row)
                        .ok_or_else(|| PeopleError::Unavailable("malformed payslip row".into()))
                })
                .collect::<Result<Vec<PayslipItem>, PeopleError>>()?;
            if items.iter().any(|item| item.run_id != run_id) {
                return Err(PeopleError::Unavailable("malformed payslip row".into()));
            }
            Ok(PayslipPage { items })
        })
    }

    fn get_payslip<'a>(&'a self, id: &'a str) -> Fut<'a, PayslipDetail> {
        Box::pin(async move {
            if !query_id_ok(id) {
                return Err(PeopleError::Invalid("payslip id is required".into()));
            }
            let suffix = format!("/people/payroll/payslips/{}", escape(id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let company = self.context.as_ref().map(|context| context.company());
            payslip_detail_of(&data, id, company)
                .ok_or_else(|| PeopleError::Unavailable("malformed payslip detail".into()))
        })
    }

    fn get_payslip_export<'a>(&'a self, id: &'a str) -> Fut<'a, String> {
        Box::pin(async move {
            if !query_id_ok(id) {
                return Err(PeopleError::Invalid("payslip id is required".into()));
            }
            let suffix = format!("/people/payroll/payslips/{}/export", escape(id));
            let reply = self.get(&suffix)?;
            if reply.body.len() > 1_000_000 {
                return Err(PeopleError::Unavailable("malformed payslip export".into()));
            }
            let head: String = reply
                .body
                .trim_start()
                .chars()
                .take(15)
                .collect::<String>()
                .to_lowercase();
            if !head.starts_with("<!doctype") && !head.starts_with("<html") {
                return Err(PeopleError::Unavailable("malformed payslip export".into()));
            }
            Ok(reply.body)
        })
    }

    fn get_benefits<'a>(&'a self, personal: bool) -> Fut<'a, BenefitWorkspace> {
        Box::pin(async move {
            let extra: Vec<(String, String)> = if personal {
                vec![("x-erpx-benefits-personal".to_owned(), "1".to_owned())]
            } else {
                Vec::new()
            };
            let reply = self.get_with("/benefits", &extra)?;
            let data = data_of(&reply.body)?;
            let company = self.context.as_ref().map(|context| context.company());
            benefit_workspace_of(&data, company, self.context_user.as_deref())
                .ok_or_else(|| PeopleError::Unavailable("malformed benefits workspace".into()))
        })
    }

    fn get_benefit_detail<'a>(&'a self, id: &'a str) -> Fut<'a, BenefitDetail> {
        Box::pin(async move {
            if !query_id_ok(id) {
                return Err(PeopleError::Invalid("benefit id is required".into()));
            }
            let suffix = format!("/benefits/{}", escape(id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let company = self.context.as_ref().map(|context| context.company());
            benefit_detail_of(&data, id, company, self.context_user.as_deref())
                .ok_or_else(|| PeopleError::Unavailable("malformed benefit detail".into()))
        })
    }

    fn create_run<'a>(&'a self, req: &'a RunCreate, key: &'a str) -> Fut<'a, RunCreated> {
        Box::pin(async move {
            check_run_create(req)?;
            let body = serde_json::json!({
                "payGroupId": req.pay_group_id,
                "countryPackId": req.country_pack_id,
                "periodStart": req.period_start,
                "periodEnd": req.period_end,
                "payDate": req.pay_date,
                "currency": req.currency,
                "mode": req.mode,
            })
            .to_string();
            let reply = self.post("/people/payroll/runs", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let created = RunCreated {
                id: req_str(&data, "id").unwrap_or_default(),
                status: req_str(&data, "status").unwrap_or_default(),
                mode: req_str(&data, "mode").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
            };
            if created.id.trim().is_empty()
                || created.status != "calculating"
                || created.mode != req.mode
                || created.version != 1
            {
                return Err(PeopleError::Unavailable(
                    "malformed payroll run result".into(),
                ));
            }
            Ok(created)
        })
    }

    fn approve_run<'a>(&'a self, req: &'a RunApprove, key: &'a str) -> Fut<'a, RunApproved> {
        Box::pin(async move {
            if !query_id_ok(&req.id) {
                return Err(PeopleError::Invalid("payroll run id is required".into()));
            }
            if req.expected_version < 1 {
                return Err(PeopleError::Invalid(
                    "Reload the payroll run before approving it.".into(),
                ));
            }
            let body = serde_json::json!({
                "expectedVersion": req.expected_version,
            })
            .to_string();
            let suffix = format!("/people/payroll/runs/{}/approve", escape(&req.id));
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let approved = RunApproved {
                id: req_str(&data, "id").unwrap_or_default(),
                status: req_str(&data, "status").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
            };
            if approved.id != req.id
                || approved.status != "approved"
                || approved.version != req.expected_version + 1
            {
                return Err(PeopleError::Unavailable(
                    "malformed payroll approval result".into(),
                ));
            }
            Ok(approved)
        })
    }

    fn get_run_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<RunDetail>> {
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
            let mut entry = run_detail_of(raw)
                .ok_or_else(|| PeopleError::Unavailable("malformed run".into()))?;
            if entry.id != id {
                return Err(PeopleError::Unavailable("run id mismatch".into()));
            }
            let company = self.context.as_ref().map(|context| context.company());
            if !run_ctx_ok(&reply.body, raw, company, false) {
                return Err(PeopleError::Unavailable("run context mismatch".into()));
            }
            if entry.net_minor.is_none() {
                let currency = req_str(raw, "currency").unwrap_or_default();
                if let Some(net) = batch_net_of(&data, id, &currency) {
                    entry.net_minor = Some(net);
                }
            }
            Ok(Some(entry))
        })
    }

    fn get_run_readiness<'a>(&'a self, id: &'a str) -> Fut<'a, Option<RunReadiness>> {
        Box::pin(async move {
            self.check_record(id, "payroll run id is required")?;
            let suffix = format!("/people/payroll/runs/{}/readiness", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["PAYROLL_RUN_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let readiness = run_readiness_of(&data).ok_or_else(|| {
                PeopleError::Unavailable("malformed payroll readiness".into())
            })?;
            if readiness.run_id != id {
                return Err(PeopleError::Unavailable(
                    "readiness run id mismatch".into(),
                ));
            }
            Ok(Some(readiness))
        })
    }

    fn calculate_run<'a>(&'a self, req: &'a RunCalculate, key: &'a str) -> Fut<'a, RunCalculated> {
        Box::pin(async move {
            check_run_calculate(req)?;
            let suffix = format!("/people/payroll/runs/{}/calculate", escape(&req.id));
            let reply = self.post(&suffix, "{}", Some(key))?;
            let data = data_of(&reply.body)?;
            let totals = data
                .get("totals")
                .ok_or_else(|| PeopleError::Unavailable("malformed payroll calculation result".into()))?;
            let calculated = RunCalculated {
                id: req_str(&data, "id").unwrap_or_default(),
                status: req_str(&data, "status").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
                gross_minor: totals.get("gross").and_then(Value::as_i64).unwrap_or(0),
                deductions_minor: totals.get("deductions").and_then(Value::as_i64).unwrap_or(0),
                employer_minor: totals.get("employer").and_then(Value::as_i64).unwrap_or(0),
                net_minor: totals.get("net").and_then(Value::as_i64).unwrap_or(0),
                headcount: totals.get("headcount").and_then(Value::as_i64).unwrap_or(0),
            };
            if calculated.id != req.id
                || calculated.status != "preview"
                || calculated.version < 1
                || totals.get("gross").and_then(Value::as_i64).is_none()
                || totals.get("deductions").and_then(Value::as_i64).is_none()
                || totals.get("employer").and_then(Value::as_i64).is_none()
                || totals.get("net").and_then(Value::as_i64).is_none()
                || totals.get("headcount").and_then(Value::as_i64).is_none()
            {
                return Err(PeopleError::Unavailable(
                    "malformed payroll calculation result".into(),
                ));
            }
            Ok(calculated)
        })
    }

    fn submit_run_review<'a>(
        &'a self,
        req: &'a RunSubmitReview,
        key: &'a str,
    ) -> Fut<'a, RunSubmitted> {
        Box::pin(async move {
            check_run_submit_review(req)?;
            let body = serde_json::json!({
                "expectedVersion": req.expected_version,
                "inputDigest": req.input_digest,
            })
            .to_string();
            let suffix = format!("/people/payroll/runs/{}/submit-review", escape(&req.id));
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let submitted = RunSubmitted {
                id: req_str(&data, "id").unwrap_or_default(),
                status: req_str(&data, "status").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
                submitted_by: req_str(&data, "submittedBy").unwrap_or_default(),
                input_digest: req_str(&data, "inputDigest").unwrap_or_default(),
            };
            if submitted.id != req.id
                || submitted.status != "in_review"
                || submitted.version != req.expected_version + 1
                || submitted.submitted_by.trim().is_empty()
                || submitted.input_digest != req.input_digest
            {
                return Err(PeopleError::Unavailable(
                    "malformed payroll submit result".into(),
                ));
            }
            Ok(submitted)
        })
    }

    fn cancel_run<'a>(&'a self, req: &'a RunCancel, key: &'a str) -> Fut<'a, RunCancelled> {
        Box::pin(async move {
            check_run_cancel(req)?;
            let body = serde_json::json!({
                "expectedVersion": req.expected_version,
                "reason": req.reason,
            })
            .to_string();
            let suffix = format!("/people/payroll/runs/{}/cancel", escape(&req.id));
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let cancelled = RunCancelled {
                id: req_str(&data, "id").unwrap_or_default(),
                status: req_str(&data, "status").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
                cancellation_id: req_str(&data, "cancellationId").unwrap_or_default(),
            };
            if cancelled.id != req.id
                || cancelled.status != "cancelled"
                || cancelled.version != req.expected_version + 1
                || cancelled.cancellation_id.trim().is_empty()
            {
                return Err(PeopleError::Unavailable(
                    "malformed payroll cancellation result".into(),
                ));
            }
            Ok(cancelled)
        })
    }

    fn post_run<'a>(&'a self, req: &'a RunPost, key: &'a str) -> Fut<'a, RunPosted> {
        Box::pin(async move {
            check_run_post(req)?;
            let mut body = serde_json::json!({
                "expectedVersion": req.expected_version,
            });
            if let Some(entry_date) = &req.entry_date {
                body["entryDate"] = Value::String(entry_date.clone());
            }
            let suffix = format!("/people/payroll/runs/{}/post", escape(&req.id));
            let reply = self.post(&suffix, &body.to_string(), Some(key))?;
            let data = data_of(&reply.body)?;
            let posted = RunPosted {
                id: req_str(&data, "id").unwrap_or_default(),
                status: req_str(&data, "status").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
                journal_id: req_str(&data, "journalId").unwrap_or_default(),
                net_payable_minor: data
                    .get("netPayableMinor")
                    .and_then(Value::as_i64)
                    .unwrap_or(0),
            };
            if posted.id != req.id
                || posted.status != "posted"
                || posted.version != req.expected_version + 1
                || posted.journal_id.trim().is_empty()
                || data.get("netPayableMinor").and_then(Value::as_i64).is_none()
            {
                return Err(PeopleError::Unavailable(
                    "malformed payroll posting result".into(),
                ));
            }
            Ok(posted)
        })
    }

    fn get_run_corrections<'a>(&'a self, run_id: &'a str) -> Fut<'a, RunCorrectionView> {
        Box::pin(async move {
            if !query_id_ok(run_id) {
                return Err(PeopleError::Invalid("payroll run id is required".into()));
            }
            let suffix = format!("/people/payroll/runs/{}", escape(run_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let (actor_id, permissions, branch_id, department_id) =
                payment_context_of(&reply.body)
                    .ok_or_else(|| PeopleError::Unavailable("malformed payroll corrections".into()))?;
            correction_view_of(&data, run_id, actor_id, permissions, branch_id, department_id)
                .ok_or_else(|| PeopleError::Unavailable("malformed payroll corrections".into()))
        })
    }

    fn request_run_correction<'a>(
        &'a self,
        req: &'a RunCorrectionRequest,
        key: &'a str,
    ) -> Fut<'a, RunCorrectionRequested> {
        Box::pin(async move {
            check_correction_request(req)?;
            let body = serde_json::json!({
                "expectedVersion": req.expected_version,
                "reason": req.reason,
                "attachmentSetIds": req.attachment_set_ids,
            })
            .to_string();
            let suffix = format!(
                "/people/payroll/runs/{}/corrections",
                escape(&req.run_id)
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let requested = RunCorrectionRequested {
                id: req_str(&data, "id").unwrap_or_default(),
                run_id: req_str(&data, "runId").unwrap_or_default(),
                status: req_str(&data, "status").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
            };
            if requested.id != format!("payroll-correction-{key}")
                || requested.run_id != req.run_id
                || requested.status != "pending"
                || requested.version != 1
            {
                return Err(PeopleError::Unavailable(
                    "malformed payroll correction result".into(),
                ));
            }
            Ok(requested)
        })
    }

    fn decide_run_correction<'a>(
        &'a self,
        req: &'a RunCorrectionDecision,
        key: &'a str,
    ) -> Fut<'a, RunCorrectionDecided> {
        Box::pin(async move {
            check_correction_decision(req)?;
            let body = serde_json::json!({
                "expectedVersion": req.expected_version,
                "action": req.action,
                "reason": req.reason,
            })
            .to_string();
            let suffix = format!(
                "/people/payroll/corrections/{}/decide",
                escape(&req.id)
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let decided = RunCorrectionDecided {
                id: req_str(&data, "id").unwrap_or_default(),
                run_id: req_str(&data, "runId").unwrap_or_default(),
                status: req_str(&data, "status").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
                run_status: req_str(&data, "runStatus").unwrap_or_default(),
            };
            let want_status = match req.action.as_str() {
                "approve" => "approved",
                "reject" => "rejected",
                _ => "cancelled",
            };
            let want_run_status = if req.action == "approve" {
                "calculating"
            } else {
                "approved"
            };
            if decided.id != req.id
                || decided.run_id.trim().is_empty()
                || decided.status != want_status
                || decided.version != req.expected_version + 1
                || decided.run_status != want_run_status
            {
                return Err(PeopleError::Unavailable(
                    "malformed payroll correction decision".into(),
                ));
            }
            Ok(decided)
        })
    }

    fn create_benefit_election<'a>(
        &'a self,
        req: &'a BenefitElectionCreate,
        key: &'a str,
    ) -> Fut<'a, BenefitCommanded> {
        Box::pin(async move {
            check_benefit_election_create(req)?;
            let body = serde_json::json!({
                "entity": "election",
                "planId": req.plan_id,
                "planVersion": req.plan_version,
                "windowId": req.window_id,
                "windowVersion": req.window_version,
                "dependentIds": req.dependent_ids,
            })
            .to_string();
            let reply = self.post("/benefits", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let commanded = benefit_commanded_of(&data, None).ok_or_else(|| {
                PeopleError::Unavailable("malformed benefit election result".into())
            })?;
            if commanded.status != "elected" || commanded.version != 1 {
                return Err(PeopleError::Unavailable(
                    "malformed benefit election result".into(),
                ));
            }
            Ok(commanded)
        })
    }

    fn create_benefit_dependent<'a>(
        &'a self,
        req: &'a BenefitDependentCreate,
        key: &'a str,
    ) -> Fut<'a, BenefitCommanded> {
        Box::pin(async move {
            check_benefit_dependent_create(req)?;
            let body = serde_json::json!({
                "entity": "dependent",
                "name": req.name.trim(),
                "relationship": req.relationship.trim(),
                "birthDate": req.birth_date,
            })
            .to_string();
            let reply = self.post("/benefits", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let commanded = benefit_commanded_of(&data, None).ok_or_else(|| {
                PeopleError::Unavailable("malformed benefit dependent result".into())
            })?;
            if commanded.status != "pending" || commanded.version != 1 {
                return Err(PeopleError::Unavailable(
                    "malformed benefit dependent result".into(),
                ));
            }
            Ok(commanded)
        })
    }

    fn command_benefit<'a>(
        &'a self,
        req: &'a BenefitCommand,
        key: &'a str,
    ) -> Fut<'a, BenefitCommanded> {
        Box::pin(async move {
            check_benefit_command(req)?;
            let mut value = serde_json::json!({
                "entity": req.entity,
                "id": req.id,
                "action": req.action,
                "expectedVersion": req.expected_version,
                "reason": req.reason.trim(),
                "attachmentSetIds": req.attachment_set_ids,
            });
            if let Some(reference) = &req.provider_reference {
                value["providerReference"] = Value::String(reference.trim().to_owned());
            }
            let reply = self.post("/benefits", &value.to_string(), Some(key))?;
            let data = data_of(&reply.body)?;
            let commanded = benefit_commanded_of(&data, Some(&req.id)).ok_or_else(|| {
                PeopleError::Unavailable("malformed benefit command result".into())
            })?;
            if commanded.version != req.expected_version + 1 {
                return Err(PeopleError::Unavailable(
                    "malformed benefit command result".into(),
                ));
            }
            Ok(commanded)
        })
    }

    fn get_org_draft<'a>(&'a self, key: &'a str) -> Fut<'a, OrgDraftView> {
        Box::pin(async move {
            let reply = self.post("/people/organization/drafts", "null", Some(key))?;
            let data = data_of(&reply.body)?;
            org_view_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed organization draft".into()))
        })
    }

    fn get_org_draft_by_id<'a>(&'a self, id: &'a str, key: &'a str) -> Fut<'a, OrgDraftView> {
        Box::pin(async move {
            if !query_id_ok(id) {
                return Err(PeopleError::Invalid(
                    "organization draft id is required".into(),
                ));
            }
            let suffix = format!("/people/organization/drafts/{}/continue", escape(id));
            let reply = self.post(&suffix, "null", Some(key))?;
            let data = data_of(&reply.body)?;
            let view = org_view_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed organization draft".into()))?;
            match &view.draft {
                Some(draft) if draft.id == id => Ok(view),
                _ => Err(PeopleError::Unavailable(
                    "malformed organization draft".into(),
                )),
            }
        })
    }

    fn open_org_draft<'a>(&'a self, key: &'a str) -> Fut<'a, OrgDraftView> {
        Box::pin(async move {
            let reply = self.post("/people/organization/drafts", "{}", Some(key))?;
            let data = data_of(&reply.body)?;
            org_view_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed organization draft".into()))
        })
    }

    fn save_org_draft<'a>(&'a self, req: &'a OrgDraftSave, key: &'a str) -> Fut<'a, OrgDraftSaved> {
        Box::pin(async move {
            if !query_id_ok(&req.id) {
                return Err(PeopleError::Invalid(
                    "organization draft id is required".into(),
                ));
            }
            if !ORG_DRAFT_SAVE_ACTIONS.contains(&req.action.as_str()) {
                return Err(PeopleError::Invalid("Choose a valid draft action.".into()));
            }
            if req.expected_version < 1 {
                return Err(PeopleError::Invalid(
                    "Reload this draft before saving.".into(),
                ));
            }
            if !org_definition_ok(&req.definition) {
                return Err(PeopleError::Invalid(
                    "Review this draft before saving.".into(),
                ));
            }
            let body = serde_json::json!({
                "expectedVersion": req.expected_version,
                "definition": org_definition_value(&req.definition),
            })
            .to_string();
            let suffix = format!(
                "/people/organization/drafts/{}/{}",
                escape(&req.id),
                escape(&req.action)
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let saved = org_saved_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed draft save result".into()))?;
            let want_state = if req.action == "discard" {
                "discarded"
            } else {
                "draft"
            };
            if saved.draft.id != req.id
                || saved.draft.version != req.expected_version + 1
                || saved.draft.state != want_state
            {
                return Err(PeopleError::Unavailable(
                    "malformed draft save result".into(),
                ));
            }
            Ok(saved)
        })
    }

    fn preview_org_draft<'a>(
        &'a self,
        req: &'a OrgDraftPreviewRequest,
        key: &'a str,
    ) -> Fut<'a, OrgDraftPreview> {
        Box::pin(async move {
            if !query_id_ok(&req.id) {
                return Err(PeopleError::Invalid(
                    "organization draft id is required".into(),
                ));
            }
            if req.expected_version < 1 {
                return Err(PeopleError::Invalid(
                    "Reload this draft before previewing.".into(),
                ));
            }
            let body = serde_json::json!({
                "expectedVersion": req.expected_version,
            })
            .to_string();
            let suffix = format!("/people/organization/drafts/{}/preview", escape(&req.id));
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            org_preview_of(&data, req.expected_version)
                .ok_or_else(|| PeopleError::Unavailable("malformed draft preview".into()))
        })
    }

    fn get_org_draft_review<'a>(&'a self, id: &'a str, key: &'a str) -> Fut<'a, OrgDraftReview> {
        Box::pin(async move {
            if !query_id_ok(id) {
                return Err(PeopleError::Invalid(
                    "organization draft id is required".into(),
                ));
            }
            let suffix = format!("/people/organization/drafts/{}/continue", escape(id));
            let reply = self.post(&suffix, "null", Some(key))?;
            let data = data_of(&reply.body)?;
            let view = org_view_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed organization draft".into()))?;
            let OrgDraftView {
                draft,
                requests,
                recent,
            } = view;
            let Some(draft) = draft else {
                return Err(PeopleError::Unavailable(
                    "malformed organization draft".into(),
                ));
            };
            let company = self.context.as_ref().map(|context| context.company());
            if draft.id != id
                || company.is_some_and(|want| want != draft.company_id.as_str())
            {
                return Err(PeopleError::Unavailable(
                    "malformed organization draft".into(),
                ));
            }
            if draft.state != "draft" {
                return Err(PeopleError::Invalid(
                    "Review requires the current draft.".into(),
                ));
            }
            let body = serde_json::json!({
                "expectedVersion": draft.version,
            })
            .to_string();
            let preview_suffix =
                format!("/people/organization/drafts/{}/preview", escape(id));
            let preview_reply = self.post(&preview_suffix, &body, Some(key))?;
            let preview_data = data_of(&preview_reply.body)?;
            let preview = org_preview_of(&preview_data, draft.version)
                .ok_or_else(|| PeopleError::Unavailable("malformed draft preview".into()))?;
            Ok(OrgDraftReview {
                draft,
                requests,
                recent,
                preview,
            })
        })
    }

    fn submit_org_draft<'a>(
        &'a self,
        req: &'a OrgDraftSubmit,
        key: &'a str,
    ) -> Fut<'a, OrgDraftSubmitted> {
        Box::pin(async move {
            if !query_id_ok(&req.id) {
                return Err(PeopleError::Invalid(
                    "organization draft id is required".into(),
                ));
            }
            if req.expected_version < 1 {
                return Err(PeopleError::Invalid(
                    "Reload this draft before submitting.".into(),
                ));
            }
            if req.preview_token.trim().is_empty() || req.preview_token.chars().count() > 1024 {
                return Err(PeopleError::Invalid(
                    "Preview this draft before submitting.".into(),
                ));
            }
            let body = serde_json::json!({
                "expectedVersion": req.expected_version,
                "previewToken": req.preview_token,
            })
            .to_string();
            let suffix = format!("/people/organization/drafts/{}/submit", escape(&req.id));
            let unknown = |error: PeopleError| match error {
                PeopleError::Unavailable(message) => PeopleError::Unavailable(format!(
                    "{message}; org draft submit outcome unknown; retry with the same idempotency key"
                )),
                other => other,
            };
            let reply = match self.post_raw(&suffix, &body, Some(key)) {
                Ok(reply) => reply,
                Err(FetchError::Http {
                    status,
                    code,
                    message,
                }) if matches!(status, 400 | 401 | 403 | 404 | 409 | 422) => {
                    return Err(match status {
                        409 => PeopleError::Invalid(message),
                        403 if matches!(
                            code.as_deref(),
                            Some("PACKAGE_REQUIRED" | "MODULE_UNAVAILABLE")
                        ) =>
                        {
                            PeopleError::Forbidden(message)
                        }
                        _ => FetchError::Http {
                            status,
                            code,
                            message,
                        }
                        .into_error(),
                    });
                }
                Err(error) => return Err(unknown(error.into_error())),
            };
            let data = data_of(&reply.body).map_err(|error| unknown(error))?;
            let submitted = OrgDraftSubmitted {
                id: req_str(&data, "id").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
                state: req_str(&data, "state").unwrap_or_default(),
            };
            if submitted.id != req.id
                || submitted.state != "submitted"
                || submitted.version != req.expected_version + 1
            {
                return Err(unknown(PeopleError::Unavailable(
                    "malformed draft submit result".into(),
                )));
            }
            Ok(submitted)
        })
    }

    fn continue_org_draft<'a>(
        &'a self,
        req: &'a OrgDraftContinue,
        key: &'a str,
    ) -> Fut<'a, OrgDraftSaved> {
        Box::pin(async move {
            if !query_id_ok(&req.id) {
                return Err(PeopleError::Invalid(
                    "organization draft id is required".into(),
                ));
            }
            let suffix = format!("/people/organization/drafts/{}/continue", escape(&req.id));
            let reply = self.post(&suffix, "{}", Some(key))?;
            let data = data_of(&reply.body)?;
            let saved = org_saved_of(&data).ok_or_else(|| {
                PeopleError::Unavailable("malformed draft continue result".into())
            })?;
            if saved.draft.id == req.id
                || saved.draft.id.trim().is_empty()
                || saved.draft.state != "draft"
                || saved.draft.version < 1
            {
                return Err(PeopleError::Unavailable(
                    "malformed draft continue result".into(),
                ));
            }
            Ok(saved)
        })
    }

    fn list_org_moves<'a>(&'a self) -> Fut<'a, Vec<OrgMove>> {
        Box::pin(async move {
            let reply = self.get("/people/organization/position-moves")?;
            let data = data_of(&reply.body)?;
            rows_of(&data, "organization position moves")?
                .iter()
                .map(|row| {
                    org_move_of(row).ok_or_else(|| {
                        PeopleError::Unavailable("malformed organization position move".into())
                    })
                })
                .collect::<Result<Vec<OrgMove>, PeopleError>>()
        })
    }

    fn get_org_move<'a>(&'a self, id: &'a str) -> Fut<'a, Option<OrgMove>> {
        Box::pin(async move {
            self.check_record(id, "position move id is required")?;
            let suffix = format!("/people/organization/position-moves/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["POSITION_MOVE_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "organization position moves")?
                .iter()
                .map(|row| {
                    org_move_of(row).ok_or_else(|| {
                        PeopleError::Unavailable("malformed organization position move".into())
                    })
                })
                .collect::<Result<Vec<OrgMove>, PeopleError>>()?;
            match items.as_slice() {
                [] => Ok(None),
                [found] if found.id == id => Ok(Some(found.clone())),
                _ => Err(PeopleError::Unavailable(
                    "malformed organization position move".into(),
                )),
            }
        })
    }

    fn preview_org_move<'a>(&'a self, req: &'a OrgMoveInput) -> Fut<'a, OrgMovePreview> {
        Box::pin(async move {
            check_org_move_input(req)?;
            let body = org_move_input_value(req).to_string();
            let reply = self.post("/people/organization/position-moves/preview", &body, None)?;
            let data = data_of(&reply.body)?;
            let preview = org_move_preview_of(&data).ok_or_else(|| {
                PeopleError::Unavailable("malformed organization position move preview".into())
            })?;
            if preview.effective_at != req.effective_at || preview.timezone != req.timezone {
                return Err(PeopleError::Unavailable(
                    "malformed organization position move preview".into(),
                ));
            }
            Ok(preview)
        })
    }

    fn submit_org_move<'a>(
        &'a self,
        req: &'a OrgMoveSubmit,
        key: &'a str,
    ) -> Fut<'a, OrgMoveSubmitted> {
        Box::pin(async move {
            check_org_move_submit(req)?;
            let mut value = org_move_input_value(&req.input);
            value["previewToken"] = Value::String(req.preview_token.clone());
            value["expiresAt"] = serde_json::json!(req.expires_at);
            let body = value.to_string();
            let reply = self.post(
                "/people/organization/position-moves/submit",
                &body,
                Some(key),
            )?;
            let data = data_of(&reply.body)?;
            let submitted = OrgMoveSubmitted {
                id: req_str(&data, "id").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
                status: req_str(&data, "status").unwrap_or_default(),
                effective_at: data.get("effectiveAt").and_then(Value::as_i64).unwrap_or(0),
            };
            if submitted.id != format!("position-move-{key}")
                || submitted.status != "scheduled"
                || submitted.version != 1
                || submitted.effective_at != req.input.effective_at
            {
                return Err(PeopleError::Unavailable(
                    "malformed organization position move result".into(),
                ));
            }
            Ok(submitted)
        })
    }

    fn cancel_org_move<'a>(
        &'a self,
        req: &'a OrgMoveCancel,
        key: &'a str,
    ) -> Fut<'a, OrgMoveCancelled> {
        Box::pin(async move {
            if !query_id_ok(&req.id) {
                return Err(PeopleError::Invalid("position move id is required".into()));
            }
            if req.expected_version < 1 {
                return Err(PeopleError::Invalid(
                    "Reload the position move before cancelling.".into(),
                ));
            }
            let body = serde_json::json!({
                "expectedVersion": req.expected_version,
            })
            .to_string();
            let suffix = format!(
                "/people/organization/position-moves/{}/cancel",
                escape(&req.id)
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let cancelled = OrgMoveCancelled {
                id: req_str(&data, "id").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
                status: req_str(&data, "status").unwrap_or_default(),
            };
            if cancelled.id != req.id
                || cancelled.status != "cancelled"
                || cancelled.version != req.expected_version + 1
            {
                return Err(PeopleError::Unavailable(
                    "malformed organization position move cancel result".into(),
                ));
            }
            Ok(cancelled)
        })
    }

    fn get_roster<'a>(
        &'a self,
        department_id: &'a str,
        week_start: &'a str,
    ) -> Fut<'a, RosterData> {
        Box::pin(async move {
            let department = department_id.trim();
            if !department.is_empty() && !query_id_ok(department) {
                return Err(PeopleError::Invalid("Choose a valid department.".into()));
            }
            let week = week_start.trim();
            if !week.is_empty() && !valid_monday(week) {
                return Err(PeopleError::Invalid("Choose a valid Monday.".into()));
            }
            let mut suffix = "/people/roster".to_owned();
            let mut params: Vec<String> = Vec::new();
            if !department.is_empty() {
                params.push(format!("department={}", escape(department)));
            }
            if !week.is_empty() {
                params.push(format!("week={}", escape(week)));
            }
            if !params.is_empty() {
                suffix.push('?');
                suffix.push_str(&params.join("&"));
            }
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let roster = roster_data_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed roster".into()))?;
            if (!department.is_empty() && roster.department_id.as_deref() != Some(department))
                || (!week.is_empty() && roster.week_start != week)
            {
                return Err(PeopleError::Unavailable("roster scope mismatch".into()));
            }
            Ok(roster)
        })
    }

    fn command_roster<'a>(
        &'a self,
        req: &'a RosterCommand,
        key: &'a str,
    ) -> Fut<'a, RosterCommanded> {
        Box::pin(async move {
            check_roster_command(req)?;
            let body = roster_command_value(req).to_string();
            let reply = self.post("/people/roster", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            roster_commanded_of(&data, req, key)
                .ok_or_else(|| PeopleError::Unavailable("malformed roster command result".into()))
        })
    }

    fn get_relationships<'a>(&'a self) -> Fut<'a, RelationshipsSnapshot> {
        Box::pin(async move {
            let reply = self.get("/iam/people-relationships")?;
            let data = data_of(&reply.body)?;
            relationships_snapshot_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed people relationships".into()))
        })
    }

    fn preview_relationship<'a>(
        &'a self,
        req: &'a RelationshipChange,
    ) -> Fut<'a, RelationshipPreview> {
        Box::pin(async move {
            check_relationship_change(req)?;
            let body = serde_json::json!({
                "change": relationship_change_value(req),
            })
            .to_string();
            let reply = self.post("/iam/people-relationships/preview", &body, None)?;
            let data = data_of(&reply.body)?;
            relationship_preview_of(&data, req)
                .ok_or_else(|| PeopleError::Unavailable("malformed relationship preview".into()))
        })
    }

    fn apply_relationship<'a>(
        &'a self,
        req: &'a RelationshipApply,
        key: &'a str,
    ) -> Fut<'a, RelationshipApplied> {
        Box::pin(async move {
            check_relationship_apply(req)?;
            let body = serde_json::json!({
                "previewToken": req.token,
            })
            .to_string();
            let reply = self.post("/iam/people-relationships/apply", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let change = data.get("change");
            let applied = RelationshipApplied {
                id: req_str(&data, "id").unwrap_or_default(),
                operation: change
                    .and_then(|value| req_str(value, "operation"))
                    .unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
            };
            if applied.id.trim().is_empty()
                || applied.operation != req.operation
                || req.expected_version.checked_add(1) != Some(applied.version)
            {
                return Err(PeopleError::Unavailable(
                    "malformed relationship result".into(),
                ));
            }
            Ok(applied)
        })
    }

    fn get_person_directory<'a>(&'a self, person_id: &'a str) -> Fut<'a, PersonDirectoryFacts> {
        Box::pin(async move {
            let Some(raw) = self.person_raw(person_id)? else {
                return Err(PeopleError::NotFound);
            };
            if id_of(&raw).as_deref() != Some(person_id) {
                return Err(PeopleError::Unavailable("person id mismatch".into()));
            }
            person_directory_facts_of(&raw)
                .ok_or_else(|| PeopleError::Unavailable("malformed person directory facts".into()))
        })
    }

    fn create_person<'a>(&'a self, req: &'a PersonSave, key: &'a str) -> Fut<'a, PersonSaved> {
        Box::pin(async move {
            check_person_save(req)?;
            let body = person_save_value(req).to_string();
            let reply = self.post("/people/directory", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let saved = PersonSaved {
                id: req_str(&data, "id").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
            };
            if saved.id.trim().is_empty() || saved.version != 1 {
                return Err(PeopleError::Unavailable("malformed person result".into()));
            }
            Ok(saved)
        })
    }

    fn update_person<'a>(&'a self, req: &'a PersonUpdate, key: &'a str) -> Fut<'a, PersonSaved> {
        Box::pin(async move {
            if !query_id_ok(&req.id) {
                return Err(PeopleError::Invalid("person id is required".into()));
            }
            check_person_update(req)?;
            let mut value = person_save_value(&req.profile);
            let object = value
                .as_object_mut()
                .ok_or_else(|| PeopleError::Unavailable("malformed person update".into()))?;
            object.insert("expectedVersion".into(), req.expected_version.into());
            object.insert("engagementId".into(), serde_json::json!(req.engagement_id));
            object.insert(
                "expectedEngagementVersion".into(),
                serde_json::json!(req.expected_engagement_version),
            );
            let suffix = format!("/people/directory/{}", escape(&req.id));
            let reply = self.post(&suffix, &value.to_string(), Some(key))?;
            let data = data_of(&reply.body)?;
            let saved = PersonSaved {
                id: req_str(&data, "id").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
            };
            if saved.id != req.id || saved.version != req.expected_version + 1 {
                return Err(PeopleError::Unavailable("malformed person result".into()));
            }
            Ok(saved)
        })
    }

    fn set_person_status<'a>(
        &'a self,
        req: &'a PersonStatusCommand,
        key: &'a str,
    ) -> Fut<'a, PersonStatusSaved> {
        Box::pin(async move {
            if !query_id_ok(&req.id) {
                return Err(PeopleError::Invalid("person id is required".into()));
            }
            check_person_status(req)?;
            let body = serde_json::json!({
                "status": req.status,
                "expectedVersion": req.expected_version,
            })
            .to_string();
            let suffix = format!("/people/directory/{}/status", escape(&req.id));
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let saved = PersonStatusSaved {
                id: req_str(&data, "id").unwrap_or_default(),
                status: req_str(&data, "status").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
            };
            if saved.id != req.id
                || saved.status != req.status
                || saved.version != req.expected_version + 1
            {
                return Err(PeopleError::Unavailable(
                    "malformed person status result".into(),
                ));
            }
            Ok(saved)
        })
    }

    fn invite_person_access<'a>(
        &'a self,
        req: &'a DirectoryGrant,
        key: &'a str,
    ) -> Fut<'a, PersonInvited> {
        Box::pin(async move {
            check_directory_grant(req)?;
            let body = directory_grant_value(req).to_string();
            let suffix = format!(
                "/people/directory/{}/invite",
                escape(req.person_id.trim())
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            invited_of(&data).ok_or_else(|| {
                PeopleError::Unavailable("malformed invitation result".into())
            })
        })
    }

    fn grant_person_access<'a>(
        &'a self,
        req: &'a DirectoryGrant,
        key: &'a str,
    ) -> Fut<'a, PersonAccessCommanded> {
        Box::pin(async move {
            check_directory_grant(req)?;
            let body = directory_grant_value(req).to_string();
            let suffix = format!(
                "/people/directory/{}/grant",
                escape(req.person_id.trim())
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            access_commanded_of(&data, req.person_id.trim(), &["pending"]).ok_or_else(|| {
                PeopleError::Unavailable("malformed access grant result".into())
            })
        })
    }

    fn revoke_person_access<'a>(
        &'a self,
        req: &'a DirectoryRevoke,
        key: &'a str,
    ) -> Fut<'a, PersonAccessCommanded> {
        Box::pin(async move {
            check_directory_revoke(req)?;
            let body = serde_json::json!({
                "assignmentId": req.assignment_id.trim(),
            })
            .to_string();
            let suffix = format!(
                "/people/directory/{}/revoke",
                escape(req.person_id.trim())
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            access_commanded_of(&data, req.person_id.trim(), &["revoked", "pending"])
                .ok_or_else(|| {
                    PeopleError::Unavailable("malformed access revoke result".into())
                })
        })
    }

    fn retry_person_invitation<'a>(
        &'a self,
        person_id: &'a str,
        invitation_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, InvitationCommanded> {
        Box::pin(async move {
            check_invitation(person_id, invitation_id)?;
            let suffix = format!(
                "/people/directory/{}/invitations/{}/retry",
                escape(person_id.trim()),
                escape(invitation_id.trim())
            );
            let reply = self.post(&suffix, "{}", Some(key))?;
            let data = data_of(&reply.body)?;
            invitation_commanded_of(&data, invitation_id.trim(), "queued").ok_or_else(|| {
                PeopleError::Unavailable("malformed invitation result".into())
            })
        })
    }

    fn revoke_person_invitation<'a>(
        &'a self,
        person_id: &'a str,
        invitation_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, InvitationCommanded> {
        Box::pin(async move {
            check_invitation(person_id, invitation_id)?;
            let suffix = format!(
                "/people/directory/{}/invitations/{}/revoke",
                escape(person_id.trim()),
                escape(invitation_id.trim())
            );
            let reply = self.post(&suffix, "{}", Some(key))?;
            let data = data_of(&reply.body)?;
            invitation_commanded_of(&data, invitation_id.trim(), "revoked").ok_or_else(|| {
                PeopleError::Unavailable("malformed invitation result".into())
            })
        })
    }

    fn list_hire_handoffs<'a>(&'a self) -> Fut<'a, Vec<HireHandoffQueueRow>> {
        Box::pin(async move {
            let reply = self.get("/people/hire-handoffs")?;
            let data = data_of(&reply.body)?;
            rows_of(&data, "hire handoffs")?
                .iter()
                .map(|row| {
                    hire_queue_row_of(row)
                        .ok_or_else(|| PeopleError::Unavailable("malformed hire handoff".into()))
                })
                .collect::<Result<Vec<HireHandoffQueueRow>, PeopleError>>()
        })
    }

    fn get_hire_workspace<'a>(&'a self, id: &'a str) -> Fut<'a, HireWorkspace> {
        Box::pin(async move {
            if !query_id_ok(id) {
                return Err(PeopleError::Invalid("hire handoff id is required".into()));
            }
            let suffix = format!("/people/hire-handoffs/{}/pay-groups", escape(id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let company = self.context.as_ref().map(|context| context.company());
            hire_workspace_of(&data, id, company)
                .ok_or_else(|| PeopleError::Unavailable("malformed hire handoff workspace".into()))
        })
    }

    fn create_hire_pay_group<'a>(
        &'a self,
        req: &'a HirePayGroupCreate,
        key: &'a str,
    ) -> Fut<'a, HirePayGroupCreated> {
        Box::pin(async move {
            check_hire_pay_group_create(req)?;
            let body = hire_pay_group_create_value(req).to_string();
            let suffix = format!(
                "/people/hire-handoffs/{}/pay-groups",
                escape(req.handoff_id.trim())
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let created =
                hire_pay_group_created_of(&data, req.handoff_id.trim(), &hire_upper(&req.currency))
                    .ok_or_else(|| {
                        PeopleError::Unavailable("malformed hire pay group result".into())
                    })?;
            if created.handoff_id != req.handoff_id.trim() {
                return Err(PeopleError::Unavailable(
                    "malformed hire pay group result".into(),
                ));
            }
            Ok(created)
        })
    }

    fn consume_hire_handoff<'a>(
        &'a self,
        req: &'a HireConsume,
        key: &'a str,
    ) -> Fut<'a, HireConsumed> {
        Box::pin(async move {
            check_hire_consume(req)?;
            let body = hire_consume_value(req).to_string();
            let reply = self.post("/people/hire-handoffs/consume", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            hire_consumed_of(&data, req.handoff_id.trim())
                .ok_or_else(|| PeopleError::Unavailable("malformed hire consumption result".into()))
        })
    }

    fn list_advances<'a>(&'a self) -> Fut<'a, AdvanceWorkspace> {
        Box::pin(async move {
            let reply = self.get("/people/payroll/advances")?;
            let data = data_of(&reply.body)?;
            advance_workspace_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed payroll advances".into()))
        })
    }

    fn request_advance<'a>(
        &'a self,
        req: &'a AdvanceRequest,
        key: &'a str,
    ) -> Fut<'a, AdvanceRequested> {
        Box::pin(async move {
            check_advance_request(req)?;
            let body = advance_request_value(req).to_string();
            let reply = self.post("/people/payroll/advances", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            advance_requested_of(&data, req.engagement_id.trim()).ok_or_else(|| {
                PeopleError::Unavailable("malformed payroll advance result".into())
            })
        })
    }

    fn decide_advance<'a>(
        &'a self,
        req: &'a AdvanceDecision,
        key: &'a str,
    ) -> Fut<'a, AdvanceDecided> {
        Box::pin(async move {
            check_advance_decision(req)?;
            let body = advance_decision_value(req).to_string();
            let suffix = format!(
                "/people/payroll/advances/{}/decide",
                escape(req.id.trim())
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            advance_decided_of(&data, req.id.trim(), req.action.trim()).ok_or_else(|| {
                PeopleError::Unavailable("malformed payroll advance decision".into())
            })
        })
    }

    fn list_recoveries<'a>(&'a self) -> Fut<'a, RecoveryWorkspace> {
        Box::pin(async move {
            let reply = self.get("/people/payroll/recoveries")?;
            let data = data_of(&reply.body)?;
            recovery_workspace_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed payroll recoveries".into()))
        })
    }

    fn request_recovery<'a>(
        &'a self,
        req: &'a RecoveryRequest,
        key: &'a str,
    ) -> Fut<'a, RecoveryRequested> {
        Box::pin(async move {
            check_recovery_request(req)?;
            let body = recovery_request_value(req).to_string();
            let suffix = format!(
                "/people/payroll/runs/{}/recoveries",
                escape(req.run_id.trim())
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            recovery_requested_of(&data, req.run_id.trim()).ok_or_else(|| {
                PeopleError::Unavailable("malformed payroll recovery result".into())
            })
        })
    }

    fn consent_recovery<'a>(
        &'a self,
        req: &'a RecoveryConsent,
        key: &'a str,
    ) -> Fut<'a, RecoveryConsented> {
        Box::pin(async move {
            check_recovery_consent(req)?;
            let body = recovery_consent_value(req).to_string();
            let suffix = format!(
                "/people/payroll/recoveries/{}/consent",
                escape(req.id.trim())
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            recovery_consented_of(&data, req.id.trim(), req.action.trim()).ok_or_else(|| {
                PeopleError::Unavailable("malformed payroll recovery consent".into())
            })
        })
    }

    fn review_recovery<'a>(
        &'a self,
        req: &'a RecoveryReview,
        key: &'a str,
    ) -> Fut<'a, RecoveryReviewed> {
        Box::pin(async move {
            check_recovery_review(req)?;
            let body = recovery_review_value(req).to_string();
            let suffix = format!(
                "/people/payroll/recoveries/{}/review",
                escape(req.id.trim())
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            recovery_reviewed_of(&data, req.id.trim(), req.action.trim()).ok_or_else(|| {
                PeopleError::Unavailable("malformed payroll recovery review".into())
            })
        })
    }

    fn recognize_recovery<'a>(
        &'a self,
        req: &'a RecoveryRecognize,
        key: &'a str,
    ) -> Fut<'a, RecoveryRecognized> {
        Box::pin(async move {
            check_recovery_recognize(req)?;
            let body = recovery_recognize_value(req).to_string();
            let suffix = format!(
                "/people/payroll/recoveries/{}/recognize",
                escape(req.id.trim())
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            recovery_recognized_of(&data, req.id.trim()).ok_or_else(|| {
                PeopleError::Unavailable("malformed payroll recovery recognition".into())
            })
        })
    }

    fn get_evaluation<'a>(&'a self) -> Fut<'a, EvaluationWorkspace> {
        Box::pin(async move {
            let reply = self.get("/people/evaluation")?;
            let data = data_of(&reply.body)?;
            evaluation_workspace_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed evaluation workspace".into()))
        })
    }

    fn get_evaluation_graph<'a>(&'a self) -> Fut<'a, EvaluationGraphWorkspace> {
        Box::pin(async move {
            let reply = self.get("/people/evaluation")?;
            let data = data_of(&reply.body)?;
            evaluation_graph_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed evaluation graph".into()))
        })
    }

    fn get_evaluation_definitions<'a>(
        &'a self,
    ) -> Fut<'a, EvaluationDefinitionsWorkspace> {
        Box::pin(async move {
            let reply = self.get("/people/evaluation")?;
            let data = data_of(&reply.body)?;
            evaluation_definitions_of(&data).ok_or_else(|| {
                PeopleError::Unavailable("malformed evaluation definitions".into())
            })
        })
    }

    fn get_evaluation_detail<'a>(&'a self, id: &'a str) -> Fut<'a, EvaluationDetail> {
        Box::pin(async move {
            if !query_id_ok(id.trim()) {
                return Err(PeopleError::Invalid("assessment id is required".into()));
            }
            let suffix = format!("/people/evaluation/assessments/{}", escape(id.trim()));
            let Some(reply) = self.get_opt(&suffix, &["NOT_FOUND"])? else {
                return Err(PeopleError::NotFound);
            };
            let data = data_of(&reply.body)?;
            evaluation_detail_of(&data, id.trim())
                .ok_or_else(|| PeopleError::Unavailable("malformed evaluation detail".into()))
        })
    }

    fn create_evaluation<'a>(
        &'a self,
        req: &'a EvaluationCreate,
        key: &'a str,
    ) -> Fut<'a, EvaluationCreated> {
        Box::pin(async move {
            check_evaluation_create(req)?;
            let body = evaluation_create_value(req).to_string();
            let reply = self.post("/people/evaluation/assessments", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            evaluation_created_of(&data, None).ok_or_else(|| {
                PeopleError::Unavailable("malformed evaluation create result".into())
            })
        })
    }

    fn transition_evaluation<'a>(
        &'a self,
        req: &'a EvaluationTransition,
        key: &'a str,
    ) -> Fut<'a, EvaluationCreated> {
        Box::pin(async move {
            check_evaluation_transition(req)?;
            let body = evaluation_transition_value(req).to_string();
            let suffix = format!(
                "/people/evaluation/assessments/{}/transition",
                escape(req.id.trim())
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            evaluation_created_of(&data, Some(req.id.trim())).ok_or_else(|| {
                PeopleError::Unavailable("malformed evaluation transition result".into())
            })
        })
    }

    fn add_evaluation_evidence<'a>(
        &'a self,
        req: &'a EvaluationEvidenceAdd,
        key: &'a str,
    ) -> Fut<'a, EvaluationEvidenceAdded> {
        Box::pin(async move {
            check_evaluation_evidence(req)?;
            let body = evaluation_evidence_value(req).to_string();
            let suffix = format!(
                "/people/evaluation/assessments/{}/evidence",
                escape(req.id.trim())
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            evaluation_evidence_added_of(&data, req.expected_version + 1).ok_or_else(|| {
                PeopleError::Unavailable("malformed evaluation evidence result".into())
            })
        })
    }

    fn list_hr_topics<'a>(&'a self) -> Fut<'a, Vec<String>> {
        Box::pin(async move {
            let reply = self.get("/people/hr-settings")?;
            let data = data_of(&reply.body)?;
            hr_topics_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed HR settings topics".into()))
        })
    }

    fn get_hr_topic<'a>(&'a self, topic: &'a str) -> Fut<'a, HrTopicData> {
        Box::pin(async move {
            let topic = topic.trim();
            if !HR_TOPICS.contains(&topic) {
                return Err(PeopleError::Invalid(
                    "Choose a current HR settings topic.".into(),
                ));
            }
            let suffix = format!("/people/hr-settings?topic={}", escape(topic));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            hr_topic_data_of(&data, topic)
                .ok_or_else(|| PeopleError::Unavailable("malformed HR settings topic".into()))
        })
    }

    fn get_levels<'a>(&'a self) -> Fut<'a, LevelsData> {
        Box::pin(async move {
            let reply = self.get("/people/hr-settings?topic=levels")?;
            let data = data_of(&reply.body)?;
            levels_data_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed staff levels".into()))
        })
    }

    fn save_staff_level<'a>(
        &'a self,
        req: &'a StaffLevelSave,
        key: &'a str,
    ) -> Fut<'a, StaffLevelSaved> {
        Box::pin(async move {
            check_staff_level_save(req)?;
            let body = staff_level_value(req).to_string();
            let (suffix, operation, want_id) = match req.id.as_deref() {
                Some(id) => (
                    format!("/staff-settings/levels/{}", escape(id.trim())),
                    "staff.level.update",
                    Some(id.trim()),
                ),
                None => (
                    "/staff-settings/levels".to_owned(),
                    "staff.level.create",
                    None,
                ),
            };
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            staff_level_saved_of(&data, operation, want_id, req.expected_version + 1)
                .ok_or_else(|| PeopleError::Unavailable("malformed staff level result".into()))
        })
    }

    fn save_level_leave_default<'a>(
        &'a self,
        req: &'a LevelLeaveSave,
        key: &'a str,
    ) -> Fut<'a, LevelLeaveSaved> {
        Box::pin(async move {
            check_level_leave_save(req)?;
            let body = serde_json::json!({
                "annualDays": req.annual_days,
                "sickDays": req.sick_days,
                "expectedVersion": req.expected_version,
            })
            .to_string();
            let suffix = format!(
                "/people/organization/levels/{}/default-leave",
                escape(req.level_id.trim())
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            level_leave_saved_of(&data, key, req.expected_version + 1).ok_or_else(|| {
                PeopleError::Unavailable("malformed level leave default result".into())
            })
        })
    }

    fn install_staff_levels<'a>(&'a self, key: &'a str) -> Fut<'a, StaffLevelsInstalled> {
        Box::pin(async move {
            let reply = self.post("/people/organization/levels", "{}", Some(key))?;
            let data = data_of(&reply.body)?;
            staff_levels_installed_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed staff level install".into()))
        })
    }

    fn get_lifecycle<'a>(&'a self) -> Fut<'a, LifecycleData> {
        Box::pin(async move {
            let reply = self.get("/people/lifecycle")?;
            let data = data_of(&reply.body)?;
            lifecycle_data_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed lifecycle data".into()))
        })
    }

    fn complete_lifecycle_task<'a>(
        &'a self,
        req: &'a LifecycleTaskComplete,
        key: &'a str,
    ) -> Fut<'a, LifecycleTaskDone> {
        Box::pin(async move {
            check_lifecycle_task_complete(req)?;
            let body = serde_json::json!({"expectedVersion": req.expected_version}).to_string();
            let suffix = format!("/people/lifecycle/tasks/{}/complete", escape(req.id.trim()));
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            lifecycle_task_done_of(&data, req.id.trim()).ok_or_else(|| {
                PeopleError::Unavailable("malformed lifecycle task result".into())
            })
        })
    }

    fn preview_lifecycle<'a>(
        &'a self,
        req: &'a LifecycleInput,
        placement_only: bool,
        key: &'a str,
    ) -> Fut<'a, LifecyclePreview> {
        Box::pin(async move {
            check_lifecycle_input(req)?;
            let body = lifecycle_input_value(req, None, None).to_string();
            let reply = self.post(&lifecycle_suffix(placement_only, "preview"), &body, Some(key))?;
            let data = data_of(&reply.body)?;
            lifecycle_preview_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed lifecycle preview".into()))
        })
    }

    fn draft_lifecycle<'a>(
        &'a self,
        req: &'a LifecycleInput,
        placement_only: bool,
        key: &'a str,
    ) -> Fut<'a, LifecycleSaved> {
        Box::pin(async move {
            check_lifecycle_save(req)?;
            let body = lifecycle_input_value(req, None, None).to_string();
            let reply = self.post(&lifecycle_suffix(placement_only, "draft"), &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let saved = lifecycle_saved_of(&data, req.id.as_deref()).ok_or_else(|| {
                PeopleError::Unavailable("malformed lifecycle draft result".into())
            })?;
            if saved.status != "draft" {
                return Err(PeopleError::Unavailable(
                    "malformed lifecycle draft result".into(),
                ));
            }
            Ok(saved)
        })
    }

    fn submit_lifecycle<'a>(
        &'a self,
        req: &'a LifecycleInput,
        placement_only: bool,
        token: &'a str,
        supersede: Option<&'a BatchSupersede>,
        key: &'a str,
    ) -> Fut<'a, LifecycleSaved> {
        Box::pin(async move {
            check_lifecycle_save(req)?;
            let token = token.trim();
            if token.chars().count() != 64 {
                return Err(PeopleError::Invalid(
                    "Preview this lifecycle case before submitting it.".into(),
                ));
            }
            if let Some(supersede) = supersede {
                if !placement_only {
                    return Err(PeopleError::Invalid(
                        "A legacy case can be superseded only when submitting an HR placement."
                            .into(),
                    ));
                }
                if !query_id_ok(supersede.id.trim()) || supersede.expected_version < 1 {
                    return Err(PeopleError::Invalid(
                        "Reload the older case before confirming its supersede.".into(),
                    ));
                }
            }
            let body = lifecycle_input_value(req, Some(token), supersede).to_string();
            let reply = self.post(&lifecycle_suffix(placement_only, "submit"), &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let saved = lifecycle_saved_of(&data, req.id.as_deref()).ok_or_else(|| {
                PeopleError::Unavailable("malformed lifecycle submit result".into())
            })?;
            if !matches!(saved.status.as_str(), "scheduled" | "pending_review" | "waiting_it") {
                return Err(PeopleError::Unavailable(
                    "malformed lifecycle submit result".into(),
                ));
            }
            Ok(saved)
        })
    }

    fn save_lifecycle_settings<'a>(
        &'a self,
        req: &'a LifecycleSettingsSave,
        key: &'a str,
    ) -> Fut<'a, LifecycleSettingsSaved> {
        Box::pin(async move {
            check_lifecycle_settings_save(req)?;
            let body = serde_json::json!({
                "expectedVersion": req.expected_version,
                "itAssigneeId": req.it_assignee_id.as_ref().map(|value| value.trim().to_owned()),
                "onboardingTasks": req
                    .onboarding_tasks
                    .iter()
                    .map(|task| task.trim().to_owned())
                    .collect::<Vec<String>>(),
                "offboardingTasks": req
                    .offboarding_tasks
                    .iter()
                    .map(|task| task.trim().to_owned())
                    .collect::<Vec<String>>(),
            })
            .to_string();
            let reply = self.post("/people/lifecycle/settings", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            lifecycle_settings_saved_of(&data)
                .ok_or_else(|| {
                    PeopleError::Unavailable("malformed lifecycle settings result".into())
                })
        })
    }

    fn rehire_lifecycle<'a>(
        &'a self,
        req: &'a LifecycleRehire,
        key: &'a str,
    ) -> Fut<'a, LifecycleRehireCreated> {
        Box::pin(async move {
            check_lifecycle_rehire(req)?;
            let body = serde_json::json!({
                "personId": req.person_id.trim(),
                "engagementId": req.engagement_id.trim(),
                "positionId": req.position_id.trim(),
                "startDate": req.start_date.trim(),
                "reason": req.reason.trim(),
            })
            .to_string();
            let reply = self.post("/people/lifecycle/rehire", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            lifecycle_rehire_created_of(&data, req.person_id.trim(), key.trim()).ok_or_else(|| {
                PeopleError::Unavailable("malformed lifecycle rehire result".into())
            })
        })
    }

    fn cancel_lifecycle_case<'a>(
        &'a self,
        req: &'a LifecycleCancel,
        key: &'a str,
    ) -> Fut<'a, LifecycleCancelled> {
        Box::pin(async move {
            check_lifecycle_cancel(req)?;
            let body = serde_json::json!({"expectedVersion": req.expected_version}).to_string();
            let suffix = format!("/people/lifecycle/cases/{}/cancel", escape(req.id.trim()));
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            lifecycle_cancelled_of(&data, req.id.trim()).ok_or_else(|| {
                PeopleError::Unavailable("malformed lifecycle cancel result".into())
            })
        })
    }

    fn preview_move_batch<'a>(
        &'a self,
        req: &'a BatchMoveInput,
        key: &'a str,
    ) -> Fut<'a, BatchMovePreview> {
        Box::pin(async move {
            check_batch_move(req)?;
            let body = batch_move_value(req, None).to_string();
            let reply =
                self.post("/people/lifecycle/placements/batch/preview", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            batch_move_preview_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed placement batch preview".into()))
        })
    }

    fn submit_move_batch<'a>(
        &'a self,
        req: &'a BatchMoveInput,
        token: &'a str,
        key: &'a str,
    ) -> Fut<'a, BatchMoveSubmitted> {
        Box::pin(async move {
            check_batch_move(req)?;
            let token = token.trim();
            if token.chars().count() != 64 {
                return Err(PeopleError::Invalid(
                    "Preview this batch before submitting it.".into(),
                ));
            }
            let body = batch_move_value(req, Some(token)).to_string();
            let reply =
                self.post("/people/lifecycle/placements/batch/submit", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            batch_move_submitted_of(&data, req.items.len()).ok_or_else(|| {
                PeopleError::Unavailable("malformed placement batch result".into())
            })
        })
    }

    fn get_payroll_summary<'a>(&'a self) -> Fut<'a, PayrollSummary> {
        Box::pin(async move {
            let reply = self.get("/people/summary")?;
            let data = data_of(&reply.body)?;
            payroll_summary_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed payroll summary".into()))
        })
    }

    fn get_payroll_month<'a>(&'a self, month: &'a str) -> Fut<'a, Vec<PayrollMonthRow>> {
        Box::pin(async move {
            let month = month.trim();
            if !payroll_month_ok(month) {
                return Err(PeopleError::Invalid(
                    "Use a calendar payroll month in YYYY-MM form.".into(),
                ));
            }
            let suffix = format!("/people/payroll/summary?payMonth={}", escape(month));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let rows = payroll_months_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed payroll month".into()))?;
            if rows.iter().any(|row| row.pay_month != month) {
                return Err(PeopleError::Unavailable(
                    "payroll month mismatch".into(),
                ));
            }
            Ok(rows)
        })
    }

    fn get_posting_options<'a>(&'a self) -> Fut<'a, PostingOptions> {
        Box::pin(async move {
            let reply = self.get("/people/payroll/posting-options")?;
            let data = data_of(&reply.body)?;
            posting_options_of(&data)
                .ok_or_else(|| PeopleError::Unavailable("malformed posting options".into()))
        })
    }

    fn get_thai_configuration<'a>(&'a self) -> Fut<'a, ThaiConfiguration> {
        Box::pin(async move {
            let reply = self.get("/people/payroll/thai-configuration")?;
            let data = data_of(&reply.body)?;
            thai_configuration_of(&data).ok_or_else(|| {
                PeopleError::Unavailable("malformed Thai payroll configuration".into())
            })
        })
    }

    fn create_thai_profile<'a>(
        &'a self,
        req: &'a ThaiProfileCreate,
        key: &'a str,
    ) -> Fut<'a, ThaiProfileCreated> {
        Box::pin(async move {
            check_thai_profile_create(req)?;
            let body = thai_profile_create_value(req).to_string();
            let reply = self.post("/people/payroll/thai-profiles", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let expected_id = format!("thai-payroll-profile-{key}");
            thai_profile_created_of(&data, &expected_id).ok_or_else(|| {
                PeopleError::Unavailable("malformed Thai payroll profile result".into())
            })
        })
    }

    fn decide_thai_profile<'a>(
        &'a self,
        req: &'a ThaiProfileDecision,
        key: &'a str,
    ) -> Fut<'a, ThaiProfileDecided> {
        Box::pin(async move {
            check_thai_profile_decision(req)?;
            let body = thai_profile_decision_value(req).to_string();
            let suffix = format!(
                "/people/payroll/thai-profiles/{}/decision",
                escape(req.id.trim())
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            thai_profile_decided_of(&data, req).ok_or_else(|| {
                PeopleError::Unavailable("malformed Thai payroll profile decision".into())
            })
        })
    }

    fn get_posting_prerequisites<'a>(
        &'a self,
        pay_group_id: Option<&'a str>,
    ) -> Fut<'a, PostingView> {
        Box::pin(async move {
            let requested = match pay_group_id {
                Some(value) if !value.trim().is_empty() => Some(value.trim()),
                _ => None,
            };
            let suffix = match requested {
                Some(value) => {
                    if !query_id_ok(value) {
                        return Err(PeopleError::Invalid(
                            "pay group id is invalid".into(),
                        ));
                    }
                    format!(
                        "/people/payroll/posting-prerequisites?payGroupId={}",
                        escape(value)
                    )
                }
                _ => "/people/payroll/posting-prerequisites".to_owned(),
            };
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let view = posting_view_of(&data).ok_or_else(|| {
                PeopleError::Unavailable("malformed posting prerequisites".into())
            })?;
            let company = self.context.as_ref().map(|context| context.company());
            let mismatch = company.is_some_and(|want| want != view.company_id)
                || match (requested, view.selection.as_ref()) {
                    (Some(want), Some(selection)) => selection.id != want,
                    (None, Some(_)) => true,
                    _ => false,
                };
            if mismatch {
                return Err(PeopleError::Unavailable(
                    "posting prerequisites scope mismatch".into(),
                ));
            }
            Ok(view)
        })
    }

    fn create_posting_chart<'a>(
        &'a self,
        req: &'a PostingChartCreate,
        key: &'a str,
    ) -> Fut<'a, PostingChartCreated> {
        Box::pin(async move {
            check_posting_chart(req)?;
            let body = posting_chart_value(req).to_string();
            let reply = self.post(
                "/people/payroll/posting-prerequisites/charts",
                &body,
                Some(key),
            )?;
            let data = data_of(&reply.body)?;
            posting_chart_created_of(&data).ok_or_else(|| {
                PeopleError::Unavailable("malformed posting chart result".into())
            })
        })
    }

    fn create_posting_account<'a>(
        &'a self,
        req: &'a PostingAccountCreate,
        key: &'a str,
    ) -> Fut<'a, PostingAccountCreated> {
        Box::pin(async move {
            check_posting_account(req)?;
            let body = posting_account_value(req).to_string();
            let reply = self.post(
                "/people/payroll/posting-prerequisites/accounts",
                &body,
                Some(key),
            )?;
            let data = data_of(&reply.body)?;
            posting_account_created_of(&data).ok_or_else(|| {
                PeopleError::Unavailable("malformed posting account result".into())
            })
        })
    }

    fn create_posting_period<'a>(
        &'a self,
        req: &'a PostingPeriodCreate,
        key: &'a str,
    ) -> Fut<'a, PostingPeriodCreated> {
        Box::pin(async move {
            check_posting_period(req)?;
            let body = posting_period_value(req).to_string();
            let reply = self.post(
                "/people/payroll/posting-prerequisites/periods",
                &body,
                Some(key),
            )?;
            let data = data_of(&reply.body)?;
            posting_period_created_of(&data).ok_or_else(|| {
                PeopleError::Unavailable("malformed posting period result".into())
            })
        })
    }

    fn create_posting_rate<'a>(
        &'a self,
        req: &'a PostingRateCreate,
        key: &'a str,
    ) -> Fut<'a, PostingRateCreated> {
        Box::pin(async move {
            check_posting_rate(req)?;
            let body = posting_rate_value(req).to_string();
            let reply = self.post(
                "/people/payroll/posting-prerequisites/rates",
                &body,
                Some(key),
            )?;
            let data = data_of(&reply.body)?;
            posting_rate_created_of(&data).ok_or_else(|| {
                PeopleError::Unavailable("malformed posting rate result".into())
            })
        })
    }

    fn get_explorer_detail<'a>(
        &'a self,
        kind: &'a str,
        id: &'a str,
        tab: &'a str,
    ) -> Fut<'a, ExplorerDetail> {
        Box::pin(async move {
            let kind = kind.trim();
            let id = id.trim();
            let tab = tab.trim();
            if !EXPLORER_KINDS.contains(&kind) {
                return Err(PeopleError::Invalid(
                    "Choose a current directory item.".into(),
                ));
            }
            if !query_id_ok(id) {
                return Err(PeopleError::Invalid("directory item id is required".into()));
            }
            if tab.is_empty() || tab.chars().count() > 40 {
                return Err(PeopleError::Invalid("Choose a directory section.".into()));
            }
            let request_tab = if tab.eq_ignore_ascii_case("working-time") {
                if kind == "person" {
                    "profile"
                } else {
                    "overview"
                }
            } else {
                tab
            };
            let suffix = format!(
                "/people/explorer-detail?kind={}&id={}&tab={}",
                escape(kind),
                escape(id),
                escape(request_tab)
            );
            let Some(reply) = self.get_opt(&suffix, &["EXPLORER_ITEM_NOT_FOUND"])? else {
                return Err(PeopleError::NotFound);
            };
            let data = data_of(&reply.body)?;
            explorer_detail_of(&data, kind, id, request_tab).ok_or_else(|| {
                PeopleError::Unavailable("malformed directory explorer detail".into())
            })
        })
    }

    fn list_country_packs<'a>(&'a self) -> Fut<'a, Vec<CountryPack>> {
        Box::pin(async move {
            let reply = self.get("/people/country-packs")?;
            let data = data_of(&reply.body)?;
            rows_of(&data, "country packs")?
                .iter()
                .map(|row| {
                    country_pack_of(row).ok_or_else(|| {
                        PeopleError::Unavailable("malformed country pack".into())
                    })
                })
                .collect::<Result<Vec<CountryPack>, PeopleError>>()
        })
    }

    fn create_country_pack<'a>(
        &'a self,
        req: &'a CountryPackCreate,
        key: &'a str,
    ) -> Fut<'a, CountryPackCreated> {
        Box::pin(async move {
            check_country_pack_create(req)?;
            let body = country_pack_create_value(req).to_string();
            let reply = self.post("/people/country-packs", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            country_pack_created_of(&data, req).ok_or_else(|| {
                PeopleError::Unavailable("malformed country pack result".into())
            })
        })
    }

    fn transition_country_pack<'a>(
        &'a self,
        req: &'a CountryPackTransition,
        key: &'a str,
    ) -> Fut<'a, CountryPackTransitioned> {
        Box::pin(async move {
            check_country_pack_transition(req)?;
            let body = country_pack_transition_value(req).to_string();
            let suffix = format!(
                "/people/country-packs/{}/transition",
                escape(req.id.trim())
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            country_pack_transitioned_of(&data, req).ok_or_else(|| {
                PeopleError::Unavailable("malformed country pack transition result".into())
            })
        })
    }

    fn get_holding_templates<'a>(&'a self) -> Fut<'a, HoldingTemplatesData> {
        Box::pin(async move {
            let reply = self.get("/people/hr-settings?topic=templates")?;
            let data = data_of(&reply.body)?;
            if req_str(&data, "topic").as_deref() != Some("templates") {
                return Err(PeopleError::Unavailable(
                    "malformed holding templates".into(),
                ));
            }
            let holding = data
                .get("holding")
                .ok_or_else(|| PeopleError::Unavailable("malformed holding templates".into()))?;
            holding_templates_of(holding).ok_or_else(|| {
                PeopleError::Unavailable("malformed holding templates".into())
            })
        })
    }

    fn publish_holding_template<'a>(
        &'a self,
        req: &'a HoldingTemplatePublish,
        key: &'a str,
    ) -> Fut<'a, HoldingTemplatePublished> {
        Box::pin(async move {
            check_holding_template_publish(req)?;
            let body = holding_template_publish_value(req).to_string();
            let reply = self.post("/people/templates/publish", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            holding_template_published_of(&data, req).ok_or_else(|| {
                PeopleError::Unavailable("malformed holding template publish result".into())
            })
        })
    }

    fn preview_holding_template<'a>(
        &'a self,
        req: &'a HoldingTemplatePreview,
        key: &'a str,
    ) -> Fut<'a, HoldingTemplateAdopted> {
        Box::pin(async move {
            check_holding_template_preview(req)?;
            let body = holding_template_preview_value(req).to_string();
            let reply = self.post("/people/templates/preview", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            holding_template_adopted_of(&data).ok_or_else(|| {
                PeopleError::Unavailable("malformed holding template preview".into())
            })
        })
    }

    fn adopt_holding_template<'a>(
        &'a self,
        req: &'a HoldingTemplateAdopt,
        key: &'a str,
    ) -> Fut<'a, HoldingTemplateAdopted> {
        Box::pin(async move {
            check_holding_template_adopt(req)?;
            let body = holding_template_adopt_value(req).to_string();
            let reply = self.post("/people/templates/adopt", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            holding_template_adopted_of(&data).ok_or_else(|| {
                PeopleError::Unavailable("malformed holding template adopt result".into())
            })
        })
    }

    fn create_time_entry<'a>(
        &'a self,
        req: &'a TimeEntryCreate,
        key: &'a str,
    ) -> Fut<'a, TimeEntryCommanded> {
        Box::pin(async move {
            check_time_entry_create(req)?;
            let body = time_entry_create_value(req).to_string();
            let reply = self.post("/people/time-entries", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let commanded = time_entry_commanded_of(&data, None, "submitted").ok_or_else(|| {
                PeopleError::Unavailable("malformed time entry result".into())
            })?;
            if commanded.version != 1 {
                return Err(PeopleError::Unavailable(
                    "malformed time entry result".into(),
                ));
            }
            Ok(commanded)
        })
    }

    fn update_time_entry<'a>(
        &'a self,
        req: &'a TimeEntryUpdate,
        key: &'a str,
    ) -> Fut<'a, TimeEntryCommanded> {
        Box::pin(async move {
            check_time_entry_update(req)?;
            let body = time_entry_update_value(req).to_string();
            let suffix = format!("/people/time-entries/{}", escape(req.id.trim()));
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            time_entry_commanded_of(
                &data,
                Some((req.id.trim(), req.expected_version + 1)),
                "submitted",
            )
            .ok_or_else(|| PeopleError::Unavailable("malformed time entry result".into()))
        })
    }

    fn reject_time_entry<'a>(
        &'a self,
        req: &'a TimeEntryReview,
        key: &'a str,
    ) -> Fut<'a, TimeEntryCommanded> {
        Box::pin(async move {
            check_time_entry_review(req)?;
            let body = time_entry_review_value(req).to_string();
            let suffix = format!("/people/time-entries/{}/reject", escape(req.id.trim()));
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            time_entry_commanded_of(
                &data,
                Some((req.id.trim(), req.expected_version + 1)),
                "rejected",
            )
            .ok_or_else(|| PeopleError::Unavailable("malformed time entry result".into()))
        })
    }

    fn approve_time_entry<'a>(
        &'a self,
        req: &'a TimeEntryApprove,
        key: &'a str,
    ) -> Fut<'a, TimeEntryCommanded> {
        Box::pin(async move {
            check_time_entry_approve(req)?;
            let body = serde_json::json!({"expectedVersion": req.expected_version}).to_string();
            let suffix = format!("/people/time-entries/{}/approve", escape(req.id.trim()));
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            time_entry_commanded_of(
                &data,
                Some((req.id.trim(), req.expected_version + 1)),
                "approved",
            )
            .ok_or_else(|| PeopleError::Unavailable("malformed time entry result".into()))
        })
    }

    fn get_payment_batch<'a>(&'a self, run_id: &'a str) -> Fut<'a, PaymentBatchView> {
        Box::pin(async move {
            if !query_id_ok(run_id) {
                return Err(PeopleError::Invalid("payroll run id is required".into()));
            }
            let suffix = format!("/people/payroll/runs/{}", escape(run_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let (actor_id, permissions, branch_id, department_id) =
                payment_context_of(&reply.body)
                    .ok_or_else(|| PeopleError::Unavailable("malformed payment batch".into()))?;
            payment_view_of(&data, run_id, actor_id, permissions, branch_id, department_id)
                .ok_or_else(|| PeopleError::Unavailable("malformed payment batch".into()))
        })
    }

    fn create_payment_batch<'a>(
        &'a self,
        req: &'a PaymentCreate,
        key: &'a str,
    ) -> Fut<'a, PaymentCreated> {
        Box::pin(async move {
            check_payment_create(req)?;
            let mut object = serde_json::Map::new();
            object.insert(
                "sourceType".to_owned(),
                Value::String(req.source_type.clone()),
            );
            object.insert(
                "sourceId".to_owned(),
                Value::String(req.source_id.clone()),
            );
            object.insert(
                "formatCode".to_owned(),
                Value::String(req.format_code.clone()),
            );
            if let Some(bank) = &req.bank_account_id {
                object.insert("bankAccountId".to_owned(), Value::String(bank.clone()));
            }
            let body = Value::Object(object).to_string();
            let reply = self.post("/people/payments/batches", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let created = PaymentCreated {
                id: req_str(&data, "id").unwrap_or_default(),
                status: req_str(&data, "status").unwrap_or_default(),
                total_minor: data.get("totalMinor").and_then(Value::as_i64).unwrap_or(0),
                item_count: data.get("itemCount").and_then(Value::as_i64).unwrap_or(0),
            };
            if !query_id_ok(&created.id)
                || created.status != "draft"
                || created.total_minor <= 0
                || created.item_count < 1
                || data.get("totalMinor").and_then(Value::as_i64) != Some(created.total_minor)
                || data.get("itemCount").and_then(Value::as_i64) != Some(created.item_count)
            {
                return Err(PeopleError::Unavailable(
                    "malformed payment batch result".into(),
                ));
            }
            Ok(created)
        })
    }

    fn approve_payment_batch<'a>(
        &'a self,
        req: &'a PaymentApprove,
        key: &'a str,
    ) -> Fut<'a, PaymentApproved> {
        Box::pin(async move {
            check_payment_version(&req.id, req.expected_version)?;
            let body = serde_json::json!({"expectedVersion": req.expected_version}).to_string();
            let suffix = format!("/people/payments/batches/{}/approve", escape(&req.id));
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let approved = PaymentApproved {
                id: req_str(&data, "id").unwrap_or_default(),
                status: req_str(&data, "status").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
            };
            if approved.id != req.id
                || approved.status != "approved"
                || approved.version != req.expected_version + 1
            {
                return Err(PeopleError::Unavailable(
                    "malformed payment batch result".into(),
                ));
            }
            Ok(approved)
        })
    }

    fn retry_payment_batch<'a>(
        &'a self,
        req: &'a PaymentRetry,
        key: &'a str,
    ) -> Fut<'a, PaymentRetried> {
        Box::pin(async move {
            check_payment_version(&req.id, req.expected_version)?;
            let body = serde_json::json!({"expectedVersion": req.expected_version}).to_string();
            let suffix = format!("/people/payments/batches/{}/retry", escape(&req.id));
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let retried = PaymentRetried {
                id: req_str(&data, "id").unwrap_or_default(),
                status: req_str(&data, "status").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
                retry_items: data.get("retryItems").and_then(Value::as_i64).unwrap_or(0),
            };
            if retried.id != req.id
                || retried.status != "draft"
                || retried.version != req.expected_version + 1
                || retried.retry_items < 1
                || data.get("retryItems").and_then(Value::as_i64) != Some(retried.retry_items)
            {
                return Err(PeopleError::Unavailable(
                    "malformed payment batch result".into(),
                ));
            }
            Ok(retried)
        })
    }

    fn export_payment_batch<'a>(
        &'a self,
        req: &'a PaymentExport,
        key: &'a str,
    ) -> Fut<'a, PaymentExported> {
        Box::pin(async move {
            if !query_id_ok(&req.id) {
                return Err(PeopleError::Invalid("payment batch id is required".into()));
            }
            let suffix = format!("/people/payments/batches/{}/export", escape(&req.id));
            let reply = self.post(&suffix, "{}", Some(key))?;
            let data = data_of(&reply.body)?;
            let exported = PaymentExported {
                id: req_str(&data, "id").unwrap_or_default(),
                status: req_str(&data, "status").unwrap_or_default(),
                file_key: req_str(&data, "fileKey").unwrap_or_default(),
                checksum: req_str(&data, "checksum").unwrap_or_default(),
                item_count: data.get("itemCount").and_then(Value::as_i64).unwrap_or(0),
                total_minor: data.get("totalMinor").and_then(Value::as_i64).unwrap_or(0),
                synthetic: data.get("synthetic").and_then(Value::as_bool).unwrap_or(false),
            };
            if exported.id != req.id
                || exported.status != "exported"
                || exported.file_key.is_empty()
                || !run_digest_ok(&exported.checksum)
                || exported.item_count < 1
                || exported.total_minor <= 0
                || !exported.synthetic
            {
                return Err(PeopleError::Unavailable(
                    "malformed payment batch result".into(),
                ));
            }
            Ok(exported)
        })
    }

    fn confirm_payment_batch<'a>(
        &'a self,
        req: &'a PaymentConfirm,
        key: &'a str,
    ) -> Fut<'a, PaymentConfirmed> {
        Box::pin(async move {
            check_payment_confirm(req)?;
            let body = payment_confirm_value(req).to_string();
            let suffix = format!("/people/payments/batches/{}/confirm", escape(&req.id));
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let confirmed = PaymentConfirmed {
                id: req_str(&data, "id").unwrap_or_default(),
                status: req_str(&data, "status").unwrap_or_default(),
                confirmed: data.get("confirmed").and_then(Value::as_i64).unwrap_or(-1),
                failed: data.get("failed").and_then(Value::as_i64).unwrap_or(-1),
            };
            if confirmed.id != req.id
                || !matches!(confirmed.status.as_str(), "partially_settled" | "settled")
                || confirmed.confirmed < 0
                || confirmed.failed < 0
                || confirmed.confirmed + confirmed.failed != req.rows.len() as i64
            {
                return Err(PeopleError::Unavailable(
                    "malformed payment batch result".into(),
                ));
            }
            Ok(confirmed)
        })
    }

    fn import_payment_batch<'a>(
        &'a self,
        req: &'a PaymentImport,
        key: &'a str,
    ) -> Fut<'a, PaymentConfirmed> {
        Box::pin(async move {
            check_payment_import(req)?;
            let rows = parse_payment_import_csv(&req.csv)?;
            let body = payment_import_value(req).to_string();
            let suffix = format!(
                "/people/payments/batches/{}/import-result",
                escape(&req.id)
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let confirmed = PaymentConfirmed {
                id: req_str(&data, "id").unwrap_or_default(),
                status: req_str(&data, "status").unwrap_or_default(),
                confirmed: data.get("confirmed").and_then(Value::as_i64).unwrap_or(-1),
                failed: data.get("failed").and_then(Value::as_i64).unwrap_or(-1),
            };
            if confirmed.id != req.id
                || !matches!(confirmed.status.as_str(), "partially_settled" | "settled")
                || confirmed.confirmed < 0
                || confirmed.failed < 0
                || confirmed.confirmed + confirmed.failed != rows.len() as i64
            {
                return Err(PeopleError::Unavailable(
                    "malformed payment batch result".into(),
                ));
            }
            Ok(confirmed)
        })
    }

    fn get_payment_batch_file<'a>(&'a self, id: &'a str) -> Fut<'a, String> {
        Box::pin(async move {
            if !query_id_ok(id) {
                return Err(PeopleError::Invalid("payment batch id is required".into()));
            }
            let suffix = format!("/people/payments/batches/{}/file", escape(id));
            let reply = self.get(&suffix)?;
            if reply.body.len() > 2_000_000 {
                return Err(PeopleError::Unavailable("malformed payment batch file".into()));
            }
            Ok(reply.body)
        })
    }

    fn get_mapping_workspace<'a>(&'a self) -> Fut<'a, MappingWorkspace> {
        Box::pin(async move {
            let reply = self.get("/people/payroll/posting-options")?;
            let data = data_of(&reply.body)?;
            mapping_workspace_of(&data).ok_or_else(|| {
                PeopleError::Unavailable("malformed payroll account mappings".into())
            })
        })
    }

    fn list_cost_assignments<'a>(
        &'a self,
        engagement_id: &'a str,
    ) -> Fut<'a, Vec<CostAssignmentRow>> {
        Box::pin(async move {
            if !query_id_ok(engagement_id.trim()) {
                return Err(PeopleError::Invalid("engagement id is required".into()));
            }
            let suffix = format!(
                "/people/payroll/cost-assignments/{}",
                escape(engagement_id.trim())
            );
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            cost_assignments_of(&data).ok_or_else(|| {
                PeopleError::Unavailable("malformed cost assignments".into())
            })
        })
    }

    fn save_account_mapping<'a>(
        &'a self,
        req: &'a AccountMappingSave,
        key: &'a str,
    ) -> Fut<'a, AccountMappingSaved> {
        Box::pin(async move {
            check_account_mapping_save(req)?;
            let body = account_mapping_save_value(req).to_string();
            let suffix = format!(
                "/people/payroll/pay-groups/{}/account-mappings",
                escape(req.pay_group_id.trim())
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            account_mapping_saved_of(&data, req, key).ok_or_else(|| {
                PeopleError::Unavailable("malformed payroll account mapping result".into())
            })
        })
    }

    fn approve_account_mapping<'a>(
        &'a self,
        req: &'a AccountMappingApprove,
        key: &'a str,
    ) -> Fut<'a, AccountMappingApproved> {
        Box::pin(async move {
            check_account_mapping_approve(req)?;
            let body = serde_json::json!({ "expectedVersion": req.expected_version }).to_string();
            let suffix = format!(
                "/people/payroll/account-mappings/{}/approve",
                escape(req.id.trim())
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            account_mapping_approved_of(&data, req).ok_or_else(|| {
                PeopleError::Unavailable("malformed payroll account mapping result".into())
            })
        })
    }

    fn verify_cost_assignment<'a>(
        &'a self,
        req: &'a CostAssignmentVerify,
        key: &'a str,
    ) -> Fut<'a, CostAssignmentVerified> {
        Box::pin(async move {
            check_cost_assignment_verify(req)?;
            let body = serde_json::json!({
                "expectedVersion": req.expected_version,
                "evidenceRef": req.evidence_ref.trim(),
            })
            .to_string();
            let suffix = format!(
                "/people/payroll/cost-assignments/{}/verify",
                escape(req.id.trim())
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            cost_assignment_verified_of(&data, req).ok_or_else(|| {
                PeopleError::Unavailable("malformed cost assignment result".into())
            })
        })
    }

    fn create_engagement<'a>(
        &'a self,
        req: &'a EngagementCreate,
        key: &'a str,
    ) -> Fut<'a, EngagementCreated> {
        Box::pin(async move {
            check_engagement_create(req)?;
            let body = engagement_create_value(req).to_string();
            let reply = self.post("/people/engagements", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            engagement_created_of(&data, req).ok_or_else(|| {
                PeopleError::Unavailable("malformed engagement result".into())
            })
        })
    }

    fn assign_engagement_pay_group<'a>(
        &'a self,
        req: &'a EngagementPayGroupAssign,
        key: &'a str,
    ) -> Fut<'a, EngagementPayGroupAssigned> {
        Box::pin(async move {
            check_engagement_pay_group_assign(req)?;
            let body = serde_json::json!({
                "payGroupId": match &req.pay_group_id {
                    Some(value) => Value::String(value.trim().to_owned()),
                    None => Value::Null,
                },
                "expectedVersion": req.expected_version,
            })
            .to_string();
            let suffix = format!(
                "/people/engagements/{}/pay-group",
                escape(req.id.trim())
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            engagement_pay_group_assigned_of(&data, req).ok_or_else(|| {
                PeopleError::Unavailable("malformed engagement pay-group result".into())
            })
        })
    }

    fn transition_engagement<'a>(
        &'a self,
        req: &'a EngagementTransition,
        key: &'a str,
    ) -> Fut<'a, EngagementTransitioned> {
        Box::pin(async move {
            check_engagement_transition(req)?;
            let body = serde_json::json!({
                "status": req.status.trim(),
                "expectedVersion": req.expected_version,
                "endDate": match &req.end_date {
                    Some(value) => Value::String(value.trim().to_owned()),
                    None => Value::Null,
                },
            })
            .to_string();
            let suffix = format!(
                "/people/engagements/{}/transition",
                escape(req.id.trim())
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            engagement_transitioned_of(&data, req).ok_or_else(|| {
                PeopleError::Unavailable("malformed engagement transition result".into())
            })
        })
    }

    fn create_compensation<'a>(
        &'a self,
        req: &'a CompensationCreate,
        key: &'a str,
    ) -> Fut<'a, CompensationCreated> {
        Box::pin(async move {
            check_compensation_create(req)?;
            let body = compensation_create_value(req).to_string();
            let reply = self.post("/people/compensation", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            compensation_created_of(&data, key).ok_or_else(|| {
                PeopleError::Unavailable("malformed compensation result".into())
            })
        })
    }

    fn transition_compensation<'a>(
        &'a self,
        req: &'a CompensationTransition,
        key: &'a str,
    ) -> Fut<'a, CompensationTransitioned> {
        Box::pin(async move {
            check_compensation_transition(req)?;
            let body = serde_json::json!({
                "status": req.status.trim(),
                "expectedVersion": req.expected_version,
            })
            .to_string();
            let suffix = format!(
                "/people/compensation/{}/transition",
                escape(req.id.trim())
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            compensation_transitioned_of(&data, req).ok_or_else(|| {
                PeopleError::Unavailable("malformed compensation transition result".into())
            })
        })
    }

    fn create_pay_group<'a>(
        &'a self,
        req: &'a PayGroupCreate,
        key: &'a str,
    ) -> Fut<'a, PayGroupCreated> {
        Box::pin(async move {
            check_pay_group_create(req)?;
            let body = serde_json::json!({
                "name": req.name.trim(),
                "countryCode": req.country_code.trim(),
                "currency": req.currency.trim(),
                "frequency": req.frequency.trim(),
                "timezone": req.timezone.trim(),
                "overtimeMultiplierBps": req.overtime_multiplier_bps,
                "prorationMethod": req.proration_method.trim(),
            })
            .to_string();
            let reply = self.post("/people/pay-groups", &body, Some(key))?;
            let data = data_of(&reply.body)?;
            pay_group_created_of(&data, req).ok_or_else(|| {
                PeopleError::Unavailable("malformed pay-group result".into())
            })
        })
    }

    fn get_access_metadata<'a>(&'a self) -> Fut<'a, AccessMetadata> {
        Box::pin(async move {
            let reply = self.get("/people/access/tree")?;
            let data = data_of(&reply.body)?;
            access_metadata_of(&data).ok_or_else(|| {
                PeopleError::Unavailable("malformed people access metadata".into())
            })
        })
    }

    fn list_access_entries<'a>(
        &'a self,
        node: &'a str,
        query: &'a str,
        cursor: &'a str,
    ) -> Fut<'a, AccessEntriesPage> {
        Box::pin(async move {
            let node = node.trim();
            let query = query.trim();
            if query.chars().count() > 200 {
                return Err(PeopleError::Invalid(
                    "Keep the access search within 200 characters.".into(),
                ));
            }
            let mut suffix = format!(
                "/people/access/entries?node={}&q={}",
                escape(node),
                escape(query)
            );
            let cursor = cursor.trim();
            if !cursor.is_empty() {
                suffix.push_str(&format!("&cursor={}", escape(cursor)));
            }
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let page = access_page_of(&data).ok_or_else(|| {
                PeopleError::Unavailable("malformed people access entries".into())
            })?;
            if !query.is_empty() {
                let q = query.to_lowercase();
                let foreign = page.items.iter().any(|item| {
                    !format!("{} {}", item.label, item.email.as_deref().unwrap_or_default())
                        .to_lowercase()
                        .contains(&q)
                });
                if foreign {
                    return Err(PeopleError::Unavailable(
                        "malformed people access entries".into(),
                    ));
                }
            }
            Ok(page)
        })
    }

    fn get_access_detail<'a>(&'a self, id: &'a str) -> Fut<'a, AccessDetail> {
        Box::pin(async move {
            let id = id.trim();
            if id.is_empty() || id.chars().count() > 2000 {
                return Err(PeopleError::Invalid(
                    "access object id is required".into(),
                ));
            }
            let suffix = format!("/people/access/objects/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["ACCESS_OBJECT_NOT_FOUND"])? else {
                return Err(PeopleError::NotFound);
            };
            let data = data_of(&reply.body)?;
            access_detail_of(&data, id)
                .ok_or_else(|| PeopleError::Unavailable("malformed access detail".into()))
        })
    }

    fn compare_access<'a>(&'a self, ids: &'a [String]) -> Fut<'a, AccessComparison> {
        Box::pin(async move {
            if ids.is_empty() || ids.len() > 4 {
                return Err(PeopleError::Invalid(
                    "Choose one assignment for each of up to four people.".into(),
                ));
            }
            let mut seen = std::collections::HashSet::new();
            let mut want: Vec<&str> = Vec::with_capacity(ids.len());
            let mut parts = String::new();
            for id in ids {
                let id = id.trim();
                if id.is_empty() || !seen.insert(id.to_owned()) {
                    return Err(PeopleError::Invalid(
                        "Choose one assignment for each of up to four people.".into(),
                    ));
                }
                want.push(id);
                parts.push_str(&format!("assignment={}&", escape(id)));
            }
            parts.pop();
            let suffix = format!("/people/access/compare?{parts}");
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let comparison = access_comparison_of(&data).ok_or_else(|| {
                PeopleError::Unavailable("malformed access comparison".into())
            })?;
            let foreign_decision = match data.get("decisions") {
                Some(Value::Array(rows)) => rows.iter().any(|row| {
                    !row.get("assignmentId")
                        .and_then(Value::as_str)
                        .is_some_and(|owner| want.contains(&owner))
                }),
                _ => false,
            };
            if foreign_decision
                || comparison.assignments.len() != want.len()
                || comparison
                    .assignments
                    .iter()
                    .zip(&want)
                    .any(|(row, asked)| row.id != *asked)
            {
                return Err(PeopleError::Unavailable(
                    "access comparison mismatch".into(),
                ));
            }
            Ok(comparison)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::future::Future;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

    #[test]
    fn package_required_403_maps_to_unavailable_with_server_message() {
        let err = FetchError::Http {
            status: 403,
            code: Some("PACKAGE_REQUIRED".to_owned()),
            message: "This Benefits work requires its purchased capability or retained history."
                .to_owned(),
        }
        .into_error();
        assert!(
            matches!(err, PeopleError::Unavailable(ref m) if m.contains("purchased capability"))
        );
        let err = FetchError::Http {
            status: 403,
            code: Some("MODULE_UNAVAILABLE".to_owned()),
            message: "module unavailable".to_owned(),
        }
        .into_error();
        assert!(matches!(err, PeopleError::Unavailable(_)));
        let err = FetchError::Http {
            status: 403,
            code: Some("PERMISSION_REQUIRED".to_owned()),
            message: "Your selected role does not grant this permission.".to_owned(),
        }
        .into_error();
        assert_eq!(
            err,
            PeopleError::Forbidden(
                "Your selected role does not grant this permission.".to_owned()
            )
        );
        assert_ne!(err, PeopleError::Unauthorized);
        assert_eq!(
            err.to_string(),
            "forbidden: Your selected role does not grant this permission."
        );
        let err = FetchError::Http {
            status: 403,
            code: None,
            message: "denied".to_owned(),
        }
        .into_error();
        assert_eq!(err, PeopleError::Forbidden("denied".to_owned()));
        let err = FetchError::Http {
            status: 401,
            code: Some("UNAUTHENTICATED".to_owned()),
            message: "Sign in to continue.".to_owned(),
        }
        .into_error();
        assert_eq!(err, PeopleError::Unauthorized);
    }

    #[test]
    fn advance_workspace_requires_authoritative_actor() {
        let valid = serde_json::json!({
            "items": [],
            "options": [],
            "actor": {"userId": "approver-1", "permissions": ["payroll.approve"]}
        });
        let found = advance_workspace_of(&valid).expect("workspace");
        assert_eq!(found.actor_id, "approver-1");
        assert_eq!(found.permissions, vec!["payroll.approve".to_owned()]);

        let empty_permissions = serde_json::json!({
            "items": [],
            "options": [],
            "actor": {"userId": "reader-1", "permissions": []}
        });
        let found = advance_workspace_of(&empty_permissions).expect("workspace");
        assert_eq!(found.actor_id, "reader-1");
        assert!(found.permissions.is_empty());

        for bad in [
            serde_json::json!({"items": [], "options": [], "actor": null}),
            serde_json::json!({"items": [], "options": [], "actor": {"permissions": []}}),
            serde_json::json!({"items": [], "options": [], "actor": {"userId": "", "permissions": []}}),
            serde_json::json!({"items": [], "options": [], "actor": {"userId": " approver-1 ", "permissions": []}}),
            serde_json::json!({"items": [], "options": [], "actor": {"userId": "approver-1"}}),
            serde_json::json!({"items": [], "options": [], "actor": {"userId": "approver-1", "permissions": "payroll.approve"}}),
            serde_json::json!({"items": [], "options": [], "actor": {"userId": "approver-1", "permissions": [1]}}),
            serde_json::json!({"items": [], "options": [], "actor": {"userId": "approver-1", "permissions": ["payroll.read"]}}),
            serde_json::json!({"items": [], "options": [], "actor": {"userId": "approver-1", "permissions": ["payroll.approve", "payroll.approve"]}}),
        ] {
            assert!(advance_workspace_of(&bad).is_none());
        }
    }

    #[test]
    fn advance_workspace_legacy_missing_actor_is_read_only() {
        let legacy = serde_json::json!({
            "items": [{
                "id": "advance-1",
                "engagement_id": "engagement-1",
                "person_id": "person-1",
                "status": "pending",
                "version": 1,
                "amount_minor": 10000,
                "installment_count": 3,
                "first_deduction_period": "2026-02-01",
                "currency": "THB",
                "reason": "Medical advance",
                "requested_by": "requester-1",
                "legal_name": "Ada Lovelace",
                "job_title": "Cashier",
                "pay_group_id": "group-1"
            }],
            "options": [{
                "engagement_id": "engagement-1",
                "legal_name": "Ada Lovelace",
                "currency": "THB",
                "pay_group_id": "group-1"
            }]
        });
        let found = advance_workspace_of(&legacy).expect("legacy workspace");
        assert_eq!(found.actor_id, "");
        assert!(found.permissions.is_empty());
        assert_eq!(found.items.len(), 1);
        assert_eq!(found.items[0].id, "advance-1");
        assert!(found.options.is_empty());

        let empty = serde_json::json!({"items": [], "options": []});
        let found = advance_workspace_of(&empty).expect("legacy workspace");
        assert!(found.actor_id.is_empty());
        assert!(found.permissions.is_empty());
        assert!(found.items.is_empty());
        assert!(found.options.is_empty());

        for bad in [
            serde_json::json!({"items": [], "options": [], "actor": null}),
            serde_json::json!({"items": [], "options": [], "actor": "approver-1"}),
            serde_json::json!({"items": [], "options": [], "actor": {"userId": "approver-1"}}),
            serde_json::json!({"items": [], "options": [], "actor": {"userId": "approver-1", "permissions": ["payroll.read"]}}),
        ] {
            assert!(advance_workspace_of(&bad).is_none());
        }
    }

    pub(crate) fn run<T>(future: impl Future<Output = T>) -> T {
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
    pub(crate) struct Rec {
        pub(crate) log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
        pub(crate) replies: Arc<Mutex<VecDeque<Result<(u16, String), String>>>>,
    }

    impl Rec {
        pub(crate) fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                replies: Arc::new(Mutex::new(
                    vec![Ok((status, body.to_owned()))].into_iter().collect(),
                )),
            }
        }

        pub(crate) fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
            self.log.lock().expect("log lock").clone()
        }

        fn step(&self) -> Result<TransportResponse, String> {
            let next = self
                .replies
                .lock()
                .expect("replies lock")
                .pop_front()
                .unwrap_or_else(|| Err("no reply queued".to_owned()));
            next.map(|(status, body)| TransportResponse { status, body })
        }
    }

    impl Transport for Rec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
            ));
            self.step()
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
            self.step()
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                format!("PATCH {body}"),
                url.to_owned(),
                headers.to_vec(),
            ));
            self.step()
        }
    }

    pub(crate) fn http(transport: Rec) -> HttpPeoplePort<Rec> {
        let context =
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context");
        HttpPeoplePort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            transport,
        )
        .with_context(context)
    }

    pub(crate) fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn send_headers_drop_stale_authority_and_extra_cannot_override() {
        fn values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
            headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        let stale = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        let port = HttpPeoplePort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                stale("x-erpx-context-company", "stale-co"),
                stale("x-erpx-context-company", "stale-co-2"),
                stale("x-erpx-context-assignment", "stale-asg"),
                stale("x-erpx-workspace-branch", "stale-branch"),
                stale("x-erpx-workspace-department", "stale-dept"),
                stale("X-ERPX-Context-Module", "stale-module"),
                stale("x-erpx-context-destination", "stale-dest"),
                stale("x-erpx-context-proof", "stale-proof"),
                stale("x-erpx-context-role", "stale-role"),
                stale("x-erpx-context-roles", "stale-roles"),
                stale("x-erpx-requested-company", "stale-req"),
                stale("x-erpx-context-user", "stale-user"),
                stale("x-erpx-context-permissions", "people.read"),
                stale("authorization", "Bearer kept"),
                stale("x-custom", "kept"),
            ],
            Rec::new(200, "{}"),
        )
        .with_context(
            Context::new(
                "co1",
                "asg1",
                7,
                3,
                Some("bkk".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
        )
        .with_context_user("u-1");
        let headers = port.send_headers_with(&[
            stale("x-erpx-context-company", "extra-co"),
            stale("x-erpx-workspace-branch", "extra-branch"),
            stale("x-erpx-context-role", "extra-role"),
            stale("x-erpx-context-user", "extra-user"),
            stale("x-erpx-requested-company", "extra-req"),
            stale("x-erpx-benefits-personal", "1"),
        ]);
        assert_eq!(values(&headers, "x-erpx-context-company"), vec!["co1"]);
        assert_eq!(values(&headers, "x-erpx-context-assignment"), vec!["asg1"]);
        assert_eq!(values(&headers, "x-erpx-workspace-branch"), vec!["bkk"]);
        assert_eq!(
            values(&headers, "x-erpx-workspace-department"),
            vec!["ops"]
        );
        assert_eq!(values(&headers, "x-erpx-context-user"), vec!["u-1"]);
        for name in [
            "x-erpx-context-module",
            "x-erpx-context-destination",
            "x-erpx-context-proof",
            "x-erpx-context-role",
            "x-erpx-context-roles",
            "x-erpx-requested-company",
        ] {
            assert!(values(&headers, name).is_empty(), "{name}");
        }
        assert_eq!(values(&headers, "x-erpx-benefits-personal"), vec!["1"]);
        assert_eq!(values(&headers, "authorization"), vec!["Bearer kept"]);
        assert_eq!(values(&headers, "x-custom"), vec!["kept"]);
        assert_eq!(
            values(&headers, "x-erpx-context-permissions"),
            vec!["people.read"]
        );
        let bare = HttpPeoplePort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                stale("x-erpx-context-company", "stamped-co"),
                stale("x-erpx-context-company", "stamped-co-2"),
                stale("x-erpx-requested-company", "selected-co"),
                stale("x-erpx-context-role", "stale-role"),
                stale("x-erpx-context-user", "stamped-user"),
            ],
            Rec::new(200, "{}"),
        );
        let headers = bare.send_headers();
        assert_eq!(values(&headers, "x-erpx-context-company"), vec!["stamped-co"]);
        assert_eq!(
            values(&headers, "x-erpx-requested-company"),
            vec!["selected-co"]
        );
        assert!(values(&headers, "x-erpx-context-user").is_empty());
        assert!(values(&headers, "x-erpx-context-role").is_empty());
        let invalid = HttpPeoplePort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![stale("X-Erpx-Context-User", "stale-user")],
            Rec::new(200, "{}"),
        )
        .with_context_user("");
        assert!(values(&invalid.send_headers(), "x-erpx-context-user").is_empty());
        let valid = HttpPeoplePort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![stale("X-Erpx-Context-User", "stale-user")],
            Rec::new(200, "{}"),
        )
        .with_context_user("u-2");
        assert_eq!(
            values(&valid.send_headers(), "x-erpx-context-user"),
            vec!["u-2"]
        );
    }

    #[test]
    fn with_context_user_rejected_replacement_clears_prior_actor() {
        fn values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
            headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        let long = "x".repeat(257);
        for invalid in ["", "bad\u{1}user", long.as_str()] {
            let port = HttpPeoplePort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![
                    ("authorization".to_owned(), "Bearer kept".to_owned()),
                    ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
                ],
                Rec::new(200, "{}"),
            )
            .with_context(Context::new("co1", "asg1", 7, 3, None, None).expect("context"))
            .with_context_user("u-current");
            let before = port.scope_stamp();
            let port = port.with_context_user(invalid);
            assert_ne!(before, port.scope_stamp());
            let headers = port.send_headers();
            assert!(values(&headers, "x-erpx-context-user").is_empty());
            assert_eq!(values(&headers, "authorization"), vec!["Bearer kept"]);
            assert_eq!(values(&headers, "x-erpx-context-company"), vec!["co1"]);
            let cleared = port.scope_stamp();
            let port = port.with_context_user(invalid);
            assert_eq!(cleared, port.scope_stamp());
            let port = port.with_context_user("u-next");
            assert_eq!(
                values(&port.send_headers(), "x-erpx-context-user"),
                vec!["u-next"]
            );
            let port = port.with_context(
                Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context"),
            );
            let headers = port.send_headers();
            assert_eq!(values(&headers, "x-erpx-context-user"), vec!["u-next"]);
            assert_eq!(values(&headers, "x-erpx-workspace-branch"), vec!["bkk"]);
        }
    }

    #[test]
    fn stamped_context_user_survives_payroll_company_switch_on_read_and_write() {
        fn values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
            headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        let digest = "a".repeat(64);
        let detail_body = |company: &str| {
            format!(
                r#"{{"data":{{"run":{{"id":"run-1","company_id":"{company}","status":"preview","mode":"production","version":2,"input_digest":"{digest}","submitted_by":null,"approved_by":null,"posted_by":null,"adjustment_of_run_id":null}}}},"context":{{"userId":"u-active","companyId":"{company}"}}}}"#
            )
        };
        let calc_body = r#"{"data":{"id":"run-1","status":"preview","version":3,"totals":{"gross":1000,"deductions":100,"employer":50,"net":900,"headcount":2}}}"#;
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            replies: Arc::new(Mutex::new(
                vec![
                    Ok((200, detail_body("co1"))),
                    Ok((200, detail_body("co2"))),
                    Ok((200, calc_body.to_owned())),
                    Ok((200, detail_body("co3"))),
                ]
                .into_iter()
                .collect(),
            )),
        };
        let port = HttpPeoplePort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("x-erpx-context-user".to_owned(), "u-active".to_owned())],
            rec.clone(),
        )
        .with_context(Context::new("co1", "asg1", 7, 3, None, None).expect("context"));
        run(port.get_run_detail("run-1"))
            .expect("detail")
            .expect("present");
        let port = port
            .with_context(Context::new("co2", "asg2", 4, 1, None, None).expect("context"));
        run(port.get_run_detail("run-1"))
            .expect("detail after switch")
            .expect("present");
        run(port.calculate_run(
            &RunCalculate {
                id: "run-1".to_owned(),
            },
            "people-payroll-calculate:abc123",
        ))
        .expect("calculated");
        let cleared = port
            .with_context_user("bad\u{1}user")
            .with_context(Context::new("co3", "asg3", 1, 1, None, None).expect("context"));
        run(cleared.get_run_detail("run-1"))
            .expect("detail after clear")
            .expect("present");
        let calls = rec.calls();
        assert_eq!(calls.len(), 4);
        assert_eq!(values(&calls[0].2, "x-erpx-context-user"), vec!["u-active"]);
        assert_eq!(values(&calls[0].2, "x-erpx-context-company"), vec!["co1"]);
        assert_eq!(values(&calls[1].2, "x-erpx-context-user"), vec!["u-active"]);
        assert_eq!(values(&calls[1].2, "x-erpx-context-company"), vec!["co2"]);
        assert_eq!(values(&calls[2].2, "x-erpx-context-user"), vec!["u-active"]);
        assert_eq!(values(&calls[2].2, "x-erpx-context-company"), vec!["co2"]);
        assert!(values(&calls[3].2, "x-erpx-context-user").is_empty());
        assert_eq!(values(&calls[3].2, "x-erpx-context-company"), vec!["co3"]);
    }

    #[test]
    fn send_headers_strip_stale_record_from_base_and_extra() {
        fn values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
            headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        let stale = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        let port = HttpPeoplePort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                stale("X-ERPX-CONTEXT-RECORD", "stale-1"),
                stale("authorization", "Bearer kept"),
                stale("x-erpx-context-record", "stale-2"),
                stale("x-custom", "kept"),
            ],
            Rec::new(200, "{}"),
        )
        .with_context(
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context"),
        )
        .with_context_user("u-1");
        let headers = port.send_headers_with(&[
            stale("X-ErPx-CoNtExT-ReCoRd", "extra-1"),
            stale("x-erpx-context-record", "extra-2"),
            stale("x-erpx-benefits-personal", "1"),
        ]);
        assert_eq!(values(&headers, "x-erpx-context-record"), Vec::<&str>::new());
        assert_eq!(values(&headers, "x-erpx-context-company"), vec!["co1"]);
        assert_eq!(values(&headers, "x-erpx-context-user"), vec!["u-1"]);
        assert_eq!(values(&headers, "authorization"), vec!["Bearer kept"]);
        assert_eq!(values(&headers, "x-erpx-benefits-personal"), vec!["1"]);
        assert_eq!(values(&headers, "x-custom"), vec!["kept"]);
        let bare = HttpPeoplePort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![stale("x-erpx-context-record", "stale-bare")],
            Rec::new(200, "{}"),
        );
        assert_eq!(
            values(&bare.send_headers(), "x-erpx-context-record"),
            Vec::<&str>::new()
        );
        let switched = HttpPeoplePort::new(
            "http://127.0.0.1:4100",
            "acme",
            headers,
            Rec::new(200, "{}"),
        )
        .with_context(Context::new("co2", "asg2", 4, 1, None, None).expect("context"))
        .with_context_user("u-2");
        let headers = switched.send_headers();
        assert_eq!(values(&headers, "x-erpx-context-record"), Vec::<&str>::new());
        assert_eq!(values(&headers, "x-erpx-context-company"), vec!["co2"]);
        assert_eq!(values(&headers, "x-erpx-context-user"), vec!["u-2"]);
    }

    #[test]
    fn scope_stamp_tracks_slug_company_assignment_branch_and_actor() {
        fn build(
            slug: &str,
            company: &str,
            assignment: &str,
            branch: Option<&str>,
            user: Option<&str>,
        ) -> HttpPeoplePort<Rec> {
            let port = HttpPeoplePort::new(
                "http://127.0.0.1:4100",
                slug.to_owned(),
                vec![],
                Rec::new(200, "{}"),
            )
            .with_context(
                Context::new(
                    company.to_owned(),
                    assignment.to_owned(),
                    7,
                    3,
                    branch.map(str::to_owned),
                    None,
                )
                .expect("context"),
            );
            match user {
                Some(user) => port.with_context_user(user),
                None => port,
            }
        }
        let base = build("acme", "co1", "asg1", Some("bkk"), Some("u-1"));
        assert_eq!(
            base.scope_stamp(),
            build("acme", "co1", "asg1", Some("bkk"), Some("u-1")).scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build("northstar", "co1", "asg1", Some("bkk"), Some("u-1")).scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build("acme", "co2", "asg1", Some("bkk"), Some("u-1")).scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build("acme", "co1", "asg2", Some("bkk"), Some("u-1")).scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build("acme", "co1", "asg1", Some("hkt"), Some("u-1")).scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build("acme", "co1", "asg1", Some("bkk"), Some("u-2")).scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build("acme", "co1", "asg1", Some("bkk"), None).scope_stamp()
        );
        let stamped = |company: &str| {
            HttpPeoplePort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![(
                    "x-erpx-context-company".to_owned(),
                    company.to_owned(),
                )],
                Rec::new(200, "{}"),
            )
        };
        assert_ne!(stamped("co1").scope_stamp(), stamped("co2").scope_stamp());
        assert_ne!(stamped("co1").scope_stamp(), base.scope_stamp());
        let bare = |company: &str, requested: Option<&str>, user: Option<&str>| {
            let mut headers =
                vec![("x-erpx-context-company".to_owned(), company.to_owned())];
            if let Some(requested) = requested {
                headers.push((
                    "x-erpx-requested-company".to_owned(),
                    requested.to_owned(),
                ));
            }
            let port = HttpPeoplePort::new(
                "http://127.0.0.1:4100",
                "acme",
                headers,
                Rec::new(200, "{}"),
            );
            match user {
                Some(user) => port.with_context_user(user),
                None => port,
            }
        };
        assert_eq!(
            bare("co1", Some("sel1"), None).scope_stamp(),
            bare("co1", Some("sel1"), None).scope_stamp()
        );
        assert_ne!(
            bare("co1", Some("sel1"), None).scope_stamp(),
            bare("co1", Some("sel2"), None).scope_stamp()
        );
        assert_ne!(
            bare("co1", Some("sel1"), None).scope_stamp(),
            bare("co1", None, None).scope_stamp()
        );
        assert_ne!(
            bare("co1", None, Some("u-1")).scope_stamp(),
            bare("co2", None, Some("u-1")).scope_stamp()
        );
        assert_eq!(
            bare("co1", None, Some("u-1")).scope_stamp(),
            bare("co1", None, Some("u-1")).scope_stamp()
        );
        assert_ne!(
            bare("co1", None, Some("u-1")).scope_stamp(),
            bare("co1", None, Some("u-2")).scope_stamp()
        );
        let plain_selected = |selector: Option<&str>| {
            let mut headers: Vec<(String, String)> = Vec::new();
            if let Some(selector) = selector {
                headers.push(("x-erpx-requested-company".to_owned(), selector.to_owned()));
            }
            HttpPeoplePort::new(
                "http://127.0.0.1:4100",
                "acme",
                headers,
                Rec::new(200, "{}"),
            )
        };
        assert_eq!(
            plain_selected(Some("sel-a")).scope_stamp(),
            plain_selected(Some("sel-a")).scope_stamp()
        );
        assert_ne!(
            plain_selected(Some("sel-a")).scope_stamp(),
            plain_selected(Some("sel-b")).scope_stamp()
        );
        assert_ne!(
            plain_selected(Some("sel-a")).scope_stamp(),
            plain_selected(None).scope_stamp()
        );
        let ctx = || {
            Context::new(
                "co1",
                "asg1",
                7,
                3,
                Some("bkk".to_owned()),
                None,
            )
            .expect("context")
        };
        let with_raw = HttpPeoplePort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("x-erpx-requested-company".to_owned(), "sel-a".to_owned())],
            Rec::new(200, "{}"),
        )
        .with_context(ctx())
        .with_context_user("u-1");
        let without_raw = HttpPeoplePort::new(
            "http://127.0.0.1:4100",
            "acme",
            Vec::new(),
            Rec::new(200, "{}"),
        )
        .with_context(ctx())
        .with_context_user("u-1");
        assert!(with_raw
            .send_headers()
            .iter()
            .all(|(name, _)| !name.eq_ignore_ascii_case("x-erpx-requested-company")));
        assert_eq!(with_raw.scope_stamp(), without_raw.scope_stamp());
        let secret = |auth: &str, proof: &str| {
            HttpPeoplePort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![
                    ("x-erpx-context-company".to_owned(), "co1".to_owned()),
                    ("authorization".to_owned(), auth.to_owned()),
                    ("x-erpx-context-proof".to_owned(), proof.to_owned()),
                ],
                Rec::new(200, "{}"),
            )
        };
        assert_eq!(
            secret("Bearer a", "proof-a").scope_stamp(),
            secret("Bearer b", "proof-b").scope_stamp()
        );
    }

    fn save() -> PersonSave {
        PersonSave {
            legal_name: "Ada Lovelace".to_owned(),
            preferred_name: Some("Ada".to_owned()),
            email: "Ada@Example.Test".to_owned(),
            phone: None,
            work_email: Some("ada.work@example.test".to_owned()),
            work_phone: None,
            country_code: "th".to_owned(),
            branch_id: "branch-1".to_owned(),
            department_id: Some("dep-1".to_owned()),
            job_title: "Engineer".to_owned(),
            worker_type: "employee".to_owned(),
            employment_type: "salaried".to_owned(),
            start_date: "2026-01-15".to_owned(),
            currency: "thb".to_owned(),
            manager_person_id: Some("person-9".to_owned()),
            level_id: Some("level-2".to_owned()),
            position_id: None,
            reason: Some("New staff profile".to_owned()),
        }
    }

    fn update() -> PersonUpdate {
        PersonUpdate {
            id: "person-1".to_owned(),
            profile: save(),
            expected_version: 3,
            engagement_id: Some("eng-1".to_owned()),
            expected_engagement_version: Some(2),
        }
    }

    #[test]
    fn email_and_record_id_rules() {
        assert!(person_email_ok("ada@example.test"));
        assert!(!person_email_ok("ada@example"));
        assert!(!person_email_ok("ada@@example.test"));
        assert!(!person_email_ok("@example.test"));
        assert!(!person_email_ok("ada@.example.test"));
        assert!(!person_email_ok("ada@example.test."));
        assert!(!person_email_ok("a da@example.test"));
        assert!(record_id_ok("branch-1"));
        assert!(!record_id_ok(""));
        assert!(!record_id_ok(" branch-1"));
        assert!(!record_id_ok("branch-1 "));
    }

    #[test]
    fn person_save_checks_match_server_directory_rules() {
        assert!(check_person_save(&save()).is_ok());
        let mut req = save();
        req.legal_name = "A".to_owned();
        assert!(matches!(
            check_person_save(&req),
            Err(PeopleError::Invalid(_))
        ));
        let mut req = save();
        req.email = "not-an-email".to_owned();
        assert!(matches!(
            check_person_save(&req),
            Err(PeopleError::Invalid(_))
        ));
        let mut req = save();
        req.work_email = Some("bad".to_owned());
        assert!(matches!(
            check_person_save(&req),
            Err(PeopleError::Invalid(_))
        ));
        let mut req = save();
        req.country_code = "THA".to_owned();
        assert!(matches!(
            check_person_save(&req),
            Err(PeopleError::Invalid(_))
        ));
        let mut req = save();
        req.branch_id = " branch-1".to_owned();
        assert!(matches!(
            check_person_save(&req),
            Err(PeopleError::Invalid(_))
        ));
        let mut req = save();
        req.worker_type = "contractor".to_owned();
        assert!(matches!(
            check_person_save(&req),
            Err(PeopleError::Invalid(_))
        ));
        let mut req = save();
        req.employment_type = "contractor".to_owned();
        assert!(matches!(
            check_person_save(&req),
            Err(PeopleError::Invalid(_))
        ));
        let mut req = save();
        req.currency = "JPY".to_owned();
        assert!(matches!(
            check_person_save(&req),
            Err(PeopleError::Invalid(_))
        ));
        let mut req = save();
        req.start_date = "2026-02-30".to_owned();
        assert!(matches!(
            check_person_save(&req),
            Err(PeopleError::Invalid(_))
        ));
        let mut req = save();
        req.reason = Some("No".to_owned());
        assert!(matches!(
            check_person_save(&req),
            Err(PeopleError::Invalid(_))
        ));
    }

    #[test]
    fn person_save_value_normalizes_and_clears() {
        let value = person_save_value(&save());
        assert_eq!(value["email"], "ada@example.test");
        assert_eq!(value["countryCode"], "TH");
        assert_eq!(value["currency"], "THB");
        assert_eq!(value["phone"], serde_json::Value::Null);
        assert_eq!(value["positionId"], serde_json::Value::Null);
        assert_eq!(value["branchId"], "branch-1");
        assert_eq!(value["workerType"], "employee");
    }

    fn facts_row() -> String {
        r#"{"data":{"person":{"id":"person-1","user_id":"user-1","legal_name":"Ada Lovelace","preferred_name":"Ada","email":"ada@example.test","phone":null,"work_email":"ada.work@example.test","work_phone":null,"country_code":"TH","status":"active","version":3,"engagement_id":"eng-1","engagement_version":2,"branch_id":"branch-1","department_id":"dep-1","job_title":"Engineer","worker_type":"employee","employment_type":"salaried","start_date":"2026-01-15","end_date":null,"currency":"THB","engagement_status":"active","manager_person_id":"person-9","pay_group_id":"pg-1","position_id":null,"level_id":"level-2"}}}"#
            .to_owned()
    }

    fn profile_data(private_person: Value, tabs: Value) -> Value {
        serde_json::json!({
            "selection": {"kind": "person", "id": "eng-1"},
            "tab": "Profile",
            "tabs": tabs,
            "privatePerson": private_person,
        })
    }

    #[test]
    fn person_profile_rejects_stale_identity_and_duplicate_tabs() {
        let tabs = serde_json::json!(["Profile", "Employment"]);
        let full = serde_json::json!({"person": {"id": "person-1", "engagement_id": "eng-1", "legal_name": "Ada Lovelace", "preferred_name": "Ada", "email": "ada@example.test", "job_title": "Engineer"}});
        let done = person_profile_of(&profile_data(full.clone(), tabs.clone()), "person-1", "eng-1")
            .expect("matching profile");
        assert_eq!(done.fields.expect("fields").name, "Ada Lovelace");
        for private_person in [
            serde_json::json!({"person": {"engagement_id": "eng-1", "legal_name": "Ada Lovelace", "preferred_name": "Ada"}}),
            serde_json::json!({"person": {"id": "person-1", "legal_name": "Ada Lovelace", "preferred_name": "Ada"}}),
            serde_json::json!({"person": {"id": "person-1", "engagement_id": "eng-9", "legal_name": "Ada Lovelace", "preferred_name": "Ada"}}),
            serde_json::json!({"person": {"id": null, "engagement_id": "eng-1", "legal_name": "Ada Lovelace", "preferred_name": "Ada"}}),
        ] {
            assert!(
                person_profile_of(&profile_data(private_person, tabs.clone()), "person-1", "eng-1")
                    .is_none()
            );
        }
        let duplicate_tabs = profile_data(full.clone(), serde_json::json!(["Profile", "Profile"]));
        assert!(person_profile_of(&duplicate_tabs, "person-1", "eng-1").is_none());
        let duplicate_tab = profile_data(full, serde_json::json!(["Profile", "Employment", "Employment"]));
        assert!(person_profile_of(&duplicate_tab, "person-1", "eng-1").is_none());
        let restricted = person_profile_of(
            &profile_data(Value::Null, tabs.clone()),
            "person-1",
            "eng-1",
        )
        .expect("restricted profile");
        assert!(restricted.fields.is_none());
        let trimmed_person = serde_json::json!({"person": {"id": "person-1", "engagement_id": "eng-1", "pay_group_id": "pg-1"}});
        let trimmed = person_profile_of(
            &profile_data(trimmed_person, serde_json::json!(["Profile"])),
            "person-1",
            "eng-1",
        )
        .expect("trimmed profile");
        assert!(trimmed.fields.is_none());
    }

    #[test]
    fn http_get_person_directory_parse_and_trimmed_rejected() {
        let rec = Rec::new(200, &facts_row());
        let port = http(rec.clone());
        let facts = run(port.get_person_directory("person-1")).expect("facts");
        assert_eq!(facts.person_id, "person-1");
        assert_eq!(facts.version, 3);
        assert_eq!(facts.branch_id, "branch-1");
        assert_eq!(facts.engagement_id.as_deref(), Some("eng-1"));
        assert_eq!(facts.engagement_version, Some(2));
        assert_eq!(facts.level_id.as_deref(), Some("level-2"));
        assert_eq!(facts.position_id, None);
        let calls = rec.calls();
        assert_eq!(calls[0].0, "GET");
        assert!(
            calls[0]
                .1
                .ends_with("/api/v1/holdings/acme/people/person-1")
        );

        let trimmed = r#"{"data":{"person":{"id":"person-1","engagement_id":"eng-1","engagement_version":2,"pay_group_id":"pg-1","currency":"THB"}}}"#;
        let rec = Rec::new(200, trimmed);
        let port = http(rec);
        let err = run(port.get_person_directory("person-1")).expect_err("trimmed must fail");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let rec = Rec::new(
            404,
            r#"{"error":{"code":"PERSON_NOT_FOUND","message":"missing"}}"#,
        );
        let port = http(rec);
        let err = run(port.get_person_directory("person-1")).expect_err("missing must fail");
        assert!(matches!(err, PeopleError::NotFound));
    }

    #[test]
    fn product_entry_reads_switcher_choices_and_directs_sole_people_workspace() {
        let href = "https://acme.example.test/launch?companyId=c1&app=people";
        let body = r#"{"data":{"user":{"id":"u1","name":"User","email":"u@example.test"},"workspaces":[{"key":"https://finance.example.test/launch","kind":"work","productId":"finance","companyId":"c9","target":"/holdings/acme/finance","scope":{"kind":"holding","holdingSlug":"acme"}},{"key":"__HREF__","kind":"work","productId":"people","companyId":"c1","target":"/holdings/acme/people","scope":{"kind":"holding","holdingSlug":"acme"}},{"key":"https://admin.example.test/launch","kind":"admin","productId":"admin","companyId":"c1","target":"/admin","scope":{"kind":"holding","holdingSlug":"acme"}}],"workspace":null,"roles":[],"revision":0,"provider":null}}"#
            .replace("__HREF__", &href);
        let rec = Rec::new(200, &body);
        let port = http(rec.clone());
        let choices = run(port.product_entry_choices()).expect("entry choices");
        assert_eq!(
            choices,
            vec![ProductEntryChoice {
                product_id: "people".to_owned(),
                href: href.to_owned(),
                holding_slug: "acme".to_owned(),
            }]
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.ends_with("/api/v1/account/switcher-context"));
        let holding = ProductEntryHolding {
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example.test".to_owned(),
        };
        assert_eq!(
            direct_product_entry_href("people", &choices, Some(&holding)),
            Some(href.to_owned())
        );
        assert_eq!(
            direct_product_entry_href("people", &choices, None),
            Some(href.to_owned())
        );
        let cross = ProductEntryHolding {
            holding_slug: "northstar".to_owned(),
            origin: "https://northstar.example.test".to_owned(),
        };
        assert_eq!(
            direct_product_entry_href("people", &choices, Some(&cross)),
            None
        );
        assert_eq!(direct_product_entry_href("apps", &choices, None), None);
        let mut two = choices.clone();
        two.push(choices[0].clone());
        assert_eq!(direct_product_entry_href("people", &two, None), None);
        assert_eq!(direct_product_entry_href("people", &[], None), None);
    }

    #[test]
    fn product_entry_direct_rejects_unsafe_hrefs_and_maps_session_errors() {
        let base = ProductEntryChoice {
            product_id: "people".to_owned(),
            href: "/holdings/acme/people".to_owned(),
            holding_slug: "acme".to_owned(),
        };
        assert_eq!(
            direct_product_entry_href("people", std::slice::from_ref(&base), None),
            Some(base.href.clone())
        );
        for href in [
            "javascript:alert(1)",
            "http://people.example/sso",
            "//evil.example/sso",
            "https://user:secret@people.example/sso",
            "/",
            "",
            "/holdings/acme/people\nset-cookie: forged",
        ] {
            let choice = ProductEntryChoice {
                href: href.to_owned(),
                ..base.clone()
            };
            assert_eq!(
                direct_product_entry_href("people", std::slice::from_ref(&choice), None),
                None,
                "{href:?}"
            );
        }
        let wrong_product = ProductEntryChoice {
            product_id: "sales".to_owned(),
            ..base.clone()
        };
        assert_eq!(
            direct_product_entry_href("people", std::slice::from_ref(&wrong_product), None),
            None
        );
        let bad_slug = ProductEntryChoice {
            holding_slug: "Acme".to_owned(),
            ..base.clone()
        };
        assert_eq!(
            direct_product_entry_href("people", std::slice::from_ref(&bad_slug), None),
            None
        );
        let astral = ProductEntryChoice {
            href: format!("/holdings/acme/{}", "\u{1f600}".repeat(2049)),
            ..base.clone()
        };
        assert_eq!(
            direct_product_entry_href("people", std::slice::from_ref(&astral), None),
            None
        );
        let signed_out = http(Rec::new(
            401,
            r#"{"error":{"code":"UNAUTHENTICATED","message":"sign in"}}"#,
        ));
        assert_eq!(
            run(signed_out.product_entry_choices()),
            Err(PeopleError::Unauthorized)
        );
        let malformed = http(Rec::new(
            200,
            r#"{"data":{"workspaces":[{"kind":"work","productId":"people","scope":{"kind":"holding","holdingSlug":"acme"}}]}}"#,
        ));
        assert!(matches!(
            run(malformed.product_entry_choices()).expect_err("malformed row"),
            PeopleError::Unavailable(_)
        ));
        let mismatched = http(Rec::new(
            200,
            r#"{"data":{"user":{"id":"u2"},"workspaces":[]}}"#,
        ))
        .with_context_user("u1");
        assert!(matches!(
            run(mismatched.product_entry_choices()).expect_err("user mismatch"),
            PeopleError::Unavailable(_)
        ));
        let empty = http(Rec::new(200, r#"{"data":{"workspaces":[]}}"#));
        assert_eq!(run(empty.product_entry_choices()).expect("empty"), Vec::new());
    }

    #[test]
    fn account_continue_href_keeps_safe_next_and_strips_callback_credentials() {
        let req = AccountContinueRequest {
            next: Some(
                "/holdings/acme/people/payroll?tab=runs&code=secret&state=s&token=t&session_token=x&_rsc=y&page=2"
                    .to_owned(),
            ),
            company_id: Some("company-1".to_owned()),
            resume: false,
            account: None,
        };
        let href = "/account/continue?next=%2Fholdings%2Facme%2Fpeople%2Fpayroll%3Ftab%3Druns%26page%3D2&companyId=company-1";
        assert_eq!(account_continue_href(&req).expect("continue href"), href);
        let resume = AccountContinueRequest {
            resume: true,
            account: Some("u1".to_owned()),
            ..req.clone()
        };
        assert_eq!(
            account_continue_href(&resume).expect("resume href"),
            format!("{href}&resume=1&account=u1")
        );
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        assert_eq!(
            run(port.account_continue_href(&req)).expect("port href"),
            href
        );
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn account_continue_href_fails_closed_on_unsafe_next_and_bad_fields() {
        for next in [
            "//evil.example/phish",
            "https://evil.example/phish",
            "/login",
            "/login/again",
            "/sso/start?next=%2F",
            "/api/auth/callback",
            "/product-entry",
            "/%2f%2fevil.example",
            "/%5cevil.example",
            "/holdings/acme/people\nforged",
            "/%zz",
            "",
            "relative/path",
        ] {
            let req = AccountContinueRequest {
                next: Some(next.to_owned()),
                company_id: None,
                resume: false,
                account: None,
            };
            assert_eq!(
                account_continue_href(&req).expect("href"),
                "/account/continue?next=%2F",
                "{next:?}"
            );
        }
        let too_long = format!("/{}", "a".repeat(4096));
        let req = AccountContinueRequest {
            next: Some(too_long),
            company_id: None,
            resume: false,
            account: None,
        };
        assert_eq!(
            account_continue_href(&req).expect("href"),
            "/account/continue?next=%2F"
        );
        for req in [
            AccountContinueRequest {
                next: None,
                company_id: None,
                resume: true,
                account: None,
            },
            AccountContinueRequest {
                next: None,
                company_id: None,
                resume: true,
                account: Some(" u1 ".to_owned()),
            },
            AccountContinueRequest {
                next: None,
                company_id: None,
                resume: false,
                account: Some("u1".to_owned()),
            },
            AccountContinueRequest {
                next: None,
                company_id: Some(String::new()),
                resume: false,
                account: None,
            },
            AccountContinueRequest {
                next: None,
                company_id: Some(" company-1".to_owned()),
                resume: false,
                account: None,
            },
        ] {
            assert!(matches!(
                account_continue_href(&req),
                Err(PeopleError::Invalid(_))
            ));
        }
    }

    #[test]
    fn account_resumed_outcome_requires_exact_type_ok_and_expected_user() {
        let ok = account_resumed_of(&serde_json::json!({
            "type": "erpx:account-resumed", "ok": true, "userId": "u1"
        }))
        .expect("resumed");
        assert!(account_resume_ok(&ok, "u1"));
        assert!(!account_resume_ok(&ok, "u2"));
        assert!(!account_resume_ok(&ok, ""));
        let denied = account_resumed_of(&serde_json::json!({
            "type": "erpx:account-resumed", "ok": false, "userId": "u1"
        }))
        .expect("denied outcome");
        assert!(!account_resume_ok(&denied, "u1"));
        for data in [
            serde_json::json!({"type": "other", "ok": true, "userId": "u1"}),
            serde_json::json!({"type": "erpx:account-resumed", "ok": true}),
            serde_json::json!({"type": "erpx:account-resumed", "ok": true, "userId": "u1", "extra": 1}),
            serde_json::json!({"type": "erpx:account-resumed", "ok": "yes", "userId": "u1"}),
            serde_json::json!({"type": "erpx:account-resumed", "ok": true, "userId": " u1 "}),
        ] {
            assert!(account_resumed_of(&data).is_none(), "{data}");
        }
    }

    #[test]
    fn login_entry_scopes_next_to_holding_and_platform_pages() {
        for (next, kept) in [
            (
                "/holdings/acme/people-organization/people?tab=directory#top",
                "/holdings/acme/people-organization/people?tab=directory#top",
            ),
            (
                "/holdings/acme/people?code=secret&tab=directory&state=s&token=t&session_token=x&_rsc=y&%63ode=z#top",
                "/holdings/acme/people?tab=directory#top",
            ),
            ("/platform/admin/home", "/platform/admin/home"),
            ("/holdings/acme", "/holdings/acme"),
        ] {
            assert_eq!(
                login_entry(Some(next), None, None, false, None).next,
                kept,
                "{next}"
            );
        }
        for next in [
            None,
            Some(""),
            Some("/"),
            Some("/login?next=%2Fholdings%2Facme%2Fpeople"),
            Some("/product-entry"),
            Some("/api/auth/session"),
            Some("https://evil.test/holdings/acme/people"),
            Some("//evil.test/holdings/acme/people"),
            Some("/holdings"),
            Some("/holdings/"),
            Some("/holdings//people"),
            Some("/holdings/acme%2fpeople"),
            Some("/holdings/acme%5cpeople"),
            Some("/holdings/acme%00people"),
            Some("/holdings/acme%7fpeople"),
            Some("/holdings/acme/../platform/home"),
            Some("/holdings/%2e%2e/platform/home"),
            Some("/holdings/acme/./people"),
            Some("/holdings\\acme/people"),
            Some("/holdings/acme/my work"),
            Some("/holdings/acme/people?x=%zz"),
            Some("/holdings/acme/people?x=%5cevil"),
        ] {
            assert_eq!(
                login_entry(next, None, None, false, None).next,
                "/",
                "{next:?}"
            );
        }
        let longest = format!("/holdings/{}", "a".repeat(1990));
        assert_eq!(
            login_entry(Some(&longest), None, None, false, None).next,
            longest
        );
        let too_long = format!("/holdings/{}", "a".repeat(1991));
        assert_eq!(login_entry(Some(&too_long), None, None, false, None).next, "/");
    }

    #[test]
    fn login_entry_shows_local_form_when_directory_lookup_fails() {
        let connection = "01234567-89ab-cdef-0123-456789abcdef";
        let row = serde_json::json!({
            "id": connection, "name": "Acme AD", "status": "active",
            "config": {"mode": "oidc"},
        });
        let entry = login_entry(
            Some("/holdings/acme/people"),
            Some(connection),
            Some("sign_in"),
            true,
            Some(&row),
        );
        assert_eq!(entry.next, "/holdings/acme/people");
        assert!(entry.session_expired && entry.show_registration);
        assert_eq!(
            entry.directory,
            Some(LoginDirectory {
                id: connection.to_owned(),
                name: "Acme AD".to_owned(),
                mode: DirectoryMode::Oidc,
            })
        );
        assert_eq!(DirectoryMode::Oidc.wire(), "oidc");
        assert_eq!(DirectoryMode::Ldaps.wire(), "ldaps");
        let failed = login_entry(
            Some("/holdings/acme/people"),
            Some(connection),
            Some("sign_in"),
            false,
            None,
        );
        assert_eq!(failed.directory, None);
        assert_eq!(failed.next, "/holdings/acme/people");
        assert!(failed.session_expired && !failed.show_registration);
        for bad in [
            serde_json::json!({"id": connection, "name": "Acme AD", "status": "disabled", "config": {"mode": "oidc"}}),
            serde_json::json!({"id": "fedcba98-7654-3210-fedc-ba9876543210", "name": "Acme AD", "status": "active", "config": {"mode": "oidc"}}),
            serde_json::json!({"id": connection, "name": "Acme AD", "status": "active", "config": {"mode": "saml"}}),
            serde_json::json!({"id": connection, "name": "Bad\nName", "status": "active", "config": {"mode": "oidc"}}),
            serde_json::json!({"id": connection, "status": "active", "config": {"mode": "oidc"}}),
            serde_json::json!({"id": connection, "name": "Acme AD", "status": "active"}),
        ] {
            assert_eq!(
                login_entry(None, Some(connection), None, false, Some(&bad)).directory,
                None,
                "{bad}"
            );
        }
        for malformed in [
            "01234567-89ab-cdef-0123-456789abcde",
            "01234567-89ab-cdef-0123-456789abcdef0",
            "01234567_89ab_cdef_0123_456789abcdef",
            " 01234567-89ab-cdef-0123-456789abcdef",
        ] {
            assert_eq!(
                login_entry(None, Some(malformed), None, false, Some(&row)).directory,
                None,
                "{malformed:?}"
            );
        }
        assert_eq!(
            login_entry(None, Some("01234567-89AB-CDEF-0123-456789ABCDEF"), None, false, Some(&serde_json::json!({"id": "01234567-89AB-CDEF-0123-456789ABCDEF", "name": "Acme AD", "status": "active", "config": {"mode": "ldaps"}})))
                .directory
                .map(|row| row.mode),
            Some(DirectoryMode::Ldaps)
        );
    }

    #[test]
    fn login_entry_expires_notice_only_for_sign_in_reason() {
        assert!(login_entry(None, None, Some("sign_in"), false, None).session_expired);
        assert!(!login_entry(None, None, Some("sso_expired"), false, None).session_expired);
        assert!(!login_entry(None, None, Some("Sign_In"), false, None).session_expired);
        assert!(!login_entry(None, None, None, false, None).session_expired);
    }

    #[test]
    fn http_level_explorer_detail_canonicalizes_route_sections() {
        let overview = r#"{"data":{"selection":{"kind":"level","id":"level-1"},"tab":"Overview","tabs":["Overview","Positions"]}}"#;
        let rec = Rec::new(200, overview);
        let port = http(rec.clone());
        let detail = run(port.get_explorer_detail("level", "level-1", "overview"))
            .expect("level overview");
        assert_eq!(detail.kind, "level");
        assert_eq!(detail.id, "level-1");
        assert_eq!(detail.tab, "Overview");
        assert_eq!(detail.tabs, vec!["Overview".to_owned(), "Positions".to_owned()]);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0]
            .1
            .ends_with("/api/v1/holdings/acme/people/explorer-detail?kind=level&id=level-1&tab=overview"));

        let positions = r#"{"data":{"selection":{"kind":"level","id":"level-1"},"tab":"Positions","tabs":["Overview","Positions"]}}"#;
        let port = http(Rec::new(200, positions));
        let detail = run(port.get_explorer_detail("level", "level-1", "positions"))
            .expect("level positions");
        assert_eq!(detail.tab, "Positions");

        let port = http(Rec::new(200, overview));
        let detail = run(port.get_explorer_detail("level", "level-1", "Overview"))
            .expect("level canonical");
        assert_eq!(detail.tab, "Overview");

        let wrong_tab = r#"{"data":{"selection":{"kind":"level","id":"level-1"},"tab":"Positions","tabs":["Overview","Positions"]}}"#;
        let port = http(Rec::new(200, wrong_tab));
        let err = run(port.get_explorer_detail("level", "level-1", "overview"))
            .expect_err("tab echo must pin");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let unlisted = r#"{"data":{"selection":{"kind":"level","id":"level-1"},"tab":"Overview","tabs":["Positions"]}}"#;
        let port = http(Rec::new(200, unlisted));
        let err = run(port.get_explorer_detail("level", "level-1", "overview"))
            .expect_err("tab must be listed");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let wrong_id = r#"{"data":{"selection":{"kind":"level","id":"level-2"},"tab":"Overview","tabs":["Overview","Positions"]}}"#;
        let port = http(Rec::new(200, wrong_id));
        let err = run(port.get_explorer_detail("level", "level-1", "overview"))
            .expect_err("id echo must pin");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    #[test]
    fn http_company_explorer_detail_canonicalizes_route_sections() {
        let sections = [
            ("overview", "Overview"),
            ("people", "People"),
            ("positions", "Positions"),
            ("changes", "Changes"),
            ("settings", "Settings"),
        ];
        for (slug, canonical) in sections {
            let body = format!(
                r#"{{"data":{{"selection":{{"kind":"company","id":"co-1"}},"tab":"{canonical}","tabs":["Overview","People","Positions","Changes","Settings"]}}}}"#
            );
            let rec = Rec::new(200, &body);
            let port = http(rec.clone());
            let detail = run(port.get_explorer_detail("company", "co-1", slug))
                .expect("company section");
            assert_eq!(detail.kind, "company");
            assert_eq!(detail.id, "co-1");
            assert_eq!(detail.tab, canonical);
            assert_eq!(
                detail.tabs,
                ["Overview", "People", "Positions", "Changes", "Settings"]
                    .iter()
                    .map(|tab| tab.to_string())
                    .collect::<Vec<String>>()
            );
            let calls = rec.calls();
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].0, "GET");
            assert!(calls[0].1.ends_with(&format!(
                "/api/v1/holdings/acme/people/explorer-detail?kind=company&id=co-1&tab={slug}"
            )));
            assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
        }
        let body = r#"{"data":{"selection":{"kind":"company","id":"co-1"},"tab":"Overview","tabs":["Overview","People","Positions","Changes","Settings"]}}"#;
        let port = http(Rec::new(200, body));
        let detail = run(port.get_explorer_detail("company", "co-1", "Overview"))
            .expect("company canonical");
        assert_eq!(detail.tab, "Overview");
        let unlisted = r#"{"data":{"selection":{"kind":"company","id":"co-1"},"tab":"Settings","tabs":["Overview","People","Positions"]}}"#;
        let port = http(Rec::new(200, unlisted));
        let err = run(port.get_explorer_detail("company", "co-1", "settings"))
            .expect_err("settings must be listed");
        assert!(matches!(err, PeopleError::Unavailable(_)));
        let wrong_id = r#"{"data":{"selection":{"kind":"company","id":"co-9"},"tab":"Overview","tabs":["Overview","People","Positions","Changes","Settings"]}}"#;
        let port = http(Rec::new(200, wrong_id));
        let err = run(port.get_explorer_detail("company", "co-1", "overview"))
            .expect_err("id echo must pin");
        assert!(matches!(err, PeopleError::Unavailable(_)));
        let wrong_kind = r#"{"data":{"selection":{"kind":"department","id":"co-1"},"tab":"Overview","tabs":["Overview","People","Positions","Changes","Settings"]}}"#;
        let port = http(Rec::new(200, wrong_kind));
        let err = run(port.get_explorer_detail("company", "co-1", "overview"))
            .expect_err("kind echo must pin");
        assert!(matches!(err, PeopleError::Unavailable(_)));
        let port = http(Rec::new(
            403,
            r#"{"error":{"code":"EXPLORER_TAB_FORBIDDEN","message":"This detail section is not available to your role."}}"#,
        ));
        assert_eq!(
            run(port.get_explorer_detail("company", "co-1", "settings"))
                .expect_err("forbidden section must not open"),
            PeopleError::Forbidden(
                "This detail section is not available to your role.".to_owned()
            )
        );
        let port = http(Rec::new(
            404,
            r#"{"error":{"code":"EXPLORER_ITEM_NOT_FOUND","message":"gone"}}"#,
        ));
        assert_eq!(
            run(port.get_explorer_detail("company", "co-9", "overview"))
                .expect_err("foreign company must not open"),
            PeopleError::NotFound
        );
    }

    #[test]
    fn http_department_explorer_detail_canonicalizes_route_sections() {
        let sections = [
            ("overview", "Overview"),
            ("people", "People"),
            ("positions", "Positions"),
            ("approvals", "Approvals"),
        ];
        for (slug, canonical) in sections {
            let body = format!(
                r#"{{"data":{{"selection":{{"kind":"department","id":"dept-1"}},"tab":"{canonical}","tabs":["Overview","People","Positions","Approvals"]}}}}"#
            );
            let rec = Rec::new(200, &body);
            let port = http(rec.clone());
            let detail = run(port.get_explorer_detail("department", "dept-1", slug))
                .expect("department section");
            assert_eq!(detail.kind, "department");
            assert_eq!(detail.id, "dept-1");
            assert_eq!(detail.tab, canonical);
            assert_eq!(
                detail.tabs,
                ["Overview", "People", "Positions", "Approvals"]
                    .iter()
                    .map(|tab| tab.to_string())
                    .collect::<Vec<String>>()
            );
            let calls = rec.calls();
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].0, "GET");
            assert!(calls[0].1.ends_with(&format!(
                "/api/v1/holdings/acme/people/explorer-detail?kind=department&id=dept-1&tab={slug}"
            )));
            assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
        }
        let body = r#"{"data":{"selection":{"kind":"department","id":"dept-1"},"tab":"Overview","tabs":["Overview","People","Positions","Approvals"]}}"#;
        let port = http(Rec::new(200, body));
        let detail = run(port.get_explorer_detail("department", "dept-1", "Overview"))
            .expect("department canonical");
        assert_eq!(detail.tab, "Overview");
        let wrong_id = r#"{"data":{"selection":{"kind":"department","id":"dept-9"},"tab":"Overview","tabs":["Overview","People","Positions","Approvals"]}}"#;
        let port = http(Rec::new(200, wrong_id));
        let err = run(port.get_explorer_detail("department", "dept-1", "overview"))
            .expect_err("id echo must pin");
        assert!(matches!(err, PeopleError::Unavailable(_)));
        let unlisted = r#"{"data":{"selection":{"kind":"department","id":"dept-1"},"tab":"Approvals","tabs":["Overview","People","Positions"]}}"#;
        let port = http(Rec::new(200, unlisted));
        let err = run(port.get_explorer_detail("department", "dept-1", "approvals"))
            .expect_err("approvals must be listed");
        assert!(matches!(err, PeopleError::Unavailable(_)));
        let wrong_kind = r#"{"data":{"selection":{"kind":"company","id":"dept-1"},"tab":"Overview","tabs":["Overview","People","Positions","Approvals"]}}"#;
        let port = http(Rec::new(200, wrong_kind));
        let err = run(port.get_explorer_detail("department", "dept-1", "overview"))
            .expect_err("kind echo must pin");
        assert!(matches!(err, PeopleError::Unavailable(_)));
        let port = http(Rec::new(
            403,
            r#"{"error":{"code":"EXPLORER_TAB_FORBIDDEN","message":"This detail section is not available to your role."}}"#,
        ));
        assert_eq!(
            run(port.get_explorer_detail("department", "dept-1", "approvals"))
                .expect_err("forbidden section must not open"),
            PeopleError::Forbidden(
                "This detail section is not available to your role.".to_owned()
            )
        );
        let port = http(Rec::new(
            404,
            r#"{"error":{"code":"EXPLORER_ITEM_NOT_FOUND","message":"gone"}}"#,
        ));
        assert_eq!(
            run(port.get_explorer_detail("department", "dept-9", "overview"))
                .expect_err("foreign department must not open"),
            PeopleError::NotFound
        );
    }

    #[test]
    fn http_working_time_alias_maps_person_to_profile_and_others_to_overview() {
        let body = r#"{"data":{"selection":{"kind":"department","id":"dept-1"},"tab":"Overview","tabs":["Overview","People","Positions","Approvals"]}}"#;
        let rec = Rec::new(200, body);
        let port = http(rec.clone());
        let detail = run(port.get_explorer_detail("department", "dept-1", "working-time"))
            .expect("department working-time alias");
        assert_eq!(detail.tab, "Overview");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.ends_with(
            "/api/v1/holdings/acme/people/explorer-detail?kind=department&id=dept-1&tab=overview"
        ));
        let body = r#"{"data":{"selection":{"kind":"person","id":"person-1"},"tab":"Profile","tabs":["Profile","Employment","History"]}}"#;
        let rec = Rec::new(200, body);
        let port = http(rec.clone());
        let detail = run(port.get_explorer_detail("person", "person-1", "working-time"))
            .expect("person working-time alias");
        assert_eq!(detail.tab, "Profile");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.ends_with(
            "/api/v1/holdings/acme/people/explorer-detail?kind=person&id=person-1&tab=profile"
        ));
        let wrong_id = r#"{"data":{"selection":{"kind":"department","id":"dept-9"},"tab":"Overview","tabs":["Overview"]}}"#;
        let port = http(Rec::new(200, wrong_id));
        let err = run(port.get_explorer_detail("department", "dept-1", "working-time"))
            .expect_err("department working-time alias id echo must pin");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    #[test]
    fn http_team_explorer_detail_canonicalizes_route_sections() {
        let sections = [
            ("overview", "Overview"),
            ("people", "People"),
            ("positions", "Positions"),
            ("approvals", "Approvals"),
        ];
        for (slug, canonical) in sections {
            let body = format!(
                r#"{{"data":{{"selection":{{"kind":"team","id":"team-1"}},"tab":"{canonical}","tabs":["Overview","People","Positions","Approvals"]}}}}"#
            );
            let rec = Rec::new(200, &body);
            let port = http(rec.clone());
            let detail = run(port.get_explorer_detail("team", "team-1", slug))
                .expect("team section");
            assert_eq!(detail.kind, "team");
            assert_eq!(detail.id, "team-1");
            assert_eq!(detail.tab, canonical);
            assert_eq!(
                detail.tabs,
                ["Overview", "People", "Positions", "Approvals"]
                    .iter()
                    .map(|tab| tab.to_string())
                    .collect::<Vec<String>>()
            );
            let calls = rec.calls();
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].0, "GET");
            assert!(calls[0].1.ends_with(&format!(
                "/api/v1/holdings/acme/people/explorer-detail?kind=team&id=team-1&tab={slug}"
            )));
            assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
        }
        let body = r#"{"data":{"selection":{"kind":"team","id":"team-1"},"tab":"Overview","tabs":["Overview","People","Positions","Approvals"]}}"#;
        let port = http(Rec::new(200, body));
        let detail = run(port.get_explorer_detail("team", "team-1", "Overview"))
            .expect("team canonical");
        assert_eq!(detail.tab, "Overview");
        let wrong_id = r#"{"data":{"selection":{"kind":"team","id":"team-9"},"tab":"Overview","tabs":["Overview","People","Positions","Approvals"]}}"#;
        let port = http(Rec::new(200, wrong_id));
        let err = run(port.get_explorer_detail("team", "team-1", "overview"))
            .expect_err("id echo must pin");
        assert!(matches!(err, PeopleError::Unavailable(_)));
        let wrong_kind = r#"{"data":{"selection":{"kind":"department","id":"team-1"},"tab":"Overview","tabs":["Overview","People","Positions","Approvals"]}}"#;
        let port = http(Rec::new(200, wrong_kind));
        let err = run(port.get_explorer_detail("team", "team-1", "overview"))
            .expect_err("kind echo must pin");
        assert!(matches!(err, PeopleError::Unavailable(_)));
        let unlisted = r#"{"data":{"selection":{"kind":"team","id":"team-1"},"tab":"Approvals","tabs":["Overview","People","Positions"]}}"#;
        let port = http(Rec::new(200, unlisted));
        let err = run(port.get_explorer_detail("team", "team-1", "approvals"))
            .expect_err("approvals must be listed");
        assert!(matches!(err, PeopleError::Unavailable(_)));
        let port = http(Rec::new(
            403,
            r#"{"error":{"code":"EXPLORER_TAB_FORBIDDEN","message":"This detail section is not available to your role."}}"#,
        ));
        assert_eq!(
            run(port.get_explorer_detail("team", "team-1", "approvals"))
                .expect_err("unavailable section must not open"),
            PeopleError::Forbidden(
                "This detail section is not available to your role.".to_owned()
            )
        );
        let port = http(Rec::new(
            404,
            r#"{"error":{"code":"EXPLORER_ITEM_NOT_FOUND","message":"gone"}}"#,
        ));
        assert_eq!(
            run(port.get_explorer_detail("team", "team-9", "overview"))
                .expect_err("foreign team must not open"),
            PeopleError::NotFound
        );
    }

    #[test]
    fn http_position_explorer_detail_canonicalizes_route_sections() {
        let sections = [
            ("overview", "Overview"),
            ("people", "People"),
            ("compensation", "Compensation"),
            ("history", "History"),
        ];
        for (slug, canonical) in sections {
            let body = format!(
                r#"{{"data":{{"selection":{{"kind":"position","id":"pos-1"}},"tab":"{canonical}","tabs":["Overview","People","Compensation","History"]}}}}"#
            );
            let rec = Rec::new(200, &body);
            let port = http(rec.clone());
            let detail = run(port.get_explorer_detail("position", "pos-1", slug))
                .expect("position section");
            assert_eq!(detail.kind, "position");
            assert_eq!(detail.id, "pos-1");
            assert_eq!(detail.tab, canonical);
            assert_eq!(
                detail.tabs,
                ["Overview", "People", "Compensation", "History"]
                    .iter()
                    .map(|tab| tab.to_string())
                    .collect::<Vec<String>>()
            );
            let calls = rec.calls();
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].0, "GET");
            assert!(calls[0].1.ends_with(&format!(
                "/api/v1/holdings/acme/people/explorer-detail?kind=position&id=pos-1&tab={slug}"
            )));
            assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
        }
        let body = r#"{"data":{"selection":{"kind":"position","id":"pos-1"},"tab":"Overview","tabs":["Overview","People","Compensation","History"]}}"#;
        let port = http(Rec::new(200, body));
        let detail = run(port.get_explorer_detail("position", "pos-1", "Overview"))
            .expect("position canonical");
        assert_eq!(detail.tab, "Overview");
        let rec = Rec::new(200, body);
        let port = http(rec.clone());
        let detail = run(port.get_explorer_detail("position", "pos-1", "working-time"))
            .expect("position working-time alias");
        assert_eq!(detail.kind, "position");
        assert_eq!(detail.id, "pos-1");
        assert_eq!(detail.tab, "Overview");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.ends_with(
            "/api/v1/holdings/acme/people/explorer-detail?kind=position&id=pos-1&tab=overview"
        ));
        let alias_wrong_id = r#"{"data":{"selection":{"kind":"position","id":"pos-9"},"tab":"Overview","tabs":["Overview","People","Compensation","History"]}}"#;
        let port = http(Rec::new(200, alias_wrong_id));
        let err = run(port.get_explorer_detail("position", "pos-1", "working-time"))
            .expect_err("working-time alias id echo must pin");
        assert!(matches!(err, PeopleError::Unavailable(_)));
        let port = http(Rec::new(
            403,
            r#"{"error":{"code":"EXPLORER_TAB_FORBIDDEN","message":"This detail section is not available to your role."}}"#,
        ));
        assert_eq!(
            run(port.get_explorer_detail("position", "pos-1", "working-time"))
                .expect_err("forbidden working-time alias must not open"),
            PeopleError::Forbidden(
                "This detail section is not available to your role.".to_owned()
            )
        );
        let wrong_id = r#"{"data":{"selection":{"kind":"position","id":"pos-9"},"tab":"Overview","tabs":["Overview","People","Compensation","History"]}}"#;
        let port = http(Rec::new(200, wrong_id));
        let err = run(port.get_explorer_detail("position", "pos-1", "overview"))
            .expect_err("id echo must pin");
        assert!(matches!(err, PeopleError::Unavailable(_)));
        let wrong_kind = r#"{"data":{"selection":{"kind":"department","id":"pos-1"},"tab":"Overview","tabs":["Overview","People","Compensation","History"]}}"#;
        let port = http(Rec::new(200, wrong_kind));
        let err = run(port.get_explorer_detail("position", "pos-1", "overview"))
            .expect_err("kind echo must pin");
        assert!(matches!(err, PeopleError::Unavailable(_)));
        let unlisted = r#"{"data":{"selection":{"kind":"position","id":"pos-1"},"tab":"Overview","tabs":["Overview","People"]}}"#;
        for slug in ["compensation", "history"] {
            let port = http(Rec::new(200, unlisted));
            let err = run(port.get_explorer_detail("position", "pos-1", slug))
                .expect_err("gated section must be listed");
            assert!(matches!(err, PeopleError::Unavailable(_)));
        }
        let port = http(Rec::new(
            403,
            r#"{"error":{"code":"EXPLORER_TAB_FORBIDDEN","message":"This detail section is not available to your role."}}"#,
        ));
        assert_eq!(
            run(port.get_explorer_detail("position", "pos-1", "compensation"))
                .expect_err("forbidden section must not open"),
            PeopleError::Forbidden(
                "This detail section is not available to your role.".to_owned()
            )
        );
        let port = http(Rec::new(
            404,
            r#"{"error":{"code":"EXPLORER_ITEM_NOT_FOUND","message":"gone"}}"#,
        ));
        assert_eq!(
            run(port.get_explorer_detail("position", "pos-9", "overview"))
                .expect_err("foreign position must not open"),
            PeopleError::NotFound
        );
    }

    #[test]
    fn org_move_input_rejects_non_query_ids() {
        fn valid() -> OrgMoveInput {
            OrgMoveInput {
                position_id: "pos-1".to_owned(),
                expected_version: 1,
                target_kind: "level".to_owned(),
                target_id: "lvl-1".to_owned(),
                effective_at: 1,
                timezone: "UTC".to_owned(),
                manager_assignments: vec![OrgMoveManager {
                    engagement_id: "eng-1".to_owned(),
                    manager_person_id: Some("person-1".to_owned()),
                }],
                reports_to_position_id: Some(Some("pos-2".to_owned())),
                reason: "Reorganize team".to_owned(),
            }
        }
        assert!(check_org_move_input(&valid()).is_ok());
        for bad in ["pos/1", "pos 1", "pos\\1", "ตำแหน่ง-1", ""] {
            let mut req = valid();
            req.position_id = bad.to_owned();
            assert!(matches!(check_org_move_input(&req), Err(PeopleError::Invalid(_))), "{bad}");
            let mut req = valid();
            req.target_id = bad.to_owned();
            assert!(matches!(check_org_move_input(&req), Err(PeopleError::Invalid(_))), "{bad}");
            let mut req = valid();
            req.manager_assignments[0].engagement_id = bad.to_owned();
            assert!(matches!(check_org_move_input(&req), Err(PeopleError::Invalid(_))), "{bad}");
            let mut req = valid();
            req.manager_assignments[0].manager_person_id = Some(bad.to_owned());
            assert!(matches!(check_org_move_input(&req), Err(PeopleError::Invalid(_))), "{bad}");
            let mut req = valid();
            req.reports_to_position_id = Some(Some(bad.to_owned()));
            assert!(matches!(check_org_move_input(&req), Err(PeopleError::Invalid(_))), "{bad}");
        }
        let mut long = valid();
        long.position_id = "a".repeat(181);
        assert!(matches!(check_org_move_input(&long), Err(PeopleError::Invalid(_))));
    }

    #[test]
    fn http_create_person_shape_replay_and_receipt() {
        let rec = Rec::new(200, r#"{"data":{"id":"person-1","version":1}}"#);
        let port = http(rec.clone());
        let saved = run(port.create_person(&save(), "people-person-create:abc123")).expect("saved");
        assert_eq!(saved.id, "person-1");
        assert_eq!(saved.version, 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.starts_with("POST "));
        assert!(
            calls[0]
                .1
                .ends_with("/api/v1/holdings/acme/people/directory")
        );
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("people-person-create:abc123")
        );
        let body: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(body["legalName"], "Ada Lovelace");
        assert_eq!(body["email"], "ada@example.test");
        assert_eq!(body["countryCode"], "TH");
        assert_eq!(body["currency"], "THB");
        assert_eq!(body["phone"], Value::Null);

        let rec = Rec::new(200, r#"{"data":{"id":"person-1","version":2}}"#);
        let port = http(rec);
        let err = run(port.create_person(&save(), "people-person-create:abc123"))
            .expect_err("version drift must fail");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    #[test]
    fn http_update_person_shape_and_self_manager_local() {
        let rec = Rec::new(200, r#"{"data":{"id":"person-1","version":4}}"#);
        let port = http(rec.clone());
        let saved =
            run(port.update_person(&update(), "people-person-update:abc123")).expect("saved");
        assert_eq!(saved.version, 4);
        let calls = rec.calls();
        assert!(
            calls[0]
                .1
                .ends_with("/api/v1/holdings/acme/people/directory/person-1")
        );
        let body: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(body["expectedVersion"], 3);
        assert_eq!(body["engagementId"], "eng-1");
        assert_eq!(body["expectedEngagementVersion"], 2);

        let mut req = update();
        req.profile.manager_person_id = Some("person-1".to_owned());
        let rec = Rec::new(200, r#"{"data":{"id":"person-1","version":4}}"#);
        let port = http(rec.clone());
        let err = run(port.update_person(&req, "people-person-update:abc123"))
            .expect_err("self manager must fail locally");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_set_person_status_shape_errors_and_local_validation() {
        let req = PersonStatusCommand {
            id: "person-1".to_owned(),
            status: "archived".to_owned(),
            expected_version: 3,
        };
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"person-1","status":"archived","version":4}}"#,
        );
        let port = http(rec.clone());
        let saved =
            run(port.set_person_status(&req, "people-person-status:abc123")).expect("saved");
        assert_eq!(saved.status, "archived");
        let calls = rec.calls();
        assert!(
            calls[0]
                .1
                .ends_with("/api/v1/holdings/acme/people/directory/person-1/status")
        );
        let body: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(body["status"], "archived");
        assert_eq!(body["expectedVersion"], 3);

        let rec = Rec::new(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#,
        );
        let port = http(rec);
        let err = run(port.set_person_status(&req, "people-person-status:abc123"))
            .expect_err("denied must fail");
        assert_eq!(err, PeopleError::Forbidden("denied".to_owned()));

        let mut bad = req.clone();
        bad.status = "suspended".to_owned();
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"person-1","status":"suspended","version":4}}"#,
        );
        let port = http(rec.clone());
        let err = run(port.set_person_status(&bad, "people-person-status:abc123"))
            .expect_err("unknown status must fail locally");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_list_archived_people_fails_closed_without_transport() {
        let rec = Rec::new(
            200,
            r#"{"data":[{"id":"person-2","user_id":"usr-2","legal_name":"Ben Archived","preferred_name":"Ben","email":"ben@example.test","status":"archived","job_title":"Operator","branch_name":"Bangkok"}]}"#,
        );
        let port = http(rec.clone());
        let err = run(port.list_archived_people()).expect_err("archived must fail closed");
        assert!(matches!(err, PeopleError::Unavailable(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_create_person_validation_stays_local() {
        let mut req = save();
        req.worker_type = "contractor".to_owned();
        let rec = Rec::new(200, r#"{"data":{"id":"person-1","version":1}}"#);
        let port = http(rec.clone());
        let err = run(port.create_person(&req, "people-person-create:abc123"))
            .expect_err("contractor must fail locally");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    fn hire_queue_body() -> String {
        r#"{"data":[{"id":"handoff-1","offer_id":"offer-1","company_id":"co1","branch_id":"branch-1","department_id":null,"candidate_id":"cand-1","source_offer_version":2,"status":"accepted","created_at":1796400000000,"application_id":"app-1","currency":"THB","base_amount_minor":5000000,"start_date":"2026-02-01","offer_version":2,"legal_name":"Ada Lovelace","candidate_version":3,"candidate_status":"active","job_title":"Engineer","receipt_id":null,"person_id":null,"engagement_id":null}],"context":{}}"#.to_owned()
    }

    fn hire_workspace_body(can_create: Option<bool>) -> String {
        let gate = match can_create {
            Some(value) => format!(r#","canCreatePayGroup":{value}"#),
            None => String::new(),
        };
        format!(
            r#"{{"data":{{"companyId":"co1","handoff":{{"id":"handoff-1","applicationId":"app-1","offerVersion":2,"candidateVersion":3,"legalName":"Ada Lovelace","email":"ada@example.test","jobTitle":"Engineer","currency":"THB","baseAmountMinor":5000000,"startDate":"2026-02-01"}},"receipt":null,"payGroups":[{{"id":"pg-1","name":"Standard","currency":"THB","frequency":"monthly"}}],"people":[{{"id":"person-1","legalName":"Ada Lovelace","version":4,"status":"active","mergedIntoId":null}}],"canConsume":true{gate},"purchase":{{"newWork":true,"settleExisting":true,"history":true,"revision":"rev-1"}}}}}}"#
        )
    }

    fn hire_create_req() -> HirePayGroupCreate {
        HirePayGroupCreate {
            handoff_id: "handoff-1".to_owned(),
            expected_offer_version: 2,
            expected_candidate_version: 3,
            name: "Standard THB".to_owned(),
            country_code: "th".to_owned(),
            currency: "thb".to_owned(),
            frequency: "monthly".to_owned(),
            timezone: Some("Asia/Bangkok".to_owned()),
            overtime_multiplier_bps: Some(15_000),
            proration_method: None,
        }
    }

    fn hire_consume_req() -> HireConsume {
        HireConsume {
            handoff_id: "handoff-1".to_owned(),
            expected_offer_version: 2,
            expected_candidate_version: 3,
            country_code: String::new(),
            pay_group_id: "pg-1".to_owned(),
            reconcile_person_id: Some("person-1".to_owned()),
            expected_person_version: Some(4),
            evidence_ref: "identity acceptance onboarding evidence".to_owned(),
        }
    }

    #[test]
    fn http_list_hire_handoffs_shape_and_parse() {
        let rec = Rec::new(200, &hire_queue_body());
        let port = http(rec.clone());
        let rows = run(port.list_hire_handoffs()).expect("queue");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].legal_name, "Ada Lovelace");
        assert_eq!(rows[0].base_amount_minor, 5_000_000);
        assert!(rows[0].receipt_id.is_none());
        let calls = rec.calls();
        assert!(
            calls[0]
                .1
                .ends_with("/api/v1/holdings/acme/people/hire-handoffs")
        );

        let rec = Rec::new(200, r#"{"data":[{"id":"handoff-1"}],"context":{}}"#);
        let port = http(rec);
        let err = run(port.list_hire_handoffs()).expect_err("malformed queue must fail");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    #[test]
    fn http_get_hire_workspace_shape_parse_and_mismatch() {
        let rec = Rec::new(200, &hire_workspace_body(Some(true)));
        let port = http(rec.clone());
        let ws = run(port.get_hire_workspace("handoff-1")).expect("workspace");
        assert_eq!(ws.handoff.offer_version, 2);
        assert_eq!(ws.pay_groups[0].id, "pg-1");
        assert_eq!(ws.people[0].version, 4);
        assert!(ws.can_consume);
        assert_eq!(ws.can_create_pay_group, Some(true));
        assert!(
            rec.calls()[0]
                .1
                .ends_with("/people/hire-handoffs/handoff-1/pay-groups")
        );

        let rec = Rec::new(200, &hire_workspace_body(None));
        let port = http(rec);
        let ws = run(port.get_hire_workspace("handoff-1")).expect("workspace without gate");
        assert_eq!(ws.can_create_pay_group, None);

        let body = hire_workspace_body(Some(true)).replace("\"handoff-1\"", "\"handoff-2\"");
        let rec = Rec::new(200, &body);
        let port = http(rec);
        let err = run(port.get_hire_workspace("handoff-1")).expect_err("mismatch must fail");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let rec = Rec::new(
            403,
            r#"{"error":{"code":"COMPANY_HR_SCOPE_REQUIRED","message":"company scope"}}"#,
        );
        let port = http(rec);
        let err = run(port.get_hire_workspace("handoff-1")).expect_err("denied must fail");
        assert_eq!(err, PeopleError::Forbidden("company scope".to_owned()));

        let body =
            hire_workspace_body(Some(true)).replace(r#""companyId":"co1""#, r#""companyId":"co2""#);
        let port = http(Rec::new(200, &body));
        let err = run(port.get_hire_workspace("handoff-1"))
            .expect_err("cross-company workspace must fail");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let port = http(Rec::new(200, &hire_workspace_body(Some(false))));
        let err = run(port.get_hire_workspace("handoff-1"))
            .expect_err("explicit false gate must fail");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let receipt = r#"{"id":"rc1","personId":"person-1","engagementId":"eng-1","compensationId":"comp-1","sourceOfferVersion":2,"sourceCandidateVersion":3,"createdAt":1796400000000}"#;
        let consumed = hire_workspace_body(None)
            .replace(r#""receipt":null"#, &format!(r#""receipt":{receipt}"#))
            .replace(r#""canConsume":true"#, r#""canConsume":false"#)
            .replace(
                r#""payGroups":[{"id":"pg-1","name":"Standard","currency":"THB","frequency":"monthly"}]"#,
                r#""payGroups":[]"#,
            )
            .replace(
                r#""people":[{"id":"person-1","legalName":"Ada Lovelace","version":4,"status":"active","mergedIntoId":null}]"#,
                r#""people":[]"#,
            );
        let port = http(Rec::new(200, &consumed));
        let ws = run(port.get_hire_workspace("handoff-1")).expect("consumed workspace");
        assert_eq!(ws.receipt.expect("receipt").person_id, "person-1");
        assert!(!ws.can_consume);

        let consumed_open = consumed.replace(
            r#""payGroups":[]"#,
            r#""payGroups":[{"id":"pg-1","name":"Standard","currency":"THB","frequency":"monthly"}]"#,
        );
        let port = http(Rec::new(200, &consumed_open));
        let err = run(port.get_hire_workspace("handoff-1"))
            .expect_err("consumed handoff with pay groups must fail");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    #[test]
    fn http_get_roster_scope_mismatch_and_denied() {
        let body = r#"{"data":{"asOf":1767225600000,"departments":[{"id":"dept-1","name":"Operations","branch_id":"br-1","branch_name":"Bangkok"}],"departmentId":"dept-1","weekStart":"2026-12-21","week":null,"weeks":[],"templates":[],"shifts":[],"assignments":[],"requests":[],"people":[],"history":[],"conflicts":[],"coverageGaps":[],"selfPersonId":null,"selfRosterRequired":false,"canManage":false,"canApprove":false},"context":{}}"#;
        let rec = Rec::new(200, body);
        let port = http(rec.clone());
        let roster = run(port.get_roster("dept-1", "2026-12-21")).expect("roster");
        assert_eq!(roster.department_id.as_deref(), Some("dept-1"));
        assert_eq!(roster.week_start, "2026-12-21");
        assert_eq!(roster.departments.len(), 1);
        assert_eq!(roster.departments[0].id, "dept-1");
        assert_eq!(roster.departments[0].name, "Operations");
        assert_eq!(roster.departments[0].branch_name.as_deref(), Some("Bangkok"));
        assert_eq!(roster.self_person_id, None);
        assert!(!roster.self_roster_required);
        assert!(!roster.can_manage);
        assert!(!roster.can_approve);
        assert_eq!(roster.purchase, None);
        assert!(
            rec.calls()[0]
                .1
                .ends_with("/people/roster?department=dept-1&week=2026-12-21")
        );

        let mismatched_dept = body
            .replace("\"departmentId\":\"dept-1\"", "\"departmentId\":\"dept-2\"")
            .replace(
                "\"departments\":[{\"id\":\"dept-1\"",
                "\"departments\":[{\"id\":\"dept-2\",\"name\":\"People\",\"branch_id\":\"br-1\",\"branch_name\":\"Bangkok\"},{\"id\":\"dept-1\"",
            );
        let rec = Rec::new(200, &mismatched_dept);
        let port = http(rec);
        let err = run(port.get_roster("dept-1", "2026-12-21"))
            .expect_err("department mismatch must fail closed");
        assert_eq!(
            err,
            PeopleError::Unavailable("roster scope mismatch".into())
        );

        let mismatched_week =
            body.replace("\"weekStart\":\"2026-12-21\"", "\"weekStart\":\"2026-12-28\"");
        let rec = Rec::new(200, &mismatched_week);
        let port = http(rec);
        let err = run(port.get_roster("dept-1", "2026-12-21"))
            .expect_err("week mismatch must fail closed");
        assert_eq!(
            err,
            PeopleError::Unavailable("roster scope mismatch".into())
        );

        let malformed = body.replace(
            "\"week\":null",
            "\"week\":{\"id\":\"wk-1\",\"department_id\":\"dept-1\",\"week_start\":\"2026-12-21\",\"timezone\":\"Asia/Bangkok\",\"state\":\"bogus\",\"version\":1}",
        );
        let rec = Rec::new(200, &malformed);
        let port = http(rec);
        let err = run(port.get_roster("dept-1", "2026-12-21"))
            .expect_err("malformed roster must fail");
        assert_eq!(err, PeopleError::Unavailable("malformed roster".into()));

        let rec = Rec::new(
            403,
            r#"{"error":{"code":"ROSTER_SCOPE","message":"This department is outside your roster access."}}"#,
        );
        let port = http(rec);
        let err = run(port.get_roster("dept-1", "2026-12-21")).expect_err("denied must fail");
        assert_eq!(
            err,
            PeopleError::Forbidden(
                "This department is outside your roster access.".to_owned()
            )
        );
    }

    #[test]
    fn http_get_roster_unbound_records_fail_closed() {
        let body = r#"{"data":{"asOf":1767225600000,"departments":[{"id":"dept-1","name":"Operations","branch_id":"br-1","branch_name":"Bangkok"}],"departmentId":"dept-1","weekStart":"2026-12-21","week":null,"weeks":[],"templates":[],"shifts":[],"assignments":[],"requests":[],"people":[],"history":[],"conflicts":[],"coverageGaps":[],"selfPersonId":null,"selfRosterRequired":false,"canManage":false,"canApprove":false},"context":{}}"#;
        let fails = |payload: &str, department: &str, week: &str| {
            let port = http(Rec::new(200, payload));
            let err =
                run(port.get_roster(department, week)).expect_err("unbound roster must fail");
            assert_eq!(err, PeopleError::Unavailable("malformed roster".into()));
        };
        fails(
            &body.replace("\"weekStart\":\"2026-12-21\"", "\"weekStart\":\"2026-12-22\""),
            "",
            "",
        );
        fails(
            &body.replace(
                "\"week\":null",
                "\"week\":{\"id\":\"wk-1\",\"branch_id\":\"br-1\",\"department_id\":\"dept-2\",\"week_start\":\"2026-12-21\",\"timezone\":\"Asia/Bangkok\",\"state\":\"draft\",\"version\":1,\"published_by\":null}",
            ),
            "dept-1",
            "2026-12-21",
        );
        fails(
            &body.replace(
                "\"weeks\":[]",
                "\"weeks\":[{\"id\":\"wk-1\",\"branch_id\":\"br-1\",\"department_id\":\"dept-2\",\"week_start\":\"2026-12-28\",\"timezone\":\"Asia/Bangkok\",\"state\":\"draft\",\"version\":1,\"published_by\":null}]",
            ),
            "dept-1",
            "2026-12-21",
        );
        fails(
            &body
                .replace("\"canManage\":false", "\"canManage\":true")
                .replace(
                    "\"templates\":[]",
                    "\"templates\":[{\"id\":\"tp-1\",\"department_id\":\"dept-2\",\"name\":\"Day\",\"start_time\":\"09:00\",\"end_time\":\"17:00\",\"capacity\":1,\"active\":true,\"version\":1}]",
                ),
            "dept-1",
            "2026-12-21",
        );
        fails(
            &body.replace(
                "\"people\":[]",
                "\"people\":[{\"person_id\":\"p-1\",\"legal_name\":\"A\",\"engagement_id\":\"e-1\"}]",
            ),
            "dept-1",
            "2026-12-21",
        );
        fails(
            &body
                .replace("\"departmentId\":\"dept-1\"", "\"departmentId\":null")
                .replace(
                    "\"weeks\":[]",
                    "\"weeks\":[{\"id\":\"wk-1\",\"branch_id\":\"br-1\",\"department_id\":\"dept-1\",\"week_start\":\"2026-12-28\",\"timezone\":\"Asia/Bangkok\",\"state\":\"draft\",\"version\":1,\"published_by\":null}]",
                ),
            "",
            "",
        );
        fails(
            &body.replace("\"selfRosterRequired\":false", "\"selfRosterRequired\":true"),
            "dept-1",
            "2026-12-21",
        );
        fails(
            &body.replace(
                "\"requests\":[]",
                "\"requests\":[{\"id\":\"rq-1\",\"department_id\":\"dept-2\",\"kind\":\"extra\",\"requester_person_id\":\"p-1\",\"requester_name\":\"A\",\"coworker_person_id\":null,\"coworker_name\":null,\"source_assignment_id\":null,\"source_version\":null,\"target_shift_id\":\"sh-1\",\"target_assignment_id\":null,\"target_version\":null,\"state\":\"pending_manager\",\"reason\":\"cover\",\"decision_note\":\"\",\"version\":1,\"permittedActions\":[\"withdraw\"]}]",
            ),
            "dept-1",
            "2026-12-21",
        );
        fails(
            &body.replace(
                "\"requests\":[]",
                "\"requests\":[{\"id\":\"rq-1\",\"department_id\":\"dept-1\",\"kind\":\"extra\",\"requester_person_id\":\"p-1\",\"requester_name\":\"A\",\"coworker_person_id\":null,\"coworker_name\":null,\"source_assignment_id\":null,\"source_version\":null,\"target_shift_id\":\"sh-1\",\"target_assignment_id\":null,\"target_version\":null,\"state\":\"pending_manager\",\"reason\":\"cover\",\"decision_note\":\"\",\"version\":1,\"permittedActions\":[\"delete\"]}]",
            ),
            "dept-1",
            "2026-12-21",
        );
        fails(
            &body.replace(
                "\"shifts\":[]",
                "\"shifts\":[{\"id\":\"sh-1\",\"week_id\":\"wk-9\",\"template_id\":null,\"name\":\"Day\",\"local_date\":\"2026-12-21\",\"start_time\":\"09:00\",\"end_time\":\"17:00\",\"starts_at\":1,\"ends_at\":2,\"capacity\":1,\"state\":\"active\",\"version\":1}]",
            ),
            "dept-1",
            "2026-12-21",
        );
    }

    #[test]
    fn http_get_posting_prerequisites_scope_pinned() {
        fn view_body(selection: &str) -> String {
            format!(
                r#"{{"data":{{"companyId":"co1","available":true,"contextKey":null,"selection":{selection},"groups":[],"canCreateChart":false,"canCreateAccount":false,"canCreatePeriod":false,"canConfirmRate":false,"charts":[],"accounts":[],"periods":[],"rates":[],"unavailableReason":null}}}}"#
            )
        }
        let grp1 = r#"{"id":"grp-1","name":"Monthly THB","currency":"THB","status":"active"}"#;
        let grp2 = r#"{"id":"grp-2","name":"Weekly THB","currency":"THB","status":"active"}"#;
        let rec = Rec::new(200, &view_body(grp1));
        let port = http(rec.clone());
        let view = run(port.get_posting_prerequisites(Some("grp-1"))).expect("matching view");
        assert_eq!(view.selection.expect("selection").id, "grp-1");
        assert!(
            rec.calls()[0]
                .1
                .ends_with("/people/payroll/posting-prerequisites?payGroupId=grp-1")
        );

        let port = http(Rec::new(200, &view_body(grp2)));
        let err = run(port.get_posting_prerequisites(Some("grp-1")))
            .expect_err("selection mismatch must fail closed");
        assert_eq!(
            err,
            PeopleError::Unavailable("posting prerequisites scope mismatch".into())
        );

        let port = http(Rec::new(200, &view_body(grp1)));
        let err = run(port.get_posting_prerequisites(None))
            .expect_err("unrequested selection must fail closed");
        assert_eq!(
            err,
            PeopleError::Unavailable("posting prerequisites scope mismatch".into())
        );

        let port = http(Rec::new(200, &view_body("null")));
        let view = run(port.get_posting_prerequisites(None)).expect("unselected view");
        assert!(view.selection.is_none());

        let port = http(Rec::new(200, &view_body("null")));
        let view = run(port.get_posting_prerequisites(Some("grp-1")))
            .expect("unavailable group view");
        assert!(view.selection.is_none());
    }

    #[test]
    fn http_posting_prerequisites_contract_pinned() {
        let key64 = "a".repeat(64);
        let grp = r#"{"id":"grp-1","name":"Monthly THB","currency":"THB","status":"active"}"#;
        let base = format!(
            r#"{{"data":{{"companyId":"co1","available":true,"contextKey":"{key64}","selection":{grp},"groups":[{grp}],"canCreateChart":true,"canCreateAccount":false,"canCreatePeriod":false,"canConfirmRate":false,"charts":[],"accounts":[],"periods":[{{"id":"per-1","name":"2026-12","startDate":"2026-12-01","endDate":"2026-12-31","state":"open","version":0}}],"rates":[],"unavailableReason":null}}}}"#
        );
        let port = http(Rec::new(200, &base));
        let view = run(port.get_posting_prerequisites(Some("grp-1"))).expect("contract view");
        assert_eq!(view.periods[0].version, 0);
        assert!(view.can_create_chart);
        let malformed = PeopleError::Unavailable("malformed posting prerequisites".into());
        for body in [
            base.replace(r#""state":"open""#, r#""state":"closed""#),
            base.replace(r#""available":true"#, r#""available":false"#),
            base.replace(r#""status":"active""#, r#""status":"bogus""#),
            base.replace(r#""unavailableReason":null"#, r#""unavailableReason":"bogus""#),
            base.replace(
                &format!("\"contextKey\":\"{key64}\""),
                "\"contextKey\":null",
            ),
        ] {
            let port = http(Rec::new(200, &body));
            assert_eq!(
                run(port.get_posting_prerequisites(Some("grp-1")))
                    .expect_err("malformed posting view must fail closed"),
                malformed
            );
        }
        let port = http(Rec::new(
            200,
            &base.replace(r#""companyId":"co1""#, r#""companyId":"co2""#),
        ));
        assert_eq!(
            run(port.get_posting_prerequisites(Some("grp-1")))
                .expect_err("foreign company view must fail closed"),
            PeopleError::Unavailable("posting prerequisites scope mismatch".into())
        );
        let req = PostingPeriodCreate {
            pay_group_id: "grp-1".into(),
            context_key: key64,
            name: "2027-01".into(),
            start_date: "2027-01-01".into(),
            end_date: "2027-01-31".into(),
        };
        let created_body = r#"{"data":{"id":"per-9","name":"2027-01","startDate":"2027-01-01","endDate":"2027-01-31","state":"open","version":0}}"#;
        let port = http(Rec::new(201, created_body));
        let created = run(port.create_posting_period(&req, "people-posting-period:abc123"))
            .expect("created period");
        assert_eq!(created.version, 0);
        let bad = created_body.replace(r#""version":0"#, r#""version":1"#);
        let port = http(Rec::new(201, &bad));
        assert_eq!(
            run(port.create_posting_period(&req, "people-posting-period:abc123"))
                .expect_err("created period version must stay 0"),
            PeopleError::Unavailable("malformed posting period result".into())
        );
    }

    #[test]
    fn http_create_hire_pay_group_shape_replay_and_parse() {
        let rec = Rec::new(
            201,
            r#"{"data":{"id":"pg-9","handoffId":"handoff-1","status":"active","currency":"THB"}}"#,
        );
        let port = http(rec.clone());
        let created =
            run(port.create_hire_pay_group(&hire_create_req(), "people-hire-pay-group:abc123"))
                .expect("created");
        assert_eq!(created.id, "pg-9");
        let calls = rec.calls();
        assert!(
            calls[0]
                .1
                .ends_with("/people/hire-handoffs/handoff-1/pay-groups")
        );
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("people-hire-pay-group:abc123")
        );
        let body: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(body["expectedOfferVersion"], 2);
        assert_eq!(body["input"]["countryCode"], "TH");
        assert_eq!(body["input"]["currency"], "THB");
        assert_eq!(body["input"]["overtimeMultiplierBps"], 15_000);
        assert!(body["input"].get("prorationMethod").is_none());

        let mut bad = hire_create_req();
        bad.frequency = "daily".to_owned();
        let rec = Rec::new(201, r#"{"data":{}}"#);
        let port = http(rec.clone());
        let err = run(port.create_hire_pay_group(&bad, "people-hire-pay-group:abc123"))
            .expect_err("bad frequency must fail locally");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_consume_hire_handoff_shape_replay_parse_and_local_validation() {
        let rec = Rec::new(
            201,
            r#"{"data":{"id":"hire-consumption-k1","handoffId":"handoff-1","personId":"person-1","engagementId":"engagement-hire-k1","compensationId":"compensation-hire-k1","status":"consumed","version":1,"reconciled":true}}"#,
        );
        let port = http(rec.clone());
        let done =
            run(port.consume_hire_handoff(&hire_consume_req(), "people-hire-consume:abc123"))
                .expect("consumed");
        assert!(done.reconciled);
        assert_eq!(done.person_id, "person-1");
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/hire-handoffs/consume"));
        let body: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(body["countryCode"], "TH");
        assert_eq!(body["reconcilePersonId"], "person-1");
        assert_eq!(body["expectedPersonVersion"], 4);

        let mut bad = hire_consume_req();
        bad.expected_person_version = None;
        let rec = Rec::new(201, r#"{"data":{}}"#);
        let port = http(rec.clone());
        let err = run(port.consume_hire_handoff(&bad, "people-hire-consume:abc123"))
            .expect_err("reconcile without version must fail locally");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let mut bad = hire_consume_req();
        bad.evidence_ref = "short".to_owned();
        let rec = Rec::new(201, r#"{"data":{}}"#);
        let port = http(rec.clone());
        let err = run(port.consume_hire_handoff(&bad, "people-hire-consume:abc123"))
            .expect_err("short evidence must fail locally");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    fn pack_create() -> CountryPackCreate {
        CountryPackCreate {
            country_code: "th".to_owned(),
            version: " TH-2026-10-02-r1 ".to_owned(),
            rules: serde_json::json!({"a": 1}),
            export_formats: vec!["csv".to_owned()],
        }
    }

    fn pack_transition() -> CountryPackTransition {
        CountryPackTransition {
            id: "pack-1".to_owned(),
            expected_version: 1,
            status: "validated".to_owned(),
            proof: " source digest checked ".to_owned(),
        }
    }

    fn pack_row() -> String {
        r#"{"id":"pack-1","country_code":"TH","version":"TH-2026-10-02-r1","status":"testing","effective_from":"2026-01-01","effective_to":"2026-12-31","adapter_id":"thai-payroll-v1","source_digest":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","record_version":1,"export_formats_json":["csv"],"validated_by":null,"updated_at":"2026-10-02T00:00:00Z"}"#.to_owned()
    }

    #[test]
    fn http_list_country_packs_shape_and_parse() {
        let body = format!(r#"{{"data":[{}]}}"#, pack_row());
        let rec = Rec::new(200, &body);
        let port = http(rec.clone());
        let done = run(port.list_country_packs()).expect("packs");
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].country_code, "TH");
        assert_eq!(done[0].status, "testing");
        assert_eq!(done[0].record_version, 1);
        assert_eq!(done[0].export_formats, vec!["csv".to_owned()]);
        let calls = rec.calls();
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.ends_with("/people/country-packs"));

        let bad = r#"{"data":[{"id":"pack-1","country_code":"th","version":"v1","status":"testing","effective_from":null,"effective_to":null,"adapter_id":null,"source_digest":null,"record_version":1,"export_formats_json":[],"validated_by":null,"updated_at":"2026-10-02T00:00:00Z"}]}"#;
        let rec = Rec::new(200, bad);
        let port = http(rec.clone());
        let err = run(port.list_country_packs()).expect_err("lowercase country must fail closed");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    #[test]
    fn http_create_country_pack_shape_replay_and_parse() {
        let rec = Rec::new(
            201,
            r#"{"data":{"id":"pack-1","countryCode":"TH","version":"TH-2026-10-02-r1","status":"testing","recordVersion":1,"adapterId":"thai-payroll-v1"}}"#,
        );
        let port = http(rec.clone());
        let done = run(port.create_country_pack(&pack_create(), "people-country-pack:abc123"))
            .expect("created");
        assert_eq!(done.id, "pack-1");
        assert_eq!(done.status, "testing");
        assert_eq!(done.adapter_id.as_deref(), Some("thai-payroll-v1"));
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/country-packs"));
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("people-country-pack:abc123")
        );
        let body: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(body["countryCode"], "TH");
        assert_eq!(body["version"], "TH-2026-10-02-r1");
        assert_eq!(body["rules"], serde_json::json!({"a": 1}));
        assert_eq!(body["exportFormats"], serde_json::json!(["csv"]));

        let rec = Rec::new(
            201,
            r#"{"data":{"id":"pack-1","countryCode":"TH","version":"TH-2026-10-02-r1","status":"active","recordVersion":1,"adapterId":null}}"#,
        );
        let port = http(rec.clone());
        let err = run(port.create_country_pack(&pack_create(), "people-country-pack:abc123"))
            .expect_err("non-testing receipt must fail closed");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let mut bad = pack_create();
        bad.rules = serde_json::json!([1]);
        let rec = Rec::new(201, r#"{"data":{}}"#);
        let port = http(rec.clone());
        let err = run(port.create_country_pack(&bad, "people-country-pack:abc123"))
            .expect_err("array rules must fail locally");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_transition_country_pack_shape_replay_and_parse() {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"pack-1","status":"validated","recordVersion":2}}"#,
        );
        let port = http(rec.clone());
        let done = run(port.transition_country_pack(
            &pack_transition(),
            "people-country-pack-transition:abc123",
        ))
        .expect("transitioned");
        assert_eq!(done.record_version, 2);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/country-packs/pack-1/transition"));
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("people-country-pack-transition:abc123")
        );
        let body: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(body["expectedVersion"], 1);
        assert_eq!(body["status"], "validated");
        assert_eq!(body["proof"], "source digest checked");

        let rec = Rec::new(
            200,
            r#"{"data":{"id":"pack-1","status":"validated","recordVersion":3}}"#,
        );
        let port = http(rec.clone());
        let err = run(port.transition_country_pack(
            &pack_transition(),
            "people-country-pack-transition:abc123",
        ))
        .expect_err("version skip must fail closed");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let mut bad = pack_transition();
        bad.expected_version = 0;
        let rec = Rec::new(200, r#"{"data":{}}"#);
        let port = http(rec.clone());
        let err = run(port.transition_country_pack(&bad, "people-country-pack-transition:abc123"))
            .expect_err("zero version must fail locally");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_country_pack_errors_map_honestly() {
        let forbidden = r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#;
        let rec = Rec::new(403, forbidden);
        let port = http(rec.clone());
        let err = run(port.create_country_pack(&pack_create(), "people-country-pack:abc123"))
            .expect_err("denied create");
        assert_eq!(
            err,
            PeopleError::Forbidden(
                "Your selected role does not grant this permission.".to_owned()
            )
        );

        let conflict = r#"{"error":{"code":"COUNTRY_PACK_CHANGED","message":"The rule pack changed. Reload before deciding."}}"#;
        let rec = Rec::new(409, conflict);
        let port = http(rec.clone());
        let err = run(port.transition_country_pack(
            &pack_transition(),
            "people-country-pack-transition:abc123",
        ))
        .expect_err("conflict transition");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    fn thai_profile_create() -> ThaiProfileCreate {
        ThaiProfileCreate {
            engagement_id: "eng-1".to_owned(),
            expected_engagement_version: 4,
            tax_year: 2026,
            effective_from: "2026-01-01".to_owned(),
            effective_to: "2026-12-31".to_owned(),
            verified_annual_deductions_minor: 6_000_000,
            scheduled_pays_in_year: 12,
            social_security_eligible: true,
            social_security_exemption_evidence: None,
            opening_through_date: "2025-12-31".to_owned(),
            opening_taxable_minor: 12_000_000,
            opening_irregular_minor: 0,
            opening_withheld_minor: 500_000,
            prior_income_complete: true,
            evidence_ref: "rd-filing-ref-1".to_owned(),
        }
    }

    fn thai_profile_decision() -> ThaiProfileDecision {
        ThaiProfileDecision {
            id: "profile-1".to_owned(),
            expected_version: 1,
            action: "approve".to_owned(),
            reason: " Verified against current RD and SSO rules ".to_owned(),
        }
    }

    fn thai_configuration_body() -> String {
        r#"{"data":{"supportedPack":{},"profiles":[{"id":"profile-1","company_id":"co1","engagement_id":"eng-1","tax_year":2026,"effective_from":"2026-01-01","effective_to":"2026-12-31","annual_deductions_minor":6000000,"scheduled_pays":12,"social_security_eligible":true,"social_security_exemption_evidence":null,"opening_through_date":"2025-12-31","opening_taxable_minor":12000000,"opening_irregular_minor":0,"opening_withheld_minor":500000,"prior_income_complete":true,"evidence_ref":"rd-filing-ref-1","status":"draft","created_by":"user-1","approved_by":null,"version":1,"created_at":1,"updated_at":1}],"employees":[{"id":"eng-1","version":4,"status":"active","worker_type":"employee","employment_type":"salaried","legal_name":"Ada Lovelace"}]}}"#.to_owned()
    }

    #[test]
    fn http_get_thai_configuration_parse_typed_rows() {
        let rec = Rec::new(200, &thai_configuration_body());
        let port = http(rec.clone());
        let done = run(port.get_thai_configuration()).expect("thai configuration");
        assert_eq!(done.profiles.len(), 1);
        assert_eq!(done.profiles[0].engagement_id, "eng-1");
        assert_eq!(done.profiles[0].tax_year, 2026);
        assert_eq!(done.profiles[0].status, "draft");
        assert_eq!(done.profiles[0].version, 1);
        assert_eq!(done.profiles[0].created_by, "user-1");
        assert_eq!(done.employees.len(), 1);
        assert_eq!(done.employees[0].legal_name, "Ada Lovelace");
        assert_eq!(done.employees[0].version, 4);
        assert!(rec.calls()[0].1.ends_with("/people/payroll/thai-configuration"));

        let bad = thai_configuration_body().replace(r#""status":"draft""#, r#""status":"pending""#);
        let rec = Rec::new(200, &bad);
        let port = http(rec.clone());
        let err = run(port.get_thai_configuration()).expect_err("unknown status must fail closed");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    #[test]
    fn http_create_thai_profile_shape_and_parse() {
        let key = "people-thai-profile:abc123";
        let body = format!(
            "{{\"data\":{{\"id\":\"thai-payroll-profile-{key}\",\"status\":\"draft\",\"version\":1}}}}"
        );
        let rec = Rec::new(201, &body);
        let port = http(rec.clone());
        let done = run(port.create_thai_profile(&thai_profile_create(), key)).expect("created");
        assert_eq!(done.id, format!("thai-payroll-profile-{key}"));
        assert_eq!(done.status, "draft");
        assert_eq!(done.version, 1);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/payroll/thai-profiles"));
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
        let sent: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(sent["engagementId"], "eng-1");
        assert_eq!(sent["expectedEngagementVersion"], 4);
        assert_eq!(sent["taxYear"], 2026);
        assert_eq!(sent["effectiveFrom"], "2026-01-01");
        assert_eq!(sent["verifiedAnnualDeductionsMinor"], 6_000_000);
        assert_eq!(sent["scheduledPaysInYear"], 12);
        assert_eq!(sent["socialSecurityEligible"], true);
        assert!(sent.get("socialSecurityExemptionEvidence").is_none());
        assert_eq!(sent["openingThroughDate"], "2025-12-31");
        assert_eq!(sent["openingTaxableMinor"], 12_000_000);
        assert_eq!(sent["priorIncomeComplete"], true);
        assert_eq!(sent["evidenceRef"], "rd-filing-ref-1");

        let mut exempt = thai_profile_create();
        exempt.social_security_eligible = false;
        exempt.social_security_exemption_evidence =
            Some(" sso-exemption-letter-7 ".to_owned());
        let rec = Rec::new(201, &body);
        let port = http(rec.clone());
        run(port.create_thai_profile(&exempt, key)).expect("exempt created");
        let calls = rec.calls();
        let sent: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(sent["socialSecurityEligible"], false);
        assert_eq!(sent["socialSecurityExemptionEvidence"], "sso-exemption-letter-7");
    }

    #[test]
    fn http_create_thai_profile_receipts_fail_closed() {
        let key = "people-thai-profile:abc123";
        for receipt in [
            format!(
                "{{\"data\":{{\"id\":\"thai-payroll-profile-{key}\",\"status\":\"approved\",\"version\":1}}}}"
            ),
            r#"{"data":{"id":"thai-payroll-profile-other","status":"draft","version":1}}"#
                .to_owned(),
            format!(
                "{{\"data\":{{\"id\":\"thai-payroll-profile-{key}\",\"status\":\"draft\",\"version\":2}}}}"
            ),
        ] {
            let rec = Rec::new(201, &receipt);
            let port = http(rec.clone());
            let err = run(port.create_thai_profile(&thai_profile_create(), key))
                .expect_err("receipt must fail closed");
            assert!(matches!(err, PeopleError::Unavailable(_)), "{err:?}");
        }
    }

    #[test]
    fn http_create_thai_profile_validation_stays_local() {
        let mut cases = Vec::new();
        let mut bad_year = thai_profile_create();
        bad_year.tax_year = 1999;
        cases.push(bad_year);
        let mut reversed = thai_profile_create();
        reversed.effective_from = "2026-12-31".to_owned();
        reversed.effective_to = "2026-01-01".to_owned();
        cases.push(reversed);
        let mut cross_year = thai_profile_create();
        cross_year.effective_to = "2027-01-01".to_owned();
        cases.push(cross_year);
        let mut opening_same_day = thai_profile_create();
        opening_same_day.opening_through_date = "2026-01-01".to_owned();
        cases.push(opening_same_day);
        let mut irregular_over = thai_profile_create();
        irregular_over.opening_irregular_minor = 12_000_001;
        cases.push(irregular_over);
        let mut no_sso_evidence = thai_profile_create();
        no_sso_evidence.social_security_eligible = false;
        cases.push(no_sso_evidence);
        let mut negative = thai_profile_create();
        negative.opening_withheld_minor = -1;
        cases.push(negative);
        let mut pays = thai_profile_create();
        pays.scheduled_pays_in_year = 13;
        cases.push(pays);
        let mut short_evidence = thai_profile_create();
        short_evidence.evidence_ref = "short".to_owned();
        cases.push(short_evidence);
        let mut bad_date = thai_profile_create();
        bad_date.effective_from = "2026-02-30".to_owned();
        cases.push(bad_date);
        for case in cases {
            let rec = Rec::new(201, r#"{"data":{}}"#);
            let port = http(rec.clone());
            let err = run(port.create_thai_profile(&case, "people-thai-profile:abc123"))
                .expect_err("invalid create must stay local");
            assert!(matches!(err, PeopleError::Invalid(_)), "{err:?}");
            assert!(rec.calls().is_empty());
        }
    }

    #[test]
    fn http_decide_thai_profile_shape_and_parse() {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"profile-1","status":"approved","version":2}}"#,
        );
        let port = http(rec.clone());
        let done = run(port.decide_thai_profile(
            &thai_profile_decision(),
            "people-thai-profile-decision:abc123",
        ))
        .expect("decided");
        assert_eq!(done.status, "approved");
        assert_eq!(done.version, 2);
        let calls = rec.calls();
        assert!(calls[0]
            .1
            .ends_with("/people/payroll/thai-profiles/profile-1/decision"));
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("people-thai-profile-decision:abc123")
        );
        let sent: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(sent["expectedVersion"], 1);
        assert_eq!(sent["action"], "approve");
        assert_eq!(sent["reason"], "Verified against current RD and SSO rules");

        let mut supersede = thai_profile_decision();
        supersede.action = "supersede".to_owned();
        supersede.expected_version = 2;
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"profile-1","status":"superseded","version":3}}"#,
        );
        let port = http(rec.clone());
        let done = run(port.decide_thai_profile(
            &supersede,
            "people-thai-profile-decision:def456",
        ))
        .expect("superseded");
        assert_eq!(done.status, "superseded");
        assert_eq!(done.version, 3);
    }

    #[test]
    fn http_decide_thai_profile_validation_and_receipts() {
        let mut bad_action = thai_profile_decision();
        bad_action.action = "reject".to_owned();
        let mut short_reason = thai_profile_decision();
        short_reason.reason = "short".to_owned();
        let mut zero_version = thai_profile_decision();
        zero_version.expected_version = 0;
        for case in [bad_action, short_reason, zero_version] {
            let rec = Rec::new(200, r#"{"data":{}}"#);
            let port = http(rec.clone());
            let err = run(port.decide_thai_profile(&case, "people-thai-profile-decision:abc123"))
                .expect_err("invalid decision must stay local");
            assert!(matches!(err, PeopleError::Invalid(_)), "{err:?}");
            assert!(rec.calls().is_empty());
        }

        let rec = Rec::new(
            200,
            r#"{"data":{"id":"profile-1","status":"approved","version":3}}"#,
        );
        let port = http(rec.clone());
        let err = run(port.decide_thai_profile(
            &thai_profile_decision(),
            "people-thai-profile-decision:abc123",
        ))
        .expect_err("version skip must fail closed");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let rec = Rec::new(
            200,
            r#"{"data":{"id":"profile-1","status":"superseded","version":2}}"#,
        );
        let port = http(rec.clone());
        let err = run(port.decide_thai_profile(
            &thai_profile_decision(),
            "people-thai-profile-decision:abc123",
        ))
        .expect_err("wrong status must fail closed");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    #[test]
    fn http_thai_profile_errors_map_honestly() {
        let forbidden = r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#;
        let rec = Rec::new(403, forbidden);
        let port = http(rec.clone());
        let err = run(port.create_thai_profile(
            &thai_profile_create(),
            "people-thai-profile:abc123",
        ))
        .expect_err("denied create");
        assert_eq!(
            err,
            PeopleError::Forbidden(
                "Your selected role does not grant this permission.".to_owned()
            )
        );

        let conflict = r#"{"error":{"code":"PAYROLL_PROFILE_CHANGED","message":"The payroll evidence changed. Reload before deciding."}}"#;
        let rec = Rec::new(409, conflict);
        let port = http(rec.clone());
        let err = run(port.decide_thai_profile(
            &thai_profile_decision(),
            "people-thai-profile-decision:abc123",
        ))
        .expect_err("conflict decision");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let invalid = r#"{"error":{"code":"SSO_ELIGIBILITY_UNVERIFIED","message":"Record the verified Section 33 exemption evidence."}}"#;
        let rec = Rec::new(422, invalid);
        let port = http(rec.clone());
        let err = run(port.create_thai_profile(
            &thai_profile_create(),
            "people-thai-profile:abc123",
        ))
        .expect_err("server validation");
        assert!(matches!(err, PeopleError::Invalid(_)));
    }

    fn time_create() -> TimeEntryCreate {
        TimeEntryCreate {
            engagement_id: "eng-1".to_owned(),
            work_date: "2026-09-03".to_owned(),
            regular_hours: 8.0,
            overtime_hours: 1.5,
            note: "Site work".to_owned(),
        }
    }

    fn time_update() -> TimeEntryUpdate {
        TimeEntryUpdate {
            id: "time-1".to_owned(),
            work_date: "2026-09-03".to_owned(),
            regular_hours: 7.5,
            overtime_hours: 0.0,
            note: "Corrected hours".to_owned(),
            expected_version: 1,
            attachment_set_ids: vec!["set-1".to_owned()],
        }
    }

    fn time_review() -> TimeEntryReview {
        TimeEntryReview {
            id: "time-1".to_owned(),
            expected_version: 2,
            reason: "  Hours do not match the roster  ".to_owned(),
        }
    }

    fn time_approve() -> TimeEntryApprove {
        TimeEntryApprove {
            id: "time-1".to_owned(),
            expected_version: 2,
        }
    }

    #[test]
    fn http_create_time_entry_shape_and_parse() {
        let rec = Rec::new(
            201,
            r#"{"data":{"id":"time-1","status":"submitted","version":1}}"#,
        );
        let port = http(rec.clone());
        let done = run(port.create_time_entry(&time_create(), "people-time-entry:abc123"))
            .expect("created");
        assert_eq!(done.id, "time-1");
        assert_eq!(done.status, "submitted");
        assert_eq!(done.version, 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.ends_with("/people/time-entries"));
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("people-time-entry:abc123")
        );
        let body: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(body["engagementId"], "eng-1");
        assert_eq!(body["workDate"], "2026-09-03");
        assert_eq!(body["regularHours"].as_f64(), Some(8.0));
        assert_eq!(body["overtimeHours"].as_f64(), Some(1.5));
        assert_eq!(body["note"], "Site work");

        let rec = Rec::new(
            201,
            r#"{"data":{"id":"time-1","status":"approved","version":1}}"#,
        );
        let port = http(rec.clone());
        let err = run(port.create_time_entry(&time_create(), "people-time-entry:abc123"))
            .expect_err("non-submitted receipt must fail closed");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let rec = Rec::new(
            201,
            r#"{"data":{"id":"time-1","status":"submitted","version":2}}"#,
        );
        let port = http(rec.clone());
        let err = run(port.create_time_entry(&time_create(), "people-time-entry:abc123"))
            .expect_err("version above one must fail closed");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    #[test]
    fn http_update_time_entry_shape_and_receipt() {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"time-1","status":"submitted","version":2}}"#,
        );
        let port = http(rec.clone());
        let done = run(port.update_time_entry(&time_update(), "people-time-entry-update:abc123"))
            .expect("updated");
        assert_eq!(done.id, "time-1");
        assert_eq!(done.status, "submitted");
        assert_eq!(done.version, 2);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/time-entries/time-1"));
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("people-time-entry-update:abc123")
        );
        let body: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(body["expectedVersion"], 1);
        assert_eq!(body["attachmentSetIds"], serde_json::json!(["set-1"]));
        assert_eq!(body["workDate"], "2026-09-03");

        let rec = Rec::new(
            200,
            r#"{"data":{"id":"time-9","status":"submitted","version":2}}"#,
        );
        let port = http(rec.clone());
        let err = run(port.update_time_entry(&time_update(), "people-time-entry-update:abc123"))
            .expect_err("wrong id receipt must fail closed");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    #[test]
    fn http_reject_and_approve_time_entry_shapes() {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"time-1","status":"rejected","version":3}}"#,
        );
        let port = http(rec.clone());
        let done = run(port.reject_time_entry(&time_review(), "people-time-entry-reject:abc123"))
            .expect("rejected");
        assert_eq!(done.status, "rejected");
        assert_eq!(done.version, 3);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/time-entries/time-1/reject"));
        let body: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(body["expectedVersion"], 2);
        assert_eq!(body["reason"], "Hours do not match the roster");

        let rec = Rec::new(
            200,
            r#"{"data":{"id":"time-1","status":"approved","version":3}}"#,
        );
        let port = http(rec.clone());
        let done = run(port.approve_time_entry(&time_approve(), "people-time-entry-approve:abc123"))
            .expect("approved");
        assert_eq!(done.status, "approved");
        assert_eq!(done.version, 3);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/time-entries/time-1/approve"));
        let body: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(body["expectedVersion"], 2);
        assert!(body.get("reason").is_none());
    }

    #[test]
    fn http_time_entry_errors_map_honestly() {
        let forbidden = r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#;
        let rec = Rec::new(403, forbidden);
        let port = http(rec.clone());
        let err = run(port.approve_time_entry(&time_approve(), "people-time-entry-approve:abc123"))
            .expect_err("denied approve");
        assert_eq!(
            err,
            PeopleError::Forbidden(
                "Your selected role does not grant this permission.".to_owned()
            )
        );

        let conflict = r#"{"error":{"code":"TIME_ENTRY_CHANGED","message":"The time entry changed. Reload before deciding."}}"#;
        let rec = Rec::new(409, conflict);
        let port = http(rec.clone());
        let err = run(port.reject_time_entry(&time_review(), "people-time-entry-reject:abc123"))
            .expect_err("conflict reject");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    #[test]
    fn http_time_entry_validation_stays_local() {
        let mut bad_date = time_create();
        bad_date.work_date = "2026-02-30".to_owned();
        let rec = Rec::new(201, "{}");
        let port = http(rec.clone());
        let err = run(port.create_time_entry(&bad_date, "people-time-entry:abc123"))
            .expect_err("bad date");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let mut no_hours = time_create();
        no_hours.regular_hours = 0.0;
        no_hours.overtime_hours = 0.0;
        let rec = Rec::new(201, "{}");
        let port = http(rec.clone());
        let err = run(port.create_time_entry(&no_hours, "people-time-entry:abc123"))
            .expect_err("empty hours");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let mut long_day = time_create();
        long_day.regular_hours = 20.0;
        long_day.overtime_hours = 5.0;
        let rec = Rec::new(201, "{}");
        let port = http(rec.clone());
        let err = run(port.create_time_entry(&long_day, "people-time-entry:abc123"))
            .expect_err("day over 24 hours");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let mut bad_reason = time_review();
        bad_reason.reason = " ab ".to_owned();
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.reject_time_entry(&bad_reason, "people-time-entry-reject:abc123"))
            .expect_err("short reason");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let mut bad_version = time_approve();
        bad_version.expected_version = 0;
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err =
            run(port.approve_time_entry(&bad_version, "people-time-entry-approve:abc123"))
                .expect_err("zero version");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    fn run_calculate_req() -> RunCalculate {
        RunCalculate {
            id: "run-1".to_owned(),
        }
    }

    fn run_submit_req() -> RunSubmitReview {
        RunSubmitReview {
            id: "run-1".to_owned(),
            expected_version: 2,
            input_digest: "a".repeat(64),
        }
    }

    fn run_cancel_req() -> RunCancel {
        RunCancel {
            id: "run-1".to_owned(),
            expected_version: 2,
            reason: "Duplicate run created in error".to_owned(),
        }
    }

    fn run_post_req() -> RunPost {
        RunPost {
            id: "run-1".to_owned(),
            expected_version: 5,
            entry_date: None,
        }
    }

    #[test]
    fn http_calculate_run_shape_replay_and_parse() {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"run-1","status":"preview","version":3,"totals":{"gross":1000,"deductions":100,"employer":50,"net":900,"headcount":2}}}"#,
        );
        let port = http(rec.clone());
        let done = run(port.calculate_run(
            &run_calculate_req(),
            "people-payroll-calculate:abc123",
        ))
        .expect("calculated");
        assert_eq!(done.version, 3);
        assert_eq!(done.net_minor, 900);
        assert_eq!(done.headcount, 2);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/payroll/runs/run-1/calculate"));
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("people-payroll-calculate:abc123")
        );
        let body: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(body, serde_json::json!({}));

        let rec = Rec::new(
            200,
            r#"{"data":{"id":"run-1","status":"approved","version":3,"totals":{"gross":1000,"deductions":100,"employer":50,"net":900,"headcount":2}}}"#,
        );
        let port = http(rec.clone());
        let err = run(port.calculate_run(
            &run_calculate_req(),
            "people-payroll-calculate:abc123",
        ))
        .expect_err("wrong status must fail closed");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let mut bad = run_calculate_req();
        bad.id = String::new();
        let rec = Rec::new(200, r#"{"data":{}}"#);
        let port = http(rec.clone());
        let err = run(port.calculate_run(&bad, "people-payroll-calculate:abc123"))
            .expect_err("empty id must fail locally");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_submit_run_review_shape_replay_and_parse() {
        let digest = "a".repeat(64);
        let reply = format!(
            r#"{{"data":{{"id":"run-1","status":"in_review","version":3,"submittedBy":"preparer-1","inputDigest":"{digest}"}}}} "#
        )
        .trim()
        .to_owned();
        let rec = Rec::new(200, &reply);
        let port = http(rec.clone());
        let done = run(port.submit_run_review(&run_submit_req(), "people-payroll-submit:abc123"))
            .expect("submitted");
        assert_eq!(done.version, 3);
        assert_eq!(done.submitted_by, "preparer-1");
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/payroll/runs/run-1/submit-review"));
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("people-payroll-submit:abc123")
        );
        let body: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(body["expectedVersion"], 2);
        assert_eq!(body["inputDigest"], digest.as_str());

        let skipped = format!(
            r#"{{"data":{{"id":"run-1","status":"in_review","version":4,"submittedBy":"preparer-1","inputDigest":"{digest}"}}}} "#
        )
        .trim()
        .to_owned();
        let rec = Rec::new(200, &skipped);
        let port = http(rec.clone());
        let err = run(port.submit_run_review(&run_submit_req(), "people-payroll-submit:abc123"))
            .expect_err("version skip must fail closed");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let mut bad_digest = run_submit_req();
        bad_digest.input_digest = "xyz".to_owned();
        let rec = Rec::new(200, r#"{"data":{}}"#);
        let port = http(rec.clone());
        let err = run(port.submit_run_review(&bad_digest, "people-payroll-submit:abc123"))
            .expect_err("bad digest must fail locally");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let mut zero = run_submit_req();
        zero.expected_version = 0;
        let rec = Rec::new(200, r#"{"data":{}}"#);
        let port = http(rec.clone());
        let err = run(port.submit_run_review(&zero, "people-payroll-submit:abc123"))
            .expect_err("zero version must fail locally");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_cancel_run_shape_replay_and_parse() {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"run-1","status":"cancelled","version":3,"cancellationId":"payroll-cancellation-abc123"}}"#,
        );
        let port = http(rec.clone());
        let done = run(port.cancel_run(&run_cancel_req(), "people-payroll-cancel:abc123"))
            .expect("cancelled");
        assert_eq!(done.version, 3);
        assert_eq!(done.cancellation_id, "payroll-cancellation-abc123");
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/payroll/runs/run-1/cancel"));
        let body: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(body["expectedVersion"], 2);
        assert_eq!(body["reason"], "Duplicate run created in error");

        let rec = Rec::new(
            200,
            r#"{"data":{"id":"run-1","status":"cancelled","version":4,"cancellationId":"payroll-cancellation-abc123"}}"#,
        );
        let port = http(rec.clone());
        let err = run(port.cancel_run(&run_cancel_req(), "people-payroll-cancel:abc123"))
            .expect_err("version skip must fail closed");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let mut short = run_cancel_req();
        short.reason = "nope".to_owned();
        let rec = Rec::new(200, r#"{"data":{}}"#);
        let port = http(rec.clone());
        let err = run(port.cancel_run(&short, "people-payroll-cancel:abc123"))
            .expect_err("short reason must fail locally");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let mut untrimmed = run_cancel_req();
        untrimmed.reason = " Duplicate run created in error".to_owned();
        let rec = Rec::new(200, r#"{"data":{}}"#);
        let port = http(rec.clone());
        let err = run(port.cancel_run(&untrimmed, "people-payroll-cancel:abc123"))
            .expect_err("untrimmed reason must fail locally");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_post_run_shape_replay_and_parse() {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"run-1","status":"posted","version":6,"journalId":"journal-1","netPayableMinor":900,"payslipIds":[]}}"#,
        );
        let port = http(rec.clone());
        let done = run(port.post_run(&run_post_req(), "people-payroll-post:abc123"))
            .expect("posted");
        assert_eq!(done.version, 6);
        assert_eq!(done.journal_id, "journal-1");
        assert_eq!(done.net_payable_minor, 900);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/payroll/runs/run-1/post"));
        let body: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(body["expectedVersion"], 5);
        assert!(body.get("entryDate").is_none());

        let mut dated = run_post_req();
        dated.entry_date = Some("2026-02-10".to_owned());
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"run-1","status":"posted","version":6,"journalId":"journal-1","netPayableMinor":900,"payslipIds":[]}}"#,
        );
        let port = http(rec.clone());
        run(port.post_run(&dated, "people-payroll-post:abc123")).expect("dated post");
        let calls = rec.calls();
        let body: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(body["entryDate"], "2026-02-10");

        let mut bad_date = run_post_req();
        bad_date.entry_date = Some("2026-02-30".to_owned());
        let rec = Rec::new(200, r#"{"data":{}}"#);
        let port = http(rec.clone());
        let err = run(port.post_run(&bad_date, "people-payroll-post:abc123"))
            .expect_err("impossible date must fail locally");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_get_run_detail_parse_and_mismatch() {
        let digest = "a".repeat(64);
        let reply = format!(
            r#"{{"data":{{"run":{{"id":"run-1","company_id":"co1","status":"preview","mode":"production","version":2,"input_digest":"{digest}","submitted_by":null,"approved_by":null,"posted_by":null,"adjustment_of_run_id":null}}}},"context":{{"userId":"user-1","companyId":"co1"}}}} "#
        )
        .trim()
        .to_owned();
        let rec = Rec::new(200, &reply);
        let port = http(rec.clone());
        let detail = run(port.get_run_detail("run-1"))
            .expect("detail")
            .expect("present");
        assert_eq!(detail.state, "preview");
        assert_eq!(detail.mode, "production");
        assert_eq!(detail.version, 2);
        assert_eq!(detail.input_digest.as_deref(), Some(digest.as_str()));
        assert!(detail.submitted_by.is_none());
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/payroll/runs/run-1"));

        let mismatch = format!(
            r#"{{"data":{{"run":{{"id":"run-2","status":"preview","mode":"production","version":2,"input_digest":"{digest}","submitted_by":null,"approved_by":null,"posted_by":null,"adjustment_of_run_id":null}}}}}} "#
        )
        .trim()
        .to_owned();
        let rec = Rec::new(200, &mismatch);
        let port = http(rec.clone());
        let err = run(port.get_run_detail("run-1")).expect_err("id mismatch must fail closed");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let bad_digest = r#"{"data":{"run":{"id":"run-1","status":"preview","mode":"production","version":2,"input_digest":"zz","submitted_by":null,"approved_by":null,"posted_by":null,"adjustment_of_run_id":null}}}"#;
        let rec = Rec::new(200, bad_digest);
        let port = http(rec.clone());
        let err =
            run(port.get_run_detail("run-1")).expect_err("bad digest must fail closed");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        for foreign in [
            reply.replace(r#""companyId":"co1""#, r#""companyId":"co2""#),
            reply.replace(r#""company_id":"co1""#, r#""company_id":"co2""#),
            reply.replace(r#""userId":"user-1""#, r#""userId":" ""#),
        ] {
            let rec = Rec::new(200, &foreign);
            let port = http(rec.clone());
            let err = run(port.get_run_detail("run-1")).expect_err("foreign context must fail closed");
            assert_eq!(err, PeopleError::Unavailable("run context mismatch".to_owned()));
        }
        for absent in [
            reply.replace(r#","context":{"userId":"user-1","companyId":"co1"}"#, ""),
            reply.replace(r#","context":{"userId":"user-1","companyId":"co1"}"#, r#","context":{}"#),
            reply.replace(r#""userId":"user-1","#, ""),
            reply.replace(r#","companyId":"co1""#, ""),
        ] {
            let rec = Rec::new(200, &absent);
            let port = http(rec.clone());
            let detail = run(port.get_run_detail("run-1"))
                .expect("absent context detail")
                .expect("present");
            assert_eq!(detail.id, "run-1");
        }

        let run_body = r#"{"data":{"run":{"id":"run-1","company_id":"co1","period_start":"2026-01-01","period_end":"2026-01-31","pay_date":"2026-02-10","currency":"THB","status":"posted","version":3,"totals_json":"{\"net\":5000}"}},"context":{"userId":"user-1","companyId":"co1"}}"#;
        for body in [
            run_body.to_owned(),
            run_body.replace(
                r#","context":{"userId":"user-1","companyId":"co1"}"#,
                r#","context":{}"#,
            ),
            run_body.replace(r#","context":{"userId":"user-1","companyId":"co1"}"#, ""),
            run_body
                .replace(r#""company_id":"co1","#, "")
                .replace(r#","context":{"userId":"user-1","companyId":"co1"}"#, ""),
        ] {
            let rec = Rec::new(200, &body);
            let port = http(rec.clone());
            assert_eq!(
                run(port.get_run("run-1"))
                    .expect("run detail")
                    .expect("present")
                    .id,
                "run-1"
            );
        }
        for foreign in [
            run_body.replace(r#""companyId":"co1""#, r#""companyId":"co2""#),
            run_body.replace(r#""company_id":"co1""#, r#""company_id":"co2""#),
            run_body
                .replace(r#""company_id":"co1""#, r#""company_id":"co2""#)
                .replace(r#","context":{"userId":"user-1","companyId":"co1"}"#, ""),
        ] {
            let rec = Rec::new(200, &foreign);
            let port = http(rec.clone());
            let err = run(port.get_run("run-1")).expect_err("foreign run context must fail closed");
            assert_eq!(err, PeopleError::Unavailable("run context mismatch".to_owned()));
        }
    }

    #[test]
    fn http_get_run_readiness_parse_blockers_and_fail_closed() {
        let ready = r#"{"data":{"runId":"run-1","status":"preview","version":2,"inputDigest":null,"readyToCalculate":true,"readyToSubmit":true,"readyToApprove":false,"sourceFresh":true,"blockers":[]}}"#;
        let rec = Rec::new(200, ready);
        let port = http(rec.clone());
        let readiness = run(port.get_run_readiness("run-1"))
            .expect("readiness")
            .expect("present");
        assert_eq!(readiness.run_id, "run-1");
        assert_eq!(readiness.status, "preview");
        assert_eq!(readiness.version, 2);
        assert!(readiness.input_digest.is_none());
        assert!(readiness.ready_to_calculate);
        assert!(readiness.ready_to_submit);
        assert!(!readiness.ready_to_approve);
        assert!(readiness.source_fresh);
        assert!(readiness.blockers.is_empty());
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/payroll/runs/run-1/readiness"));

        let digest = "b".repeat(64);
        let blocked = format!(
            r#"{{"data":{{"runId":"run-1","status":"preview","version":3,"inputDigest":"{digest}","readyToCalculate":false,"readyToSubmit":false,"readyToApprove":false,"sourceFresh":true,"blockers":[{{"code":"PERIOD_OPEN","message":"Payroll preview is available after the work period closes."}},{{"code":"COMPENSATION_MISSING","message":"Approved compensation is missing for Bea.","href":"/people/person-9"}}]}}}}"#
        );
        let rec = Rec::new(200, &blocked);
        let port = http(rec.clone());
        let readiness = run(port.get_run_readiness("run-1"))
            .expect("blocked readiness")
            .expect("present");
        assert_eq!(readiness.input_digest.as_deref(), Some(digest.as_str()));
        assert!(!readiness.ready_to_calculate);
        assert_eq!(readiness.blockers.len(), 2);
        assert_eq!(readiness.blockers[0].code, "PERIOD_OPEN");
        assert!(readiness.blockers[0].href.is_none());
        assert_eq!(readiness.blockers[1].code, "COMPENSATION_MISSING");
        assert_eq!(readiness.blockers[1].href.as_deref(), Some("/people/person-9"));

        for body in [
            ready.replace(r#""runId":"run-1""#, r#""runId":"run-2""#),
            ready.replace(r#""inputDigest":null"#, r#""inputDigest":"zz""#),
            ready.replace(r#""readyToCalculate":true,"#, ""),
            ready.replace(r#""blockers":[]"#, r#""blockers":{}"#),
            ready
                .replace(r#""readyToCalculate":true"#, r#""readyToCalculate":false"#)
                .replace(
                    r#""blockers":[]"#,
                    r#""blockers":[{"code":"PERIOD_OPEN","message":"open"}]"#,
                ),
        ] {
            let rec = Rec::new(200, &body);
            let port = http(rec.clone());
            let err = run(port.get_run_readiness("run-1"))
                .expect_err("malformed readiness must fail closed");
            assert!(matches!(err, PeopleError::Unavailable(_)), "{err:?} for {body}");
        }

        let missing = r#"{"error":{"code":"PAYROLL_RUN_NOT_FOUND","message":"Payroll run not found."}}"#;
        let rec = Rec::new(404, missing);
        let port = http(rec);
        assert_eq!(run(port.get_run_readiness("run-1")).expect("absent"), None);

        let denied = r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#;
        let rec = Rec::new(403, denied);
        let port = http(rec);
        let err = run(port.get_run_readiness("run-1")).expect_err("denied must propagate");
        assert_eq!(err, PeopleError::Forbidden("denied".to_owned()));
    }

    fn correction_view_body(corrections: &str) -> String {
        let digest = "a".repeat(64);
        format!(
            r#"{{"data":{{"run":{{"id":"run-1","status":"approved","mode":"production","version":4,"input_digest":"{digest}","submitted_by":"user-1","approved_by":"user-2","posted_by":null,"adjustment_of_run_id":null}},"corrections":{corrections},"paymentBatch":null,"paymentItems":[]}},"context":{{"userId":"user-2","permissions":["payroll.prepare","payroll.approve"],"branchId":null,"departmentId":null}}}}"#
        )
    }

    fn correction_row_json() -> &'static str {
        r#"{"id":"payroll-correction-abc123","run_id":"run-1","company_id":"company-1","status":"pending","version":1,"run_version":4,"run_revision":2,"input_digest":"digest","totals_json":"{}","reason":"Wrong bank account in source","requested_by":"user-1","reviewed_by":null,"review_reason":null,"created_at":1,"reviewed_at":null,"updated_at":1}"#
    }

    #[test]
    fn http_get_run_corrections_parse_and_fail_closed() {
        let body = correction_view_body(&format!("[{}]", correction_row_json()));
        let rec = Rec::new(200, &body);
        let port = http(rec.clone());
        let view = run(port.get_run_corrections("run-1")).expect("correction view");
        assert_eq!(view.run_id, "run-1");
        assert_eq!(view.run_state, "approved");
        assert_eq!(view.run_version, 4);
        assert!(view.run_has_digest);
        assert_eq!(view.actor_id, "user-2");
        assert!(view.permissions.contains(&"payroll.approve".to_owned()));
        assert_eq!(view.corrections.len(), 1);
        assert_eq!(view.corrections[0].status, "pending");
        assert_eq!(view.corrections[0].requested_by, "user-1");
        assert_eq!(view.corrections[0].run_revision, 2);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/payroll/runs/run-1"));

        let wrong_run = correction_row_json().replace(r#""run_id":"run-1""#, r#""run_id":"run-2""#);
        let rec = Rec::new(200, &correction_view_body(&format!("[{wrong_run}]")));
        let port = http(rec.clone());
        let err = run(port.get_run_corrections("run-1")).expect_err("correction run mismatch");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let bad_status = correction_row_json().replace(r#""status":"pending""#, r#""status":"open""#);
        let rec = Rec::new(200, &correction_view_body(&format!("[{bad_status}]")));
        let port = http(rec.clone());
        let err = run(port.get_run_corrections("run-1")).expect_err("unknown correction status");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let no_context = correction_view_body("[]").replace(
            r#","context":{"userId":"user-2","permissions":["payroll.prepare","payroll.approve"],"branchId":null,"departmentId":null}"#,
            "",
        );
        let rec = Rec::new(200, &no_context);
        let port = http(rec.clone());
        let err = run(port.get_run_corrections("run-1")).expect_err("missing context");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    fn correction_request() -> RunCorrectionRequest {
        RunCorrectionRequest {
            run_id: "run-1".to_owned(),
            expected_version: 4,
            reason: "Wrong bank account in source".to_owned(),
            attachment_set_ids: vec!["set-1".to_owned()],
        }
    }

    #[test]
    fn http_request_correction_shape_and_local_validation() {
        let key = "people-payroll-correction-request:abc123";
        let reply = format!(
            r#"{{"data":{{"id":"payroll-correction-{key}","runId":"run-1","status":"pending","version":1}}}}"#
        );
        let rec = Rec::new(201, &reply);
        let port = http(rec.clone());
        let done = run(port.request_run_correction(&correction_request(), key)).expect("requested");
        assert_eq!(done.status, "pending");
        assert_eq!(done.version, 1);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/payroll/runs/run-1/corrections"));
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
        let body: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(body["expectedVersion"], 4);
        assert_eq!(body["reason"], "Wrong bank account in source");
        assert_eq!(body["attachmentSetIds"][0], "set-1");

        let rec = Rec::new(201, &reply);
        let port = http(rec.clone());
        let err =
            run(port.request_run_correction(&correction_request(), "people-payroll-correction-request:other9"))
                .expect_err("minted id mismatch must fail closed");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let mut short = correction_request();
        short.reason = "no".to_owned();
        let rec = Rec::new(200, r#"{"data":{}}"#);
        let port = http(rec.clone());
        let err = run(port.request_run_correction(&short, key))
            .expect_err("short reason must fail locally");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    fn correction_decision(action: &str) -> RunCorrectionDecision {
        RunCorrectionDecision {
            id: "payroll-correction-abc123".to_owned(),
            expected_version: 1,
            action: action.to_owned(),
            reason: "Source evidence confirms the correction".to_owned(),
        }
    }

    #[test]
    fn http_decide_correction_shape_and_local_validation() {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"payroll-correction-abc123","runId":"run-1","status":"approved","version":2,"runStatus":"calculating"}}"#,
        );
        let port = http(rec.clone());
        let done = run(
            port.decide_run_correction(
                &correction_decision("approve"),
                "people-payroll-correction-decide:abc123",
            ),
        )
        .expect("decided");
        assert_eq!(done.status, "approved");
        assert_eq!(done.run_status, "calculating");
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/payroll/corrections/payroll-correction-abc123/decide"));
        let body: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(body["expectedVersion"], 1);
        assert_eq!(body["action"], "approve");

        let rec = Rec::new(
            200,
            r#"{"data":{"id":"payroll-correction-abc123","runId":"run-1","status":"rejected","version":2,"runStatus":"calculating"}}"#,
        );
        let port = http(rec.clone());
        let err = run(
            port.decide_run_correction(
                &correction_decision("reject"),
                "people-payroll-correction-decide:abc123",
            ),
        )
        .expect_err("run status mismatch must fail closed");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let rec = Rec::new(200, r#"{"data":{}}"#);
        let port = http(rec.clone());
        let err = run(
            port.decide_run_correction(
                &correction_decision("reopen"),
                "people-payroll-correction-decide:abc123",
            ),
        )
        .expect_err("unknown action must fail locally");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    fn payment_context() -> &'static str {
        r#""context":{"userId":"user-2","permissions":["payroll.payment.prepare","finance.pay","payroll.payment.execute","payroll.payment.read"],"branchId":null,"departmentId":null}"#
    }

    fn payment_view_body(batch: &str, items: &str) -> String {
        format!(
            r#"{{"data":{{"run":{{"id":"run-1","status":"posted","mode":"production","version":4,"input_digest":null,"submitted_by":"user-1","approved_by":"user-2","posted_by":"user-2","adjustment_of_run_id":null}},"paymentBatch":{batch},"paymentItems":{items}}},{}}}"#,
            payment_context()
        )
    }

    fn payment_batch_json(status: &str, version: i64) -> String {
        format!(
            r#"{{"id":"batch-1","source_type":"payroll","source_id":"run-1","currency":"THB","status":"{status}","format_code":"generic-csv","file_key":null,"file_checksum":null,"total_minor":150000,"version":{version},"created_by":"user-1","approved_by":null,"exported_at":null,"bank_account_id":"bank-1","retry_requested_by":null}}"#
        )
    }

    fn payment_item_json(reference: &str, status: &str, amount: i64) -> String {
        format!(
            r#"{{"id":"item-{reference}","batch_id":"batch-1","engagement_id":"eng-1","person_id":"person-1","reference":"{reference}","payee_name":"Ada Lovelace","amount_minor":{amount},"currency":"THB","status":"{status}","confirmation_ref":null,"settled_at":null}}"#
        )
    }

    fn payment_create() -> PaymentCreate {
        PaymentCreate {
            source_type: "payroll".to_owned(),
            source_id: "run-1".to_owned(),
            format_code: "generic-csv".to_owned(),
            bank_account_id: Some("bank-1".to_owned()),
        }
    }

    fn payment_confirm() -> PaymentConfirm {
        PaymentConfirm {
            id: "batch-1".to_owned(),
            rows: vec![
                PaymentConfirmRow {
                    reference: "PAY-run-1-item-1".to_owned(),
                    status: "confirmed".to_owned(),
                    confirmation_ref: Some("bank-ref-1".to_owned()),
                    bank_transaction_id: Some("btx-1".to_owned()),
                    bank_version: Some(2),
                },
                PaymentConfirmRow {
                    reference: "PAY-run-1-item-2".to_owned(),
                    status: "failed".to_owned(),
                    confirmation_ref: Some("bank-ref-2".to_owned()),
                    bank_transaction_id: None,
                    bank_version: None,
                },
            ],
        }
    }

    #[test]
    fn http_get_payment_batch_parse_none_and_batch() {
        let rec = Rec::new(200, &payment_view_body("null", "[]"));
        let port = http(rec.clone());
        let view = run(port.get_payment_batch("run-1")).expect("empty view");
        assert_eq!(view.run_id, "run-1");
        assert_eq!(view.run_state, "posted");
        assert!(view.batch.is_none());
        assert!(view.items.is_empty());
        assert_eq!(view.actor_id, "user-2");
        assert!(view.permissions.contains(&"finance.pay".to_owned()));
        assert!(view.branch_id.is_none() && view.department_id.is_none());
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/payroll/runs/run-1"));

        let items = format!(
            "[{},{}]",
            payment_item_json("PAY-run-1-item-1", "outstanding", 100000),
            payment_item_json("PAY-run-1-item-2", "outstanding", 50000)
        );
        let rec = Rec::new(200, &payment_view_body(&payment_batch_json("draft", 1), &items));
        let port = http(rec.clone());
        let view = run(port.get_payment_batch("run-1")).expect("batch view");
        let batch = view.batch.expect("batch");
        assert_eq!(batch.id, "batch-1");
        assert_eq!(batch.status, "draft");
        assert_eq!(batch.created_by, "user-1");
        assert_eq!(batch.bank_account_id.as_deref(), Some("bank-1"));
        assert_eq!(view.items.len(), 2);
        assert_eq!(view.items[0].payee_name, "Ada Lovelace");
        assert_eq!(view.items[1].amount_minor, 50000);
    }

    #[test]
    fn http_get_payment_batch_malformed_fails_closed() {
        let wrong_source = payment_batch_json("draft", 1).replace("run-1", "run-2");
        let rec = Rec::new(200, &payment_view_body(&wrong_source, "[]"));
        let port = http(rec.clone());
        let err = run(port.get_payment_batch("run-1")).expect_err("source mismatch");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let orphan = format!("[{}]", payment_item_json("PAY-run-1-item-1", "outstanding", 1000));
        let rec = Rec::new(200, &payment_view_body("null", &orphan));
        let port = http(rec.clone());
        let err = run(port.get_payment_batch("run-1")).expect_err("items without batch");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let no_context = r#"{"data":{"run":{"id":"run-1","status":"posted","mode":"production","version":4,"input_digest":null,"submitted_by":null,"approved_by":null,"posted_by":null,"adjustment_of_run_id":null},"paymentBatch":null,"paymentItems":[]}}"#;
        let rec = Rec::new(200, no_context);
        let port = http(rec.clone());
        let err = run(port.get_payment_batch("run-1")).expect_err("missing context");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let bad_status = payment_batch_json("shipped", 1);
        let rec = Rec::new(200, &payment_view_body(&bad_status, "[]"));
        let port = http(rec.clone());
        let err = run(port.get_payment_batch("run-1")).expect_err("unknown batch status");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    #[test]
    fn http_create_payment_batch_shape_replay_and_parse() {
        let rec = Rec::new(
            201,
            r#"{"data":{"id":"batch-1","status":"draft","totalMinor":150000,"itemCount":2}}"#,
        );
        let port = http(rec.clone());
        let done = run(port.create_payment_batch(&payment_create(), "people-payment-create:abc123"))
            .expect("created");
        assert_eq!(done.id, "batch-1");
        assert_eq!(done.total_minor, 150000);
        assert_eq!(done.item_count, 2);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/payments/batches"));
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("people-payment-create:abc123")
        );
        let body: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(body["sourceType"], "payroll");
        assert_eq!(body["sourceId"], "run-1");
        assert_eq!(body["formatCode"], "generic-csv");
        assert_eq!(body["bankAccountId"], "bank-1");

        let mut bare = payment_create();
        bare.bank_account_id = None;
        let rec = Rec::new(
            201,
            r#"{"data":{"id":"batch-1","status":"approved","totalMinor":150000,"itemCount":2}}"#,
        );
        let port = http(rec.clone());
        let err = run(port.create_payment_batch(&bare, "people-payment-create:abc123"))
            .expect_err("non-draft receipt must fail closed");
        assert!(matches!(err, PeopleError::Unavailable(_)));
        let calls = rec.calls();
        let body: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert!(body.get("bankAccountId").is_none());
    }

    #[test]
    fn http_payment_batch_command_shapes_and_parse() {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"batch-1","status":"approved","version":2}}"#,
        );
        let port = http(rec.clone());
        let approve = PaymentApprove {
            id: "batch-1".to_owned(),
            expected_version: 1,
        };
        let done = run(port.approve_payment_batch(&approve, "people-payment-approve:abc123"))
            .expect("approved");
        assert_eq!(done.version, 2);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/payments/batches/batch-1/approve"));
        let body: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(body["expectedVersion"], 1);

        let rec = Rec::new(
            200,
            r#"{"data":{"id":"batch-1","status":"draft","version":4,"retryItems":1}}"#,
        );
        let port = http(rec.clone());
        let retry = PaymentRetry {
            id: "batch-1".to_owned(),
            expected_version: 3,
        };
        let done = run(port.retry_payment_batch(&retry, "people-payment-retry:abc123"))
            .expect("retried");
        assert_eq!(done.retry_items, 1);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/payments/batches/batch-1/retry"));

        let checksum = "a".repeat(64);
        let body = format!(
            r#"{{"data":{{"id":"batch-1","status":"exported","fileKey":"acme/people/payments/batch-1/attempt-2.csv","checksum":"{checksum}","itemCount":2,"totalMinor":150000,"synthetic":true}}}}"#
        );
        let rec = Rec::new(200, &body);
        let port = http(rec.clone());
        let export = PaymentExport {
            id: "batch-1".to_owned(),
        };
        let done = run(port.export_payment_batch(&export, "people-payment-export:abc123"))
            .expect("exported");
        assert!(done.file_key.ends_with("attempt-2.csv"));
        assert_eq!(done.item_count, 2);

        let rec = Rec::new(
            200,
            r#"{"data":{"id":"batch-1","status":"partially_settled","confirmed":1,"failed":1}}"#,
        );
        let port = http(rec.clone());
        let done =
            run(port.confirm_payment_batch(&payment_confirm(), "people-payment-confirm:abc123"))
                .expect("confirmed");
        assert_eq!(done.confirmed, 1);
        assert_eq!(done.failed, 1);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/payments/batches/batch-1/confirm"));
        let body: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(body["rows"][0]["reference"], "PAY-run-1-item-1");
        assert_eq!(body["rows"][0]["bankTransactionId"], "btx-1");
        assert_eq!(body["rows"][0]["bankVersion"], 2);
        assert!(body["rows"][1].get("bankTransactionId").is_none());

        let rec = Rec::new(
            200,
            r#"{"data":{"id":"batch-1","status":"settled","confirmed":1,"failed":0}}"#,
        );
        let port = http(rec.clone());
        let err = run(port.confirm_payment_batch(&payment_confirm(), "people-payment-confirm:abc123"))
            .expect_err("count mismatch must fail closed");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let rec = Rec::new(200, "reference,status\nPAY-1,confirmed\n");
        let port = http(rec.clone());
        let file = run(port.get_payment_batch_file("batch-1")).expect("file");
        assert!(file.contains("PAY-1"));
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/payments/batches/batch-1/file"));
    }

    #[test]
    fn http_payment_batch_errors_map_honestly() {
        let denied = r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#;
        let rec = Rec::new(403, denied);
        let port = http(rec.clone());
        let approve = PaymentApprove {
            id: "batch-1".to_owned(),
            expected_version: 1,
        };
        let err = run(port.approve_payment_batch(&approve, "people-payment-approve:abc123"))
            .expect_err("denied approve");
        assert_eq!(
            err,
            PeopleError::Forbidden(
                "Your selected role does not grant this permission.".to_owned()
            )
        );

        let conflict = r#"{"error":{"code":"SELF_REVIEW_FORBIDDEN","message":"A different person must approve the payment batch."}}"#;
        let rec = Rec::new(409, conflict);
        let port = http(rec.clone());
        let approve = PaymentApprove {
            id: "batch-1".to_owned(),
            expected_version: 1,
        };
        let err = run(port.approve_payment_batch(&approve, "people-payment-approve:abc123"))
            .expect_err("self review conflict");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let rec = Rec::new(503, "down");
        let port = http(rec.clone());
        let export = PaymentExport {
            id: "batch-1".to_owned(),
        };
        let err = run(port.export_payment_batch(&export, "people-payment-export:abc123"))
            .expect_err("unavailable export");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    #[test]
    fn http_payment_batch_validation_stays_local() {
        let mut wrong_source = payment_create();
        wrong_source.source_type = "contractor".to_owned();
        let rec = Rec::new(201, "{}");
        let port = http(rec.clone());
        let err = run(port.create_payment_batch(&wrong_source, "people-payment-create:abc123"))
            .expect_err("contractor source is outside this journey");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let mut blank_bank = payment_create();
        blank_bank.bank_account_id = Some(" ".to_owned());
        let rec = Rec::new(201, "{}");
        let port = http(rec.clone());
        let err = run(port.create_payment_batch(&blank_bank, "people-payment-create:abc123"))
            .expect_err("blank bank account");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let mut missing_evidence = payment_confirm();
        missing_evidence.rows[0].bank_version = None;
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.confirm_payment_batch(&missing_evidence, "people-payment-confirm:abc123"))
            .expect_err("confirmed row needs bank version");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let mut duplicate = payment_confirm();
        duplicate.rows[1].reference = duplicate.rows[0].reference.clone();
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.confirm_payment_batch(&duplicate, "people-payment-confirm:abc123"))
            .expect_err("duplicate references");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    fn payment_import_csv() -> String {
        "reference,status,confirmation_ref,bank_transaction_id,bank_version\nPAY-run-1-item-1,confirmed,bank-ref-1,btx-1,2\nPAY-run-1-item-2,failed,,,\n".to_owned()
    }

    fn payment_import() -> PaymentImport {
        PaymentImport {
            id: "batch-1".to_owned(),
            csv: payment_import_csv(),
        }
    }

    #[test]
    fn http_import_payment_batch_shape_and_parse() {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"batch-1","status":"partially_settled","confirmed":1,"failed":1}}"#,
        );
        let port = http(rec.clone());
        let key = "people-payment-import:abc123";
        let done = run(port.import_payment_batch(&payment_import(), key)).expect("imported");
        assert_eq!(done.id, "batch-1");
        assert_eq!(done.status, "partially_settled");
        assert_eq!(done.confirmed, 1);
        assert_eq!(done.failed, 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(
            calls[0].1.ends_with("/people/payments/batches/batch-1/import-result")
        );
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
        let body: Value = serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(body["csv"], payment_import_csv());

        let rec = Rec::new(
            200,
            r#"{"data":{"id":"batch-1","status":"settled","confirmed":1,"failed":0}}"#,
        );
        let port = http(rec.clone());
        let err = run(port.import_payment_batch(&payment_import(), key))
            .expect_err("count mismatch must fail closed");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    #[test]
    fn http_import_payment_batch_validation_stays_local() {
        let header = "reference,status,confirmation_ref,bank_transaction_id,bank_version\n";
        let cases: Vec<String> = vec![
            String::new(),
            format!("bad,header\nPAY-run-1-item-1,failed,,,\n"),
            format!("{header}PAY-run-1-item-1,failed,REF-1,,\n"),
            format!("{header}PAY-run-1-item-1,confirmed,REF-1,btx-1,0\n"),
            format!("{header}PAY-run-1-item-1,confirmed,,btx-1,2\n"),
            format!("{header}PAY-run-1-item-1,settled,,,\n"),
            format!("{header}PAY-run-1-item-1,failed,,,\nPAY-run-1-item-1,failed,,,\n"),
            format!(
                "{header}PAY-run-1-item-1,confirmed,REF-1,btx-1,2\nPAY-run-1-item-2,confirmed,REF-2,btx-1,1\n"
            ),
            format!("{header}PAY-run-1-item-1,confirmed,REF-1,btx-1\n"),
            format!("{header}PAY-run-1-item-1,confirmed,\"REF-1,btx-1,2\n"),
        ];
        for csv in cases {
            let req = PaymentImport {
                id: "batch-1".to_owned(),
                csv,
            };
            let rec = Rec::new(200, "{}");
            let port = http(rec.clone());
            let err = run(port.import_payment_batch(&req, "people-payment-import:abc123"))
                .expect_err("invalid import stays local");
            assert!(matches!(err, PeopleError::Invalid(_)));
            assert!(rec.calls().is_empty());
        }

        let mut blank_id = payment_import();
        blank_id.id = " ".to_owned();
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.import_payment_batch(&blank_id, "people-payment-import:abc123"))
            .expect_err("blank batch id");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let quoted = format!(
            "{header}PAY-run-1-item-1,confirmed,\"REF,1\",btx-1,2\r\nPAY-run-1-item-2,failed,,,\r\n"
        );
        let rows = parse_payment_import_csv(&quoted).expect("quoted rows");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].confirmation_ref.as_deref(), Some("REF,1"));
        assert_eq!(rows[0].bank_version, Some(2));
        assert!(rows[1].bank_transaction_id.is_none());

        let bom = format!("\u{feff}{header}PAY-run-1-item-1,failed,,,\n");
        let rows = parse_payment_import_csv(&bom).expect("bom rows");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].status, "failed");
    }

    #[test]
    fn http_import_payment_batch_errors_map_honestly() {
        let denied = r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#;
        let rec = Rec::new(403, denied);
        let port = http(rec.clone());
        let err = run(port.import_payment_batch(&payment_import(), "people-payment-import:abc123"))
            .expect_err("denied import");
        assert_eq!(
            err,
            PeopleError::Forbidden(
                "Your selected role does not grant this permission.".to_owned()
            )
        );

        let conflict = r#"{"error":{"code":"PAYMENT_ITEMS_CHANGED","message":"Review the current outstanding payment items."}}"#;
        let rec = Rec::new(409, conflict);
        let port = http(rec.clone());
        let err = run(port.import_payment_batch(&payment_import(), "people-payment-import:abc123"))
            .expect_err("changed items conflict");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let rec = Rec::new(503, "down");
        let port = http(rec.clone());
        let err = run(port.import_payment_batch(&payment_import(), "people-payment-import:abc123"))
            .expect_err("unavailable import");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    fn mapping_workspace_body() -> String {
        r#"{"data":{"groups":[{"id":"group-1","name":"Monthly salaries","currency":"THB","frequency":"monthly"}],"charts":[{"id":"chart-1","name":"Main chart","base_currency":"THB"}],"accounts":[{"id":"acc-exp","chart_id":"chart-1","code":"5100","name":"Salaries expense","category":"expense","currency":"THB"},{"id":"acc-net","chart_id":"chart-1","code":"2110","name":"Net payable","category":"liability","currency":"THB"},{"id":"acc-tax","chart_id":"chart-1","code":"2120","name":"Tax payable","category":"liability","currency":"THB"}],"mappings":[{"id":"mapping-1","pay_group_id":"group-1","chart_id":"chart-1","accounts_json":{},"status":"draft","version":1,"created_by":"user-1","approved_by":null}]}}"#.to_owned()
    }

    fn account_mapping_save() -> AccountMappingSave {
        AccountMappingSave {
            pay_group_id: "group-1".to_owned(),
            accounts: vec![
                ("netPayableAccountId".to_owned(), "acc-net".to_owned()),
                ("chartId".to_owned(), "chart-1".to_owned()),
                ("taxPayableAccountId".to_owned(), "acc-tax".to_owned()),
                ("expenseAccountId".to_owned(), "acc-exp".to_owned()),
            ],
        }
    }

    #[test]
    fn http_get_mapping_workspace_parse_and_fail_closed() {
        let rec = Rec::new(200, &mapping_workspace_body());
        let port = http(rec.clone());
        let done = run(port.get_mapping_workspace()).expect("mapping workspace");
        assert_eq!(done.groups.len(), 1);
        assert_eq!(done.groups[0].currency, "THB");
        assert_eq!(done.charts[0].base_currency, "THB");
        assert_eq!(done.accounts.len(), 3);
        assert_eq!(done.accounts[0].category, "expense");
        assert_eq!(done.mappings.len(), 1);
        assert_eq!(done.mappings[0].status, "draft");
        assert_eq!(done.mappings[0].created_by, "user-1");
        assert!(done.mappings[0].approved_by.is_none());
        assert!(rec.calls()[0].1.ends_with("/people/payroll/posting-options"));

        let bad_category = mapping_workspace_body().replace(r#""category":"expense""#, r#""category":"equity""#);
        let rec = Rec::new(200, &bad_category);
        let port = http(rec.clone());
        let err = run(port.get_mapping_workspace()).expect_err("unknown category");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let bad_ref = mapping_workspace_body().replace(r#""pay_group_id":"group-1""#, r#""pay_group_id":"group-9""#);
        let rec = Rec::new(200, &bad_ref);
        let port = http(rec.clone());
        let err = run(port.get_mapping_workspace()).expect_err("unknown pay group");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let denied = Rec::new(403, r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#);
        let port = http(denied);
        let err = run(port.get_mapping_workspace()).expect_err("denied workspace");
        assert_eq!(
            err,
            PeopleError::Forbidden(
                "Your selected role does not grant this permission.".to_owned()
            )
        );
    }

    #[test]
    fn http_save_account_mapping_shape_parse_and_local_validation() {
        let key = "people-mapping-save:abc123";
        let body = format!(
            "{{\"data\":{{\"id\":\"payroll-mapping-{key}\",\"payGroupId\":\"group-1\",\"status\":\"draft\",\"version\":1}}}}"
        );
        let rec = Rec::new(200, &body);
        let port = http(rec.clone());
        let done = run(port.save_account_mapping(&account_mapping_save(), key)).expect("saved");
        assert_eq!(done.id, format!("payroll-mapping-{key}"));
        assert_eq!(done.pay_group_id, "group-1");
        assert_eq!(done.status, "draft");
        assert_eq!(done.version, 1);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/payroll/pay-groups/group-1/account-mappings"));
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
        let sent: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(sent["chartId"], "chart-1");
        assert_eq!(sent["expenseAccountId"], "acc-exp");
        assert_eq!(sent["netPayableAccountId"], "acc-net");
        assert_eq!(sent["taxPayableAccountId"], "acc-tax");
        assert!(sent.get("bonusExpenseAccountId").is_none());

        let wrong = format!(
            "{{\"data\":{{\"id\":\"payroll-mapping-other\",\"payGroupId\":\"group-1\",\"status\":\"draft\",\"version\":1}}}}"
        );
        let rec = Rec::new(200, &wrong);
        let port = http(rec.clone());
        let err = run(port.save_account_mapping(&account_mapping_save(), key))
            .expect_err("wrong receipt id");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let mut missing = account_mapping_save();
        missing.accounts.retain(|(field, _)| field != "expenseAccountId");
        let rec = Rec::new(200, &body);
        let port = http(rec.clone());
        let err = run(port.save_account_mapping(&missing, key)).expect_err("missing required");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let mut duplicate = account_mapping_save();
        duplicate
            .accounts
            .push(("chartId".to_owned(), "chart-2".to_owned()));
        let rec = Rec::new(200, &body);
        let port = http(rec.clone());
        let err = run(port.save_account_mapping(&duplicate, key)).expect_err("duplicate field");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_approve_mapping_and_verify_cost_shape_and_receipts() {
        let approve = AccountMappingApprove {
            id: "mapping-1".to_owned(),
            expected_version: 1,
        };
        let body = r#"{"data":{"id":"mapping-1","status":"approved","version":2}}"#;
        let rec = Rec::new(200, body);
        let port = http(rec.clone());
        let done = run(port.approve_account_mapping(&approve, "people-mapping-approve:abc123"))
            .expect("approved");
        assert_eq!(done.status, "approved");
        assert_eq!(done.version, 2);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/payroll/account-mappings/mapping-1/approve"));
        let sent: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(sent["expectedVersion"], 1);

        let stale = r#"{"data":{"id":"mapping-1","status":"approved","version":3}}"#;
        let rec = Rec::new(200, stale);
        let port = http(rec.clone());
        let err = run(port.approve_account_mapping(&approve, "people-mapping-approve:abc123"))
            .expect_err("stale receipt");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let zero = AccountMappingApprove {
            id: "mapping-1".to_owned(),
            expected_version: 0,
        };
        let rec = Rec::new(200, body);
        let port = http(rec.clone());
        let err = run(port.approve_account_mapping(&zero, "people-mapping-approve:abc123"))
            .expect_err("zero version");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let verify = CostAssignmentVerify {
            id: "cost-1".to_owned(),
            expected_version: 2,
            evidence_ref: " migration-evidence-7 ".to_owned(),
        };
        let verified = r#"{"data":{"id":"cost-1","status":"verified","version":3}}"#;
        let rec = Rec::new(200, verified);
        let port = http(rec.clone());
        let done = run(port.verify_cost_assignment(&verify, "people-cost-verify:abc123"))
            .expect("verified");
        assert_eq!(done.status, "verified");
        assert_eq!(done.version, 3);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/payroll/cost-assignments/cost-1/verify"));
        let sent: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(sent["expectedVersion"], 2);
        assert_eq!(sent["evidenceRef"], "migration-evidence-7");

        let mut short = verify.clone();
        short.evidence_ref = "short".to_owned();
        let rec = Rec::new(200, verified);
        let port = http(rec.clone());
        let err = run(port.verify_cost_assignment(&short, "people-cost-verify:abc123"))
            .expect_err("short evidence");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_list_cost_assignments_parse_and_errors() {
        let body = r#"{"data":[{"id":"cost-1","effective_from":"2026-01-01","effective_to":null,"branch_id":"branch-1","department_id":null,"evidence_status":"legacy_unverified","source":"migration","version":2,"evidence_ref":null,"verified_by":null,"verified_at":null}]}"#;
        let rec = Rec::new(200, body);
        let port = http(rec.clone());
        let rows = run(port.list_cost_assignments("eng-1")).expect("cost rows");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "cost-1");
        assert_eq!(rows[0].effective_from, "2026-01-01");
        assert!(rows[0].effective_to.is_none());
        assert_eq!(rows[0].branch_id.as_deref(), Some("branch-1"));
        assert!(rows[0].department_id.is_none());
        assert_eq!(rows[0].evidence_status, "legacy_unverified");
        assert_eq!(rows[0].version, 2);
        assert!(rec.calls()[0].1.ends_with("/people/payroll/cost-assignments/eng-1"));

        let bad_date = body.replace("2026-01-01", "2026-13-01");
        let rec = Rec::new(200, &bad_date);
        let port = http(rec.clone());
        let err = run(port.list_cost_assignments("eng-1")).expect_err("bad date");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let missing = Rec::new(404, r#"{"error":{"code":"ENGAGEMENT_NOT_FOUND","message":"Engagement not found."}}"#);
        let port = http(missing);
        let err = run(port.list_cost_assignments("eng-x")).expect_err("missing engagement");
        assert!(matches!(err, PeopleError::NotFound));

        let rec = Rec::new(200, body);
        let port = http(rec.clone());
        let err = run(port.list_cost_assignments(" ")).expect_err("blank engagement");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    fn core_engagement_create() -> EngagementCreate {
        EngagementCreate {
            person_id: "person-1".to_owned(),
            branch_id: None,
            department_id: Some("dept-1".to_owned()),
            worker_type: "employee".to_owned(),
            employment_type: "salaried".to_owned(),
            start_date: "2026-01-01".to_owned(),
            end_date: None,
            manager_person_id: Some("person-2".to_owned()),
            job_title: "Engineer".to_owned(),
            currency: "THB".to_owned(),
            pay_group_id: Some("group-1".to_owned()),
        }
    }

    #[test]
    fn http_create_engagement_shape_parse_and_local_validation() {
        let key = "people-engagement-create:abc123";
        let body = r#"{"data":{"id":"eng-1","personId":"person-1","status":"onboarding","version":1}}"#;
        let rec = Rec::new(201, body);
        let port = http(rec.clone());
        let done = run(port.create_engagement(&core_engagement_create(), key)).expect("created");
        assert_eq!(done.id, "eng-1");
        assert_eq!(done.person_id, "person-1");
        assert_eq!(done.status, "onboarding");
        assert_eq!(done.version, 1);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/engagements"));
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
        let sent: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(sent["personId"], "person-1");
        assert_eq!(sent["departmentId"], "dept-1");
        assert!(sent["branchId"].is_null());
        assert_eq!(sent["workerType"], "employee");
        assert_eq!(sent["employmentType"], "salaried");
        assert_eq!(sent["startDate"], "2026-01-01");
        assert!(sent["endDate"].is_null());
        assert_eq!(sent["managerPersonId"], "person-2");
        assert_eq!(sent["jobTitle"], "Engineer");
        assert_eq!(sent["currency"], "THB");
        assert_eq!(sent["payGroupId"], "group-1");

        let wrong = r#"{"data":{"id":"eng-1","personId":"person-9","status":"onboarding","version":1}}"#;
        let rec = Rec::new(201, wrong);
        let port = http(rec.clone());
        let err = run(port.create_engagement(&core_engagement_create(), key))
            .expect_err("wrong person receipt");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let mut contractor = core_engagement_create();
        contractor.employment_type = "contractor".to_owned();
        let rec = Rec::new(201, body);
        let port = http(rec.clone());
        let err = run(port.create_engagement(&contractor, key))
            .expect_err("employee contractor combo");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let mut bad_dates = core_engagement_create();
        bad_dates.end_date = Some("2025-12-31".to_owned());
        let rec = Rec::new(201, body);
        let port = http(rec.clone());
        let err = run(port.create_engagement(&bad_dates, key)).expect_err("end before start");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let missing = Rec::new(
            404,
            r#"{"error":{"code":"PERSON_NOT_FOUND","message":"Person not found."}}"#,
        );
        let port = http(missing);
        let err = run(port.create_engagement(&core_engagement_create(), key))
            .expect_err("missing person");
        assert!(matches!(err, PeopleError::NotFound));
    }

    #[test]
    fn http_assign_and_transition_engagement_shape_and_receipts() {
        let assign = EngagementPayGroupAssign {
            id: "eng-1".to_owned(),
            pay_group_id: Some("group-1".to_owned()),
            expected_version: 1,
        };
        let body = r#"{"data":{"id":"eng-1","version":2}}"#;
        let rec = Rec::new(200, body);
        let port = http(rec.clone());
        let done = run(port.assign_engagement_pay_group(&assign, "people-engagement-assign:abc123"))
            .expect("assigned");
        assert_eq!(done.id, "eng-1");
        assert_eq!(done.version, 2);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/engagements/eng-1/pay-group"));
        let sent: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(sent["payGroupId"], "group-1");
        assert_eq!(sent["expectedVersion"], 1);

        let clear = EngagementPayGroupAssign {
            id: "eng-1".to_owned(),
            pay_group_id: None,
            expected_version: 2,
        };
        let rec = Rec::new(200, r#"{"data":{"id":"eng-1","version":3}}"#);
        let port = http(rec.clone());
        let done = run(port.assign_engagement_pay_group(&clear, "people-engagement-assign:abc124"))
            .expect("cleared");
        assert_eq!(done.version, 3);
        let sent: Value = serde_json::from_str(
            rec.calls()[0].0.strip_prefix("POST ").unwrap(),
        )
        .expect("body");
        assert!(sent["payGroupId"].is_null());

        let rec = Rec::new(200, r#"{"data":{"id":"eng-1","version":9}}"#);
        let port = http(rec.clone());
        let err = run(port.assign_engagement_pay_group(&assign, "people-engagement-assign:abc123"))
            .expect_err("wrong assign version");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let transition = EngagementTransition {
            id: "eng-1".to_owned(),
            status: "active".to_owned(),
            expected_version: 2,
            end_date: None,
        };
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"eng-1","status":"active","version":3}}"#,
        );
        let port = http(rec.clone());
        let done = run(port.transition_engagement(
            &transition,
            "people-engagement-transition:abc123",
        ))
        .expect("activated");
        assert_eq!(done.status, "active");
        assert_eq!(done.version, 3);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/engagements/eng-1/transition"));
        let sent: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(sent["status"], "active");
        assert_eq!(sent["expectedVersion"], 2);
        assert!(sent["endDate"].is_null());

        let mut ended = transition.clone();
        ended.status = "ended".to_owned();
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.transition_engagement(
            &ended,
            "people-engagement-transition:abc123",
        ))
        .expect_err("ended needs end date");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let wrong = r#"{"data":{"id":"eng-1","status":"suspended","version":3}}"#;
        let rec = Rec::new(200, wrong);
        let port = http(rec.clone());
        let err = run(port.transition_engagement(
            &transition,
            "people-engagement-transition:abc123",
        ))
        .expect_err("wrong transition status");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    fn core_compensation_create() -> CompensationCreate {
        CompensationCreate {
            engagement_id: "eng-1".to_owned(),
            effective_from: "2026-01-01".to_owned(),
            effective_to: None,
            pay_frequency: "monthly".to_owned(),
            base_amount: "30000.00".to_owned(),
            hourly_rate: "200.5".to_owned(),
            daily_rate: "0".to_owned(),
            standard_daily_hours: 8.0,
            expected_hours: 160.0,
            currency: "THB".to_owned(),
            components: vec![
                CompensationComponentInput {
                    code: "housing".to_owned(),
                    label: "Housing".to_owned(),
                    kind: "earning".to_owned(),
                    amount: "5000".to_owned(),
                    taxable: true,
                    income_timing: Some("regular".to_owned()),
                    social_security_wage: Some(true),
                },
                CompensationComponentInput {
                    code: "fund".to_owned(),
                    label: "Provident fund".to_owned(),
                    kind: "deduction".to_owned(),
                    amount: "1500.25".to_owned(),
                    taxable: false,
                    income_timing: None,
                    social_security_wage: None,
                },
            ],
        }
    }

    #[test]
    fn http_create_compensation_shape_parse_and_local_validation() {
        let key = "people-compensation-create:abc123";
        let body = format!(
            "{{\"data\":{{\"id\":\"comp-{key}\",\"status\":\"draft\",\"version\":1}}}}"
        );
        let rec = Rec::new(201, &body);
        let port = http(rec.clone());
        let done = run(port.create_compensation(&core_compensation_create(), key))
            .expect("compensation");
        assert_eq!(done.id, format!("comp-{key}"));
        assert_eq!(done.status, "draft");
        assert_eq!(done.version, 1);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/compensation"));
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
        let sent: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(sent["engagementId"], "eng-1");
        assert_eq!(sent["effectiveFrom"], "2026-01-01");
        assert!(sent["effectiveTo"].is_null());
        assert_eq!(sent["payFrequency"], "monthly");
        assert_eq!(sent["baseAmount"], "30000.00");
        assert_eq!(sent["currency"], "THB");
        assert_eq!(sent["components"][0]["code"], "housing");
        assert_eq!(sent["components"][0]["taxable"], true);
        assert_eq!(sent["components"][0]["incomeTiming"], "regular");
        assert_eq!(sent["components"][0]["socialSecurityWage"], true);
        assert_eq!(sent["components"][1]["code"], "fund");
        assert!(sent["components"][1].get("incomeTiming").is_none());
        assert!(sent["components"][1].get("socialSecurityWage").is_none());

        let wrong = r#"{"data":{"id":"comp-other","status":"draft","version":1}}"#;
        let rec = Rec::new(201, wrong);
        let port = http(rec.clone());
        let err = run(port.create_compensation(&core_compensation_create(), key))
            .expect_err("wrong compensation id");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let mut duplicate = core_compensation_create();
        duplicate.components[1].code = "housing".to_owned();
        let rec = Rec::new(201, &body);
        let port = http(rec.clone());
        let err = run(port.create_compensation(&duplicate, key)).expect_err("duplicate codes");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let mut precise = core_compensation_create();
        precise.base_amount = "1.234".to_owned();
        let rec = Rec::new(201, &body);
        let port = http(rec.clone());
        let err = run(port.create_compensation(&precise, key)).expect_err("too precise amount");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let mut bad_dates = core_compensation_create();
        bad_dates.effective_to = Some("2025-12-31".to_owned());
        let rec = Rec::new(201, &body);
        let port = http(rec.clone());
        let err = run(port.create_compensation(&bad_dates, key)).expect_err("end before start");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    fn core_pay_group_create() -> PayGroupCreate {
        PayGroupCreate {
            name: "Monthly salaries".to_owned(),
            country_code: "TH".to_owned(),
            currency: "THB".to_owned(),
            frequency: "monthly".to_owned(),
            timezone: "Asia/Bangkok".to_owned(),
            overtime_multiplier_bps: 15_000,
            proration_method: "calendar_days".to_owned(),
        }
    }

    #[test]
    fn http_transition_compensation_and_create_pay_group_shape_and_receipts() {
        let transition = CompensationTransition {
            id: "comp-1".to_owned(),
            status: "approved".to_owned(),
            expected_version: 1,
        };
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"comp-1","status":"approved","version":2}}"#,
        );
        let port = http(rec.clone());
        let done = run(port.transition_compensation(
            &transition,
            "people-compensation-transition:abc123",
        ))
        .expect("approved");
        assert_eq!(done.status, "approved");
        assert_eq!(done.version, 2);
        let calls = rec.calls();
        assert!(calls[0]
            .1
            .ends_with("/people/compensation/comp-1/transition"));
        let sent: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(sent["status"], "approved");
        assert_eq!(sent["expectedVersion"], 1);

        let mut bad_status = transition.clone();
        bad_status.status = "draft".to_owned();
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.transition_compensation(
            &bad_status,
            "people-compensation-transition:abc123",
        ))
        .expect_err("draft is not a transition target");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let body = r#"{"data":{"id":"group-9","name":"Monthly salaries","countryCode":"TH","currency":"THB","frequency":"monthly","timezone":"Asia/Bangkok","overtimeMultiplierBps":15000,"prorationMethod":"calendar_days","status":"active"}}"#;
        let rec = Rec::new(201, body);
        let port = http(rec.clone());
        let done = run(port.create_pay_group(
            &core_pay_group_create(),
            "people-pay-group-create:abc123",
        ))
        .expect("pay group");
        assert_eq!(done.id, "group-9");
        assert_eq!(done.name, "Monthly salaries");
        assert_eq!(done.country_code, "TH");
        assert_eq!(done.frequency, "monthly");
        assert_eq!(done.timezone, "Asia/Bangkok");
        assert_eq!(done.overtime_multiplier_bps, 15_000);
        assert_eq!(done.status, "active");
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/pay-groups"));
        let sent: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(sent["name"], "Monthly salaries");
        assert_eq!(sent["countryCode"], "TH");
        assert_eq!(sent["overtimeMultiplierBps"], 15_000);
        assert_eq!(sent["prorationMethod"], "calendar_days");

        let wrong = body.replace(r#""frequency":"monthly""#, r#""frequency":"weekly""#);
        let rec = Rec::new(201, &wrong);
        let port = http(rec.clone());
        let err = run(port.create_pay_group(
            &core_pay_group_create(),
            "people-pay-group-create:abc123",
        ))
        .expect_err("wrong frequency receipt");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let mut bad_bps = core_pay_group_create();
        bad_bps.overtime_multiplier_bps = 9_999;
        let rec = Rec::new(201, body);
        let port = http(rec.clone());
        let err = run(port.create_pay_group(&bad_bps, "people-pay-group-create:abc123"))
            .expect_err("bps out of range");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    fn directory_grant() -> DirectoryGrant {
        DirectoryGrant {
            person_id: "person-1".to_owned(),
            role: "employee".to_owned(),
            scope: "branch".to_owned(),
            expires_at: "2026-06-01".to_owned(),
        }
    }

    fn directory_revoke() -> DirectoryRevoke {
        DirectoryRevoke {
            person_id: "person-1".to_owned(),
            assignment_id: "assign-9".to_owned(),
        }
    }

    #[test]
    fn http_invite_person_access_shape_replay_and_parse() {
        let body = r#"{"data":{"id":"invite-0123456789abcdef0123456789abcdef01","token":"token-abc-123","reviewId":"review-1","deliveryState":"awaiting_approval","message":"Invitation prepared. Independent approval is required before email delivery.","expiresAt":1780272000000}}"#;
        let rec = Rec::new(200, body);
        let port = http(rec.clone());
        let done = run(port.invite_person_access(
            &directory_grant(),
            "people-person-invite:abc123",
        ))
        .expect("invited");
        assert_eq!(done.id, "invite-0123456789abcdef0123456789abcdef01");
        assert_eq!(done.review_id, "review-1");
        assert_eq!(done.delivery_state, "awaiting_approval");
        assert_eq!(done.expires_at, 1_780_272_000_000);
        let calls = rec.calls();
        assert!(calls[0]
            .1
            .ends_with("/people/directory/person-1/invite"));
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("people-person-invite:abc123")
        );
        let sent: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(sent["role"], "employee");
        assert_eq!(sent["scope"], "branch");
        assert_eq!(sent["expiresAt"], "2026-06-01");

        let wrong = body.replace("awaiting_approval", "queued");
        let rec = Rec::new(200, &wrong);
        let port = http(rec.clone());
        let err = run(port.invite_person_access(
            &directory_grant(),
            "people-person-invite:abc123",
        ))
        .expect_err("wrong delivery state receipt");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let wrong = body.replace(r#""token":"token-abc-123","#, "");
        let rec = Rec::new(200, &wrong);
        let port = http(rec.clone());
        let err = run(port.invite_person_access(
            &directory_grant(),
            "people-person-invite:abc123",
        ))
        .expect_err("missing token receipt");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    #[test]
    fn http_grant_and_revoke_person_access_shapes() {
        let grant_body = r#"{"data":{"id":"review-9","status":"pending","message":"Submitted for independent review.","personId":"person-1"}}"#;
        let rec = Rec::new(200, grant_body);
        let port = http(rec.clone());
        let done = run(port.grant_person_access(
            &directory_grant(),
            "people-person-grant:abc123",
        ))
        .expect("granted");
        assert_eq!(done.id, "review-9");
        assert_eq!(done.status, "pending");
        assert_eq!(done.person_id, "person-1");
        assert_eq!(
            done.message.as_deref(),
            Some("Submitted for independent review.")
        );
        let calls = rec.calls();
        assert!(calls[0]
            .1
            .ends_with("/people/directory/person-1/grant"));
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("people-person-grant:abc123")
        );

        let revoke_body =
            r#"{"data":{"id":"assign-9","status":"revoked","personId":"person-1"}}"#;
        let rec = Rec::new(200, revoke_body);
        let port = http(rec.clone());
        let done = run(port.revoke_person_access(
            &directory_revoke(),
            "people-person-revoke-access:abc123",
        ))
        .expect("revoked");
        assert_eq!(done.status, "revoked");
        assert_eq!(done.message, None);
        let calls = rec.calls();
        assert!(calls[0]
            .1
            .ends_with("/people/directory/person-1/revoke"));
        let sent: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(sent["assignmentId"], "assign-9");

        let wrong = revoke_body.replace(r#""personId":"person-1""#, r#""personId":"person-2""#);
        let rec = Rec::new(200, &wrong);
        let port = http(rec.clone());
        let err = run(port.revoke_person_access(
            &directory_revoke(),
            "people-person-revoke-access:abc123",
        ))
        .expect_err("wrong person receipt");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let wrong = grant_body.replace(r#""status":"pending""#, r#""status":"revoked""#);
        let rec = Rec::new(200, &wrong);
        let port = http(rec.clone());
        let err = run(port.grant_person_access(
            &directory_grant(),
            "people-person-grant:abc123",
        ))
        .expect_err("grant must stay pending");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    #[test]
    fn http_person_invitation_retry_and_revoke_shapes() {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"invite-1","status":"queued"}}"#,
        );
        let port = http(rec.clone());
        let done = run(port.retry_person_invitation(
            "person-1",
            "invite-1",
            "people-person-invitation-retry:abc123",
        ))
        .expect("retried");
        assert_eq!(done.status, "queued");
        let calls = rec.calls();
        assert!(calls[0].1.ends_with(
            "/people/directory/person-1/invitations/invite-1/retry"
        ));
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("people-person-invitation-retry:abc123")
        );
        let sent: Value =
            serde_json::from_str(calls[0].0.strip_prefix("POST ").unwrap()).expect("body");
        assert_eq!(sent, serde_json::json!({}));

        let rec = Rec::new(
            200,
            r#"{"data":{"id":"invite-1","status":"revoked"}}"#,
        );
        let port = http(rec.clone());
        let done = run(port.revoke_person_invitation(
            "person-1",
            "invite-1",
            "people-person-invitation-revoke:abc123",
        ))
        .expect("revoked invitation");
        assert_eq!(done.status, "revoked");
        let calls = rec.calls();
        assert!(calls[0].1.ends_with(
            "/people/directory/person-1/invitations/invite-1/revoke"
        ));

        let rec = Rec::new(
            200,
            r#"{"data":{"id":"invite-2","status":"revoked"}}"#,
        );
        let port = http(rec.clone());
        let err = run(port.revoke_person_invitation(
            "person-1",
            "invite-1",
            "people-person-invitation-revoke:abc123",
        ))
        .expect_err("wrong invitation receipt");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    #[test]
    fn http_directory_access_errors_map_honestly() {
        let forbidden = r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#;
        let rec = Rec::new(403, forbidden);
        let port = http(rec.clone());
        let err = run(port.invite_person_access(
            &directory_grant(),
            "people-person-invite:abc123",
        ))
        .expect_err("denied invite");
        assert_eq!(
            err,
            PeopleError::Forbidden(
                "Your selected role does not grant this permission.".to_owned()
            )
        );

        let missing = r#"{"error":{"code":"PERSON_NOT_FOUND","message":"Person not found in this workspace."}}"#;
        let rec = Rec::new(404, missing);
        let port = http(rec.clone());
        let err = run(port.grant_person_access(
            &directory_grant(),
            "people-person-grant:abc123",
        ))
        .expect_err("missing person grant");
        assert!(matches!(err, PeopleError::NotFound));

        let invalid = r#"{"error":{"code":"VALIDATION_FAILED","message":"IT administrators require company scope."}}"#;
        let rec = Rec::new(422, invalid);
        let port = http(rec.clone());
        let err = run(port.grant_person_access(
            &directory_grant(),
            "people-person-grant:abc123",
        ))
        .expect_err("invalid grant");
        assert!(matches!(err, PeopleError::Invalid(_)));

        let down = r#"{"error":{"code":"DIRECTORY_ACCESS_PORT_UNAVAILABLE","message":"The native directory access port is unavailable."}}"#;
        let rec = Rec::new(503, down);
        let port = http(rec.clone());
        let err = run(port.retry_person_invitation(
            "person-1",
            "invite-1",
            "people-person-invitation-retry:abc123",
        ))
        .expect_err("unavailable retry");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    #[test]
    fn http_directory_access_validation_stays_local() {
        let mut bad_role = directory_grant();
        bad_role.role = "superuser".to_owned();
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.invite_person_access(&bad_role, "people-person-invite:abc123"))
            .expect_err("bad role");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let mut it_branch = directory_grant();
        it_branch.role = "it_admin".to_owned();
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.grant_person_access(&it_branch, "people-person-grant:abc123"))
            .expect_err("it admin branch scope");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let mut bad_date = directory_grant();
        bad_date.expires_at = "2026-02-30".to_owned();
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.grant_person_access(&bad_date, "people-person-grant:abc123"))
            .expect_err("bad expiry date");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let mut blank_assign = directory_revoke();
        blank_assign.assignment_id = "  ".to_owned();
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.revoke_person_access(
            &blank_assign,
            "people-person-revoke-access:abc123",
        ))
        .expect_err("blank assignment");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.retry_person_invitation(
            "person-1",
            " ",
            "people-person-invitation-retry:abc123",
        ))
        .expect_err("blank invitation");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn payroll_month_http_rejects_bad_month_without_call() {
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.get_payroll_month("2026-13")).expect_err("bad month");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_payroll_summary_pins_owner_counts_context_and_failures() {
        let body = r#"{"data":{"people":10,"active":7,"contractors":3,"payrollRuns":5,"pendingLeave":9}}"#;
        let rec = Rec::new(200, body);
        let port = http(rec.clone());
        let summary = run(port.get_payroll_summary()).expect("owner summary");
        assert_eq!(summary.people, 10);
        assert_eq!(summary.active, 7);
        assert_eq!(summary.contractors, 3);
        assert_eq!(summary.payroll_runs, 5);
        assert_eq!(summary.pending_leave, 9);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.ends_with("/people/summary"));
        assert_eq!(
            header(&calls[0].2, "x-erpx-context-company"),
            Some("co1")
        );
        assert_eq!(
            header(&calls[0].2, "x-erpx-context-assignment"),
            Some("asg1")
        );

        let denied = r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant payroll read access."}}"#;
        let port = http(Rec::new(403, denied));
        let err = run(port.get_payroll_summary()).expect_err("denied summary");
        assert_eq!(
            err,
            PeopleError::Forbidden(
                "Your selected role does not grant payroll read access.".to_owned()
            )
        );

        let negative =
            r#"{"data":{"people":-1,"active":7,"contractors":3,"payrollRuns":5,"pendingLeave":9}}"#;
        let port = http(Rec::new(200, negative));
        let err = run(port.get_payroll_summary()).expect_err("negative summary");
        assert_eq!(
            err,
            PeopleError::Unavailable("malformed payroll summary".into())
        );

        let missing = r#"{"data":{"people":10,"active":7,"contractors":3,"payrollRuns":5}}"#;
        let port = http(Rec::new(200, missing));
        let err = run(port.get_payroll_summary()).expect_err("missing summary field");
        assert_eq!(
            err,
            PeopleError::Unavailable("malformed payroll summary".into())
        );
    }

    #[test]
    fn http_list_runs_pins_owner_rows_and_rejects_malformed() {
        let row = r#"{"id":"run-1","pay_group_id":null,"period_start":"2026-10-01","period_end":"2026-10-31","pay_date":"2026-11-05","currency":"THB","status":"draft","mode":"preview","revision":1,"version":2,"totals_json":null,"payment_batch_id":null,"payment_status":null,"net_payable_minor":null}"#;
        let body = format!(r#"{{"data":[{row}]}}"#);
        let rec = Rec::new(200, &body);
        let port = http(rec.clone());
        let page = run(port.list_runs()).expect("owner runs");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "run-1");
        assert_eq!(page.items[0].pay_group_id, "");
        assert_eq!(page.items[0].state, "draft");
        assert_eq!(page.items[0].currency, "THB");
        assert_eq!(page.items[0].net_minor, None);
        assert_eq!(page.items[0].version, 2);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.ends_with("/people/payroll/runs"));
        assert_eq!(
            header(&calls[0].2, "x-erpx-context-company"),
            Some("co1")
        );

        let bad_row = r#"{"id":"run-1","pay_group_id":"grp-1","period_start":"2026-10-31","period_end":"2026-10-01","pay_date":"2026-11-05","currency":"THB","status":"draft","mode":"preview","revision":1,"version":2,"totals_json":null,"payment_batch_id":null,"payment_status":null,"net_payable_minor":null}"#;
        let bad_body = format!(r#"{{"data":[{bad_row}]}}"#);
        let port = http(Rec::new(200, &bad_body));
        let err = run(port.list_runs()).expect_err("malformed run row");
        assert_eq!(
            err,
            PeopleError::Unavailable("malformed run row".into())
        );

        let denied = r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant payroll read access."}}"#;
        let port = http(Rec::new(403, denied));
        let err = run(port.list_runs()).expect_err("denied runs");
        assert_eq!(
            err,
            PeopleError::Forbidden(
                "Your selected role does not grant payroll read access.".to_owned()
            )
        );
    }

    #[test]
    fn access_compare_http_rejects_five_ids_without_call() {
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let ids = vec![
            "a".to_owned(),
            "b".to_owned(),
            "c".to_owned(),
            "d".to_owned(),
            "e".to_owned(),
        ];
        let err = run(port.compare_access(&ids)).expect_err("five ids");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_compare_access_pins_ids_scope_and_decisions() {
        fn row(id: &str, scope_kind: &str, scope_node: &str) -> String {
            format!(
                r#"{{"id":"{id}","role":"hr_admin","scope_kind":"{scope_kind}","scope_node_id":{scope_node},"active":true}}"#
            )
        }
        fn body(rows: &str, decisions: &str) -> String {
            format!(
                r#"{{"data":{{"assignments":[{rows}],"decisions":[{decisions}],"catalog":null}}}}"#
            )
        }
        fn rejected(rows: &str, decisions: &str, asked: &[String]) {
            let port = http(Rec::new(200, &body(rows, decisions)));
            let err = run(port.compare_access(asked)).expect_err("mismatch must fail closed");
            assert_eq!(
                err,
                PeopleError::Unavailable("access comparison mismatch".into())
            );
        }
        let asked = vec![" asg-1 ".to_owned(), "asg-2".to_owned()];
        let first = row("asg-1", "holding", "\"company-1\"");
        let second = row("asg-2", "branch", "\"dept-1\"");
        let foreign = row("asg-9", "holding", "\"company-1\"");
        let decisions = r#"{"assignmentId":"asg-1"},{"assignmentId":"asg-1"},{"assignmentId":"asg-2"}"#;
        let rec = Rec::new(200, &body(&format!("{first},{second}"), decisions));
        let port = http(rec.clone());
        let comparison = run(port.compare_access(&asked)).expect("pinned comparison");
        assert_eq!(comparison.assignments.len(), 2);
        assert_eq!(comparison.assignments[0].id, "asg-1");
        assert_eq!(comparison.assignments[0].scope_kind, "holding");
        assert_eq!(
            comparison.assignments[0].scope_node_id.as_deref(),
            Some("company-1")
        );
        assert_eq!(comparison.assignments[1].id, "asg-2");
        assert_eq!(comparison.assignments[1].scope_kind, "branch");
        assert_eq!(
            comparison.assignments[1].scope_node_id.as_deref(),
            Some("dept-1")
        );
        assert_eq!(comparison.decision_count, 3);
        assert!(
            rec.calls()[0]
                .1
                .ends_with("/people/access/compare?assignment=asg-1&assignment=asg-2")
        );
        rejected(&format!("{second},{first}"), decisions, &asked);
        rejected(&format!("{first},{first}"), decisions, &asked);
        rejected(&format!("{first},{foreign}"), decisions, &asked);
        rejected(&first, decisions, &asked);
        rejected(
            &format!("{first},{second}"),
            r#"{"assignmentId":"asg-9"}"#,
            &asked,
        );
        rejected(
            &format!("{first},{second}"),
            r#"{"owner":"dec-1"}"#,
            &asked,
        );
    }

    fn lifecycle_req() -> LifecycleInput {
        LifecycleInput {
            id: None,
            expected_version: 0,
            kind: "onboarding".to_owned(),
            person_id: "person-1".to_owned(),
            engagement_id: "eng-1".to_owned(),
            position_id: Some("pos-1".to_owned()),
            manager_person_id: None,
            accept_recommended_pay: true,
            accept_recommended_leave: true,
            effective_at: 1_893_456_000_000,
            departure_reason: "other".to_owned(),
            timezone: "Asia/Bangkok".to_owned(),
            clearance_owners: LifecycleClearanceOwners::default(),
            last_working_date: None,
            reason: "Joining the team".to_owned(),
        }
    }

    fn lifecycle_preview_body(ready: bool) -> String {
        let blockers: Vec<String> = if ready {
            Vec::new()
        } else {
            vec!["IT has not prepared this position access package.".to_owned()]
        };
        serde_json::json!({
            "data": {
                "recommendation": {
                    "levelName": "Band 2",
                    "currency": "THB",
                    "monthlyAmountMinor": 2500000,
                    "annualDays": "12",
                    "sickDays": "30"
                },
                "token": "a".repeat(64),
                "ready": ready,
                "blockers": blockers,
                "legacyCaseToSupersede": null,
                "definition": null,
                "removed": [],
                "added": ["role-1"],
                "accounts": ["acct-1"],
                "affectedPositions": [],
                "affectedPeople": ["Ada Lovelace"],
                "affectedComputers": []
            }
        })
        .to_string()
    }

    fn posted_json(call: &(String, String, Vec<(String, String)>)) -> Value {
        serde_json::from_str(call.0.strip_prefix("POST ").expect("post")).expect("body json")
    }

    #[test]
    fn http_preview_lifecycle_case_shape_and_parse() {
        let rec = Rec::new(200, &lifecycle_preview_body(true));
        let port = http(rec.clone());
        let preview = run(port.preview_lifecycle(
            &lifecycle_req(),
            false,
            "people-lifecycle-preview:abc123",
        ))
        .expect("preview");
        assert!(preview.ready);
        assert_eq!(preview.token.chars().count(), 64);
        assert!(preview.blockers.is_empty());
        assert_eq!(preview.legacy_case_to_supersede, None);
        let recommendation = preview.recommendation.as_ref().expect("recommendation");
        assert_eq!(recommendation.level_name.as_deref(), Some("Band 2"));
        assert_eq!(recommendation.monthly_amount_minor, Some(2500000));
        assert_eq!(preview.affected_people, vec!["Ada Lovelace".to_owned()]);
        assert_eq!(preview.added, vec!["role-1".to_owned()]);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.ends_with("/people/lifecycle/cases/preview"));
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("people-lifecycle-preview:abc123")
        );
        let body = posted_json(&calls[0]);
        assert_eq!(body["kind"], "onboarding");
        assert_eq!(body["personId"], "person-1");
        assert_eq!(body["engagementId"], "eng-1");
        assert_eq!(body["positionId"], "pos-1");
        assert_eq!(body["managerPersonId"], Value::Null);
        assert_eq!(body["effectiveAt"], 1_893_456_000_000_i64);
        assert_eq!(body["timezone"], "Asia/Bangkok");
        assert_eq!(body["clearanceOwners"]["equipment"], Value::Null);
        assert_eq!(body["lastWorkingDate"], Value::Null);
        assert!(body.get("id").is_none());
        assert!(body.get("previewToken").is_none());
        assert!(body.get("supersedeLegacyCase").is_none());
    }

    #[test]
    fn http_preview_lifecycle_placement_url_and_local_validation() {
        let rec = Rec::new(200, &lifecycle_preview_body(false));
        let port = http(rec.clone());
        let preview = run(port.preview_lifecycle(
            &lifecycle_req(),
            true,
            "people-lifecycle-preview:abc123",
        ))
        .expect("placement preview");
        assert!(!preview.ready);
        assert_eq!(preview.blockers.len(), 1);
        assert!(rec.calls()[0].1.ends_with("/people/lifecycle/placements/preview"));

        let mut bad_kind = lifecycle_req();
        bad_kind.kind = "bogus".to_owned();
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.preview_lifecycle(
            &bad_kind,
            false,
            "people-lifecycle-preview:abc123",
        ))
        .expect_err("bad kind");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let mut retirement_transfer = lifecycle_req();
        retirement_transfer.kind = "transfer".to_owned();
        retirement_transfer.departure_reason = "retirement".to_owned();
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.preview_lifecycle(
            &retirement_transfer,
            false,
            "people-lifecycle-preview:abc123",
        ))
        .expect_err("retirement transfer");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let mut no_effective = lifecycle_req();
        no_effective.effective_at = 0;
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.preview_lifecycle(
            &no_effective,
            false,
            "people-lifecycle-preview:abc123",
        ))
        .expect_err("missing effective");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_draft_lifecycle_shape_and_save_gate() {
        let rec = Rec::new(
            200,
            "{\"data\":{\"id\":\"lifecycle-1\",\"version\":1,\"status\":\"draft\"}}",
        );
        let port = http(rec.clone());
        let saved = run(port.draft_lifecycle(
            &lifecycle_req(),
            false,
            "people-lifecycle-draft:abc123",
        ))
        .expect("draft");
        assert_eq!(saved.id, "lifecycle-1");
        assert_eq!(saved.version, 1);
        assert_eq!(saved.status, "draft");
        assert!(rec.calls()[0].1.ends_with("/people/lifecycle/cases/draft"));

        let mut offboarding = lifecycle_req();
        offboarding.kind = "offboarding".to_owned();
        offboarding.position_id = None;
        offboarding.accept_recommended_pay = false;
        offboarding.accept_recommended_leave = false;
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.draft_lifecycle(
            &offboarding,
            false,
            "people-lifecycle-draft:abc123",
        ))
        .expect_err("offboarding needs last working date");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        offboarding.last_working_date = Some("2026-12-31".to_owned());
        let rec = Rec::new(
            200,
            "{\"data\":{\"id\":\"lifecycle-2\",\"version\":1,\"status\":\"draft\"}}",
        );
        let port = http(rec.clone());
        let saved = run(port.draft_lifecycle(
            &offboarding,
            false,
            "people-lifecycle-draft:abc123",
        ))
        .expect("offboarding draft");
        assert_eq!(saved.id, "lifecycle-2");
        let body = posted_json(&rec.calls()[0]);
        assert_eq!(body["positionId"], Value::Null);
        assert_eq!(body["lastWorkingDate"], "2026-12-31");
    }

    #[test]
    fn http_submit_lifecycle_placement_token_and_supersede() {
        let token = "b".repeat(64);
        let supersede = BatchSupersede {
            id: "case-9".to_owned(),
            expected_version: 2,
        };
        let rec = Rec::new(
            200,
            "{\"data\":{\"id\":\"lifecycle-3\",\"version\":1,\"status\":\"scheduled\"}}",
        );
        let port = http(rec.clone());
        let saved = run(port.submit_lifecycle(
            &lifecycle_req(),
            true,
            &token,
            Some(&supersede),
            "people-lifecycle-submit:abc123",
        ))
        .expect("placement submit");
        assert_eq!(saved.status, "scheduled");
        assert!(rec.calls()[0].1.ends_with("/people/lifecycle/placements/submit"));
        let body = posted_json(&rec.calls()[0]);
        assert_eq!(body["previewToken"], token.as_str());
        assert_eq!(body["supersedeLegacyCase"]["id"], "case-9");
        assert_eq!(body["supersedeLegacyCase"]["expectedVersion"], 2);

        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.submit_lifecycle(
            &lifecycle_req(),
            true,
            "too-short",
            None,
            "people-lifecycle-submit:abc123",
        ))
        .expect_err("short token");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.submit_lifecycle(
            &lifecycle_req(),
            false,
            &token,
            Some(&supersede),
            "people-lifecycle-submit:abc123",
        ))
        .expect_err("case supersede locally rejected");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_lifecycle_errors_and_malformed_results_fail_closed() {
        let rec = Rec::new(
            403,
            "{\"error\":{\"code\":\"PERMISSION_REQUIRED\",\"message\":\"People access is unavailable for this role.\"}}",
        );
        let port = http(rec);
        let err = run(port.preview_lifecycle(
            &lifecycle_req(),
            false,
            "people-lifecycle-preview:abc123",
        ))
        .expect_err("forbidden preview");
        assert_eq!(
            err,
            PeopleError::Forbidden(
                "People access is unavailable for this role.".to_owned()
            )
        );

        let rec = Rec::new(200, "{\"data\":{\"ready\":true,\"blockers\":[]}}");
        let port = http(rec);
        let err = run(port.preview_lifecycle(
            &lifecycle_req(),
            false,
            "people-lifecycle-preview:abc123",
        ))
        .expect_err("preview without token");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let token = "c".repeat(64);
        let rec = Rec::new(
            200,
            "{\"data\":{\"id\":\"lifecycle-4\",\"version\":1,\"status\":\"draft\"}}",
        );
        let port = http(rec);
        let err = run(port.submit_lifecycle(
            &lifecycle_req(),
            false,
            &token,
            None,
            "people-lifecycle-submit:abc123",
        ))
        .expect_err("submit returning draft");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    #[test]
    fn lifecycle_preview_parse_rejects_ready_mismatch_and_short_token() {
        let mut inconsistent = serde_json::json!({
            "token": "a".repeat(64),
            "ready": true,
            "blockers": ["IT must review the position."],
            "legacyCaseToSupersede": null,
            "definition": null,
            "removed": [],
            "added": [],
            "accounts": [],
            "affectedPositions": [],
            "affectedPeople": [],
            "affectedComputers": []
        });
        assert!(lifecycle_preview_of(&inconsistent).is_none());
        inconsistent["ready"] = serde_json::json!(false);
        let parsed = lifecycle_preview_of(&inconsistent).expect("blocked preview");
        assert!(!parsed.ready);
        assert_eq!(parsed.recommendation, None);
        inconsistent["token"] = serde_json::json!("short");
        assert!(lifecycle_preview_of(&inconsistent).is_none());
    }

    fn lifecycle_settings_save() -> LifecycleSettingsSave {
        LifecycleSettingsSave {
            expected_version: 2,
            it_assignee_id: Some(" owner-1 ".to_owned()),
            onboarding_tasks: vec![" Prepare laptop ".to_owned()],
            offboarding_tasks: Vec::new(),
        }
    }

    fn lifecycle_rehire() -> LifecycleRehire {
        LifecycleRehire {
            person_id: "person-1".to_owned(),
            engagement_id: "eng-1".to_owned(),
            position_id: "pos-1".to_owned(),
            start_date: "2026-03-02".to_owned(),
            reason: "Returning engineer".to_owned(),
        }
    }

    #[test]
    fn http_save_lifecycle_settings_shape_and_parse() {
        let rec = Rec::new(200, "{\"data\":{\"version\":3}}");
        let port = http(rec.clone());
        let saved = run(port.save_lifecycle_settings(
            &lifecycle_settings_save(),
            "people-lifecycle-settings:abc123",
        ))
        .expect("settings saved");
        assert_eq!(saved.version, 3);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.ends_with("/people/lifecycle/settings"));
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("people-lifecycle-settings:abc123")
        );
        let body = posted_json(&calls[0]);
        assert_eq!(body["expectedVersion"], 2);
        assert_eq!(body["itAssigneeId"], "owner-1");
        assert_eq!(body["onboardingTasks"], serde_json::json!(["Prepare laptop"]));
        assert_eq!(body["offboardingTasks"], serde_json::json!([]));
    }

    #[test]
    fn http_save_lifecycle_settings_validation_stays_local() {
        let mut short_task = lifecycle_settings_save();
        short_task.onboarding_tasks = vec!["a".to_owned()];
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.save_lifecycle_settings(
            &short_task,
            "people-lifecycle-settings:abc123",
        ))
        .expect_err("short task");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let mut blank_owner = lifecycle_settings_save();
        blank_owner.it_assignee_id = Some("  ".to_owned());
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.save_lifecycle_settings(
            &blank_owner,
            "people-lifecycle-settings:abc123",
        ))
        .expect_err("blank owner");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let mut stale = lifecycle_settings_save();
        stale.expected_version = -1;
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.save_lifecycle_settings(
            &stale,
            "people-lifecycle-settings:abc123",
        ))
        .expect_err("stale version");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_rehire_lifecycle_shape_and_parse() {
        let key = "people-lifecycle-rehire:abc123";
        let body = format!(
            "{{\"data\":{{\"id\":\"eng-rehire-{key}\",\"personId\":\"person-1\",\"status\":\"onboarding\"}}}}"
        );
        let rec = Rec::new(200, &body);
        let port = http(rec.clone());
        let created = run(port.rehire_lifecycle(&lifecycle_rehire(), key)).expect("rehire");
        assert_eq!(created.id, format!("eng-rehire-{key}"));
        assert_eq!(created.person_id, "person-1");
        assert_eq!(created.status, "onboarding");
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/lifecycle/rehire"));
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
        let sent = posted_json(&calls[0]);
        assert_eq!(sent["personId"], "person-1");
        assert_eq!(sent["engagementId"], "eng-1");
        assert_eq!(sent["positionId"], "pos-1");
        assert_eq!(sent["startDate"], "2026-03-02");
        assert_eq!(sent["reason"], "Returning engineer");
    }

    #[test]
    fn http_rehire_lifecycle_mismatch_and_local_validation() {
        let rec = Rec::new(
            200,
            "{\"data\":{\"id\":\"eng-other\",\"personId\":\"person-1\",\"status\":\"onboarding\"}}",
        );
        let port = http(rec.clone());
        let err = run(port.rehire_lifecycle(
            &lifecycle_rehire(),
            "people-lifecycle-rehire:abc123",
        ))
        .expect_err("mismatched rehire id");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let mut bad_date = lifecycle_rehire();
        bad_date.start_date = "2023-02-29".to_owned();
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.rehire_lifecycle(
            &bad_date,
            "people-lifecycle-rehire:abc123",
        ))
        .expect_err("invalid start date");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());

        let mut short_reason = lifecycle_rehire();
        short_reason.reason = "No".to_owned();
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.rehire_lifecycle(
            &short_reason,
            "people-lifecycle-rehire:abc123",
        ))
        .expect_err("short reason");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_cancel_lifecycle_case_shape_parse_and_forbidden() {
        let req = LifecycleCancel {
            id: "case-1".to_owned(),
            expected_version: 3,
        };
        let rec = Rec::new(
            200,
            "{\"data\":{\"id\":\"case-1\",\"status\":\"cancelled\"}}",
        );
        let port = http(rec.clone());
        let done = run(port.cancel_lifecycle_case(&req, "people-lifecycle-cancel:abc123"))
            .expect("cancelled");
        assert_eq!(done.id, "case-1");
        assert_eq!(done.status, "cancelled");
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/people/lifecycle/cases/case-1/cancel"));
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("people-lifecycle-cancel:abc123")
        );
        assert_eq!(posted_json(&calls[0])["expectedVersion"], 3);

        let denied = Rec::new(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
        );
        let port = http(denied);
        let err = run(port.cancel_lifecycle_case(&req, "people-lifecycle-cancel:abc123"))
            .expect_err("forbidden cancel");
        assert_eq!(
            err,
            PeopleError::Forbidden(
                "Your selected role does not grant this permission.".to_owned()
            )
        );

        let stale = LifecycleCancel {
            id: "case-1".to_owned(),
            expected_version: 0,
        };
        let rec = Rec::new(200, "{}");
        let port = http(rec.clone());
        let err = run(port.cancel_lifecycle_case(&stale, "people-lifecycle-cancel:abc123"))
            .expect_err("stale cancel");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn lifecycle_data_parses_settings_and_purchase() {
        let base = serde_json::json!({
            "cases": [], "tasks": [], "positions": [], "nodes": [], "roster": [],
            "clearanceOwners": [], "canPrepare": false, "canManage": true, "canReview": false
        });
        let bare = lifecycle_data_of(&base).expect("bare lifecycle data");
        assert_eq!(bare.settings, LifecycleSettings::default());
        assert_eq!(bare.purchase, None);

        let mut full = base.clone();
        full["settings"] = serde_json::json!({
            "version": 4, "itAssigneeId": "owner-1",
            "onboardingTasks": ["Prepare laptop"],
            "offboardingTasks": ["Return equipment"]
        });
        full["purchases"] = serde_json::json!({
            "lifecycle": {"newWork": true, "settleExisting": false, "history": true, "revision": "rev-1"}
        });
        let parsed = lifecycle_data_of(&full).expect("full lifecycle data");
        assert_eq!(parsed.settings.version, 4);
        assert_eq!(parsed.settings.it_assignee_id.as_deref(), Some("owner-1"));
        assert_eq!(parsed.settings.onboarding_tasks, vec!["Prepare laptop"]);
        let purchase = parsed.purchase.expect("purchase");
        assert!(purchase.new_work);
        assert!(!purchase.settle_existing);
        assert_eq!(purchase.revision, "rev-1");

        let mut bad_task = full.clone();
        bad_task["settings"]["onboardingTasks"] = serde_json::json!(["a"]);
        assert!(lifecycle_data_of(&bad_task).is_none());
    }

    #[test]
    fn leave_admin_parses_calendars_and_rejects_malformed() {
        let data = serde_json::json!({
            "types": [],
            "policies": [],
            "calendars": [
                {"id": "cal-1", "name": "Thailand holidays"},
                {"id": "cal-2", "name": "Singapore holidays"}
            ],
            "engagements": [],
            "assignments": [],
            "eligibilities": []
        });
        let parsed = leave_admin_of(&data).expect("leave admin");
        assert_eq!(parsed.calendars.len(), 2);
        assert_eq!(parsed.calendars[0].id, "cal-1");
        assert_eq!(parsed.calendars[1].name, "Singapore holidays");

        assert!(leave_admin_of(&serde_json::json!({"types": []})).is_none());
        assert!(
            leave_admin_of(&serde_json::json!({"calendars": [{"id": "cal-1"}]})).is_none()
        );
        assert!(
            leave_admin_of(&serde_json::json!({
                "calendars": [{"id": "cal-1", "name": " Thailand holidays "}]
            }))
            .is_none()
        );
        assert!(
            leave_admin_of(&serde_json::json!({
                "calendars": [{"id": "cal-1", "name": ""}]
            }))
            .is_none()
        );
    }

    #[test]
    fn leave_admin_checks_match_server_bounds() {
        let calendar = LeaveCalendarCreate {
            name: "Thailand holidays".to_owned(),
            timezone: "Asia/Bangkok".to_owned(),
        };
        assert!(check_leave_calendar_create(&calendar).is_ok());
        let mut long_name = calendar.clone();
        long_name.name = "x".repeat(101);
        assert!(matches!(
            check_leave_calendar_create(&long_name),
            Err(PeopleError::Invalid(_))
        ));
        let mut blank_zone = calendar.clone();
        blank_zone.timezone = "  ".to_owned();
        assert!(matches!(
            check_leave_calendar_create(&blank_zone),
            Err(PeopleError::Invalid(_))
        ));
        let mut long_zone = calendar;
        long_zone.timezone = "z".repeat(81);
        assert!(matches!(
            check_leave_calendar_create(&long_zone),
            Err(PeopleError::Invalid(_))
        ));

        let holiday = LeaveHolidayCreate {
            calendar_id: "cal-1".to_owned(),
            date: "2026-01-01".to_owned(),
            name: "New Year".to_owned(),
        };
        assert!(check_leave_holiday_create(&holiday).is_ok());
        let mut leap = holiday.clone();
        leap.date = "2027-02-29".to_owned();
        assert!(matches!(
            check_leave_holiday_create(&leap),
            Err(PeopleError::Invalid(_))
        ));
        let mut unpadded = holiday.clone();
        unpadded.date = "2026-1-01".to_owned();
        assert!(matches!(
            check_leave_holiday_create(&unpadded),
            Err(PeopleError::Invalid(_))
        ));
        let mut no_calendar = holiday.clone();
        no_calendar.calendar_id = String::new();
        assert!(matches!(
            check_leave_holiday_create(&no_calendar),
            Err(PeopleError::Invalid(_))
        ));
        let mut no_name = holiday;
        no_name.name = String::new();
        assert!(matches!(
            check_leave_holiday_create(&no_name),
            Err(PeopleError::Invalid(_))
        ));
    }

    #[test]
    fn leave_admin_http_reads_calendars() {
        let transport = Rec::new(
            200,
            r#"{"data":{"types":[],"policies":[],"calendars":[{"id":"cal-1","name":"Thailand holidays"}],"engagements":[],"assignments":[],"eligibilities":[]}}"#,
        );
        let port = http(transport.clone());
        let data = run(async move { port.get_leave_admin().await }).expect("leave admin");
        assert_eq!(data.calendars.len(), 1);
        assert_eq!(data.calendars[0].name, "Thailand holidays");
        let calls = transport.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.ends_with("/api/v1/holdings/acme/leave/admin"));
    }

    #[test]
    fn leave_admin_http_creates_calendar_and_holiday() {
        let transport = Rec::new(201, r#"{"data":{"id":"cal-9"}}"#);
        let port = http(transport.clone());
        let req = LeaveCalendarCreate {
            name: " Thailand holidays ".to_owned(),
            timezone: "Asia/Bangkok".to_owned(),
        };
        let created =
            run(async move { port.create_leave_calendar(&req, "test-leave-key-0001").await })
                .expect("calendar created");
        assert_eq!(created.id, "cal-9");
        let calls = transport.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.contains(r#""resource":"calendar""#));
        assert!(calls[0].0.contains(r#""name":"Thailand holidays""#));
        assert!(calls[0].0.contains(r#""timezone":"Asia/Bangkok""#));
        assert!(calls[0].1.ends_with("/api/v1/holdings/acme/leave/admin"));
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("test-leave-key-0001")
        );

        let transport = Rec::new(201, r#"{"data":{"id":"hol-3"}}"#);
        let port = http(transport.clone());
        let req = LeaveHolidayCreate {
            calendar_id: "cal-9".to_owned(),
            date: "2026-04-13".to_owned(),
            name: "Songkran".to_owned(),
        };
        let created =
            run(async move { port.create_leave_holiday(&req, "test-leave-key-0002").await })
                .expect("holiday created");
        assert_eq!(created.id, "hol-3");
        let calls = transport.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.contains(r#""resource":"holiday""#));
        assert!(calls[0].0.contains(r#""calendarId":"cal-9""#));
        assert!(calls[0].0.contains(r#""date":"2026-04-13""#));
        assert!(calls[0].0.contains(r#""name":"Songkran""#));
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("test-leave-key-0002")
        );
    }

    #[test]
    fn leave_admin_http_rejects_invalid_without_calling() {
        let transport = Rec::new(201, r#"{"data":{"id":"cal-9"}}"#);
        let port = http(transport.clone());
        let req = LeaveCalendarCreate {
            name: "x".repeat(101),
            timezone: "Asia/Bangkok".to_owned(),
        };
        let result = run(async move { port.create_leave_calendar(&req, "test-leave-key-0003").await });
        assert!(matches!(result, Err(PeopleError::Invalid(_))));
        assert!(transport.calls().is_empty());

        let transport = Rec::new(201, r#"{"data":{"id":"hol-3"}}"#);
        let port = http(transport.clone());
        let req = LeaveHolidayCreate {
            calendar_id: "cal-9".to_owned(),
            date: "2027-02-29".to_owned(),
            name: "Leap day".to_owned(),
        };
        let result = run(async move { port.create_leave_holiday(&req, "test-leave-key-0004").await });
        assert!(matches!(result, Err(PeopleError::Invalid(_))));
        assert!(transport.calls().is_empty());
    }

    #[test]
    fn leave_write_receipts_reject_wrong_state_id_and_partial_data() {
        let create_req = || LeaveCreate {
            leave_type_id: "lt-1".to_owned(),
            start_date: "2026-05-04".to_owned(),
            end_date: "2026-05-05".to_owned(),
            start_segment: "full".to_owned(),
            end_segment: "full".to_owned(),
            handover_note: String::new(),
            days: 2,
            calculated_units: 2.0,
            policy_version_id: "pol-1".to_owned(),
            evidence: serde_json::json!({}),
            submit: true,
        };
        let port = http(Rec::new(
            201,
            r#"{"data":{"id":"leave-test-leave-key-1001","state":"pending_approval","version":1}}"#,
        ));
        let req = create_req();
        let created = run(async move {
            port.create_leave(&req, "test-leave-key-1001").await
        })
        .expect("leave created");
        assert_eq!(created.id, "leave-test-leave-key-1001");
        assert_eq!(created.state, "pending_approval");
        assert_eq!(created.version, 1);

        for body in [
            r#"{"data":{"id":"leave-test-leave-key-1001","state":"approved","version":1}}"#,
            r#"{"data":{"id":"leave-other","state":"pending_approval","version":1}}"#,
            r#"{"data":{"id":"leave-test-leave-key-1001","state":"pending_approval","version":2}}"#,
            r#"{"data":{"id":"leave-test-leave-key-1001","state":"pending_approval"}}"#,
        ] {
            let port = http(Rec::new(201, body));
            let req = create_req();
            let result =
                run(async move { port.create_leave(&req, "test-leave-key-1001").await });
            assert!(
                matches!(result, Err(PeopleError::Unavailable(_))),
                "body: {body}"
            );
        }

        let decide = |action: &str| LeaveCommand {
            id: "lv-1".to_owned(),
            action: action.to_owned(),
            expected_version: 2,
            note: "checked".to_owned(),
        };
        let port = http(Rec::new(
            200,
            r#"{"data":{"id":"lv-1","state":"approved","version":3}}"#,
        ));
        let req = decide("approve");
        let commanded =
            run(async move { port.decide_leave(&req, "test-leave-key-1002").await })
                .expect("leave approved");
        assert_eq!(commanded.state, "approved");
        assert_eq!(commanded.version, 3);

        for (action, body) in [
            (
                "approve",
                r#"{"data":{"id":"lv-1","state":"rejected","version":3}}"#,
            ),
            (
                "approve",
                r#"{"data":{"id":"lv-2","state":"approved","version":3}}"#,
            ),
            (
                "approve_cancellation",
                r#"{"data":{"id":"lv-1","state":"cancelled","version":3}}"#,
            ),
            (
                "reject_cancellation",
                r#"{"data":{"id":"lv-1","state":"cancelled","cancellationState":"approved","version":3}}"#,
            ),
        ] {
            let port = http(Rec::new(200, body));
            let req = decide(action);
            let result =
                run(async move { port.decide_leave(&req, "test-leave-key-1003").await });
            assert!(
                matches!(result, Err(PeopleError::Unavailable(_))),
                "action: {action} body: {body}"
            );
        }

        let port = http(Rec::new(
            200,
            r#"{"data":{"id":"lv-1","state":"cancelled","cancellationState":"approved","version":3}}"#,
        ));
        let req = decide("approve_cancellation");
        let commanded =
            run(async move { port.decide_leave(&req, "test-leave-key-1004").await })
                .expect("cancellation approved");
        assert_eq!(commanded.cancellation_state.as_deref(), Some("approved"));

        let port = http(Rec::new(
            200,
            r#"{"data":{"id":"lv-1","state":"approved","version":3}}"#,
        ));
        let cancel = LeaveCancel {
            id: "lv-1".to_owned(),
            reason: "plans changed".to_owned(),
            expected_version: 2,
        };
        let result =
            run(async move { port.cancel_leave(&cancel, "test-leave-key-1005").await });
        assert!(matches!(result, Err(PeopleError::Unavailable(_))));

        let port = http(Rec::new(
            200,
            r#"{"data":{"id":"lv-1","state":"approved","cancellationState":"pending_review","version":3}}"#,
        ));
        let cancel = LeaveCancel {
            id: "lv-1".to_owned(),
            reason: "plans changed".to_owned(),
            expected_version: 2,
        };
        let cancelled =
            run(async move { port.cancel_leave(&cancel, "test-leave-key-1006").await })
                .expect("approved leave cancellation opened");
        assert_eq!(cancelled.cancellation_state.as_deref(), Some("pending_review"));
    }

    fn leave_policy_rule(leave_type_id: &str) -> LeavePolicyRule {
        LeavePolicyRule {
            leave_type_id: leave_type_id.to_owned(),
            grant_kind: "annual".to_owned(),
            grant_units: 10.0,
            accrual_units: 0.0,
            accrual_period: None,
            carryover_limit: None,
            employee_eligible: true,
            contractor_eligible: false,
            evidence_purpose: None,
            evidence_min_units: None,
            evidence_min_count: 0,
            evidence_due_stage: "before_final_approval".to_owned(),
            evidence_grace_days: 0,
            evidence_note: String::new(),
        }
    }

    #[test]
    fn leave_settings_parse_full_topic_payload() {
        let data = serde_json::json!({
            "topic": "leave",
            "types": [{"id": "lt-1", "name": "Annual", "tracked": true}],
            "policies": [{"id": "pol-1", "name": "Standard", "version": 2, "effective_from": "2026-01-01", "effective_to": null}],
            "calendars": [{"id": "cal-1", "name": "Thailand holidays"}],
            "engagements": [{"id": "eng-1", "name": "Ada", "worker_type": "employee"}],
            "assignments": [{"id": "asg-1", "name": "Ada", "policy": "Standard", "effective_from": "2026-01-01", "effective_to": null, "version": 3}],
            "eligibilities": [{"engagement_id": "eng-1", "eligible": true, "version": 1, "top_level": false}],
            "holidays": [{"id": "hol-1", "calendar_id": "cal-1", "holiday_date": "2026-04-13", "name": "Songkran"}]
        });
        let parsed = leave_settings_of(&data).expect("leave settings");
        assert_eq!(parsed.types[0].name, "Annual");
        assert!(parsed.types[0].tracked);
        assert_eq!(parsed.policies[0].version, 2);
        assert_eq!(parsed.policies[0].effective_to, None);
        assert_eq!(parsed.assignments[0].policy, "Standard");
        assert_eq!(parsed.assignments[0].version, 3);
        assert!(parsed.eligibilities[0].eligible);
        assert_eq!(parsed.holidays[0].holiday_date, "2026-04-13");
        assert!(leave_settings_of(&serde_json::json!({"topic": "calendars"})).is_none());
        let mut wrong_topic = data.clone();
        wrong_topic["topic"] = Value::String("calendars".into());
        assert!(leave_settings_of(&wrong_topic).is_none());
        let mut bad_type = data.clone();
        bad_type["types"][0]["tracked"] = Value::String("yes".into());
        assert!(leave_settings_of(&bad_type).is_none());
        let mut bad_range = data;
        bad_range["assignments"][0]["effective_to"] = Value::String("2025-01-01".into());
        assert!(leave_settings_of(&bad_range).is_none());
    }

    #[test]
    fn leave_settings_http_reads_leave_topic() {
        let transport = Rec::new(
            200,
            r#"{"data":{"topic":"leave","types":[],"policies":[],"calendars":[],"engagements":[],"assignments":[],"eligibilities":[],"holidays":[]}}"#,
        );
        let port = http(transport.clone());
        let data = run(async move { port.get_leave_settings().await }).expect("leave settings");
        assert!(data.types.is_empty() && data.holidays.is_empty());
        let calls = transport.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.ends_with("/api/v1/holdings/acme/people/hr-settings?topic=leave"));
    }

    #[test]
    fn http_get_levels_parses_levels_and_defaults() {
        let body = r#"{"data":{"topic":"levels","levels":[{"id":"lvl-1","company_id":"co-1","code":"L1","name":"Level 1","rank":10,"level_number":1,"active":1,"version":2},{"id":"lvl-x","company_id":"co-1","code":"PRO","name":"Professional","rank":0,"level_number":null,"active":0,"version":1}],"defaults":[{"level_id":"lvl-1","version":3,"policy_version_id":"pol-1","name":"Standard","effective_from":"2026-01-01","annual_days":12.5,"sick_days":30}]}}"#;
        let transport = Rec::new(200, body);
        let port = http(transport.clone());
        let data = run(async move { port.get_levels().await }).expect("levels");
        assert_eq!(data.levels.len(), 2);
        assert_eq!(data.levels[0].code, "L1");
        assert_eq!(data.levels[0].rank, 10);
        assert_eq!(data.levels[0].level_number, Some(1));
        assert!(data.levels[0].active);
        assert_eq!(data.levels[0].version, 2);
        assert_eq!(data.levels[1].level_number, None);
        assert!(!data.levels[1].active);
        assert_eq!(data.defaults.len(), 1);
        assert_eq!(data.defaults[0].level_id, "lvl-1");
        assert_eq!(data.defaults[0].version, 3);
        assert_eq!(data.defaults[0].annual_days, 12.5);
        assert_eq!(data.defaults[0].sick_days, 30.0);
        let calls = transport.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.ends_with("/api/v1/holdings/acme/people/hr-settings?topic=levels"));
    }

    #[test]
    fn http_get_levels_malformed_is_unavailable() {
        let transport = Rec::new(200, r#"{"data":{"topic":"levels","levels":[]}}"#);
        let port = http(transport.clone());
        let result = run(async move { port.get_levels().await });
        assert!(matches!(result, Err(PeopleError::Unavailable(_))));

        let body = r#"{"data":{"topic":"levels","levels":[{"id":"lvl-1","code":"L1","name":"Level 1","rank":10,"level_number":7,"active":1,"version":1}],"defaults":[]}}"#;
        let transport = Rec::new(200, body);
        let port = http(transport.clone());
        let result = run(async move { port.get_levels().await });
        assert!(matches!(result, Err(PeopleError::Unavailable(_))));
    }

    #[test]
    fn http_get_hr_topic_pay_groups_allow_deny_and_failure() {
        let body = r#"{"data":{"topic":"pay-groups","groups":[{"id":"group-1","name":"Monthly salaries","currency":"THB","frequency":"monthly"}],"canManage":true}}"#;
        let transport = Rec::new(200, body);
        let port = http(transport.clone());
        let data = run(async move { port.get_hr_topic("pay-groups").await }).expect("pay groups");
        assert_eq!(data.topic, "pay-groups");
        assert_eq!(data.rows.len(), 1);
        assert_eq!(data.rows[0].id, "group-1");
        assert_eq!(data.rows[0].label, "Monthly salaries");
        assert_eq!(data.rows[0].sub, "THB");
        let calls = transport.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0]
            .1
            .ends_with("/api/v1/holdings/acme/people/hr-settings?topic=pay-groups"));

        let transport = Rec::new(200, "{}");
        let port = http(transport.clone());
        let err = run(async move { port.get_hr_topic("bogus").await }).expect_err("unknown topic");
        assert!(matches!(err, PeopleError::Invalid(_)));
        assert!(transport.calls().is_empty());

        let wrong = body.replace(r#""topic":"pay-groups""#, r#""topic":"leave""#);
        let transport = Rec::new(200, &wrong);
        let port = http(transport.clone());
        let err = run(async move { port.get_hr_topic("pay-groups").await })
            .expect_err("wrong topic echo");
        assert!(matches!(err, PeopleError::Unavailable(_)));

        let no_id = body.replace(r#""id":"group-1","#, "");
        let transport = Rec::new(200, &no_id);
        let port = http(transport.clone());
        let err = run(async move { port.get_hr_topic("pay-groups").await })
            .expect_err("group without id");
        assert!(matches!(err, PeopleError::Unavailable(_)));
    }

    #[test]
    fn http_save_staff_level_create_and_update_shape_and_parse() {
        let transport = Rec::new(
            201,
            r#"{"data":{"id":"lvl-new","operation":"staff.level.create","version":1}}"#,
        );
        let port = http(transport.clone());
        let req = StaffLevelSave {
            id: None,
            code: " L5 ".to_owned(),
            name: " Level 5 ".to_owned(),
            rank: 5,
            level_number: None,
            active: true,
            expected_version: 0,
        };
        let done =
            run(async move { port.save_staff_level(&req, "test-level-key-001").await })
                .expect("level created");
        assert_eq!(done.id, "lvl-new");
        assert_eq!(done.operation, "staff.level.create");
        assert_eq!(done.version, 1);
        let calls = transport.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.contains(r#""code":"L5""#));
        assert!(calls[0].0.contains(r#""name":"Level 5""#));
        assert!(calls[0].0.contains(r#""rank":5"#));
        assert!(calls[0].0.contains(r#""active":true"#));
        assert!(calls[0].0.contains(r#""expectedVersion":0"#));
        assert!(!calls[0].0.contains("levelNumber"));
        assert!(calls[0].1.ends_with("/api/v1/holdings/acme/staff-settings/levels"));
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some("test-level-key-001"));

        let transport = Rec::new(
            200,
            r#"{"data":{"id":"lvl-1","operation":"staff.level.update","version":3}}"#,
        );
        let port = http(transport.clone());
        let req = StaffLevelSave {
            id: Some("lvl-1".to_owned()),
            code: "L1".to_owned(),
            name: "Level One".to_owned(),
            rank: 10,
            level_number: Some(1),
            active: false,
            expected_version: 2,
        };
        let done =
            run(async move { port.save_staff_level(&req, "test-level-key-002").await })
                .expect("level updated");
        assert_eq!(done.version, 3);
        let calls = transport.calls();
        assert!(calls[0].0.contains(r#""levelNumber":1"#));
        assert!(calls[0].0.contains(r#""expectedVersion":2"#));
        assert!(calls[0].1.ends_with("/api/v1/holdings/acme/staff-settings/levels/lvl-1"));

        let transport = Rec::new(
            200,
            r#"{"data":{"id":"lvl-1","operation":"staff.level.create","version":3}}"#,
        );
        let port = http(transport.clone());
        let req = StaffLevelSave {
            id: Some("lvl-1".to_owned()),
            code: "L1".to_owned(),
            name: "Level One".to_owned(),
            rank: 10,
            level_number: Some(1),
            active: true,
            expected_version: 2,
        };
        let result = run(async move { port.save_staff_level(&req, "test-level-key-003").await });
        assert!(matches!(result, Err(PeopleError::Unavailable(_))));
    }

    #[test]
    fn http_save_staff_level_rejects_invalid_without_calling() {
        let transport = Rec::new(201, r#"{"data":{"id":"lvl-new"}}"#);
        let port = http(transport.clone());
        let bad_code = StaffLevelSave {
            id: None,
            code: "BAD CODE!".to_owned(),
            name: "Level".to_owned(),
            rank: 1,
            level_number: None,
            active: true,
            expected_version: 0,
        };
        let result = run(async move { port.save_staff_level(&bad_code, "test-level-key-004").await });
        assert!(matches!(result, Err(PeopleError::Invalid(_))));
        assert!(transport.calls().is_empty());

        let transport = Rec::new(201, r#"{"data":{"id":"lvl-new"}}"#);
        let port = http(transport.clone());
        let bad_create = StaffLevelSave {
            id: None,
            code: "L1".to_owned(),
            name: "Level".to_owned(),
            rank: 1,
            level_number: None,
            active: true,
            expected_version: 1,
        };
        let result =
            run(async move { port.save_staff_level(&bad_create, "test-level-key-005").await });
        assert!(matches!(result, Err(PeopleError::Invalid(_))));
        assert!(transport.calls().is_empty());
    }

    #[test]
    fn http_save_level_leave_default_shape_and_parse() {
        let transport = Rec::new(
            201,
            r#"{"data":{"id":"level-leave-test-level-key-006","version":3,"policyVersionId":"policy-test-level-key-006"}}"#,
        );
        let port = http(transport.clone());
        let req = LevelLeaveSave {
            level_id: "lvl-1".to_owned(),
            annual_days: 12.5,
            sick_days: 30.0,
            expected_version: 2,
        };
        let done = run(async move {
            port.save_level_leave_default(&req, "test-level-key-006").await
        })
        .expect("level leave default saved");
        assert_eq!(done.version, 3);
        assert_eq!(done.policy_version_id, "policy-test-level-key-006");
        let calls = transport.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.contains(r#""annualDays":12.5"#));
        assert!(calls[0].0.contains(r#""sickDays":30.0"#));
        assert!(calls[0].0.contains(r#""expectedVersion":2"#));
        assert!(
            calls[0].1
                .ends_with("/api/v1/holdings/acme/people/organization/levels/lvl-1/default-leave")
        );
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some("test-level-key-006"));

        let transport = Rec::new(201, r#"{"data":{"id":"level-leave-x","version":1}}"#);
        let port = http(transport.clone());
        let bad = LevelLeaveSave {
            level_id: "lvl-1".to_owned(),
            annual_days: 366.0,
            sick_days: 30.0,
            expected_version: 0,
        };
        let result =
            run(async move { port.save_level_leave_default(&bad, "test-level-key-007").await });
        assert!(matches!(result, Err(PeopleError::Invalid(_))));
        assert!(transport.calls().is_empty());
    }

    #[test]
    fn http_install_staff_levels_shape_and_parse() {
        let transport = Rec::new(200, r#"{"data":{"id":"co-1"}}"#);
        let port = http(transport.clone());
        let done = run(async move { port.install_staff_levels("test-level-key-008").await })
            .expect("levels installed");
        assert_eq!(done.id, "co-1");
        let calls = transport.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST {}");
        assert!(calls[0].1.ends_with("/api/v1/holdings/acme/people/organization/levels"));
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some("test-level-key-008"));
    }

    #[test]
    fn leave_settings_http_posts_admin_resources() {
        let transport = Rec::new(201, r#"{"data":{"id":"new-1"}}"#);
        let port = http(transport.clone());
        let type_req = LeaveTypeCreate {
            code: "ANN".to_owned(),
            name: "Annual".to_owned(),
            description: String::new(),
            tracked: true,
            evidence_after_units: Some(5.0),
            evidence_note: "Note".to_owned(),
        };
        let created =
            run(async move { port.create_leave_type(&type_req, "test-leave-key-1001").await })
                .expect("type created");
        assert_eq!(created.id, "new-1");
        let calls = transport.calls();
        assert!(calls[0].0.contains(r#""resource":"type""#));
        assert!(calls[0].0.contains(r#""code":"ANN""#));
        assert!(calls[0].0.contains(r#""evidenceAfterUnits":5.0"#));
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some("test-leave-key-1001"));

        let transport = Rec::new(201, r#"{"data":{"id":"new-2"}}"#);
        let port = http(transport.clone());
        let policy_req = LeavePolicyCreate {
            policy_key: "standard".to_owned(),
            version: 1,
            name: "Standard".to_owned(),
            effective_from: "2026-01-01".to_owned(),
            effective_to: None,
            timezone: "Asia/Bangkok".to_owned(),
            workweek: vec![1, 2, 3, 4, 5],
            allow_negative: false,
            rules: vec![leave_policy_rule("lt-1")],
        };
        let created =
            run(async move { port.create_leave_policy(&policy_req, "test-leave-key-1002").await })
                .expect("policy created");
        assert_eq!(created.id, "new-2");
        let calls = transport.calls();
        assert!(calls[0].0.contains(r#""resource":"policy""#));
        assert!(calls[0].0.contains(r#""policyKey":"standard""#));
        assert!(calls[0].0.contains(r#""leaveTypeId":"lt-1""#));
        assert!(calls[0].0.contains(r#""grantKind":"annual""#));

        let transport = Rec::new(201, r#"{"data":{"id":"new-3"}}"#);
        let port = http(transport.clone());
        let assign_req = LeaveAssignmentCreate {
            engagement_id: "eng-1".to_owned(),
            policy_version_id: "pol-1".to_owned(),
            calendar_id: None,
            effective_from: "2026-01-01".to_owned(),
            effective_to: None,
        };
        let created =
            run(async move { port.assign_leave_policy(&assign_req, "test-leave-key-1003").await })
                .expect("assignment created");
        assert_eq!(created.id, "new-3");
        let calls = transport.calls();
        assert!(calls[0].0.contains(r#""resource":"assignment""#));
        assert!(calls[0].0.contains(r#""policyVersionId":"pol-1""#));
        assert!(calls[0].0.contains(r#""calendarId":null"#));

        let transport = Rec::new(201, r#"{"data":{"id":"new-4"}}"#);
        let port = http(transport.clone());
        let end_req = LeaveAssignmentEnd {
            id: "asg-1".to_owned(),
            expected_version: 3,
            effective_to: "2026-12-31".to_owned(),
        };
        let created =
            run(async move { port.end_leave_assignment(&end_req, "test-leave-key-1004").await })
                .expect("assignment ended");
        assert_eq!(created.id, "new-4");
        let calls = transport.calls();
        assert!(calls[0].0.contains(r#""resource":"assignment_end""#));
        assert!(calls[0].0.contains(r#""expectedVersion":3"#));

        let transport = Rec::new(201, r#"{"data":{"id":"new-5"}}"#);
        let port = http(transport.clone());
        let adjust_req = LeaveAdjustmentCreate {
            engagement_id: "eng-1".to_owned(),
            leave_type_id: "lt-1".to_owned(),
            units: 2.5,
            effective_date: "2026-01-01".to_owned(),
            note: "Correction".to_owned(),
        };
        let created =
            run(async move { port.record_leave_adjustment(&adjust_req, "test-leave-key-1005").await })
                .expect("adjustment recorded");
        assert_eq!(created.id, "new-5");
        let calls = transport.calls();
        assert!(calls[0].0.contains(r#""resource":"adjustment""#));
        assert!(calls[0].0.contains(r#""units":2.5"#));
        assert!(calls[0].1.ends_with("/api/v1/holdings/acme/leave/admin"));
    }

    #[test]
    fn leave_settings_http_rejects_invalid_without_calling() {
        let transport = Rec::new(201, r#"{"data":{"id":"new-1"}}"#);
        let port = http(transport.clone());
        let dup_policy = LeavePolicyCreate {
            policy_key: "standard".to_owned(),
            version: 1,
            name: "Standard".to_owned(),
            effective_from: "2026-01-01".to_owned(),
            effective_to: None,
            timezone: "Asia/Bangkok".to_owned(),
            workweek: vec![1],
            allow_negative: false,
            rules: vec![leave_policy_rule("lt-1"), leave_policy_rule("lt-1")],
        };
        let result =
            run(async move { port.create_leave_policy(&dup_policy, "test-leave-key-2001").await });
        assert!(matches!(result, Err(PeopleError::Invalid(_))));
        assert!(transport.calls().is_empty());

        let transport = Rec::new(201, r#"{"data":{"id":"new-2"}}"#);
        let port = http(transport.clone());
        let zero_adjust = LeaveAdjustmentCreate {
            engagement_id: "eng-1".to_owned(),
            leave_type_id: "lt-1".to_owned(),
            units: 0.0,
            effective_date: "2026-01-01".to_owned(),
            note: "Correction".to_owned(),
        };
        let result =
            run(async move { port.record_leave_adjustment(&zero_adjust, "test-leave-key-2002").await });
        assert!(matches!(result, Err(PeopleError::Invalid(_))));
        assert!(transport.calls().is_empty());

        let transport = Rec::new(201, r#"{"data":{"id":"new-3"}}"#);
        let port = http(transport.clone());
        let bad_range = LeaveAssignmentCreate {
            engagement_id: "eng-1".to_owned(),
            policy_version_id: "pol-1".to_owned(),
            calendar_id: None,
            effective_from: "2026-06-01".to_owned(),
            effective_to: Some("2026-01-01".to_owned()),
        };
        let result =
            run(async move { port.assign_leave_policy(&bad_range, "test-leave-key-2003").await });
        assert!(matches!(result, Err(PeopleError::Invalid(_))));
        assert!(transport.calls().is_empty());
    }

    fn holding_template_field() -> HoldingTemplateField {
        HoldingTemplateField {
            key: "work_email".to_owned(),
            label: "Work email".to_owned(),
            help: String::new(),
            target: "person".to_owned(),
            field_type: "text".to_owned(),
            required: false,
            options: Vec::new(),
            archived: false,
            owner_role: None,
            read_roles: None,
            write_roles: None,
            branch_override: None,
        }
    }

    fn holding_template_publish_new() -> HoldingTemplatePublish {
        HoldingTemplatePublish {
            id: None,
            expected_version: 0,
            name: " Standard HR ".to_owned(),
            definition: HoldingTemplateDefinition {
                onboarding_tasks: vec!["Welcome aboard".to_owned()],
                offboarding_tasks: Vec::new(),
                attributes: Vec::new(),
            },
            reason: "Seed the template".to_owned(),
        }
    }

    fn holding_token() -> String {
        "a".repeat(64)
    }

    #[test]
    fn http_get_holding_templates_parses_holding_and_gates() {
        let body = format!(
            r#"{{"data":{{"topic":"templates","templates":[],"nodes":[],"holding":{{"templates":[{{"id":"tpl-1","name":"Standard HR","version":2,"definition":{{"onboardingTasks":["Welcome aboard"],"offboardingTasks":["Return badge"],"attributes":[{{"key":"work_email","label":"Work email","help":"","target":"person","type":"text","required":false,"options":[],"archived":false}}]}},"adoptedVersion":1}}],"canPublish":true,"canAdopt":false}}}}}}"#
        );
        let transport = Rec::new(200, &body);
        let port = http(transport.clone());
        let data = run(async move { port.get_holding_templates().await }).expect("holding templates");
        assert!(data.can_publish);
        assert!(!data.can_adopt);
        assert_eq!(data.templates.len(), 1);
        let template = &data.templates[0];
        assert_eq!(template.id, "tpl-1");
        assert_eq!(template.version, 2);
        assert_eq!(template.adopted_version, Some(1));
        assert_eq!(template.definition.onboarding_tasks, vec!["Welcome aboard"]);
        assert_eq!(template.definition.attributes.len(), 1);
        assert_eq!(template.definition.attributes[0].key, "work_email");
        assert_eq!(template.definition.attributes[0].field_type, "text");
        let calls = transport.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.ends_with("/api/v1/holdings/acme/people/hr-settings?topic=templates"));
    }

    #[test]
    fn http_get_holding_templates_malformed_is_unavailable() {
        let transport = Rec::new(200, r#"{"data":{"topic":"templates","templates":[],"nodes":[]}}"#);
        let port = http(transport.clone());
        let result = run(async move { port.get_holding_templates().await });
        assert!(matches!(result, Err(PeopleError::Unavailable(_))));

        let body = r#"{"data":{"topic":"templates","holding":{"templates":[{"id":"tpl-1","name":"Standard HR","version":1,"definition":{"onboardingTasks":[],"offboardingTasks":[],"attributes":[{"key":"level","label":"Level","target":"person","type":"single-select","options":[]}]},"adoptedVersion":null}],"canPublish":false,"canAdopt":true}}}"#;
        let transport = Rec::new(200, body);
        let port = http(transport.clone());
        let result = run(async move { port.get_holding_templates().await });
        assert!(matches!(result, Err(PeopleError::Unavailable(_))));
    }

    #[test]
    fn http_publish_holding_template_shape_and_parse() {
        let transport = Rec::new(201, r#"{"data":{"id":"tpl-9","version":1}}"#);
        let port = http(transport.clone());
        let req = holding_template_publish_new();
        let done = run(async move { port.publish_holding_template(&req, "test-template-key-01").await })
            .expect("template published");
        assert_eq!(done.id, "tpl-9");
        assert_eq!(done.version, 1);
        let calls = transport.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.contains(r#""expectedVersion":0"#));
        assert!(calls[0].0.contains(r#""name":"Standard HR""#));
        assert!(calls[0].0.contains(r#""onboardingTasks":["Welcome aboard"]"#));
        assert!(calls[0].0.contains(r#""reason":"Seed the template""#));
        assert!(calls[0].1.ends_with("/api/v1/holdings/acme/people/templates/publish"));
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some("test-template-key-01"));

        let transport = Rec::new(201, r#"{"data":{"id":"tpl-1","version":3}}"#);
        let port = http(transport.clone());
        let req = HoldingTemplatePublish {
            id: Some("tpl-1".to_owned()),
            expected_version: 2,
            name: "Standard HR".to_owned(),
            definition: HoldingTemplateDefinition {
                onboarding_tasks: vec!["Welcome aboard".to_owned()],
                offboarding_tasks: Vec::new(),
                attributes: vec![holding_template_field()],
            },
            reason: "Add the work email field".to_owned(),
        };
        let done = run(async move { port.publish_holding_template(&req, "test-template-key-02").await })
            .expect("template revision published");
        assert_eq!(done.id, "tpl-1");
        assert_eq!(done.version, 3);
        let calls = transport.calls();
        assert!(calls[0].0.contains(r#""id":"tpl-1""#));
        assert!(calls[0].0.contains(r#""expectedVersion":2"#));
        assert!(calls[0].0.contains(r#""key":"work_email""#));
        assert!(calls[0].0.contains(r#""type":"text""#));
    }

    #[test]
    fn http_publish_holding_template_rejects_invalid_without_calling() {
        let mut bad_name = holding_template_publish_new();
        bad_name.name = "x".to_owned();
        let transport = Rec::new(201, r#"{"data":{"id":"tpl-9","version":1}}"#);
        let port = http(transport.clone());
        let result = run(async move { port.publish_holding_template(&bad_name, "test-template-key-03").await });
        assert!(matches!(result, Err(PeopleError::Invalid(_))));
        assert!(transport.calls().is_empty());

        let mut bad_task = holding_template_publish_new();
        bad_task.definition.onboarding_tasks = vec!["x".to_owned()];
        let transport = Rec::new(201, r#"{"data":{"id":"tpl-9","version":1}}"#);
        let port = http(transport.clone());
        let result = run(async move { port.publish_holding_template(&bad_task, "test-template-key-04").await });
        assert!(matches!(result, Err(PeopleError::Invalid(_))));
        assert!(transport.calls().is_empty());

        let mut stale = holding_template_publish_new();
        stale.id = Some("tpl-1".to_owned());
        let transport = Rec::new(201, r#"{"data":{"id":"tpl-1","version":1}}"#);
        let port = http(transport.clone());
        let result = run(async move { port.publish_holding_template(&stale, "test-template-key-05").await });
        assert!(matches!(result, Err(PeopleError::Invalid(_))));
        assert!(transport.calls().is_empty());

        let mut duplicate = holding_template_publish_new();
        duplicate.definition.attributes = vec![holding_template_field(), holding_template_field()];
        let transport = Rec::new(201, r#"{"data":{"id":"tpl-9","version":1}}"#);
        let port = http(transport.clone());
        let result = run(async move { port.publish_holding_template(&duplicate, "test-template-key-06").await });
        assert!(matches!(result, Err(PeopleError::Invalid(_))));
        assert!(transport.calls().is_empty());
    }

    #[test]
    fn http_preview_and_adopt_holding_template_shape_and_parse() {
        let token = holding_token();
        let body = format!(
            r#"{{"data":{{"previewToken":"{token}","onboardingTasks":["Welcome aboard"],"offboardingTasks":[],"attributes":["Work email"],"message":"Existing values are retained."}}}}"#
        );
        let transport = Rec::new(200, &body);
        let port = http(transport.clone());
        let req = HoldingTemplatePreview {
            template_id: "tpl-1".to_owned(),
            revision: 2,
            reason: "Review Holding template adoption".to_owned(),
        };
        let done = run(async move { port.preview_holding_template(&req, "test-template-key-07").await })
            .expect("template previewed");
        assert_eq!(done.preview_token, token);
        assert_eq!(done.onboarding_tasks, vec!["Welcome aboard"]);
        assert_eq!(done.attributes, vec!["Work email"]);
        let calls = transport.calls();
        assert!(calls[0].0.contains(r#""templateId":"tpl-1""#));
        assert!(calls[0].0.contains(r#""revision":2"#));
        assert!(calls[0].1.ends_with("/api/v1/holdings/acme/people/templates/preview"));
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some("test-template-key-07"));

        let transport = Rec::new(200, &body);
        let port = http(transport.clone());
        let req = HoldingTemplateAdopt {
            template_id: "tpl-1".to_owned(),
            revision: 2,
            reason: "Adopt reviewed Holding template".to_owned(),
            preview_token: token.clone(),
        };
        let done = run(async move { port.adopt_holding_template(&req, "test-template-key-08").await })
            .expect("template adopted");
        assert_eq!(done.preview_token, token);
        let calls = transport.calls();
        assert!(calls[0].0.contains(&format!(r#""previewToken":"{token}""#)));
        assert!(calls[0].1.ends_with("/api/v1/holdings/acme/people/templates/adopt"));
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some("test-template-key-08"));

        let transport = Rec::new(200, &body);
        let port = http(transport.clone());
        let req = HoldingTemplateAdopt {
            template_id: "tpl-1".to_owned(),
            revision: 2,
            reason: "Adopt reviewed Holding template".to_owned(),
            preview_token: "not-a-token".to_owned(),
        };
        let result = run(async move { port.adopt_holding_template(&req, "test-template-key-09").await });
        assert!(matches!(result, Err(PeopleError::Invalid(_))));
        assert!(transport.calls().is_empty());

        let transport = Rec::new(200, &body);
        let port = http(transport.clone());
        let req = HoldingTemplatePreview {
            template_id: "tpl-1".to_owned(),
            revision: 2,
            reason: "no".to_owned(),
        };
        let result = run(async move { port.preview_holding_template(&req, "test-template-key-10").await });
        assert!(matches!(result, Err(PeopleError::Invalid(_))));
        assert!(transport.calls().is_empty());
    }
}

#[cfg(test)]
mod exit_tests {
    use super::tests::{Rec, header, http, run};
    use super::*;
    use std::sync::{Arc, Mutex};

    fn graph_data() -> Value {
        serde_json::json!({
            "canCompensation": true,
            "rows": [{
                "key": "eng-1:role-1",
                "employee": {
                    "id": "eng-1", "personId": "person-1", "name": "Ada Lovelace",
                    "userId": null, "positionId": "pos-1", "levelId": null,
                    "jobTitle": "Engineer", "department": "Engineering",
                    "currency": "THB", "startDate": "2026-01-01", "endDate": null, "version": 2
                },
                "assessment": {"id": "as-1", "cycleId": "cycle-1", "status": "confirmed", "periodStart": "2026-01-01", "periodEnd": "2026-12-31", "version": 3, "createdBy": "hr-1", "reviewedBy": null, "confirmedBy": "hr-2"},
                "roleRef": {"id": "role-1", "version": 1},
                "metrics": {"fit": 90.0, "coverage": 100.0, "conclusion": "meets_role", "criticalGaps": [], "unknown": [], "performance": 4.5, "outperform": true, "targetFit": null, "targetReady": false, "difficulty": 3.0, "responsibility": 4.0},
                "compensation": {"wage": null, "band": null, "basis": null, "basisVersion": null, "metrics": {"monthlyFteMinor": 100000, "compaRatio": 120.0, "missing": null, "marketStatus": "current"}}
            }]
        })
    }

    #[test]
    fn evaluation_graph_parses_metrics_and_compensation() {
        let workspace = evaluation_graph_of(&graph_data()).expect("graph workspace");
        assert!(workspace.can_compensation);
        assert_eq!(workspace.rows.len(), 1);
        let row = &workspace.rows[0];
        assert_eq!(row.name, "Ada Lovelace");
        assert_eq!(row.fit, Some(90.0));
        assert_eq!(row.performance, Some(4.5));
        assert_eq!(row.difficulty, Some(3.0));
        assert_eq!(row.responsibility, Some(4.0));
        assert_eq!(row.coverage, 100.0);
        assert_eq!(row.conclusion, "meets_role");
        assert_eq!(row.compa_ratio, Some(120.0));
        assert_eq!(row.comp_missing, None);
        assert_eq!(row.status.as_deref(), Some("confirmed"));
    }

    #[test]
    fn evaluation_graph_rejects_unknown_metrics_and_bad_coverage() {
        let mut bad = graph_data();
        bad["rows"][0]["metrics"]["conclusion"] = serde_json::json!("invented");
        assert!(evaluation_graph_of(&bad).is_none());
        let mut bad = graph_data();
        bad["rows"][0]["metrics"]["coverage"] = serde_json::json!(101.0);
        assert!(evaluation_graph_of(&bad).is_none());
        let mut bad = graph_data();
        bad["rows"][0]["metrics"].as_object_mut().unwrap().remove("fit");
        let workspace = evaluation_graph_of(&bad).expect("missing fit stays unknown");
        assert_eq!(workspace.rows[0].fit, None);
    }

    #[test]
    fn evaluation_graph_http_loads_holding_scoped_workspace() {
        let body = serde_json::json!({ "data": graph_data() }).to_string();
        let transport = Rec::new(200, &body);
        let port = http(transport.clone());
        let workspace =
            run(async move { port.get_evaluation_graph().await }).expect("graph workspace");
        assert!(workspace.can_compensation);
        assert_eq!(workspace.rows.len(), 1);
        assert_eq!(workspace.rows[0].name, "Ada Lovelace");
        let calls = transport.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0]
            .1
            .ends_with("/api/v1/holdings/acme/people/evaluation"));

        let bad = Rec::new(
            200,
            r#"{"data":{"canCompensation":true,"rows":[{"key":"k"}]}}"#,
        );
        let port = http(bad);
        let result = run(async move { port.get_evaluation_graph().await });
        assert!(matches!(result, Err(PeopleError::Unavailable(_))));
    }

    fn definitions_data(can_compensation: bool, can_configure: bool, new_work: bool) -> Value {
        serde_json::json!({
            "canCompensation": can_compensation,
            "canConfigure": can_configure,
            "canEvidenceFiles": can_compensation,
            "cycleId": "cycle-1",
            "purchase": {"newWork": new_work, "settleExisting": true, "history": true, "revision": "r1"},
            "definitions": [
                {"id": "skill-1", "kind": "skill", "version": 2, "updatedAt": 10, "data": {"name": "Analysis", "category": "professional", "behaviors": ["one", "two", "three", "four", "five"], "confirmed": true}},
                {"id": "role-1", "kind": "role", "version": 1, "updatedAt": 11, "data": {"name": "Engineer role", "positionId": "pos-1", "levelId": "lvl-1", "family": "Engineering", "location": "Bangkok", "requirements": [{"skill": {"id": "skill-1", "version": 2}, "level": 3, "weight": 50.0, "critical": true}], "difficulty": 3, "autonomy": 4, "impact": 4, "responsibility": 4, "description": "Builds reliable systems", "confirmed": true}},
                {"id": "policy-1", "kind": "policy", "version": 1, "updatedAt": 12, "data": {"name": "Annual evaluation", "weights": {"results": 50.0, "quality": 30.0, "collaboration": 20.0}, "fitThreshold": 80.0, "coverageThreshold": 80.0, "outperformThreshold": 4, "marketMaxAgeDays": 365, "maxRaisePercent": 6.0, "compensationRule": "Confirmed band only", "aiEnabled": false, "confirmed": true}},
                {"id": "band-1", "kind": "band", "version": 1, "updatedAt": 13, "data": {"name": "Band seven", "family": "Engineering", "levelId": "lvl-1", "location": "Bangkok", "currency": "THB", "basis": "monthly_fte", "minimumMinor": 4000000, "midpointMinor": 5000000, "maximumMinor": 6000000, "effectiveFrom": "2026-01-01", "effectiveTo": "2026-12-31", "benchmark": {"id": "bench-1", "version": 1}, "confirmed": true}},
                {"id": "bench-1", "kind": "benchmark", "version": 1, "updatedAt": 14, "data": {"name": "Market seven", "family": "Engineering", "levelId": "lvl-1", "location": "Bangkok", "currency": "THB", "source": "Confirmed survey", "observedOn": "2026-01-01", "validUntil": "2026-12-31", "basis": "monthly_fte", "minimumMinor": 4200000, "midpointMinor": 5200000, "maximumMinor": 6200000, "confirmed": true}},
                {"id": "cycle-1", "kind": "cycle", "version": 3, "updatedAt": 15, "data": {"name": "Cycle 2026", "year": 2026, "policy": {"id": "policy-1", "version": 1}, "status": "open", "confirmed": true}}
            ]
        })
    }

    #[test]
    fn evaluation_definitions_permitted_criteria_and_cycles() {
        let workspace = evaluation_definitions_of(&definitions_data(true, true, true))
            .expect("definitions workspace");
        assert!(evaluation_can_view_criteria(&workspace));
        assert!(evaluation_purchase_allows_new_work(&workspace));
        assert_eq!(workspace.definitions.len(), 6);
        assert_eq!(evaluation_criteria_definitions(&workspace).len(), 5);
        assert_eq!(evaluation_cycle_definitions(&workspace).len(), 1);
        let criteria = evaluation_criteria_definitions(&workspace);
        assert!(criteria.iter().any(|item| item.kind == "band"));
        assert!(criteria.iter().any(|item| item.kind == "benchmark"));
        let policy = criteria
            .iter()
            .find(|item| item.kind == "policy")
            .expect("policy criteria");
        match &policy.data {
            EvaluationDefinitionData::Policy(found) => {
                assert_eq!(found.max_raise_percent, Some(6.0));
                assert_eq!(found.compensation_rule.as_deref(), Some("Confirmed band only"));
            }
            _ => panic!("policy kind"),
        }
        let cycles = evaluation_cycle_definitions(&workspace);
        match &cycles[0].data {
            EvaluationDefinitionData::Cycle(found) => {
                assert_eq!(found.year, 2026);
                assert_eq!(found.status, "open");
                assert_eq!(found.policy_id, "policy-1");
            }
            _ => panic!("cycle kind"),
        }
        assert_eq!(workspace.cycle_id.as_deref(), Some("cycle-1"));
    }

    #[test]
    fn evaluation_definitions_forbidden_compensation_and_purchase() {
        let workspace = evaluation_definitions_of(&definitions_data(false, false, false))
            .expect("definitions workspace");
        assert!(!evaluation_can_view_criteria(&workspace));
        assert!(!evaluation_purchase_allows_new_work(&workspace));
        assert!(!workspace.can_compensation);
        assert!(!workspace.can_evidence_files);
        assert_eq!(workspace.definitions.len(), 4);
        let criteria = evaluation_criteria_definitions(&workspace);
        assert_eq!(criteria.len(), 3);
        assert!(!criteria.iter().any(|item| item.kind == "band"));
        assert!(!criteria.iter().any(|item| item.kind == "benchmark"));
        let policy = criteria
            .iter()
            .find(|item| item.kind == "policy")
            .expect("policy criteria");
        match &policy.data {
            EvaluationDefinitionData::Policy(found) => {
                assert_eq!(found.max_raise_percent, None);
                assert_eq!(found.compensation_rule, None);
                assert_eq!(
                    found.weights_results + found.weights_quality + found.weights_collaboration,
                    100.0
                );
            }
            _ => panic!("policy kind"),
        }
        let mut bad = definitions_data(true, true, true);
        bad["definitions"][2]["data"]["weights"]["results"] = serde_json::json!(40.0);
        assert!(evaluation_definitions_of(&bad).is_none());
        let mut bad = definitions_data(true, true, true);
        bad["definitions"][3]["data"]["minimumMinor"] = serde_json::json!(9000000);
        assert!(evaluation_definitions_of(&bad).is_none());
        let mut bad = definitions_data(true, true, true);
        bad["definitions"][5]["data"]["status"] = serde_json::json!("invented");
        assert!(evaluation_definitions_of(&bad).is_none());
        let mut bad = definitions_data(true, true, true);
        bad["definitions"][0]["kind"] = serde_json::json!("invented");
        assert!(evaluation_definitions_of(&bad).is_none());
    }

    #[test]
    fn evaluation_definitions_http_loads_holding_scoped_workspace() {
        let body = serde_json::json!({ "data": definitions_data(true, true, true) }).to_string();
        let transport = Rec::new(200, &body);
        let port = http(transport.clone());
        let workspace = run(async move { port.get_evaluation_definitions().await })
            .expect("definitions workspace");
        assert_eq!(workspace.definitions.len(), 6);
        let calls = transport.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0]
            .1
            .ends_with("/api/v1/holdings/acme/people/evaluation"));
        let bad = Rec::new(200, r#"{"data":{"canCompensation":true,"canConfigure":true,"definitions":[{"id":"x","kind":"invented","version":1,"updatedAt":1,"data":{}}]}}"#);
        let port = http(bad);
        let result = run(async move { port.get_evaluation_definitions().await });
        assert!(matches!(result, Err(PeopleError::Unavailable(_))));
    }

    #[test]
    fn payroll_month_validation_and_parsing() {
        assert!(payroll_month_ok("2026-01"));
        assert!(payroll_month_ok("2026-12"));
        assert!(!payroll_month_ok("2026-00"));
        assert!(!payroll_month_ok("2026-13"));
        assert!(!payroll_month_ok("2026-1"));
        assert!(!payroll_month_ok("26-01"));
        let data = serde_json::json!([{
            "pay_month": "2026-10", "currency": "THB", "run_count": 2, "headcount": 40,
            "gross_minor": 100000, "deductions_minor": 10000, "employer_cost_minor": 5000, "net_minor": 90000
        }]);
        let rows = payroll_months_of(&data).expect("month rows");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].net_minor, 90000);
        let wrapped = serde_json::json!({"rows": [{
            "pay_month": "2026-10", "currency": "USD", "run_count": 1, "headcount": 3,
            "gross_minor": 1, "deductions_minor": 0, "employer_cost_minor": 0, "net_minor": 1
        }]});
        assert_eq!(payroll_months_of(&wrapped).expect("wrapped").len(), 1);
        let mismatched = serde_json::json!([{
            "pay_month": "2026-13", "currency": "THB", "run_count": 1, "headcount": 1,
            "gross_minor": 1, "deductions_minor": 0, "employer_cost_minor": 0, "net_minor": 1
        }]);
        assert!(payroll_months_of(&mismatched).is_none());
    }

    fn access_entry_json() -> Value {
        serde_json::json!({
            "id": "person:person-1", "kind": "person", "label": "Ada Lovelace",
            "email": "ada@example.test", "userId": "user-1", "personId": "person-1",
            "connectionId": null, "externalId": null, "source": "ERPX",
            "status": "active", "account": "ERPX account", "sync": "Local record",
            "accessStatus": "Active ERPX access", "nodes": ["company-1"]
        })
    }

    #[test]
    fn access_metadata_entries_detail_and_compare_parse() {
        let meta = serde_json::json!({
            "tree": [{"id": "company-1", "parentId": null, "kind": "company", "label": "Acme", "source": "ERPX", "status": "active", "childCount": 1}],
            "root": "company-1", "fullDirectory": false, "canManage": true,
            "currentUserId": "user-9",
            "roles": [{"id": "hr_admin", "name": "HR Admin"}],
            "scopeKind": "holding", "scopeNodeId": null
        });
        let metadata = access_metadata_of(&meta).expect("metadata");
        assert_eq!(metadata.root, "company-1");
        assert_eq!(metadata.tree.len(), 1);
        assert_eq!(metadata.roles[0].name, "HR Admin");
        assert!(metadata.can_manage);
        let page = serde_json::json!({"items": [access_entry_json()], "total": 1, "nextCursor": null});
        let page = access_page_of(&page).expect("page");
        assert_eq!(page.items[0].person_id.as_deref(), Some("person-1"));
        assert_eq!(page.items[0].access_status.as_deref(), Some("Active ERPX access"));
        let detail = serde_json::json!({
            "entry": access_entry_json(),
            "assignments": [{"id": "asg-1", "role": "hr_admin", "scope_kind": "holding", "scope_node_id": null, "active": true}],
            "decisions": [{"assignmentId": "asg-1"}], "linked": [],
            "memberships": [{"connectionId": "conn-1", "groupId": "grp-1", "label": "Operators"}],
            "groups": [], "mappings": []
        });
        let detail = access_detail_of(&detail, "person:person-1").expect("detail");
        assert_eq!(detail.assignments[0].role, "hr_admin");
        assert_eq!(detail.memberships[0].label, "Operators");
        assert!(access_detail_of(&detail_json_wrong(), "person:person-1").is_none());
        let compare = access_comparison_of(&serde_json::json!({
            "assignments": [{"id": "asg-1", "role": "hr_admin", "scope_kind": "holding", "scope_node_id": null, "active": true}],
            "decisions": [{"assignmentId": "asg-1"}, {"assignmentId": "asg-1"}]
        })).expect("compare");
        assert_eq!(compare.decision_count, 2);
    }

    #[test]
    fn access_metadata_rejects_foreign_root_and_duplicate_rows() {
        fn meta(tree: Value, root: &str, roles: Value) -> Value {
            serde_json::json!({
                "tree": tree, "root": root, "fullDirectory": false, "canManage": true,
                "currentUserId": "user-9", "roles": roles,
                "scopeKind": "holding", "scopeNodeId": null
            })
        }
        fn node(id: &str) -> Value {
            serde_json::json!({"id": id, "parentId": null, "kind": "company", "label": "Acme", "source": "ERPX", "status": "active", "childCount": 0})
        }
        let role = serde_json::json!({"id": "hr_admin", "name": "HR Admin"});
        let tree = || serde_json::json!([node("company-1")]);
        let roles = || serde_json::json!([role.clone()]);
        assert!(access_metadata_of(&meta(tree(), "company-1", roles())).is_some());
        assert!(access_metadata_of(&meta(tree(), "company-9", roles())).is_none());
        assert!(access_metadata_of(&meta(serde_json::json!([]), "company-1", roles())).is_none());
        assert!(access_metadata_of(&meta(
            serde_json::json!([node("company-1"), node("company-1")]),
            "company-1",
            roles()
        ))
        .is_none());
        assert!(access_metadata_of(&meta(
            tree(),
            "company-1",
            serde_json::json!([role.clone(), role])
        ))
        .is_none());
    }

    #[test]
    fn http_access_entries_pin_query_and_page_scope() {
        fn body(items: Value, total: i64, next: Value) -> String {
            serde_json::json!({"data": {"items": items, "total": total, "nextCursor": next}})
                .to_string()
        }
        fn rejected(items: Value, total: i64, next: Value) {
            let port = http(Rec::new(200, &body(items, total, next)));
            let err = run(port.list_access_entries("company-1", "ada", ""))
                .expect_err("foreign page must fail closed");
            assert_eq!(
                err,
                PeopleError::Unavailable("malformed people access entries".into())
            );
        }
        let mut second = access_entry_json();
        second["id"] = serde_json::json!("person:person-2");
        second["label"] = serde_json::json!("Ada Byron");
        second["email"] = serde_json::json!("byron@example.test");
        let page_body = body(
            serde_json::json!([access_entry_json(), second.clone()]),
            2,
            serde_json::json!(null),
        );
        let rec = Rec::new(200, &page_body);
        let port = http(rec.clone());
        let page =
            run(port.list_access_entries("company-1", "ADA", "")).expect("pinned page");
        assert_eq!(page.items.len(), 2);
        assert!(rec.calls()[0]
            .1
            .ends_with("/people/access/entries?node=company-1&q=ADA"));
        rejected(
            serde_json::json!([second, access_entry_json()]),
            2,
            serde_json::json!(null),
        );
        rejected(serde_json::json!([access_entry_json()]), 0, serde_json::json!(null));
        let mut foreign = access_entry_json();
        foreign["label"] = serde_json::json!("Grace Hopper");
        foreign["email"] = serde_json::json!("grace@example.test");
        rejected(serde_json::json!([foreign]), 1, serde_json::json!(null));
        let mut bare = access_entry_json();
        bare["nodes"] = serde_json::json!([]);
        rejected(serde_json::json!([bare]), 1, serde_json::json!(null));
        rejected(
            serde_json::json!([access_entry_json()]),
            31,
            serde_json::json!(""),
        );
        rejected(
            serde_json::json!([access_entry_json()]),
            31,
            serde_json::json!("cursor-1"),
        );
        let forbidden = r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#;
        let port = http(Rec::new(403, forbidden));
        let err = run(port.list_access_entries("company-1", "", ""))
            .expect_err("denied entries");
        assert_eq!(
            err,
            PeopleError::Forbidden(
                "Your selected role does not grant this permission.".to_owned()
            )
        );
        let port = http(Rec::new(403, forbidden));
        let err = run(port.get_access_metadata()).expect_err("denied metadata");
        assert_eq!(
            err,
            PeopleError::Forbidden(
                "Your selected role does not grant this permission.".to_owned()
            )
        );
        let missing = r#"{"error":{"code":"ACCESS_OBJECT_NOT_FOUND","message":"This object is unavailable in your selected work context."}}"#;
        let port = http(Rec::new(404, missing));
        let err = run(port.list_access_entries("company-9", "", ""))
            .expect_err("missing node");
        assert!(matches!(err, PeopleError::NotFound));
    }

    fn detail_json_wrong() -> Value {
        let mut wrong = serde_json::json!({"entry": access_entry_json(), "assignments": [], "memberships": [], "linked": [], "groups": [], "mappings": []});
        wrong["entry"]["id"] = serde_json::json!("person:other");
        wrong
    }

    fn rel_change(operation: &str) -> RelationshipChange {
        RelationshipChange {
            operation: operation.to_owned(),
            id: None,
            expected_version: 0,
            name: "Partner".to_owned(),
            kind: "independent".to_owned(),
            organization_id: "org-1".to_owned(),
            department_id: None,
            email: "partner@example.test".to_owned(),
            team_id: None,
            sponsor_person_id: None,
            expires_at: None,
            status: "active".to_owned(),
            reason: "Record the contractor relationship".to_owned(),
        }
    }

    fn rel_snapshot_data() -> Value {
        serde_json::json!({
            "canManage": true,
            "subjects": [
                {"id": "iam-subject-1", "name": "Pat Partner", "email": "pat@example.test",
                 "kind": "external", "classification": "external", "userId": null, "personId": null,
                 "departmentId": null, "organizationId": "org-1", "teamId": "team-1",
                 "sponsorPersonId": "person-9", "expiresAt": 9000000, "status": "active",
                 "version": 2, "linkedUserIds": [], "accountSource": null},
                {"id": "employee:person-9", "name": "Ada Lovelace", "email": "ada@example.test",
                 "kind": "internal", "classification": "employee", "userId": "user-9",
                 "personId": "person-9", "departmentId": "dept-1", "organizationId": null,
                 "teamId": null, "sponsorPersonId": null, "expiresAt": null, "status": "active",
                 "version": 0, "linkedUserIds": ["user-9"], "accountSource": "local"}
            ],
            "organizations": [{"id": "org-1", "name": "Partner", "kind": "independent", "version": 1}],
            "teams": [{"id": "team-1", "name": "Crew", "organizationId": "org-1", "departmentId": null, "version": 3}],
            "units": [
                {"id": "dept-1", "name": "Ops", "kind": "department", "branchId": null},
                {"id": "br-1", "name": "BKK", "kind": "branch", "branchId": null}
            ]
        })
    }

    #[test]
    fn relationships_snapshot_matches_native_render() {
        let snap = relationships_snapshot_of(&rel_snapshot_data()).expect("native render");
        assert!(snap.can_manage);
        assert_eq!(snap.subjects.len(), 2);
        let ext = &snap.subjects[0];
        assert_eq!(ext.classification, "external");
        assert_eq!(ext.expires_at, Some(9000000));
        assert_eq!(ext.sponsor_person_id.as_deref(), Some("person-9"));
        assert_eq!(ext.version, 2);
        let emp = &snap.subjects[1];
        assert_eq!(emp.classification, "employee");
        assert_eq!(emp.expires_at, None);
        assert_eq!(snap.organizations[0].kind, "independent");
        assert_eq!(snap.teams[0].department_id, None);
        assert_eq!(snap.teams[0].version, 3);
        assert_eq!(snap.units.len(), 2);
        let mut bad = rel_snapshot_data();
        bad["subjects"][0]["version"] = serde_json::json!(-1);
        assert!(relationships_snapshot_of(&bad).is_none());
        let mut bad = rel_snapshot_data();
        bad.as_object_mut().unwrap().remove("canManage");
        assert!(relationships_snapshot_of(&bad).is_none());
        let mut bad = rel_snapshot_data();
        bad["subjects"][0]["expiresAt"] = serde_json::json!("9000000");
        assert!(relationships_snapshot_of(&bad).is_none());
    }

    #[test]
    fn relationships_organization_identity_pinned() {
        let mut data = rel_snapshot_data();
        data["organizations"][0]["kind"] = serde_json::json!("organization");
        let snap = relationships_snapshot_of(&data).expect("organization kind");
        assert_eq!(snap.organizations[0].kind, "organization");
        for kind in ["company", "", "INDEPENDENT"] {
            let mut bad = rel_snapshot_data();
            bad["organizations"][0]["kind"] = serde_json::json!(kind);
            assert!(relationships_snapshot_of(&bad).is_none());
        }
        let mut bad = rel_snapshot_data();
        bad["organizations"][0]["kind"] = serde_json::json!(null);
        assert!(relationships_snapshot_of(&bad).is_none());
        let mut bad = rel_snapshot_data();
        let dup = bad["organizations"][0].clone();
        bad["organizations"]
            .as_array_mut()
            .unwrap()
            .push(dup);
        assert!(relationships_snapshot_of(&bad).is_none());
        let mut bad = rel_snapshot_data();
        bad["organizations"][0]["version"] = serde_json::json!(-1);
        assert!(relationships_snapshot_of(&bad).is_none());
    }

    #[test]
    fn relationships_unclassified_identity_pinned() {
        let mut data = rel_snapshot_data();
        data["subjects"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "id": "subject-7", "name": "New Account", "email": "new@example.test",
                "kind": "unclassified", "classification": "unclassified", "userId": "user-7",
                "personId": null, "organizationId": null, "teamId": null,
                "sponsorPersonId": null, "expiresAt": null, "status": "active",
                "version": 3, "linkedUserIds": ["user-7"], "accountSource": "local"
            }));
        data["subjects"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "id": "account:0123456789abcdef0123456789abcdef01234567", "name": "Control Account",
                "email": "control@example.test", "kind": "unclassified",
                "classification": "unclassified", "userId": "user-8", "personId": null,
                "organizationId": null, "teamId": null, "sponsorPersonId": null,
                "expiresAt": null, "status": "active", "version": 0,
                "linkedUserIds": ["user-8"], "accountSource": "directory"
            }));
        let snap = relationships_snapshot_of(&data).expect("unclassified render");
        assert_eq!(snap.subjects.len(), 4);
        let subject = &snap.subjects[2];
        assert_eq!(subject.kind, "unclassified");
        assert_eq!(subject.classification, "unclassified");
        assert_eq!(subject.user_id.as_deref(), Some("user-7"));
        assert_eq!(subject.person_id, None);
        assert_eq!(subject.version, 3);
        let account = &snap.subjects[3];
        assert_eq!(account.classification, "unclassified");
        assert_eq!(account.version, 0);
        let mut bad = data.clone();
        bad["subjects"][2]["classification"] = serde_json::json!("employee");
        assert!(relationships_snapshot_of(&bad).is_none());
        let mut bad = data.clone();
        bad["subjects"][2]["kind"] = serde_json::json!("internal");
        assert!(relationships_snapshot_of(&bad).is_none());
        let mut bad = data.clone();
        bad["subjects"][3]["kind"] = serde_json::json!("unknown");
        assert!(relationships_snapshot_of(&bad).is_none());
        let mut bad = data.clone();
        bad["subjects"][3]["classification"] = serde_json::json!("pending");
        assert!(relationships_snapshot_of(&bad).is_none());
        let mut legacy = data.clone();
        legacy["subjects"][2]
            .as_object_mut()
            .unwrap()
            .remove("classification");
        let snap = relationships_snapshot_of(&legacy).expect("kind fallback");
        assert_eq!(snap.subjects[2].classification, "unclassified");
    }

    #[test]
    fn relationship_change_payload_and_guards_match_native() {
        let org = rel_change("organization");
        assert_eq!(
            relationship_change_value(&org),
            serde_json::json!({"operation": "organization", "id": null, "expectedVersion": 0,
                "name": "Partner", "kind": "independent",
                "reason": "Record the contractor relationship"})
        );
        let mut team = rel_change("team");
        team.name = "Crew".to_owned();
        assert_eq!(relationship_change_value(&team)["departmentId"], serde_json::json!(null));
        let mut subject = rel_change("subject");
        subject.team_id = Some(String::new());
        subject.expires_at = Some(9000000);
        let value = relationship_change_value(&subject);
        assert_eq!(value["teamId"], serde_json::json!(null));
        assert_eq!(value["sponsorPersonId"], serde_json::json!(null));
        assert_eq!(value["expiresAt"], serde_json::json!(9000000));
        assert!(check_relationship_change(&org).is_ok());
        assert!(check_relationship_change(&subject).is_ok());
        let mut bad = rel_change("organization");
        bad.operation = "account".to_owned();
        assert!(matches!(check_relationship_change(&bad), Err(PeopleError::Invalid(_))));
        let mut bad = rel_change("organization");
        bad.expected_version = -1;
        assert!(matches!(check_relationship_change(&bad), Err(PeopleError::Invalid(_))));
        let mut bad = rel_change("organization");
        bad.name = "P".to_owned();
        assert!(matches!(check_relationship_change(&bad), Err(PeopleError::Invalid(_))));
        let mut bad = rel_change("organization");
        bad.kind = "internal".to_owned();
        assert!(matches!(check_relationship_change(&bad), Err(PeopleError::Invalid(_))));
        let mut bad = rel_change("team");
        bad.organization_id = String::new();
        assert!(matches!(check_relationship_change(&bad), Err(PeopleError::Invalid(_))));
        let mut bad = rel_change("subject");
        bad.email = "not-an-email".to_owned();
        assert!(matches!(check_relationship_change(&bad), Err(PeopleError::Invalid(_))));
        let mut bad = rel_change("subject");
        bad.status = "invited".to_owned();
        assert!(matches!(check_relationship_change(&bad), Err(PeopleError::Invalid(_))));
        let mut bad = rel_change("subject");
        bad.expires_at = Some(0);
        assert!(matches!(check_relationship_change(&bad), Err(PeopleError::Invalid(_))));
        let mut bad = rel_change("subject");
        bad.reason = "no".to_owned();
        assert!(matches!(check_relationship_change(&bad), Err(PeopleError::Invalid(_))));
    }

    #[test]
    fn relationship_preview_echo_is_pinned() {
        let req = rel_change("organization");
        let token = "3f2504e0-4f89-11d3-9a0c-0305e82c3301";
        let data = |change: Value, token: &str, expires: i64| {
            serde_json::json!({"token": token, "change": change,
                "summary": "organization: Partner", "affected": [], "expiresAt": expires})
        };
        let echo = serde_json::json!({"operation": "organization", "id": null,
            "expectedVersion": 0, "name": "Partner", "kind": "independent",
            "reason": "Record the contractor relationship"});
        let preview = relationship_preview_of(&data(echo.clone(), token, 9000), &req)
            .expect("exact echo");
        assert_eq!(preview.token, token);
        assert_eq!(preview.expires_at, 9000);
        let mut wrong = echo.clone();
        wrong["name"] = serde_json::json!("Other");
        assert!(relationship_preview_of(&data(wrong, token, 9000), &req).is_none());
        let mut wrong = echo.clone();
        wrong["expectedVersion"] = serde_json::json!(1);
        assert!(relationship_preview_of(&data(wrong, token, 9000), &req).is_none());
        let mut wrong = echo;
        wrong["id"] = serde_json::json!("org-9");
        assert!(relationship_preview_of(&data(wrong, token, 9000), &req).is_none());
        let echo = serde_json::json!({"operation": "organization", "id": null,
            "expectedVersion": 0, "name": "Partner", "kind": "independent",
            "reason": "Record the contractor relationship"});
        assert!(relationship_preview_of(&data(echo.clone(), "bad", 9000), &req).is_none());
        assert!(relationship_preview_of(&data(echo.clone(), token, 0), &req).is_none());
        for key in ["kind", "reason"] {
            let mut wrong = echo.clone();
            wrong[key] = serde_json::json!("Other");
            assert!(relationship_preview_of(&data(wrong, token, 9000), &req).is_none());
        }
        let team = rel_change("team");
        let team_echo = serde_json::json!({"operation": "team", "id": null,
            "expectedVersion": 0, "name": "Partner", "organizationId": "org-1",
            "departmentId": null, "reason": "Record the contractor relationship"});
        assert!(relationship_preview_of(&data(team_echo.clone(), token, 9000), &team).is_some());
        for key in ["organizationId", "departmentId"] {
            let mut wrong = team_echo.clone();
            wrong[key] = serde_json::json!("other-1");
            assert!(relationship_preview_of(&data(wrong, token, 9000), &team).is_none());
        }
        let subject = rel_change("subject");
        let subject_echo = serde_json::json!({"operation": "subject", "id": null,
            "expectedVersion": 0, "name": "Partner", "email": "partner@example.test",
            "organizationId": "org-1", "teamId": null, "sponsorPersonId": null,
            "expiresAt": null, "status": "active",
            "reason": "Record the contractor relationship"});
        assert!(
            relationship_preview_of(&data(subject_echo.clone(), token, 9000), &subject).is_some()
        );
        for key in [
            "email",
            "organizationId",
            "teamId",
            "sponsorPersonId",
            "expiresAt",
            "status",
            "reason",
        ] {
            let mut wrong = subject_echo.clone();
            wrong[key] = serde_json::json!("other");
            assert!(relationship_preview_of(&data(wrong, token, 9000), &subject).is_none());
        }
    }

    #[test]
    fn http_relationships_uses_native_routes() {
        let body = serde_json::json!({"data": rel_snapshot_data()}).to_string();
        let rec = Rec::new(200, &body);
        let port = http(rec.clone());
        let snap = run(port.get_relationships()).expect("snapshot");
        assert_eq!(snap.subjects.len(), 2);
        let calls = rec.calls();
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.ends_with("/api/v1/holdings/acme/iam/people-relationships"));
        let req = rel_change("organization");
        let echo = serde_json::json!({"operation": "organization", "id": null,
            "expectedVersion": 0, "name": "Partner", "kind": "independent",
            "reason": "Record the contractor relationship"});
        let body = serde_json::json!({"data": {"token": "3f2504e0-4f89-11d3-9a0c-0305e82c3301",
            "change": echo, "summary": "organization: Partner", "affected": [],
            "expiresAt": 9000}}).to_string();
        let rec = Rec::new(200, &body);
        let port = http(rec.clone());
        let preview = run(port.preview_relationship(&req)).expect("preview");
        assert_eq!(preview.token, "3f2504e0-4f89-11d3-9a0c-0305e82c3301");
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/iam/people-relationships/preview"));
        assert!(calls[0].0.contains("\"change\""));
        let apply = RelationshipApply {
            token: "3f2504e0-4f89-11d3-9a0c-0305e82c3301".to_owned(),
            operation: "organization".to_owned(),
            expected_version: 0,
        };
        let body = r#"{"data":{"id":"iam-organization-1","change":{"operation":"organization"},"version":1}}"#;
        let rec = Rec::new(200, body);
        let port = http(rec.clone());
        let applied = run(port.apply_relationship(&apply, "erpx-v1-abc123")).expect("apply");
        assert_eq!(applied.id, "iam-organization-1");
        assert_eq!(applied.version, 1);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/iam/people-relationships/apply"));
        assert!(calls[0].2.iter().any(|(name, _)| name.eq_ignore_ascii_case("idempotency-key")));
        let body = r#"{"data":{"id":"iam-organization-1","change":{"operation":"organization"},"version":2}}"#;
        let port = http(Rec::new(200, body));
        let err = run(port.apply_relationship(&apply, "erpx-v1-abc123")).expect_err("version must pin");
        assert_eq!(err, PeopleError::Unavailable("malformed relationship result".into()));
        let bad_apply = RelationshipApply { token: "bad".to_owned(), ..apply.clone() };
        let port = http(Rec::new(200, body));
        let err = run(port.apply_relationship(&bad_apply, "erpx-v1-abc123")).expect_err("token must be UUID");
        assert!(matches!(err, PeopleError::Invalid(_)));
        let max_apply = RelationshipApply { expected_version: i64::MAX, ..apply.clone() };
        let port = http(Rec::new(200, body));
        let err = run(port.apply_relationship(&max_apply, "erpx-v1-abc123")).expect_err("version must not overflow");
        assert_eq!(err, PeopleError::Unavailable("malformed relationship result".into()));
    }

    #[test]
    fn http_benefits_bind_company_actor_and_plan_identity() {
        let workspace = |mutate: &dyn Fn(&mut serde_json::Value)| {
            let mut data = serde_json::json!({
                "actorId": "user-1", "canWrite": true, "canReview": true,
                "canManageDocuments": false, "workContext": "a".repeat(64),
                "plans": [{
                    "id": "plan-1", "company_id": "co1", "name": "Health Plus",
                    "provider": "Acme Insurance", "coverage_type": "family", "currency": "THB",
                    "employee_deduction_minor": 50000, "employer_cost_minor": 80000,
                    "effective_from": "2026-01-01", "effective_to": null, "status": "published",
                    "version": 2, "created_by": "user-2", "reviewed_by": null,
                    "created_at": 1000, "updated_at": 2000, "required_eligibility_code": null
                }],
                "windows": [], "dependents": [], "elections": [], "purchase": null
            });
            mutate(&mut data);
            serde_json::json!({"data": data}).to_string()
        };
        let malformed = PeopleError::Unavailable("malformed benefits workspace".into());
        let port = http(Rec::new(200, &workspace(&|_| {})));
        let found = run(port.get_benefits(false)).expect("stamped company workspace");
        assert_eq!(found.plans[0].id, "plan-1");
        let body = workspace(&|data| data["plans"][0]["company_id"] = serde_json::json!("co2"));
        let port = http(Rec::new(200, &body));
        assert_eq!(
            run(port.get_benefits(false)).expect_err("foreign company plan"),
            malformed
        );
        let body = workspace(&|data| data["actorId"] = serde_json::json!("user-2"));
        let port = http(Rec::new(200, &body)).with_context_user("user-1");
        assert_eq!(
            run(port.get_benefits(false)).expect_err("foreign actor workspace"),
            malformed
        );
        let body = workspace(&|data| {
            let mut second = data["plans"][0].clone();
            second["updated_at"] = serde_json::json!(1);
            data["plans"] = serde_json::json!([data["plans"][0].clone(), second]);
        });
        let port = http(Rec::new(200, &body));
        assert_eq!(
            run(port.get_benefits(false)).expect_err("duplicate plan id"),
            malformed
        );
        let election = |mutate: &dyn Fn(&mut serde_json::Value)| {
            let mut row = serde_json::json!({
                "id": "election-1", "company_id": "co1", "person_id": "person-1",
                "engagement_id": "engagement-1", "plan_id": "plan-1",
                "plan_name": "Health Plus", "employee_name": "Ada Lovelace",
                "plan_version": 2, "window_id": "window-1", "window_version": 1,
                "coverage_type": "family", "currency": "THB",
                "employee_deduction_minor": 50000, "employer_cost_minor": 80000,
                "effective_from": "2026-02-01", "effective_to": null, "status": "elected",
                "version": 3, "created_at": 1000, "updated_at": 2000
            });
            mutate(&mut row);
            workspace(&|data| data["elections"] = serde_json::json!([row.clone()]))
        };
        let port = http(Rec::new(200, &election(&|_| {})));
        let found = run(port.get_benefits(false)).expect("stamped company election");
        assert_eq!(found.elections[0].id, "election-1");
        assert_eq!(found.elections[0].employee_name, "Ada Lovelace");
        let body = election(&|row| row["company_id"] = serde_json::json!("co2"));
        let port = http(Rec::new(200, &body));
        assert_eq!(
            run(port.get_benefits(false)).expect_err("foreign company election"),
            malformed
        );
        let body = election(&|row| row["employee_name"] = serde_json::json!("A"));
        let port = http(Rec::new(200, &body));
        assert_eq!(
            run(port.get_benefits(false)).expect_err("short employee name"),
            malformed
        );
        let body = election(&|row| row["plan_name"] = serde_json::json!(" Health Plus"));
        let port = http(Rec::new(200, &body));
        assert_eq!(
            run(port.get_benefits(false)).expect_err("padded plan name"),
            malformed
        );
        let detail = |company: &str| {
            serde_json::json!({"data": {
                "election": {
                    "id": "election-1", "company_id": company, "person_id": "person-1",
                    "engagement_id": "engagement-1", "plan_id": "plan-1", "plan_name": "Health Plus",
                    "employee_name": "Ada Lovelace", "plan_version": 2, "plan_current_version": 2,
                    "plan_status": "published", "window_id": "window-1", "window_version": 1,
                    "coverage_type": "family", "dependent_ids": ["dependent-1"], "currency": "THB",
                    "employee_deduction_minor": 50000, "employer_cost_minor": 80000,
                    "effective_from": "2026-02-01", "effective_to": null, "status": "elected",
                    "created_by": "user-1", "submitted_by": null, "provider_reference": null,
                    "acknowledged_by": null, "released_by": null, "version": 3,
                    "created_at": 1000, "updated_at": 2000
                },
                "history": [], "payroll": null,
                "canReview": true, "canManageDocuments": false, "isOwner": true,
                "actorId": "user-1", "canWrite": true, "workContext": "a".repeat(64),
                "purchase": null
            }}).to_string()
        };
        let port = http(Rec::new(200, &detail("co1")));
        assert_eq!(
            run(port.get_benefit_detail("election-1"))
                .expect("stamped company detail")
                .election
                .id,
            "election-1"
        );
        let port = http(Rec::new(200, &detail("co2")));
        assert_eq!(
            run(port.get_benefit_detail("election-1")).expect_err("foreign company detail"),
            PeopleError::Unavailable("malformed benefit detail".into())
        );
    }

    #[test]
    fn http_get_payslip_pins_snapshot_company() {
        let body = |company: serde_json::Value| {
            serde_json::json!({"data": {
                "id": "payslip-1", "checksum": "cafe1234",
                "snapshot": {
                    "schema": "payroll.payslip.v1", "company": company,
                    "employee": {"name": "Ada Lovelace", "jobTitle": "Engineer"},
                    "run": {
                        "id": "run-1", "revision": 2, "version": 3, "mode": "standard",
                        "periodStart": "2026-01-01", "periodEnd": "2026-01-31",
                        "payDate": "2026-01-31", "currency": "THB", "journalId": "journal-1"
                    },
                    "grossMinor": 100000, "deductionsMinor": 10000, "netMinor": 90000,
                    "result": {}, "statutory": false, "sourceDigest": "digest-1"
                }
            }}).to_string()
        };
        let malformed = PeopleError::Unavailable("malformed payslip detail".into());
        let port = http(Rec::new(
            200,
            &body(serde_json::json!({"id": "co1", "name": "Acme Co"})),
        ));
        assert_eq!(run(port.get_payslip("payslip-1")).expect("stamped company").id, "payslip-1");
        let port = http(Rec::new(
            200,
            &body(serde_json::json!({"id": "co2", "name": "Acme Co"})),
        ));
        assert_eq!(
            run(port.get_payslip("payslip-1")).expect_err("foreign company payslip"),
            malformed
        );
        let port = http(Rec::new(200, &body(serde_json::json!({"name": "Acme Co"}))));
        assert_eq!(
            run(port.get_payslip("payslip-1")).expect_err("unstamped company payslip"),
            malformed
        );
    }

    fn org_review_draft_body(company: &str, state: &str) -> String {
        format!(
            r#"{{"data":{{"draft":{{"id":"draft-1","company_id":"{company}","owner_id":"user-1","state":"{state}","version":2,"definition":{{"items":[],"reason":"Move team","effectiveAt":1,"timezone":"UTC","managers":{{}},"leave":{{}}}},"base_snapshot":{{}},"created_at":1,"updated_at":2}},"requests":[],"recent":[]}}}}"#
        )
    }

    fn org_review_preview_body() -> String {
        r#"{"data":{"staleSources":[],"ready":true,"token":"tok-1","version":2,"diff":[{"key":"person:eng-1","kind":"person","id":"eng-1","label":"Ada","before":"Old","after":"New","affected":["eng-1"],"blockers":[]}],"blockers":[],"legacy":[{"engagementId":"eng-1","id":"case-1","version":3,"status":"draft"}],"affectedPeople":[{"id":"eng-1","name":"Ada","before":{"positionId":"pos-1","branchId":null,"departmentId":"dept-1","levelId":null,"managerPersonId":null},"after":{"positionId":"pos-2","branchId":null,"departmentId":"dept-2","levelId":null,"managerPersonId":null},"direct":true}],"leaveImpact":[{"engagementId":"eng-1","note":"Existing leave remains."}],"policyImpact":{"added":1,"removed":0,"retained":2}}}"#.to_owned()
    }

    fn org_review_rec(replies: Vec<Result<(u16, String), String>>) -> Rec {
        Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            replies: Arc::new(Mutex::new(replies.into_iter().collect())),
        }
    }

    #[test]
    fn org_draft_review_loads_typed_preview_for_stamped_company() {
        let rec = org_review_rec(vec![
            Ok((200, org_review_draft_body("co1", "draft"))),
            Ok((200, org_review_preview_body())),
        ]);
        let port = http(rec.clone());
        let review = run(port.get_org_draft_review("draft-1", "people-org-review:abc123"))
            .expect("review");
        assert_eq!(review.draft.company_id, "co1");
        assert_eq!(review.preview.diff[0].label, "Ada");
        assert_eq!(review.preview.diff[0].before, "Old");
        assert_eq!(review.preview.legacy[0].id, "case-1");
        assert_eq!(review.preview.affected_people[0].after.position_id.as_deref(), Some("pos-2"));
        assert_eq!(review.preview.leave_impact[0].note, "Existing leave remains.");
        assert_eq!(review.preview.policy_impact.added, 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST null");
        assert!(calls[0].1.ends_with("/people/organization/drafts/draft-1/continue"));
        assert!(calls[1].1.ends_with("/people/organization/drafts/draft-1/preview"));
    }

    #[test]
    fn org_draft_review_denies_foreign_submitted_and_malformed_preview() {
        let foreign = http(Rec::new(200, &org_review_draft_body("co2", "draft")));
        assert_eq!(
            run(foreign.get_org_draft_review("draft-1", "people-org-review:abc123"))
                .expect_err("foreign company draft"),
            PeopleError::Unavailable("malformed organization draft".into())
        );
        let submitted_rec = org_review_rec(vec![Ok((200, org_review_draft_body("co1", "submitted")))]);
        let submitted = http(submitted_rec.clone());
        assert_eq!(
            run(submitted.get_org_draft_review("draft-1", "people-org-review:abc123"))
                .expect_err("submitted draft"),
            PeopleError::Invalid("Review requires the current draft.".into())
        );
        assert_eq!(submitted_rec.calls().len(), 1);
        let malformed_preview = org_review_preview_body().replace(r#""policyImpact":{"added":1,"removed":0,"retained":2}"#, r#""policyImpact":null"#);
        let malformed = http(org_review_rec(vec![
            Ok((200, org_review_draft_body("co1", "draft"))),
            Ok((200, malformed_preview)),
        ]));
        assert_eq!(
            run(malformed.get_org_draft_review("draft-1", "people-org-review:abc123"))
                .expect_err("malformed preview"),
            PeopleError::Unavailable("malformed draft preview".into())
        );
    }

    fn org_submit() -> OrgDraftSubmit {
        OrgDraftSubmit {
            id: "draft-1".to_owned(),
            expected_version: 2,
            preview_token: "tok-1".to_owned(),
        }
    }

    #[test]
    fn org_draft_submit_transport_failure_is_unknown_outcome() {
        for reply in [Err("connection dropped".to_owned()), Ok((503, "down".to_owned()))] {
            let rec = org_review_rec(vec![reply]);
            let port = http(rec.clone());
            let err = run(port.submit_org_draft(&org_submit(), "people-org-submit:abc123"))
                .expect_err("submit outcome");
            assert!(
                matches!(&err, PeopleError::Unavailable(message) if message.contains("outcome unknown") && message.contains("same idempotency key")),
                "{err}"
            );
            let calls = rec.calls();
            assert_eq!(calls.len(), 1);
            assert!(calls[0].1.ends_with("/people/organization/drafts/draft-1/submit"), "{}", calls[0].1);
            assert_eq!(header(&calls[0].2, "idempotency-key"), Some("people-org-submit:abc123"));
        }
        let port = http(Rec::new(
            422,
            r#"{"error":{"code":"VALIDATION_FAILED","message":"bad token"}}"#,
        ));
        let err = run(port.submit_org_draft(&org_submit(), "people-org-submit:abc123"))
            .expect_err("definite rejection");
        assert_eq!(err, PeopleError::Invalid("bad token".into()));
        let rec = org_review_rec(vec![Ok((
            409,
            r#"{"error":{"code":"ORGANIZATION_DRAFT_CHANGED","message":"Reload the latest draft."}}"#.to_owned(),
        ))]);
        let port = http(rec.clone());
        let err = run(port.submit_org_draft(&org_submit(), "people-org-submit:abc123"))
            .expect_err("definite conflict");
        assert_eq!(err, PeopleError::Invalid("Reload the latest draft.".into()));
        assert_eq!(rec.calls().len(), 1);
        let rec = org_review_rec(vec![Ok((
            403,
            r#"{"error":{"code":"PACKAGE_REQUIRED","message":"This work requires its purchased capability."}}"#.to_owned(),
        ))]);
        let port = http(rec.clone());
        let err = run(port.submit_org_draft(&org_submit(), "people-org-submit:abc123"))
            .expect_err("definite package");
        assert_eq!(
            err,
            PeopleError::Forbidden("This work requires its purchased capability.".into())
        );
        assert_eq!(rec.calls().len(), 1);
    }

    #[test]
    fn org_draft_submit_ack_readback_failure_is_unknown_outcome() {
        for body in [
            "not-an-envelope",
            r#"{"data":{"id":"draft-2","state":"submitted","version":3}}"#,
            r#"{"data":{"id":"draft-1","state":"draft","version":3}}"#,
            r#"{"data":{"id":"draft-1","state":"submitted","version":2}}"#,
        ] {
            let rec = Rec::new(200, body);
            let port = http(rec.clone());
            let err = run(port.submit_org_draft(&org_submit(), "people-org-submit:abc123"))
                .expect_err("ack readback failure");
            assert!(
                matches!(&err, PeopleError::Unavailable(message) if message.contains("outcome unknown") && message.contains("same idempotency key")),
                "{body}: {err}"
            );
            assert_eq!(rec.calls().len(), 1, "{body}");
            assert_eq!(
                header(&rec.calls()[0].2, "idempotency-key"),
                Some("people-org-submit:abc123"),
                "{body}"
            );
        }
    }
}

use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::wire::{error_code, error_message, escape, valid_command_key};
use erpx_client::{Context, Transport, TransportResponse};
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

#[derive(Clone, Debug, PartialEq)]
pub struct OrgDraftPreview {
    pub stale_sources: Vec<String>,
    pub ready: bool,
    pub token: String,
    pub version: i64,
    pub diff: Value,
    pub blockers: Vec<String>,
    pub legacy: Value,
    pub affected_people: Value,
    pub leave_impact: Value,
    pub policy_impact: Value,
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
pub enum PeopleError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for PeopleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PeopleError::Unauthorized => write!(f, "unauthorized"),
            PeopleError::NotFound => write!(f, "not found"),
            PeopleError::Unavailable(message) => write!(f, "unavailable: {message}"),
            PeopleError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for PeopleError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, PeopleError>> + Send + 'a>>;

pub trait PeoplePort: Send + Sync {
    fn list_people<'a>(&'a self) -> Fut<'a, PersonPage>;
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

pub struct HttpPeoplePort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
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
        out.retain(|(name, _)| {
            !extra
                .iter()
                .any(|(seen, _)| seen.eq_ignore_ascii_case(name))
        });
        out.extend(extra.iter().cloned());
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

    fn post(
        &self,
        suffix: &str,
        body: &str,
        key: Option<&str>,
    ) -> Result<TransportResponse, PeopleError> {
        if self.slug.is_empty() {
            return Err(PeopleError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("content-type")
                && !name.eq_ignore_ascii_case("idempotency-key")
        });
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        if let Some(key) = key {
            if !key_ok(key) {
                return Err(PeopleError::Invalid(
                    "Use a valid Idempotency-Key for this action.".into(),
                ));
            }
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
                status, message, ..
            } => match status {
                401 | 403 => PeopleError::Unauthorized,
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
    Some(Person {
        id,
        name: if legal.is_empty() { preferred } else { legal },
        email: opt_str(row, "email")?,
        job_title: opt_str(row, "job_title")?,
        branch: opt_str(row, "branch_id")?,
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
    Some(OrgDraft {
        id: id_of(row)?,
        company_id: req_str(row, "company_id")?,
        owner_id: req_str(row, "owner_id")?,
        state: req_str(row, "state")?,
        version: row.get("version")?.as_i64()?,
        definition: org_definition_of(row.get("definition")?)?,
        base_snapshot: row.get("base_snapshot").cloned().unwrap_or(Value::Null),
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
        if tab.is_empty() || tab.len() > 40 {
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
                if let Some(seen) = person.get("engagement_id").and_then(Value::as_str) {
                    if seen != engagement_id {
                        return None;
                    }
                }
                if let Some(seen) = person.get("id").and_then(Value::as_str) {
                    if seen != person_id {
                        return None;
                    }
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
        Some(Value::Array(rows)) => rows.iter().map(leave_item_of).collect(),
        _ => None,
    }
}

fn leave_item_of(row: &Value) -> Option<LeaveItem> {
    let start = req_str(row, "start_date")?;
    if !valid_date(&start) {
        return None;
    }
    let state = req_str(row, "state")?;
    if id_of(row).is_none() || state.trim().is_empty() {
        return None;
    }
    Some(LeaveItem {
        id: id_of(row)?,
        number: req_str(row, "number").unwrap_or_default(),
        start_date: start,
        end_date: opt_text_of(row, "end_date")?,
        units: opt_num(row, "calculated_units")?,
        days: row.get("days")?.as_i64()?,
        state,
        leave_type_name: opt_text_of(row, "leave_type_name")?,
        version: row.get("version").and_then(Value::as_i64).unwrap_or(0),
    })
}

fn leave_summary_of(data: &Value) -> Option<LeaveSummary> {
    let balances_value = data.get("balances")?.as_array()?;
    let mut balances = Vec::new();
    for row in balances_value {
        let kind = row.get("type")?;
        let id = id_of(kind)?;
        let name = req_str(kind, "name")?;
        if name.trim().is_empty() {
            return None;
        }
        balances.push(LeaveBalance {
            id,
            code: req_str(kind, "code")?,
            name,
            tracked: kind.get("tracked")?.as_bool()?,
            available: num_of(row, "available")?,
            reserved: num_of(row, "reserved")?,
            used: num_of(row, "used")?,
            accrued: num_of(row, "accrued")?,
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
        units: opt_num(data, "calculated_units")?,
        days: data.get("days")?.as_i64()?,
        state,
        cancellation_state: opt_text_of(data, "cancellation_state")?,
        decision_note: opt_text_of(data, "decision_note")?,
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
    let mut permitted_actions = Vec::new();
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

fn payslip_detail_of(data: &Value, want_id: &str) -> Option<PayslipDetail> {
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
    Some(BenefitElection {
        id: id_of(row)?,
        person_id: word_of(row, "person_id")?,
        engagement_id: word_of(row, "engagement_id")?,
        plan_id: word_of(row, "plan_id")?,
        plan_name: word_of(row, "plan_name")?,
        employee_name: word_of(row, "employee_name")?,
        plan_version: version_of(row, "plan_version")?,
        window_id: word_of(row, "window_id")?,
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

fn benefit_workspace_of(data: &Value) -> Option<BenefitWorkspace> {
    let work_context = req_str(data, "workContext")?;
    if !work_context_ok(&work_context) {
        return None;
    }
    Some(BenefitWorkspace {
        actor_id: word_of(data, "actorId")?,
        can_write: bool_of(data, "canWrite")?,
        can_review: bool_of(data, "canReview")?,
        can_manage_documents: bool_of(data, "canManageDocuments")?,
        work_context,
        plans: benefit_rows(data, "plans", 500, benefit_plan_of)?,
        windows: benefit_rows(data, "windows", 500, benefit_window_of)?,
        dependents: benefit_rows(data, "dependents", 200, benefit_dependent_of)?,
        elections: benefit_rows(data, "elections", 1_000, benefit_election_of)?,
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

fn benefit_detail_of(data: &Value, want_id: &str) -> Option<BenefitDetail> {
    let election = benefit_detail_election_of(data.get("election")?)?;
    if election.id != want_id {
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
        Some(raw) if raw.is_object() => Some(benefit_payroll_of(raw, want_id)?),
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
        actor_id: word_of(data, "actorId")?,
        can_write: bool_of(data, "canWrite")?,
        work_context,
        purchase: benefit_purchase_of(data)?,
    })
}

fn check_org_move_input(req: &OrgMoveInput) -> Result<(), PeopleError> {
    if !org_id_ok(&req.position_id) {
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
    if !org_id_ok(&req.target_id) {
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
        if !org_id_ok(&item.engagement_id) || seen.contains(&item.engagement_id.as_str()) {
            return Err(PeopleError::Invalid(
                "Review the manager assignments for this move.".into(),
            ));
        }
        if let Some(manager) = &item.manager_person_id {
            if !org_id_ok(manager) {
                return Err(PeopleError::Invalid(
                    "Review the manager assignments for this move.".into(),
                ));
            }
        }
        seen.push(&item.engagement_id);
    }
    if let Some(Some(reports_to)) = &req.reports_to_position_id {
        if !org_id_ok(reports_to) {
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
    Some(RosterData {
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
            let fallback = if kind == "internal" {
                "employee".to_owned()
            } else {
                kind.clone()
            };
            let classification = match opt_str(row, "classification") {
                Some(value) if !value.is_empty() => value,
                _ => fallback,
            };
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
    if organizations.iter().any(|row| row.version < 0)
        || teams.iter().any(|row| row.version < 0)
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
    let want_id = req
        .id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if !valid_preview_token(&token)
        || summary.trim().is_empty()
        || expires_at < 1
        || req_str(change, "operation")? != req.operation
        || req_str(change, "name")? != req.name.trim()
        || change.get("expectedVersion")?.as_i64()? != req.expected_version
        || opt_id_of(change, "id")? != want_id.map(str::to_owned)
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

fn hire_workspace_of(data: &Value, want_id: &str) -> Option<HireWorkspace> {
    let company_id = req_str(data, "companyId")?;
    if !record_id_ok(&company_id) {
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
    if receipt.is_some() && can_consume {
        return None;
    }
    let can_create_pay_group = match data.get("canCreatePayGroup") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(value)) => Some(*value),
        Some(_) => return None,
    };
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

impl<T: Transport + Send + Sync> PeoplePort for HttpPeoplePort<T> {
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
            let entry =
                run_of(raw).ok_or_else(|| PeopleError::Unavailable("malformed run".into()))?;
            if entry.id != id {
                return Err(PeopleError::Unavailable("run id mismatch".into()));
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
            let created = LeaveCreated {
                id: req_str(&data, "id").unwrap_or_default(),
                state: req_str(&data, "state").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
            };
            if created.id.trim().is_empty()
                || created.state.trim().is_empty()
                || created.version < 1
            {
                return Err(PeopleError::Unavailable("malformed leave result".into()));
            }
            Ok(created)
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
            if opt_text_of(&data, "cancellationState").is_none() {
                return Err(PeopleError::Unavailable("malformed cancel result".into()));
            }
            let cancelled = LeaveCancelled {
                id: req_str(&data, "id").unwrap_or_default(),
                state: req_str(&data, "state").unwrap_or_default(),
                cancellation_state: opt_text_of(&data, "cancellationState").flatten(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
            };
            if cancelled.id != req.id
                || cancelled.state.trim().is_empty()
                || cancelled.version != req.expected_version + 1
            {
                return Err(PeopleError::Unavailable("malformed cancel result".into()));
            }
            Ok(cancelled)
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
            let cancellation_state = match opt_text_of(&data, "cancellationState") {
                Some(value) => value,
                None => {
                    return Err(PeopleError::Unavailable("malformed decision result".into()));
                }
            };
            let commanded = LeaveCommanded {
                id: req_str(&data, "id").unwrap_or_default(),
                state: req_str(&data, "state").unwrap_or_default(),
                cancellation_state,
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
            };
            if commanded.id != req.id
                || commanded.state.trim().is_empty()
                || commanded.version != req.expected_version + 1
            {
                return Err(PeopleError::Unavailable("malformed decision result".into()));
            }
            Ok(commanded)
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
            payslip_detail_of(&data, id)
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
            benefit_workspace_of(&data)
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
            benefit_detail_of(&data, id)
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
            let texts = |field: &str| -> Option<Vec<String>> {
                match data.get(field) {
                    None | Some(Value::Null) => Some(Vec::new()),
                    Some(Value::Array(items)) => items
                        .iter()
                        .map(|v| v.as_str().map(str::to_owned))
                        .collect(),
                    _ => None,
                }
            };
            let preview = OrgDraftPreview {
                stale_sources: texts("staleSources")
                    .ok_or_else(|| PeopleError::Unavailable("malformed draft preview".into()))?,
                ready: data
                    .get("ready")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| PeopleError::Unavailable("malformed draft preview".into()))?,
                token: req_str(&data, "token")
                    .ok_or_else(|| PeopleError::Unavailable("malformed draft preview".into()))?,
                version: data
                    .get("version")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| PeopleError::Unavailable("malformed draft preview".into()))?,
                diff: data.get("diff").cloned().unwrap_or(Value::Null),
                blockers: texts("blockers")
                    .ok_or_else(|| PeopleError::Unavailable("malformed draft preview".into()))?,
                legacy: data.get("legacy").cloned().unwrap_or(Value::Null),
                affected_people: data.get("affectedPeople").cloned().unwrap_or(Value::Null),
                leave_impact: data.get("leaveImpact").cloned().unwrap_or(Value::Null),
                policy_impact: data.get("policyImpact").cloned().unwrap_or(Value::Null),
            };
            if preview.version != req.expected_version
                || preview.token.is_empty()
                || preview.ready != preview.blockers.is_empty()
            {
                return Err(PeopleError::Unavailable("malformed draft preview".into()));
            }
            Ok(preview)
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
            let reply = self.post(&suffix, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let submitted = OrgDraftSubmitted {
                id: req_str(&data, "id").unwrap_or_default(),
                version: data.get("version").and_then(Value::as_i64).unwrap_or(0),
                state: req_str(&data, "state").unwrap_or_default(),
            };
            if submitted.id != req.id
                || submitted.state != "submitted"
                || submitted.version != req.expected_version + 1
            {
                return Err(PeopleError::Unavailable(
                    "malformed draft submit result".into(),
                ));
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
            roster_data_of(&data).ok_or_else(|| PeopleError::Unavailable("malformed roster".into()))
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
                || applied.version != req.expected_version + 1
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
            hire_workspace_of(&data, id)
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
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
        replies: Arc<Mutex<VecDeque<Result<(u16, String), String>>>>,
    }

    impl Rec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                replies: Arc::new(Mutex::new(
                    vec![Ok((status, body.to_owned()))].into_iter().collect(),
                )),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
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

    fn http(transport: Rec) -> HttpPeoplePort<Rec> {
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

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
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
        assert!(matches!(err, PeopleError::Unauthorized));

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
        assert!(matches!(err, PeopleError::Unauthorized));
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
}

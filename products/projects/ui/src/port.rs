use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::legal_wire::scoped_headers;
use erpx_client::wire::{
    command_key, data_envelope, error_code, error_message, escape, valid_command_key,
};
use erpx_client::{Context, ContextIdentity, Transport, TransportResponse};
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
pub struct ProjectAccess {
    pub is_owner: bool,
    pub can_write: bool,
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
    pub parent_milestone_id: Option<String>,
    pub ordinal_position: i64,
    pub depends_on_ids: Vec<String>,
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
pub struct GraphTask {
    pub id: String,
    pub title: String,
    pub state: String,
    pub version: i64,
    pub assignee_user_id: String,
    pub milestone_id: Option<String>,
    pub binding_version: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphActual {
    pub id: String,
    pub milestone_id: String,
    pub source_kind: String,
    pub source_id: String,
    pub source_version: i64,
    pub minutes: Option<i64>,
    pub amount_minor: Option<i64>,
    pub currency: Option<String>,
    pub user_id: Option<String>,
    pub current_source_version: i64,
    pub source_state: String,
    pub journal_status: Option<String>,
    pub journal_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphPackage {
    pub milestone: Milestone,
    pub wbs: String,
    pub depth: i64,
    pub tasks: Vec<GraphTask>,
    pub approved_minutes: i64,
    pub cost_by_currency: Vec<(String, i64)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphEdge {
    pub from: String,
    pub to: String,
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphTotals {
    pub approved_minutes: i64,
    pub cost_by_currency: Vec<(String, i64)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectGraph {
    pub project: Project,
    pub packages: Vec<GraphPackage>,
    pub tasks: Vec<GraphTask>,
    pub actuals: Vec<GraphActual>,
    pub edges: Vec<GraphEdge>,
    pub unassigned_tasks: Vec<GraphTask>,
    pub can_read_costs: bool,
    pub is_project_owner: bool,
    pub totals: GraphTotals,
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
pub struct MilestonePlacement {
    pub parent_milestone_id: Option<String>,
    pub parent_supplied: bool,
    pub ordinal_position: Option<i64>,
    pub depends_on_milestone_ids: Option<Vec<String>>,
}

impl MilestonePlacement {
    pub fn keep() -> Self {
        Self {
            parent_milestone_id: None,
            parent_supplied: false,
            ordinal_position: None,
            depends_on_milestone_ids: None,
        }
    }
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
    pub journal_status: String,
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
pub struct ProjectTask {
    pub id: String,
    pub title: String,
    pub description: String,
    pub creator_user_id: String,
    pub assignee_user_id: String,
    pub due_at: Option<i64>,
    pub project_id: Option<String>,
    pub state: String,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectTaskPage {
    pub items: Vec<ProjectTask>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateProjectTask {
    pub project_id: String,
    pub title: String,
    pub description: String,
    pub assignee_user_id: String,
    pub due_at: Option<String>,
    pub start_approvers: Vec<String>,
    pub completion_approvers: Vec<String>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateProjectTaskReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskCreationPersonOption {
    pub user_id: String,
    pub legal_name: String,
    pub department_id: Option<String>,
    pub level_id: Option<String>,
    pub level_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskCreationLevelOption {
    pub id: String,
    pub name: String,
    pub rank: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskCreationDepartmentOption {
    pub id: String,
    pub display_name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskCreationOptions {
    pub people: Vec<TaskCreationPersonOption>,
    pub levels: Vec<TaskCreationLevelOption>,
    pub departments: Vec<TaskCreationDepartmentOption>,
}

impl TaskCreationOptions {
    pub fn is_empty(&self) -> bool {
        self.people.is_empty() && self.levels.is_empty() && self.departments.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskCreationWorkspace {
    pub project: Project,
    pub can_create: bool,
    pub reason: Option<String>,
    pub options: TaskCreationOptions,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectTaskApprovalDecision {
    pub action: String,
    pub actor_user_id: String,
    pub actor_name: Option<String>,
    pub reason: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectTaskApprovalStep {
    pub id: String,
    pub ordinal: i64,
    pub approver_user_id: String,
    pub approver_name: Option<String>,
    pub authority: String,
    pub state: String,
    pub required_role: Option<String>,
    pub stage: Option<String>,
    pub route_snapshot_json: Option<String>,
    pub decided_at: Option<i64>,
    pub decision: Option<ProjectTaskApprovalDecision>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectTaskDelegation {
    pub id: String,
    pub delegate_user_id: String,
    pub expires_at: i64,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectTaskDetail {
    pub task: ProjectTask,
    pub permitted_actions: Vec<String>,
    pub blocked_reason: Option<String>,
    pub can_decide: bool,
    pub approval_state: String,
    pub approval_phase: Option<String>,
    pub approval_blocked_reason: Option<String>,
    pub approval_steps: Vec<ProjectTaskApprovalStep>,
    pub has_start_approvers: bool,
    pub has_completion_approvers: bool,
    pub start_approvers: Vec<String>,
    pub completion_approvers: Vec<String>,
    pub active_delegation: Option<ProjectTaskDelegation>,
    pub options: TaskCreationOptions,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviseProjectTask {
    pub task_id: String,
    pub project_id: String,
    pub title: String,
    pub description: String,
    pub assignee_user_id: String,
    pub due_at: Option<String>,
    pub start_approvers: Vec<String>,
    pub completion_approvers: Vec<String>,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateProjectTask {
    pub task_id: String,
    pub project_id: String,
    pub title: String,
    pub description: String,
    pub assignee_user_id: String,
    pub due_at: Option<String>,
    pub start_approvers: Vec<String>,
    pub completion_approvers: Vec<String>,
    pub expected_version: i64,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransitionProjectTask {
    pub task_id: String,
    pub action: String,
    pub expected_version: i64,
    pub note: String,
    pub attachment_set_id: Option<String>,
    pub from_state: String,
    pub has_start_approvers: bool,
    pub has_completion_approvers: bool,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DelegateProjectTask {
    pub task_id: String,
    pub delegate_user_id: String,
    pub expires_at: String,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RevokeProjectTaskDelegation {
    pub task_id: String,
    pub delegation_id: String,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectTaskReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandoffView {
    pub id: String,
    pub project_id: String,
    pub source_project_version: i64,
    pub recipient_id: String,
    pub status: String,
    pub version: i64,
    pub snapshot_sha256: String,
    pub evidence: String,
    pub prepared_by: String,
    pub prepared_at: i64,
    pub decided_by: String,
    pub decided_at: Option<i64>,
    pub decision_reason: String,
    pub approved_minutes: i64,
    pub can_read_costs: bool,
    pub is_project_owner: bool,
    pub is_recipient: bool,
    pub is_preparer: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandoffPage {
    pub items: Vec<HandoffView>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrepareHandoff {
    pub project_id: String,
    pub expected_version: i64,
    pub recipient_id: String,
    pub evidence: String,
    pub reason: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecideHandoff {
    pub project_id: String,
    pub handoff_id: String,
    pub handoff_version: i64,
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandoffReceipt {
    pub id: String,
    pub version: i64,
    pub state: String,
    pub handoff_id: String,
    pub snapshot_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssignTask {
    pub project_id: String,
    pub expected_version: i64,
    pub task_id: String,
    pub task_version: i64,
    pub milestone_id: String,
    pub milestone_version: i64,
    pub binding_version: i64,
    pub reason: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnassignTask {
    pub project_id: String,
    pub expected_version: i64,
    pub task_id: String,
    pub task_version: i64,
    pub binding_version: i64,
    pub reason: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkActual {
    pub project_id: String,
    pub expected_version: i64,
    pub milestone_id: String,
    pub milestone_version: i64,
    pub source_kind: String,
    pub source_id: String,
    pub source_version: i64,
    pub reason: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructureReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub task_id: Option<String>,
    pub binding_version: Option<i64>,
    pub actual_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentLink {
    pub id: String,
    pub source_id: Option<String>,
    pub filename: String,
    pub media_type: String,
    pub bytes: Option<i64>,
    pub source_state: Option<String>,
    pub link_state: String,
    pub caption: Option<String>,
    pub preview_available: bool,
    pub created_at: i64,
    pub expires_at: i64,
    pub bound_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentSet {
    pub id: String,
    pub target_type: String,
    pub target_id: String,
    pub component_kind: String,
    pub component_ref: Option<String>,
    pub purpose_key: String,
    pub expected_target_version: i64,
    pub policy_version: i64,
    pub classification: String,
    pub required_count: i64,
    pub max_files: i64,
    pub state: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub links: Vec<AttachmentLink>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentSetPage {
    pub items: Vec<AttachmentSet>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindAttachment {
    pub set_id: String,
    pub expected_target_version: i64,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub owner_version: i64,
    pub attachment_set_id: String,
    pub attachment_link_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateAttachmentSet {
    pub target_type: String,
    pub target_id: String,
    pub component_kind: String,
    pub component_ref: Option<String>,
    pub purpose_key: String,
    pub expected_target_version: i64,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReserveAttachmentFile {
    pub set_id: String,
    pub filename: String,
    pub media_type: String,
    pub bytes: i64,
    pub caption: Option<String>,
    pub supersedes_link_id: Option<String>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReserveReceipt {
    pub upload_id: String,
    pub link_id: String,
    pub upload_url: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompleteAttachmentUpload {
    pub upload_id: String,
    pub media_type: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompleteReceipt {
    pub upload_id: String,
    pub link_id: String,
    pub set_id: String,
    pub source_id: String,
    pub state: String,
    pub status: String,
    pub scan_attempts: i64,
    pub replay: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadStatus {
    pub upload_id: String,
    pub link_id: String,
    pub set_id: String,
    pub source_id: Option<String>,
    pub source_state: Option<String>,
    pub link_state: String,
    pub status: String,
    pub scan_attempts: i64,
    pub bindable: bool,
    pub scanned_at: Option<i64>,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentLinkStatus {
    pub link_id: String,
    pub set_id: String,
    pub source_id: Option<String>,
    pub source_state: Option<String>,
    pub link_state: String,
    pub scan_attempts: i64,
    pub scan_last_result: Option<String>,
    pub scan_last_error: Option<String>,
    pub scan_signature: Option<String>,
    pub scan_definition_updated_at: Option<i64>,
    pub scan_scanned_at: Option<i64>,
    pub preview_available: bool,
    pub bindable: bool,
    pub expires_at: i64,
    pub bound_at: Option<i64>,
    pub withdrawn_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerAccount {
    pub id: String,
    pub name: String,
    pub email: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerAccountsPage {
    pub company_id: String,
    pub items: Vec<WorkerAccount>,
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
pub struct WorkerPeoplePage {
    pub company_id: String,
    pub items: Vec<WorkerPersonOption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerBranch {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerDepartment {
    pub id: String,
    pub branch_id: Option<String>,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerLevel {
    pub id: String,
    pub name: String,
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
pub struct WorkerManager {
    pub id: String,
    pub name: String,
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
pub struct WorkerPlacementRef {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub effective_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerStartupView {
    pub company_id: String,
    pub available: bool,
    pub schema_available: bool,
    pub context_key: Option<String>,
    pub account: Option<WorkerAccount>,
    pub person: Option<WorkerPersonRef>,
    pub engagement: Option<WorkerEngagement>,
    pub placement: Option<WorkerPlacementRef>,
    pub readiness: String,
    pub can_prepare: bool,
    pub can_link: bool,
    pub can_preview_placement: bool,
    pub can_submit_placement: bool,
    pub can_cancel_placement: bool,
    pub branches: Vec<WorkerBranch>,
    pub departments: Vec<WorkerDepartment>,
    pub levels: Vec<WorkerLevel>,
    pub positions: Vec<WorkerPosition>,
    pub managers: Vec<WorkerManager>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkerSelection {
    pub account_id: Option<String>,
    pub person_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerProfile {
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
pub struct PrepareWorker {
    pub mode: String,
    pub account_id: String,
    pub person_id: Option<String>,
    pub expected_version: i64,
    pub expected_engagement_version: Option<i64>,
    pub context_key: String,
    pub reason: Option<String>,
    pub input: Option<WorkerProfile>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrepareWorkerReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerPlacement {
    pub position_id: String,
    pub manager_person_id: Option<String>,
    pub effective_at: i64,
    pub timezone: Option<String>,
    pub reason: String,
    pub expected_version: i64,
    pub context_key: String,
    pub token: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlacementPreview {
    pub token: String,
    pub ready: bool,
    pub blockers: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlacementReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CancelWorkerReceipt {
    pub id: String,
    pub status: String,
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

#[cfg(not(target_arch = "wasm32"))]
pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, ProjectsError>> + Send + 'a>>;
#[cfg(target_arch = "wasm32")]
pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, ProjectsError>> + 'a>>;

#[derive(Clone, PartialEq, Eq)]
pub struct BinaryResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl fmt::Debug for BinaryResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BinaryResponse")
            .field("status", &self.status)
            .field("headers_len", &self.headers.len())
            .field("body_len", &self.body.len())
            .finish()
    }
}

pub trait BytesTransport: Send + Sync {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<TransportResponse, String>;

    fn get_bytes(
        &self,
        _url: &str,
        _headers: &[(String, String)],
    ) -> Result<BinaryResponse, String> {
        Err("attachment download is unavailable".to_owned())
    }

    fn save_bytes(&self, _name: &str, _body: &[u8]) -> Result<(), String> {
        Err("attachment download is unavailable".to_owned())
    }

    fn download_available(&self) -> bool {
        false
    }
}

pub fn filter_projects(items: &[Project], query: &str) -> Vec<Project> {
    let want = js_trim(query).to_lowercase();
    if want.is_empty() {
        return items.to_vec();
    }
    items
        .iter()
        .filter(|project| {
            [
                project.id.as_str(),
                project.title.as_str(),
                project.description.as_str(),
                project.owner.as_str(),
                project.state.as_str(),
            ]
            .iter()
            .any(|value| value.to_lowercase().contains(&want))
        })
        .cloned()
        .collect()
}

pub trait ProjectsPort: Send + Sync {
    fn list_projects<'a>(&'a self) -> Fut<'a, ProjectPage>;
    fn search_projects<'a>(&'a self, query: &'a str) -> Fut<'a, ProjectPage> {
        Box::pin(async move {
            let want = js_trim(query);
            if want.chars().count() > 200 || want.chars().any(char::is_control) {
                return Err(ProjectsError::Invalid(
                    "Review the project search.".to_owned(),
                ));
            }
            let page = self.list_projects().await?;
            Ok(ProjectPage {
                items: filter_projects(&page.items, want),
            })
        })
    }
    fn scope_stamp(&self) -> String {
        String::new()
    }
    fn get_project<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Project>>;
    fn project_access<'a>(&'a self, _project_id: &'a str) -> Fut<'a, ProjectAccess> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "project access is unavailable".to_owned(),
            ))
        })
    }
    fn list_milestones<'a>(&'a self, project_id: &'a str) -> Fut<'a, MilestonePage>;
    fn get_wbs<'a>(&'a self, project_id: &'a str) -> Fut<'a, Option<Wbs>>;
    fn get_project_graph<'a>(&'a self, _project_id: &'a str) -> Fut<'a, Option<ProjectGraph>> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "project graph is unavailable".to_owned(),
            ))
        })
    }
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
    fn create_milestone<'a>(&'a self, _input: &'a CreateMilestone) -> Fut<'a, CreateReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "milestone create is unavailable".to_owned(),
            ))
        })
    }
    fn revise_milestone<'a>(&'a self, _input: &'a ReviseMilestone) -> Fut<'a, ReviseReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "milestone revise is unavailable".to_owned(),
            ))
        })
    }
    fn create_milestone_placed<'a>(
        &'a self,
        _input: &'a CreateMilestone,
        _placement: &'a MilestonePlacement,
    ) -> Fut<'a, CreateReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "milestone create is unavailable".to_owned(),
            ))
        })
    }
    fn revise_milestone_placed<'a>(
        &'a self,
        _input: &'a ReviseMilestone,
        _placement: &'a MilestonePlacement,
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
    fn list_cost_allocations<'a>(&'a self, _project_id: &'a str) -> Fut<'a, CostAllocationPage> {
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
    fn decide_work_log<'a>(&'a self, _input: &'a DecideWorkLog) -> Fut<'a, DecideReceipt> {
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
    fn create_cost_allocation<'a>(&'a self, _input: &'a CreateCost) -> Fut<'a, CreateCostReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "cost allocation create is unavailable".to_owned(),
            ))
        })
    }
    fn list_project_tasks<'a>(&'a self, _project_id: &'a str) -> Fut<'a, ProjectTaskPage> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "project task list is unavailable".to_owned(),
            ))
        })
    }
    fn create_project_task<'a>(
        &'a self,
        _input: &'a CreateProjectTask,
    ) -> Fut<'a, CreateProjectTaskReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "project task create is unavailable".to_owned(),
            ))
        })
    }
    fn get_project_task_creation_workspace<'a>(
        &'a self,
        project_id: &'a str,
    ) -> Fut<'a, TaskCreationWorkspace> {
        Box::pin(async move {
            if project_id.is_empty() {
                return Err(ProjectsError::Invalid("project id is required".into()));
            }
            Err(ProjectsError::Unavailable(
                "project task creation workspace is unavailable".to_owned(),
            ))
        })
    }
    fn get_project_task<'a>(
        &'a self,
        _task_id: &'a str,
    ) -> Fut<'a, Option<ProjectTaskDetail>> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "project task detail is unavailable".to_owned(),
            ))
        })
    }
    fn list_task_evidence_sets<'a>(
        &'a self,
        _task_id: &'a str,
        _task_version: i64,
    ) -> Fut<'a, AttachmentSetPage> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "task evidence is unavailable".to_owned(),
            ))
        })
    }
    fn revise_project_task<'a>(
        &'a self,
        _input: &'a ReviseProjectTask,
    ) -> Fut<'a, ProjectTaskReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "project task revise is unavailable".to_owned(),
            ))
        })
    }
    fn update_project_task<'a>(
        &'a self,
        _input: &'a UpdateProjectTask,
    ) -> Fut<'a, ProjectTaskReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "project task update is unavailable".to_owned(),
            ))
        })
    }
    fn transition_project_task<'a>(
        &'a self,
        _input: &'a TransitionProjectTask,
    ) -> Fut<'a, ProjectTaskReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "project task transition is unavailable".to_owned(),
            ))
        })
    }
    fn delegate_project_task<'a>(
        &'a self,
        _input: &'a DelegateProjectTask,
    ) -> Fut<'a, ProjectTaskReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "project task delegate is unavailable".to_owned(),
            ))
        })
    }
    fn revoke_project_task_delegation<'a>(
        &'a self,
        _input: &'a RevokeProjectTaskDelegation,
    ) -> Fut<'a, ProjectTaskReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "project task delegation revoke is unavailable".to_owned(),
            ))
        })
    }
    fn list_handoffs<'a>(&'a self, _project_id: &'a str) -> Fut<'a, HandoffPage> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "handoff list is unavailable".to_owned(),
            ))
        })
    }
    fn prepare_handoff<'a>(&'a self, _input: &'a PrepareHandoff) -> Fut<'a, HandoffReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "handoff prepare is unavailable".to_owned(),
            ))
        })
    }
    fn decide_handoff<'a>(&'a self, _input: &'a DecideHandoff) -> Fut<'a, HandoffReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "handoff decision is unavailable".to_owned(),
            ))
        })
    }
    fn assign_task<'a>(&'a self, _input: &'a AssignTask) -> Fut<'a, StructureReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "task assignment is unavailable".to_owned(),
            ))
        })
    }
    fn unassign_task<'a>(&'a self, _input: &'a UnassignTask) -> Fut<'a, StructureReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "task unassignment is unavailable".to_owned(),
            ))
        })
    }
    fn link_actual<'a>(&'a self, _input: &'a LinkActual) -> Fut<'a, StructureReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "actual link is unavailable".to_owned(),
            ))
        })
    }
    fn list_attachment_sets<'a>(&'a self, _project_id: &'a str) -> Fut<'a, AttachmentSetPage> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "attachment set list is unavailable".to_owned(),
            ))
        })
    }
    fn bind_attachment<'a>(&'a self, _input: &'a BindAttachment) -> Fut<'a, BindReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "attachment bind is unavailable".to_owned(),
            ))
        })
    }
    fn create_attachment_set<'a>(
        &'a self,
        _input: &'a CreateAttachmentSet,
    ) -> Fut<'a, AttachmentSet> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "attachment set create is unavailable".to_owned(),
            ))
        })
    }
    fn reserve_attachment_file<'a>(
        &'a self,
        _input: &'a ReserveAttachmentFile,
    ) -> Fut<'a, ReserveReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "attachment file reserve is unavailable".to_owned(),
            ))
        })
    }
    fn complete_attachment_upload<'a>(
        &'a self,
        _input: &'a CompleteAttachmentUpload,
    ) -> Fut<'a, CompleteReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "attachment upload is unavailable".to_owned(),
            ))
        })
    }
    fn get_attachment_upload_status<'a>(&'a self, _upload_id: &'a str) -> Fut<'a, UploadStatus> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "attachment upload status is unavailable".to_owned(),
            ))
        })
    }
    fn get_attachment_link_status<'a>(
        &'a self,
        _project_id: &'a str,
        _link_id: &'a str,
    ) -> Fut<'a, AttachmentLinkStatus> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "attachment link status is unavailable".to_owned(),
            ))
        })
    }
    fn attachment_download_available(&self) -> bool {
        false
    }
    fn download_attachment_content<'a>(
        &'a self,
        _project_id: &'a str,
        _link: &'a AttachmentLink,
        _variant: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "attachment download is unavailable".to_owned(),
            ))
        })
    }
    fn get_worker_startup<'a>(
        &'a self,
        _selection: &'a WorkerSelection,
    ) -> Fut<'a, WorkerStartupView> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "worker startup is unavailable".to_owned(),
            ))
        })
    }
    fn list_worker_accounts<'a>(&'a self, _query: &'a str) -> Fut<'a, WorkerAccountsPage> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "worker accounts are unavailable".to_owned(),
            ))
        })
    }
    fn list_worker_people<'a>(&'a self, _query: &'a str) -> Fut<'a, WorkerPeoplePage> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "worker profiles are unavailable".to_owned(),
            ))
        })
    }
    fn prepare_worker<'a>(&'a self, _input: &'a PrepareWorker) -> Fut<'a, PrepareWorkerReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "worker preparation is unavailable".to_owned(),
            ))
        })
    }
    fn preview_worker_placement<'a>(
        &'a self,
        _person_id: &'a str,
        _input: &'a WorkerPlacement,
    ) -> Fut<'a, PlacementPreview> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "placement preview is unavailable".to_owned(),
            ))
        })
    }
    fn submit_worker_placement<'a>(
        &'a self,
        _person_id: &'a str,
        _input: &'a WorkerPlacement,
    ) -> Fut<'a, PlacementReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "placement submission is unavailable".to_owned(),
            ))
        })
    }
    fn cancel_worker_placement<'a>(
        &'a self,
        _person_id: &'a str,
        _case_id: &'a str,
        _expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, CancelWorkerReceipt> {
        Box::pin(async move {
            Err(ProjectsError::Unavailable(
                "placement cancellation is unavailable".to_owned(),
            ))
        })
    }
}

const STALE_HEADERS: [&str; 6] = [
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
    "x-erpx-context-role",
    "x-erpx-context-roles",
    "x-erpx-requested-company",
];

pub struct HttpProjectsPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    context_user: Option<String>,
    transport: T,
    upload_transport: Option<std::sync::Arc<dyn BytesTransport>>,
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
            context_user: None,
            transport,
            upload_transport: None,
        }
    }

    pub fn with_upload_transport(mut self, transport: std::sync::Arc<dyn BytesTransport>) -> Self {
        self.upload_transport = Some(transport);
        self
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    pub fn with_context_user(mut self, user_id: impl Into<String>) -> Self {
        let user_id = user_id.into();
        self.context_user =
            (!user_id.is_empty()
                && user_id.len() <= 256
                && user_id.chars().all(|ch| (' '..='~').contains(&ch)))
            .then_some(user_id);
        self
    }

    pub fn scope_stamp(&self) -> String {
        ContextIdentity::stamp_with_selector(
            &format!(
                "{}:{};{}",
                self.slug.len(),
                self.slug,
                ContextIdentity::stamp_with_user(&self.context, self.context_user.as_deref())
            ),
            &self.send_headers(),
        )
    }

    fn tenant_row(&self, row: &Value, kind: &str) -> Result<(), ProjectsError> {
        tenant_ok(
            row,
            kind,
            self.context.as_ref().map(|found| found.company()),
        )
    }

    fn tenant_row_opt(&self, row: &Value, kind: &str) -> Result<(), ProjectsError> {
        tenant_ok_opt(
            row,
            kind,
            self.context.as_ref().map(|found| found.company()),
        )
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut out = scoped_headers(
            &self.headers,
            self.context.as_ref(),
            self.context_user.as_deref(),
        );
        out.retain(|(name, _)| {
            !STALE_HEADERS
                .iter()
                .any(|seen| seen.eq_ignore_ascii_case(name))
        });
        out
    }

    fn check_envelope(&self, body: &str) -> Result<(), ProjectsError> {
        let stale = || {
            ProjectsError::Unavailable("stale work context in projects response".to_owned())
        };
        let bad = || {
            ProjectsError::Unavailable("malformed context in projects response".to_owned())
        };
        let Ok(root) = serde_json::from_str::<Value>(body) else {
            return Ok(());
        };
        let Some(context) = root.get("context").filter(|value| !value.is_null()) else {
            return Ok(());
        };
        if !context.is_object() {
            return Err(bad());
        }
        if let Some(held) = &self.context {
            match context.get("companyId") {
                None | Some(Value::Null) => {}
                Some(Value::String(claimed)) if !claimed.is_empty() => {
                    if claimed.as_str() != held.company() {
                        return Err(stale());
                    }
                }
                _ => return Err(bad()),
            }
            match context.get("assignmentId") {
                None | Some(Value::Null) => {}
                Some(Value::String(claimed)) if !claimed.is_empty() => {
                    if claimed.as_str() != held.assignment() {
                        return Err(stale());
                    }
                }
                _ => return Err(bad()),
            }
            match context.get("assignmentVersion") {
                None | Some(Value::Null) => {}
                Some(value) => match value.as_u64() {
                    Some(claimed) if claimed == held.assignment_version() => {}
                    Some(_) => return Err(stale()),
                    None => return Err(bad()),
                },
            }
            match context.get("revision") {
                None | Some(Value::Null) => {}
                Some(value) => match value.as_u64() {
                    Some(claimed) if claimed == held.revision() => {}
                    Some(_) => return Err(stale()),
                    None => return Err(bad()),
                },
            }
            match context.get("branchSlug") {
                None => {}
                Some(Value::Null) => {
                    if held.branch().is_some() {
                        return Err(stale());
                    }
                }
                Some(Value::String(claimed)) if !claimed.is_empty() => {
                    if Some(claimed.as_str()) != held.branch() {
                        return Err(stale());
                    }
                }
                _ => return Err(bad()),
            }
            match context.get("departmentSlug") {
                None => {}
                Some(Value::Null) => {
                    if held.department().is_some() {
                        return Err(stale());
                    }
                }
                Some(Value::String(claimed)) if !claimed.is_empty() => {
                    if Some(claimed.as_str()) != held.department() {
                        return Err(stale());
                    }
                }
                _ => return Err(bad()),
            }
        }
        if let Some(user) = &self.context_user {
            match context.get("userId") {
                None | Some(Value::Null) => {}
                Some(Value::String(claimed)) if !claimed.is_empty() => {
                    if claimed.as_str() != user.as_str() {
                        return Err(stale());
                    }
                }
                _ => return Err(bad()),
            }
        }
        Ok(())
    }

    fn checked(&self, reply: TransportResponse) -> Result<TransportResponse, ProjectsError> {
        self.check_envelope(&reply.body)?;
        Ok(reply)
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
            return self.checked(reply);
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
        let url = self.url(suffix);
        self.post_at(&url, body, key)
    }

    fn bind_url(&self, set_id: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/project-attachments/{}/bind",
            self.base,
            escape(&self.slug),
            escape(set_id)
        )
    }

    fn intake_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/project-attachments{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn startup_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/people/project-worker-startup{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn staff_tasks_url(&self) -> String {
        format!(
            "{}/api/v1/holdings/{}/staff-tasks",
            self.base,
            escape(&self.slug)
        )
    }

    fn get_at(&self, url: &str) -> Result<TransportResponse, ProjectsError> {
        if self.slug.is_empty() {
            return Err(ProjectsError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(url, &self.send_headers())
            .map_err(ProjectsError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return self.checked(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn post_no_key(&self, url: &str, body: &str) -> Result<TransportResponse, ProjectsError> {
        if self.slug.is_empty() {
            return Err(ProjectsError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
        headers.retain(|(name, _)| !name.eq_ignore_ascii_case("idempotency-key"));
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        let reply = self
            .transport
            .post(url, &headers, body)
            .map_err(ProjectsError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return self.checked(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn put_at(
        &self,
        url: &str,
        media_type: &str,
        body: &[u8],
    ) -> Result<TransportResponse, ProjectsError> {
        if self.slug.is_empty() {
            return Err(ProjectsError::Invalid("holding slug is required".into()));
        }
        let transport = self.upload_transport.as_ref().ok_or_else(|| {
            ProjectsError::Unavailable("attachment upload is unavailable".to_owned())
        })?;
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
        headers.retain(|(name, _)| !name.eq_ignore_ascii_case("idempotency-key"));
        headers.push(("content-type".to_owned(), media_type.to_owned()));
        let reply = transport
            .put_bytes(url, &headers, body)
            .map_err(ProjectsError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return self.checked(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn post_at(
        &self,
        url: &str,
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
            .post(url, &headers, body)
            .map_err(ProjectsError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return self.checked(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn post_task(
        &self,
        url: &str,
        body: &str,
        key: &str,
    ) -> Result<TransportResponse, ProjectsError> {
        if self.slug.is_empty() {
            return Err(ProjectsError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
        headers.retain(|(name, _)| !name.eq_ignore_ascii_case("idempotency-key"));
        if !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("origin"))
        {
            if let Some(origin) = origin_of_base(&self.base) {
                headers.push(("origin".to_owned(), origin));
            }
        }
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(url, &headers, body)
            .map_err(ProjectsError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return self.checked(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }
}

fn origin_of_base(base: &str) -> Option<String> {
    let (scheme, rest) = base.split_once("://")?;
    if !matches!(scheme, "http" | "https") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty()
        || authority.contains('@')
        || authority
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
    {
        return None;
    }
    Some(format!("{scheme}://{authority}"))
}

pub fn attachment_download_name(filename: &str) -> Option<String> {
    let name = filename.trim();
    if name.is_empty()
        || name.len() > 255
        || matches!(name, "." | "..")
        || name
            .chars()
            .any(|ch| ch == '/' || ch == '\\' || ch.is_control())
    {
        return None;
    }
    Some(name.to_owned())
}

fn one_header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    let mut found = headers
        .iter()
        .filter(|(key, _)| key.eq_ignore_ascii_case(name));
    match (found.next(), found.next()) {
        (Some((_, value)), None) => Some(value.as_str()),
        _ => None,
    }
}

pub fn attachment_content_reply_ok(
    headers: &[(String, String)],
    body_len: usize,
    media_type: &str,
    expected: Option<usize>,
    preview: bool,
) -> bool {
    if !(1..=10 * 1024 * 1024).contains(&body_len) {
        return false;
    }
    if headers
        .iter()
        .any(|(key, _)| key.eq_ignore_ascii_case("content-encoding"))
    {
        return false;
    }
    let Some(content_type) = one_header(headers, "content-type") else {
        return false;
    };
    if preview {
        if content_type.is_empty() || content_type == "application/json" {
            return false;
        }
    } else if content_type != media_type {
        return false;
    }
    if let Some(length) = one_header(headers, "content-length") {
        if length.parse::<usize>().ok() != Some(body_len) {
            return false;
        }
    }
    if !preview {
        if let Some(want) = expected {
            if body_len != want {
                return false;
            }
        }
    }
    matches!(
        one_header(headers, "cache-control"),
        Some("no-store" | "private, no-store")
    ) && one_header(headers, "x-content-type-options") == Some("nosniff")
}

#[cfg(target_arch = "wasm32")]
async fn save_attachment_wasm(
    url: &str,
    headers: &[(String, String)],
    link: &AttachmentLink,
    preview: bool,
    name: &str,
) -> Result<(), ProjectsError> {
    use web_sys::wasm_bindgen::{JsCast, closure::Closure};
    let unavailable = || {
        ProjectsError::Unavailable("attachment download is unavailable".to_owned())
    };
    let window = web_sys::window().ok_or_else(unavailable)?;
    let fields = web_sys::Headers::new().map_err(|_| unavailable())?;
    for (key, value) in headers {
        if !key.eq_ignore_ascii_case("cookie")
            && !key.eq_ignore_ascii_case("content-type")
            && !key.eq_ignore_ascii_case("content-length")
            && !key.eq_ignore_ascii_case("idempotency-key")
        {
            fields.set(key, value).map_err(|_| unavailable())?;
        }
    }
    let init = web_sys::RequestInit::new();
    init.set_mode(web_sys::RequestMode::SameOrigin);
    init.set_credentials(web_sys::RequestCredentials::SameOrigin);
    init.set_redirect(web_sys::RequestRedirect::Error);
    init.set_cache(web_sys::RequestCache::NoStore);
    init.set_referrer("");
    init.set_method("GET");
    init.set_headers_headers(&fields);
    let response = window
        .fetch_with_str_and_init(url, &init)
        .await
        .map_err(|_| unavailable())?
        .dyn_into::<web_sys::Response>()
        .map_err(|_| unavailable())?;
    if response.status() != 200 {
        let text = response
            .text()
            .map_err(|_| unavailable())?
            .await
            .map_err(|_| unavailable())?
            .as_string()
            .unwrap_or_default();
        return Err(map_status(response.status(), &text));
    }
    if response.redirected() {
        return Err(unavailable());
    }
    let reply_headers = response.headers();
    let field = |key: &str| reply_headers.get(key).ok().flatten();
    if field("content-encoding").is_some()
        || (preview
            && field("content-type")
                .is_none_or(|value| value.is_empty() || value == "application/json"))
        || (!preview && field("content-type").as_deref() != Some(link.media_type.as_str()))
        || !matches!(
            field("cache-control").as_deref(),
            Some("no-store" | "private, no-store")
        )
        || field("x-content-type-options").as_deref() != Some("nosniff")
    {
        return Err(unavailable());
    }
    let blob = response
        .blob()
        .map_err(|_| unavailable())?
        .await
        .map_err(|_| unavailable())?
        .dyn_into::<web_sys::Blob>()
        .map_err(|_| unavailable())?;
    let size = blob.size() as usize;
    let expected = if preview {
        None
    } else {
        link.bytes.filter(|bytes| *bytes > 0).map(|bytes| bytes as usize)
    };
    if !(1..=10 * 1024 * 1024).contains(&size)
        || expected.is_some_and(|want| size != want)
        || field("content-length")
            .is_some_and(|value| value.parse::<usize>().ok() != Some(size))
    {
        return Err(unavailable());
    }
    let handle = web_sys::Url::create_object_url_with_blob(&blob).map_err(|_| unavailable())?;
    if preview {
        let opened = window.open_with_url(&handle).map_err(|_| {
            web_sys::Url::revoke_object_url(&handle);
            unavailable()
        })?;
        if opened.is_none() {
            web_sys::Url::revoke_object_url(&handle);
            return Err(unavailable());
        }
    } else {
        let anchor = window
            .document()
            .ok_or_else(unavailable)?
            .create_element("a")
            .map_err(|_| unavailable())?
            .dyn_into::<web_sys::HtmlAnchorElement>()
            .map_err(|_| unavailable())?;
        anchor.set_download(name);
        anchor.set_href(&handle);
        anchor.click();
    }
    let release = handle.clone();
    let revoke = Closure::once_into_js(move || {
        web_sys::Url::revoke_object_url(&release);
    });
    if window
        .set_timeout_with_callback_and_timeout_and_arguments_0(revoke.unchecked_ref(), 1000)
        .is_err()
    {
        web_sys::Url::revoke_object_url(&handle);
        return Err(unavailable());
    }
    Ok(())
}

fn map_status(status: u16, body: &str) -> ProjectsError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    if matches!(
        error_code(body).as_deref(),
        Some("SESSION_EXPIRED" | "UNAUTHENTICATED")
    ) {
        return ProjectsError::Unauthorized;
    }
    match status {
        401 => ProjectsError::Unauthorized,
        403 => ProjectsError::Forbidden(message),
        404 if matches!(
            error_code(body).as_deref(),
            Some(
                "PROJECT_NOT_FOUND" | "PROJECT_MILESTONE_NOT_FOUND" | "TASK_NOT_FOUND",
            )
        ) =>
        {
            ProjectsError::NotFound
        }
        404 => ProjectsError::Unavailable(message),
        409 => ProjectsError::Conflict(message),
        400 | 422 => ProjectsError::Invalid(message),
        _ => ProjectsError::Unavailable(message),
    }
}

pub fn stamp_guard<T>(
    stamp: &str,
    now: &str,
    outcome: Result<T, ProjectsError>,
) -> Result<T, ProjectsError> {
    if stamp != now {
        Err(ProjectsError::Unavailable(
            "work context changed while loading. Reload, then review again.".to_owned(),
        ))
    } else {
        outcome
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

fn tenant_ok(row: &Value, kind: &str, company_id: Option<&str>) -> Result<(), ProjectsError> {
    let Some(want) = company_id else {
        return Ok(());
    };
    if req_nonempty(row, "company_id", kind)? != want {
        return Err(malformed(kind));
    }
    Ok(())
}

fn tenant_ok_opt(row: &Value, kind: &str, company_id: Option<&str>) -> Result<(), ProjectsError> {
    if company_id.is_some() && row.get("company_id").is_some() {
        return tenant_ok(row, kind, company_id);
    }
    Ok(())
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

fn opt_some_text(row: &Value, key: &str, kind: &str) -> Result<Option<String>, ProjectsError> {
    match row.get(key) {
        Some(Value::Null) => Ok(None),
        Some(Value::String(found)) if !found.is_empty() => Ok(Some(found.clone())),
        _ => Err(malformed(kind)),
    }
}

fn task_creation_person_of(
    row: &Value,
    kind: &str,
) -> Result<TaskCreationPersonOption, ProjectsError> {
    let user_id = req_nonempty(row, "user_id", kind)?;
    if user_id.encode_utf16().count() > 200 || user_id.chars().any(char::is_control) {
        return Err(malformed(kind));
    }
    Ok(TaskCreationPersonOption {
        user_id,
        legal_name: req_nonempty(row, "legal_name", kind)?,
        department_id: opt_some_text(row, "department_id", kind)?,
        level_id: opt_some_text(row, "level_id", kind)?,
        level_name: opt_some_text(row, "level_name", kind)?,
    })
}

fn task_creation_level_of(
    row: &Value,
    kind: &str,
) -> Result<TaskCreationLevelOption, ProjectsError> {
    Ok(TaskCreationLevelOption {
        id: req_nonempty(row, "id", kind)?,
        name: req_nonempty(row, "name", kind)?,
        rank: req_num(row, "rank", kind)?,
    })
}

fn task_creation_department_of(
    row: &Value,
    kind: &str,
) -> Result<TaskCreationDepartmentOption, ProjectsError> {
    Ok(TaskCreationDepartmentOption {
        id: req_nonempty(row, "id", kind)?,
        display_name: req_nonempty(row, "display_name", kind)?,
    })
}

fn task_options_rows_of(
    options: &Value,
    container_kind: &str,
    row_kind: &str,
) -> Result<TaskCreationOptions, ProjectsError> {
    let people_rows = options
        .get("people")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed(container_kind))?;
    let levels_rows = options
        .get("levels")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed(container_kind))?;
    let departments_rows = options
        .get("departments")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed(container_kind))?;
    let people = people_rows
        .iter()
        .map(|row| task_creation_person_of(row, row_kind))
        .collect::<Result<Vec<TaskCreationPersonOption>, ProjectsError>>()?;
    let levels = levels_rows
        .iter()
        .map(|row| task_creation_level_of(row, row_kind))
        .collect::<Result<Vec<TaskCreationLevelOption>, ProjectsError>>()?;
    let departments = departments_rows
        .iter()
        .map(|row| task_creation_department_of(row, row_kind))
        .collect::<Result<Vec<TaskCreationDepartmentOption>, ProjectsError>>()?;
    let mut seen_people = BTreeSet::new();
    if people
        .iter()
        .any(|found| !seen_people.insert(found.user_id.clone()))
    {
        return Err(malformed(row_kind));
    }
    let mut seen_levels = BTreeSet::new();
    if levels.iter().any(|found| !seen_levels.insert(found.id.clone())) {
        return Err(malformed(row_kind));
    }
    let mut seen_departments = BTreeSet::new();
    if departments
        .iter()
        .any(|found| !seen_departments.insert(found.id.clone()))
    {
        return Err(malformed(row_kind));
    }
    Ok(TaskCreationOptions {
        people,
        levels,
        departments,
    })
}

fn task_creation_options_of(
    data: &Value,
    can_create: bool,
) -> Result<TaskCreationOptions, ProjectsError> {
    let options = data
        .get("options")
        .ok_or_else(|| malformed("task creation workspace"))?;
    let parsed =
        task_options_rows_of(options, "task creation workspace", "task creation option")?;
    if !can_create && !parsed.is_empty() {
        return Err(malformed("task creation workspace"));
    }
    Ok(parsed)
}

fn project_task_detail_options_of(
    data: &Value,
    permitted_actions: &[String],
    state: &str,
) -> Result<TaskCreationOptions, ProjectsError> {
    let Some(options) = data.get("options") else {
        return Ok(TaskCreationOptions::default());
    };
    let parsed = task_options_rows_of(options, "project task", "project task")?;
    let can_edit = permitted_actions.iter().any(|seen| seen == "edit")
        || (permitted_actions.iter().any(|seen| seen == "revise") && state != "draft");
    if !can_edit && !parsed.is_empty() {
        return Err(malformed("project task"));
    }
    Ok(parsed)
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
    let journal_status = req_text(row, "journal_status", "cost allocation")?;
    if !matches!(
        journal_status.as_str(),
        "draft" | "in_review" | "posted" | "reversed"
    ) {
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
        journal_status,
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

fn project_task_of(row: &Value) -> Result<ProjectTask, ProjectsError> {
    let state = req_text(row, "state", "project task")?;
    if !matches!(
        state.as_str(),
        "draft"
            | "start_approval"
            | "ready"
            | "in_progress"
            | "completion_approval"
            | "rework"
            | "completed"
            | "cancelled"
    ) {
        return Err(malformed("project task"));
    }
    let due_at = match row.get("due_at") {
        Some(Value::Null) => None,
        Some(found) => found
            .as_i64()
            .filter(|value| *value >= 0)
            .map(Some)
            .ok_or_else(|| malformed("project task"))?,
        None => return Err(malformed("project task")),
    };
    let project_id = match row.get("project_id") {
        Some(Value::Null) => None,
        Some(Value::String(found)) if !found.is_empty() => Some(found.clone()),
        _ => return Err(malformed("project task")),
    };
    let version = req_num(row, "version", "project task")?;
    let created_at = req_num(row, "created_at", "project task")?;
    let updated_at = req_num(row, "updated_at", "project task")?;
    if version < 1 || created_at < 0 || updated_at < 0 {
        return Err(malformed("project task"));
    }
    Ok(ProjectTask {
        id: req_nonempty(row, "id", "project task")?,
        title: req_nonempty(row, "title", "project task")?,
        description: req_text(row, "description", "project task")?,
        creator_user_id: req_nonempty(row, "creator_user_id", "project task")?,
        assignee_user_id: req_nonempty(row, "assignee_user_id", "project task")?,
        due_at,
        project_id,
        state,
        version,
        created_at,
        updated_at,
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
    (0..=i64::MAX as i128)
        .contains(&minor)
        .then_some(minor as i64)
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

fn sha256_of(row: &Value, key: &str, kind: &str) -> Result<String, ProjectsError> {
    let found = req_nonempty(row, key, kind)?;
    if found.len() != 64 || !found.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(malformed(kind));
    }
    Ok(found)
}

fn decided_at_of(row: &Value) -> Result<Option<i64>, ProjectsError> {
    match row.get("decided_at") {
        Some(Value::Null) => Ok(None),
        Some(Value::Number(found)) => found
            .as_i64()
            .filter(|value| *value >= 0)
            .map(Some)
            .ok_or_else(|| malformed("handoff")),
        _ => Err(malformed("handoff")),
    }
}

fn opt_num(row: &Value, key: &str, kind: &str) -> Result<Option<i64>, ProjectsError> {
    match row.get(key) {
        Some(Value::Null) => Ok(None),
        Some(Value::Number(found)) => found
            .as_i64()
            .filter(|value| *value >= 0)
            .map(Some)
            .ok_or_else(|| malformed(kind)),
        _ => Err(malformed(kind)),
    }
}

fn attachment_link_of(row: &Value) -> Result<AttachmentLink, ProjectsError> {
    let created_at = req_num(row, "createdAt", "attachment link")?;
    let expires_at = req_num(row, "expiresAt", "attachment link")?;
    if created_at < 0 || expires_at < 0 {
        return Err(malformed("attachment link"));
    }
    Ok(AttachmentLink {
        id: req_nonempty(row, "id", "attachment link")?,
        source_id: opt_nonempty(row, "sourceId", "attachment link")?,
        filename: req_text(row, "filename", "attachment link")?,
        media_type: req_text(row, "mediaType", "attachment link")?,
        bytes: opt_num(row, "bytes", "attachment link")?,
        source_state: opt_nonempty(row, "sourceState", "attachment link")?,
        link_state: req_nonempty(row, "linkState", "attachment link")?,
        caption: opt_nonempty(row, "caption", "attachment link")?,
        preview_available: req_bool(row, "previewAvailable", "attachment link")?,
        created_at,
        expires_at,
        bound_at: opt_num(row, "boundAt", "attachment link")?,
    })
}

fn attachment_set_of(row: &Value) -> Result<AttachmentSet, ProjectsError> {
    let state = req_text(row, "state", "attachment set")?;
    if !matches!(state.as_str(), "draft" | "bound") {
        return Err(malformed("attachment set"));
    }
    let expected = req_num(row, "expectedTargetVersion", "attachment set")?;
    let policy = req_num(row, "policyVersion", "attachment set")?;
    let required = req_num(row, "requiredCount", "attachment set")?;
    let max_files = req_num(row, "maxFiles", "attachment set")?;
    let created_at = req_num(row, "createdAt", "attachment set")?;
    let updated_at = req_num(row, "updatedAt", "attachment set")?;
    if expected < 1
        || policy < 1
        || required < 0
        || max_files < 1
        || created_at < 0
        || updated_at < 0
    {
        return Err(malformed("attachment set"));
    }
    let links = row
        .get("links")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed("attachment set"))?
        .iter()
        .map(attachment_link_of)
        .collect::<Result<Vec<AttachmentLink>, ProjectsError>>()?;
    let mut seen = std::collections::BTreeSet::new();
    if links.iter().any(|link| !seen.insert(link.id.clone())) {
        return Err(malformed("attachment link"));
    }
    Ok(AttachmentSet {
        id: req_nonempty(row, "id", "attachment set")?,
        target_type: req_nonempty(row, "targetType", "attachment set")?,
        target_id: req_nonempty(row, "targetId", "attachment set")?,
        component_kind: req_nonempty(row, "componentKind", "attachment set")?,
        component_ref: opt_nonempty(row, "componentRef", "attachment set")?,
        purpose_key: req_nonempty(row, "purposeKey", "attachment set")?,
        expected_target_version: expected,
        policy_version: policy,
        classification: req_text(row, "classification", "attachment set")?,
        required_count: required,
        max_files,
        state,
        created_at,
        updated_at,
        links,
    })
}

fn task_evidence_page_of(
    data: &Value,
    task_id: &str,
    task_version: i64,
) -> Result<AttachmentSetPage, ProjectsError> {
    let rows = rows_of(data, "task evidence")?;
    let mut items = Vec::with_capacity(rows.len());
    let mut seen = std::collections::BTreeSet::new();
    for row in rows {
        let set = attachment_set_of(row)?;
        if set.target_type != "staff_task"
            || set.target_id != task_id
            || set.component_kind != "action"
            || set.purpose_key != "task_evidence"
            || set.expected_target_version != task_version
            || !seen.insert(set.id.clone())
        {
            return Err(malformed("task evidence"));
        }
        items.push(set);
    }
    Ok(AttachmentSetPage { items })
}

fn handoff_of(row: &Value) -> Result<HandoffView, ProjectsError> {
    let status = req_text(row, "status", "handoff")?;
    if !matches!(
        status.as_str(),
        "pending" | "accepted" | "rejected" | "cancelled"
    ) {
        return Err(malformed("handoff"));
    }
    let version = req_num(row, "version", "handoff")?;
    let source_version = req_num(row, "source_project_version", "handoff")?;
    let prepared_at = req_num(row, "prepared_at", "handoff")?;
    if version < 1 || source_version < 1 || prepared_at < 0 {
        return Err(malformed("handoff"));
    }
    let snapshot = row
        .get("snapshot")
        .and_then(Value::as_object)
        .ok_or_else(|| malformed("handoff"))?;
    let totals = snapshot
        .get("totals")
        .and_then(Value::as_object)
        .ok_or_else(|| malformed("handoff"))?;
    let approved_minutes = totals
        .get("approvedMinutes")
        .and_then(Value::as_i64)
        .ok_or_else(|| malformed("handoff"))?;
    let costs = totals
        .get("costByCurrency")
        .and_then(Value::as_object)
        .ok_or_else(|| malformed("handoff"))?;
    if approved_minutes < 0
        || costs.values().any(|value| {
            value.as_str().is_none_or(|minor| {
                minor.is_empty()
                    || !minor.bytes().all(|byte| byte.is_ascii_digit())
                    || minor.parse::<i64>().is_err()
            })
        })
    {
        return Err(malformed("handoff"));
    }
    if snapshot.get("packages").and_then(Value::as_array).is_none()
        || snapshot.get("actuals").and_then(Value::as_array).is_none()
    {
        return Err(malformed("handoff"));
    }
    let can_read_costs = snapshot
        .get("canReadCosts")
        .and_then(Value::as_bool)
        .ok_or_else(|| malformed("handoff"))?;
    let is_project_owner = snapshot
        .get("isProjectOwner")
        .and_then(Value::as_bool)
        .ok_or_else(|| malformed("handoff"))?;
    let is_recipient = snapshot
        .get("isRecipient")
        .and_then(Value::as_bool)
        .ok_or_else(|| malformed("handoff"))?;
    let is_preparer = snapshot
        .get("isPreparer")
        .and_then(Value::as_bool)
        .ok_or_else(|| malformed("handoff"))?;
    Ok(HandoffView {
        id: req_nonempty(row, "id", "handoff")?,
        project_id: req_nonempty(row, "project_id", "handoff")?,
        source_project_version: source_version,
        recipient_id: req_nonempty(row, "recipient_id", "handoff")?,
        status,
        version,
        snapshot_sha256: sha256_of(row, "snapshot_sha256", "handoff")?,
        evidence: req_nonempty(row, "evidence", "handoff")?,
        prepared_by: req_nonempty(row, "prepared_by", "handoff")?,
        prepared_at,
        decided_by: opt_text(row, "decided_by", "handoff")?,
        decided_at: decided_at_of(row)?,
        decision_reason: opt_text(row, "decision_reason", "handoff")?,
        approved_minutes,
        can_read_costs,
        is_project_owner,
        is_recipient,
        is_preparer,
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

fn access_pair(row: &Value) -> Option<ProjectAccess> {
    Some(ProjectAccess {
        is_owner: row.get("is_owner")?.as_bool()?,
        can_write: row.get("can_write")?.as_bool()?,
    })
}

fn project_access_of(
    body: &str,
    project_id: &str,
    company_id: Option<&str>,
) -> Result<ProjectAccess, ProjectsError> {
    let root: Value = serde_json::from_str(body)
        .map_err(|error| ProjectsError::Unavailable(error.to_string()))?;
    let data = root
        .get("data")
        .ok_or_else(|| malformed("project access"))?;
    if req_nonempty(data, "id", "project access")? != project_id {
        return Err(malformed("project access"));
    }
    tenant_ok(data, "project", company_id)?;
    let envelope = access_pair(&root);
    let row = access_pair(data);
    let found = match (envelope, row) {
        (Some(proof), Some(check)) if proof == check => proof,
        (Some(proof), None) => proof,
        (None, Some(proof)) => proof,
        _ => return Err(malformed("project access")),
    };
    if found.can_write && !found.is_owner {
        return Err(malformed("project access"));
    }
    Ok(found)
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
    let id = req_nonempty(row, "id", "milestone")?;
    let parent_milestone_id = opt_some_text(row, "parent_milestone_id", "milestone")?;
    if parent_milestone_id.as_deref() == Some(id.as_str()) {
        return Err(malformed("milestone"));
    }
    let ordinal_position = req_num(row, "ordinal_position", "milestone")?;
    if !(0..=1_000_000).contains(&ordinal_position) {
        return Err(malformed("milestone"));
    }
    let depends_on_ids = req_list(row, "depends_on_ids", "milestone")?;
    let depends_on = req_list(row, "depends_on_titles", "milestone")?;
    if depends_on_ids.len() != depends_on.len() {
        return Err(malformed("milestone"));
    }
    let mut seen_dependencies = std::collections::BTreeSet::new();
    if depends_on_ids.iter().any(|dependency| {
        dependency.is_empty() || dependency == &id || !seen_dependencies.insert(dependency.clone())
    }) {
        return Err(malformed("milestone"));
    }
    Ok(Milestone {
        id,
        project_id: req_nonempty(row, "project_id", "milestone")?,
        title: req_nonempty(row, "title", "milestone")?,
        description: req_text(row, "description", "milestone")?,
        state,
        version,
        due_at,
        owner: owner_name_of(row)?,
        owner_user_id,
        overdue: req_bool(row, "is_overdue", "milestone")?,
        parent_milestone_id,
        ordinal_position,
        depends_on_ids,
        depends_on,
        blocked_by: req_list(row, "blocked_by_titles", "milestone")?,
    })
}

fn graph_task_of(row: &Value) -> Result<GraphTask, ProjectsError> {
    let kind = "graph task";
    let state = req_text(row, "state", kind)?;
    if !matches!(
        state.as_str(),
        "draft"
            | "start_approval"
            | "ready"
            | "in_progress"
            | "completion_approval"
            | "rework"
            | "completed"
            | "cancelled"
    ) {
        return Err(malformed(kind));
    }
    let version = req_num(row, "version", kind)?;
    if version < 1 {
        return Err(malformed(kind));
    }
    let milestone_id = opt_nonempty(row, "milestone_id", kind)?;
    let binding_version = opt_num(row, "binding_version", kind)?;
    let binding_ok = match (&milestone_id, binding_version) {
        (Some(_), Some(found)) => found >= 1,
        (None, None) => true,
        _ => false,
    };
    if !binding_ok {
        return Err(malformed(kind));
    }
    Ok(GraphTask {
        id: req_nonempty(row, "id", kind)?,
        title: req_nonempty(row, "title", kind)?,
        state,
        version,
        assignee_user_id: req_nonempty(row, "assignee_user_id", kind)?,
        milestone_id,
        binding_version,
    })
}

fn graph_actual_of(row: &Value) -> Result<GraphActual, ProjectsError> {
    let kind = "graph actual";
    let source_kind = req_text(row, "source_kind", kind)?;
    let source_state = req_text(row, "source_state", kind)?;
    let minutes = opt_num(row, "minutes", kind)?;
    let amount_minor = opt_num(row, "amount_minor", kind)?;
    let currency = opt_nonempty(row, "currency", kind)?;
    let user_id = opt_nonempty(row, "user_id", kind)?;
    let journal_status = opt_nonempty(row, "journal_status", kind)?;
    let journal_id = opt_nonempty(row, "journal_id", kind)?;
    let valid = match source_kind.as_str() {
        "work_log" => {
            matches!(source_state.as_str(), "submitted" | "approved" | "rejected")
                && minutes.is_some_and(|found| (1..=1_440).contains(&found))
                && amount_minor.is_none()
                && currency.is_none()
                && journal_status.is_none()
                && journal_id.is_none()
        }
        "cost_allocation" => {
            matches!(source_state.as_str(), "draft" | "approved" | "rejected")
                && minutes.is_none()
                && amount_minor.is_some_and(|found| found > 0)
                && currency.as_ref().is_some_and(|found| {
                    found.chars().count() == 3
                        && found.bytes().all(|byte| byte.is_ascii_uppercase())
                })
                && journal_id.is_some()
                && journal_status.as_deref().is_some_and(|found| {
                    matches!(found, "draft" | "in_review" | "posted" | "reversed")
                })
        }
        _ => false,
    };
    let source_version = req_num(row, "source_version", kind)?;
    let current_source_version = req_num(row, "current_source_version", kind)?;
    if !valid || source_version < 1 || current_source_version < 1 {
        return Err(malformed(kind));
    }
    Ok(GraphActual {
        id: req_nonempty(row, "id", kind)?,
        milestone_id: req_nonempty(row, "milestone_id", kind)?,
        source_kind,
        source_id: req_nonempty(row, "source_id", kind)?,
        source_version,
        minutes,
        amount_minor,
        currency,
        user_id,
        current_source_version,
        source_state,
        journal_status,
        journal_id,
    })
}

fn graph_costs_of(row: &Value, key: &str) -> Result<Vec<(String, i64)>, ProjectsError> {
    let kind = "project graph";
    let object = row
        .get(key)
        .and_then(Value::as_object)
        .ok_or_else(|| malformed(kind))?;
    let mut costs = Vec::with_capacity(object.len());
    for (currency, value) in object {
        let text = value.as_str().ok_or_else(|| malformed(kind))?;
        if currency.chars().count() != 3
            || !currency.bytes().all(|byte| byte.is_ascii_uppercase())
            || text.is_empty()
            || !text.bytes().all(|byte| byte.is_ascii_digit())
        {
            return Err(malformed(kind));
        }
        let amount = text.parse::<i64>().map_err(|_| malformed(kind))?;
        costs.push((currency.clone(), amount));
    }
    costs.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(costs)
}

fn graph_totals_of(row: &Value) -> Result<GraphTotals, ProjectsError> {
    let approved_minutes = req_num(row, "approvedMinutes", "project graph")?;
    if approved_minutes < 0 {
        return Err(malformed("project graph"));
    }
    Ok(GraphTotals {
        approved_minutes,
        cost_by_currency: graph_costs_of(row, "costByCurrency")?,
    })
}

fn project_graph_of(
    data: &Value,
    project_id: &str,
    company_id: Option<&str>,
) -> Result<ProjectGraph, ProjectsError> {
    let kind = "project graph";
    let project_row = data.get("project").ok_or_else(|| malformed(kind))?;
    tenant_ok(project_row, "project", company_id)?;
    let project = project_of(project_row)?;
    if project.id != project_id {
        return Err(malformed("project"));
    }
    let package_rows = data
        .get("packages")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed(kind))?;
    let mut packages = Vec::with_capacity(package_rows.len());
    let mut package_ids: BTreeSet<String> = BTreeSet::new();
    let mut wbs_codes: BTreeSet<String> = BTreeSet::new();
    for row in package_rows {
        tenant_ok(row, "milestone", company_id)?;
        let milestone = milestone_of(row)?;
        if milestone.project_id != project_id || !package_ids.insert(milestone.id.clone()) {
            return Err(malformed(kind));
        }
        let wbs = req_nonempty(row, "wbs", kind)?;
        if !wbs_codes.insert(wbs.clone()) {
            return Err(malformed(kind));
        }
        let depth = req_num(row, "depth", kind)?;
        let approved_minutes = req_num(row, "approvedMinutes", kind)?;
        if !(0..=30).contains(&depth) || approved_minutes < 0 {
            return Err(malformed(kind));
        }
        let task_rows = row
            .get("tasks")
            .and_then(Value::as_array)
            .ok_or_else(|| malformed(kind))?;
        for task_row in task_rows {
            tenant_ok_opt(task_row, "graph task", company_id)?;
        }
        let tasks = task_rows
            .iter()
            .map(graph_task_of)
            .collect::<Result<Vec<GraphTask>, ProjectsError>>()?;
        if tasks
            .iter()
            .any(|task| task.milestone_id.as_deref() != Some(milestone.id.as_str()))
        {
            return Err(malformed(kind));
        }
        packages.push(GraphPackage {
            milestone,
            wbs,
            depth,
            tasks,
            approved_minutes,
            cost_by_currency: graph_costs_of(row, "costByCurrency")?,
        });
    }
    let task_rows = data
        .get("tasks")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed(kind))?;
    for task_row in task_rows {
        tenant_ok_opt(task_row, "graph task", company_id)?;
    }
    let tasks = task_rows
        .iter()
        .map(graph_task_of)
        .collect::<Result<Vec<GraphTask>, ProjectsError>>()?;
    let mut task_ids: BTreeSet<String> = BTreeSet::new();
    for task in &tasks {
        let bound = match &task.milestone_id {
            Some(milestone_id) => package_ids.contains(milestone_id),
            None => true,
        };
        if !bound || !task_ids.insert(task.id.clone()) {
            return Err(malformed(kind));
        }
    }
    for package in &packages {
        let mut bound: Vec<&str> = tasks
            .iter()
            .filter(|task| task.milestone_id.as_deref() == Some(package.milestone.id.as_str()))
            .map(|task| task.id.as_str())
            .collect();
        let mut nested: Vec<&str> = package.tasks.iter().map(|task| task.id.as_str()).collect();
        bound.sort_unstable();
        nested.sort_unstable();
        if bound != nested {
            return Err(malformed(kind));
        }
    }
    let unassigned_rows = data
        .get("unassignedTasks")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed(kind))?;
    for task_row in unassigned_rows {
        tenant_ok_opt(task_row, "graph task", company_id)?;
    }
    let unassigned_tasks = unassigned_rows
        .iter()
        .map(graph_task_of)
        .collect::<Result<Vec<GraphTask>, ProjectsError>>()?;
    let unbound: Vec<&str> = tasks
        .iter()
        .filter(|task| task.milestone_id.is_none())
        .map(|task| task.id.as_str())
        .collect();
    let listed: Vec<&str> = unassigned_tasks
        .iter()
        .map(|task| task.id.as_str())
        .collect();
    if unbound != listed
        || unassigned_tasks
            .iter()
            .any(|task| task.milestone_id.is_some())
    {
        return Err(malformed(kind));
    }
    let actual_rows = data
        .get("actuals")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed(kind))?;
    for actual_row in actual_rows {
        tenant_ok_opt(actual_row, "graph actual", company_id)?;
    }
    let actuals = actual_rows
        .iter()
        .map(graph_actual_of)
        .collect::<Result<Vec<GraphActual>, ProjectsError>>()?;
    let mut actual_ids: BTreeSet<String> = BTreeSet::new();
    let mut actual_sources: BTreeSet<(String, String)> = BTreeSet::new();
    for actual in &actuals {
        if !package_ids.contains(&actual.milestone_id)
            || !actual_ids.insert(actual.id.clone())
            || !actual_sources.insert((actual.source_kind.clone(), actual.source_id.clone()))
        {
            return Err(malformed(kind));
        }
    }
    let edge_rows = data
        .get("edges")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed(kind))?;
    let mut edges = Vec::with_capacity(edge_rows.len());
    let mut edge_keys: BTreeSet<(String, String, String)> = BTreeSet::new();
    for row in edge_rows {
        let edge_kind = req_text(row, "kind", kind)?;
        if !matches!(edge_kind.as_str(), "contains" | "requires" | "task") {
            return Err(malformed(kind));
        }
        let edge = GraphEdge {
            from: req_nonempty(row, "from", kind)?,
            to: req_nonempty(row, "to", kind)?,
            kind: edge_kind,
        };
        let known = |id: &str| package_ids.contains(id) || task_ids.contains(id);
        if !known(&edge.from)
            || !known(&edge.to)
            || !edge_keys.insert((edge.from.clone(), edge.to.clone(), edge.kind.clone()))
        {
            return Err(malformed(kind));
        }
        edges.push(edge);
    }
    let totals = graph_totals_of(data.get("totals").ok_or_else(|| malformed(kind))?)?;
    let mut minutes = 0_i64;
    let mut costs: BTreeMap<String, i64> = BTreeMap::new();
    for package in &packages {
        minutes = minutes
            .checked_add(package.approved_minutes)
            .ok_or_else(|| malformed(kind))?;
        for (currency, amount) in &package.cost_by_currency {
            let entry = costs.entry(currency.clone()).or_insert(0);
            *entry = entry.checked_add(*amount).ok_or_else(|| malformed(kind))?;
        }
    }
    let summed: Vec<(String, i64)> = costs.into_iter().collect();
    if totals.approved_minutes != minutes || totals.cost_by_currency != summed {
        return Err(malformed(kind));
    }
    Ok(ProjectGraph {
        project,
        packages,
        tasks,
        actuals,
        edges,
        unassigned_tasks,
        can_read_costs: req_bool(data, "canReadCosts", kind)?,
        is_project_owner: req_bool(data, "isProjectOwner", kind)?,
        totals,
    })
}

fn data_of(body: &str) -> Result<Value, ProjectsError> {
    data_envelope(body).map_err(ProjectsError::Unavailable)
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
    if input.member_user_ids.iter().any(|member| {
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
    if !valid_command_key(&input.key) {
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
        return Err(ProjectsError::Invalid("Enter a valid due date.".to_owned()));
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
    if !valid_command_key(&input.key) {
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
        return Err(ProjectsError::Invalid("Enter a valid due date.".to_owned()));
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
    if !valid_command_key(&input.key) {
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

pub fn validate_milestone_placement(
    input: &MilestonePlacement,
    self_id: Option<&str>,
) -> Result<(), ProjectsError> {
    if input.parent_supplied {
        if let Some(parent) = &input.parent_milestone_id {
            if !bare_id(parent) || self_id == Some(parent.as_str()) {
                return Err(ProjectsError::Invalid(
                    "Choose a different parent package in this project.".to_owned(),
                ));
            }
        }
    }
    if let Some(ordinal) = input.ordinal_position {
        if !(0..=1_000_000).contains(&ordinal) {
            return Err(ProjectsError::Invalid(
                "Enter an order between 0 and 1000000.".to_owned(),
            ));
        }
    }
    if let Some(dependencies) = &input.depends_on_milestone_ids {
        if dependencies.len() > 50 {
            return Err(ProjectsError::Invalid(
                "Use at most fifty prerequisite milestones.".to_owned(),
            ));
        }
        let mut seen = std::collections::BTreeSet::new();
        for dependency in dependencies {
            if self_id == Some(dependency.as_str()) {
                return Err(ProjectsError::Invalid(
                    "A milestone cannot depend on itself.".to_owned(),
                ));
            }
            if !bare_id(dependency) || !seen.insert(dependency.clone()) {
                return Err(ProjectsError::Invalid(
                    "Prerequisite milestones must be unique current project milestones.".to_owned(),
                ));
            }
        }
    }
    Ok(())
}

fn placed_insert(map: &mut serde_json::Map<String, Value>, placement: &MilestonePlacement) {
    if placement.parent_supplied {
        let parent = match &placement.parent_milestone_id {
            Some(parent) => Value::String(parent.clone()),
            None => Value::Null,
        };
        map.insert("parentMilestoneId".to_owned(), parent);
    }
    if let Some(ordinal) = placement.ordinal_position {
        map.insert("ordinalPosition".to_owned(), Value::from(ordinal));
    }
    if let Some(dependencies) = &placement.depends_on_milestone_ids {
        map.insert(
            "dependsOnMilestoneIds".to_owned(),
            Value::Array(
                dependencies
                    .iter()
                    .map(|dependency| Value::String(dependency.clone()))
                    .collect(),
            ),
        );
    }
}

fn create_placed_body(input: &CreateMilestone, placement: &MilestonePlacement) -> String {
    let mut map = serde_json::Map::new();
    map.insert(
        "title".to_owned(),
        Value::String(js_trim(&input.title).to_owned()),
    );
    map.insert(
        "description".to_owned(),
        Value::String(js_trim(&input.description).to_owned()),
    );
    map.insert("dueAt".to_owned(), Value::String(input.due_at.clone()));
    map.insert(
        "ownerUserId".to_owned(),
        Value::String(input.owner_user_id.clone()),
    );
    map.insert(
        "reason".to_owned(),
        Value::String(js_trim(&input.reason).to_owned()),
    );
    placed_insert(&mut map, placement);
    Value::Object(map).to_string()
}

fn revise_placed_body(input: &ReviseMilestone, placement: &MilestonePlacement) -> String {
    let mut map = serde_json::Map::new();
    map.insert(
        "title".to_owned(),
        Value::String(js_trim(&input.title).to_owned()),
    );
    map.insert(
        "description".to_owned(),
        Value::String(js_trim(&input.description).to_owned()),
    );
    map.insert("dueAt".to_owned(), Value::String(input.due_at.clone()));
    map.insert(
        "ownerUserId".to_owned(),
        Value::String(input.owner_user_id.clone()),
    );
    map.insert(
        "expectedVersion".to_owned(),
        Value::from(input.expected_version),
    );
    map.insert(
        "reason".to_owned(),
        Value::String(js_trim(&input.reason).to_owned()),
    );
    placed_insert(&mut map, placement);
    Value::Object(map).to_string()
}

fn bare_id(value: &str) -> bool {
    !value.is_empty() && !value.chars().any(char::is_control) && !value.contains('/')
}

fn key_ok(key: &str) -> bool {
    valid_command_key(key)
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

fn work_log_receipt_of(data: &Value, input: &SaveWorkLog) -> Result<WorkLogReceipt, ProjectsError> {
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

fn decide_receipt_of(data: &Value, input: &DecideWorkLog) -> Result<DecideReceipt, ProjectsError> {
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

fn validate_task_approvers(
    assignee_user_id: &str,
    start_approvers: &[String],
    completion_approvers: &[String],
    due_present: bool,
) -> Result<(), ProjectsError> {
    for approvers in [start_approvers, completion_approvers] {
        if approvers.len() > 20 {
            return Err(ProjectsError::Invalid(
                "Use at most twenty approvers for one task phase.".to_owned(),
            ));
        }
        let mut seen: Vec<&str> = Vec::new();
        for approver in approvers {
            if approver.is_empty()
                || approver.chars().count() > 160
                || approver.chars().any(char::is_control)
            {
                return Err(ProjectsError::Invalid(
                    "Choose current active staff members as approvers.".to_owned(),
                ));
            }
            if seen.contains(&approver.as_str()) {
                return Err(ProjectsError::Invalid(
                    "Review the approver list.".to_owned(),
                ));
            }
            seen.push(approver.as_str());
            if approver == assignee_user_id {
                return Err(ProjectsError::Invalid(
                    "Approvers cannot include the assignee.".to_owned(),
                ));
            }
        }
    }
    if due_present {
        return Ok(());
    }
    if !start_approvers.is_empty() || !completion_approvers.is_empty() {
        return Err(ProjectsError::Invalid(
            "Set a due date for work that requires approval.".to_owned(),
        ));
    }
    Ok(())
}

fn validate_task_save_fields(
    title: &str,
    description: &str,
    assignee_user_id: &str,
    due_at: &Option<String>,
    start_approvers: &[String],
    completion_approvers: &[String],
) -> Result<(), ProjectsError> {
    let title_len = js_trim(title).chars().count();
    if !(2..=200).contains(&title_len) {
        return Err(ProjectsError::Invalid(
            "Enter a title of 2 to 200 characters.".to_owned(),
        ));
    }
    if js_trim(description).chars().count() > 10_000 {
        return Err(ProjectsError::Invalid(
            "Review the task details.".to_owned(),
        ));
    }
    if assignee_user_id.is_empty()
        || assignee_user_id.chars().count() > 160
        || assignee_user_id.chars().any(char::is_control)
    {
        return Err(ProjectsError::Invalid(
            "Choose a current active staff member as the assignee.".to_owned(),
        ));
    }
    if let Some(due_at) = due_at {
        if due_millis(due_at).is_none() {
            return Err(ProjectsError::Invalid("Enter a valid due date.".to_owned()));
        }
    }
    validate_task_approvers(
        assignee_user_id,
        start_approvers,
        completion_approvers,
        due_at.is_some(),
    )
}

pub fn validate_create_project_task(input: &CreateProjectTask) -> Result<(), ProjectsError> {
    if !bare_id(&input.project_id) {
        return Err(ProjectsError::Invalid(
            "Reload the project and try again.".to_owned(),
        ));
    }
    validate_task_save_fields(
        &input.title,
        &input.description,
        &input.assignee_user_id,
        &input.due_at,
        &input.start_approvers,
        &input.completion_approvers,
    )?;
    if !key_ok(&input.key) {
        return Err(ProjectsError::Invalid(
            "Reload the project tasks and try again.".to_owned(),
        ));
    }
    Ok(())
}

fn task_save_body(
    title: &str,
    description: &str,
    assignee_user_id: &str,
    project_id: &str,
    due_at: &Option<String>,
    start_approvers: &[String],
    completion_approvers: &[String],
    expected_version: i64,
    reason: &str,
) -> String {
    let mut body = serde_json::json!({
        "title": js_trim(title),
        "description": js_trim(description),
        "assigneeUserId": assignee_user_id,
        "projectId": project_id,
        "startApprovers": start_approvers,
        "completionApprovers": completion_approvers,
        "expectedVersion": expected_version,
        "reason": js_trim(reason),
    });
    body["dueAt"] = match due_at {
        Some(due_at) => serde_json::json!(due_at),
        None => serde_json::Value::Null,
    };
    body.to_string()
}

fn create_project_task_body(input: &CreateProjectTask) -> String {
    task_save_body(
        &input.title,
        &input.description,
        &input.assignee_user_id,
        &input.project_id,
        &input.due_at,
        &input.start_approvers,
        &input.completion_approvers,
        1,
        "",
    )
}

fn create_project_task_receipt_of(
    data: &Value,
    input: &CreateProjectTask,
) -> Result<CreateProjectTaskReceipt, ProjectsError> {
    let id = req_nonempty(data, "id", "project task create")?;
    let version = req_num(data, "version", "project task create")?;
    let state = req_text(data, "state", "project task create")?;
    let want_state = save_task_state(&input.start_approvers, &input.completion_approvers);
    if id != format!("task-{}", input.key) || version != 1 || state != want_state {
        return Err(malformed("project task create"));
    }
    Ok(CreateProjectTaskReceipt { id, version, state })
}

pub fn transition_task_states(
    action: &str,
    from_state: &str,
    has_start_approvers: bool,
    has_completion_approvers: bool,
) -> Option<Vec<&'static str>> {
    if !matches!(
        from_state,
        "draft"
            | "start_approval"
            | "ready"
            | "in_progress"
            | "completion_approval"
            | "rework"
            | "completed"
            | "cancelled"
    ) {
        return None;
    }
    let states = match action {
        "submit" => {
            if has_start_approvers {
                vec!["start_approval"]
            } else {
                vec!["ready"]
            }
        }
        "start" => vec!["in_progress"],
        "save-progress" => {
            if from_state == "rework" {
                vec!["rework"]
            } else {
                vec!["in_progress"]
            }
        }
        "complete" => {
            if has_completion_approvers {
                vec!["completion_approval"]
            } else {
                vec!["completed"]
            }
        }
        "approve" => {
            let mut out = vec!["ready", "completed"];
            if !out.contains(&from_state) {
                out.push(match from_state {
                    "draft" => "draft",
                    "start_approval" => "start_approval",
                    "ready" => "ready",
                    "in_progress" => "in_progress",
                    "completion_approval" => "completion_approval",
                    "rework" => "rework",
                    _ => return None,
                });
            }
            out
        }
        "reject" => {
            if from_state == "start_approval" {
                vec!["draft"]
            } else {
                vec!["rework"]
            }
        }
        "cancel" => vec!["cancelled"],
        _ => return None,
    };
    Some(states)
}

pub fn validate_revise_project_task(
    input: &ReviseProjectTask,
) -> Result<(), ProjectsError> {
    if !bare_id(&input.task_id) || !bare_id(&input.project_id) {
        return Err(ProjectsError::Invalid(
            "Reload the project task and try again.".to_owned(),
        ));
    }
    validate_task_save_fields(
        &input.title,
        &input.description,
        &input.assignee_user_id,
        &input.due_at,
        &input.start_approvers,
        &input.completion_approvers,
    )?;
    let reviewed = !input.start_approvers.is_empty() || !input.completion_approvers.is_empty();
    let reason_len = js_trim(&input.reason).chars().count();
    if reviewed && !(3..=2000).contains(&reason_len) {
        return Err(ProjectsError::Invalid(
            "Explain the material revision; approvals will restart.".to_owned(),
        ));
    }
    if !reviewed && reason_len > 2000 {
        return Err(ProjectsError::Invalid(
            "Enter a reason of 3 to 2000 characters.".to_owned(),
        ));
    }
    if input.expected_version < 1 {
        return Err(ProjectsError::Invalid(
            "Reload the project task and try again.".to_owned(),
        ));
    }
    if !key_ok(&input.key) {
        return Err(ProjectsError::Invalid(
            "Reload the project tasks and try again.".to_owned(),
        ));
    }
    Ok(())
}

pub fn validate_update_project_task(
    input: &UpdateProjectTask,
) -> Result<(), ProjectsError> {
    if !bare_id(&input.task_id) || !bare_id(&input.project_id) {
        return Err(ProjectsError::Invalid(
            "Reload the project task and try again.".to_owned(),
        ));
    }
    validate_task_save_fields(
        &input.title,
        &input.description,
        &input.assignee_user_id,
        &input.due_at,
        &input.start_approvers,
        &input.completion_approvers,
    )?;
    if input.expected_version < 1 {
        return Err(ProjectsError::Invalid(
            "Reload the project task and try again.".to_owned(),
        ));
    }
    if !key_ok(&input.key) {
        return Err(ProjectsError::Invalid(
            "Reload the project tasks and try again.".to_owned(),
        ));
    }
    Ok(())
}

pub fn validate_transition_project_task(
    input: &TransitionProjectTask,
) -> Result<(), ProjectsError> {
    if !bare_id(&input.task_id) {
        return Err(ProjectsError::Invalid(
            "Reload the project task and try again.".to_owned(),
        ));
    }
    if transition_task_states(
        &input.action,
        &input.from_state,
        input.has_start_approvers,
        input.has_completion_approvers,
    )
    .is_none()
    {
        return Err(ProjectsError::Invalid(
            "Choose an action available for this task.".to_owned(),
        ));
    }
    if input.expected_version < 1 {
        return Err(ProjectsError::Invalid(
            "Reload the project task and try again.".to_owned(),
        ));
    }
    let note = js_trim(&input.note);
    if note.chars().count() > 10_000 {
        return Err(ProjectsError::Invalid(
            "Use a shorter note.".to_owned(),
        ));
    }
    if input.action == "cancel" && note.is_empty() {
        return Err(ProjectsError::Invalid(
            "Explain why the task is being cancelled.".to_owned(),
        ));
    }
    if input.action == "complete" && input.has_completion_approvers && note.is_empty() {
        return Err(ProjectsError::Invalid(
            "Add a completion note for the reviewer.".to_owned(),
        ));
    }
    if let Some(set_id) = &input.attachment_set_id {
        if !bare_id(set_id)
            || !matches!(input.action.as_str(), "submit" | "save-progress" | "complete")
        {
            return Err(ProjectsError::Invalid(
                "Attach evidence only when submitting, saving progress, or completing the task."
                    .to_owned(),
            ));
        }
    }
    if !key_ok(&input.key) {
        return Err(ProjectsError::Invalid(
            "Reload the project tasks and try again.".to_owned(),
        ));
    }
    Ok(())
}

pub fn validate_delegate_project_task(
    input: &DelegateProjectTask,
) -> Result<(), ProjectsError> {
    if !bare_id(&input.task_id) {
        return Err(ProjectsError::Invalid(
            "Reload the project task and try again.".to_owned(),
        ));
    }
    if input.delegate_user_id.is_empty()
        || input.delegate_user_id.chars().count() > 160
        || input.delegate_user_id.chars().any(char::is_control)
    {
        return Err(ProjectsError::Invalid(
            "Choose a current active staff member as the delegate.".to_owned(),
        ));
    }
    if due_millis(&input.expires_at).is_none() {
        return Err(ProjectsError::Invalid(
            "Enter a valid delegation expiry.".to_owned(),
        ));
    }
    let reason_len = js_trim(&input.reason).chars().count();
    if !(3..=2000).contains(&reason_len) {
        return Err(ProjectsError::Invalid(
            "Enter a reason of 3 to 2000 characters.".to_owned(),
        ));
    }
    if input.expected_version < 1 {
        return Err(ProjectsError::Invalid(
            "Reload the project task and try again.".to_owned(),
        ));
    }
    if !key_ok(&input.key) {
        return Err(ProjectsError::Invalid(
            "Reload the project tasks and try again.".to_owned(),
        ));
    }
    Ok(())
}

pub fn validate_revoke_project_task_delegation(
    input: &RevokeProjectTaskDelegation,
) -> Result<(), ProjectsError> {
    if !bare_id(&input.task_id) || !bare_id(&input.delegation_id) {
        return Err(ProjectsError::Invalid(
            "Reload the project task and try again.".to_owned(),
        ));
    }
    let reason_len = js_trim(&input.reason).chars().count();
    if !(3..=2000).contains(&reason_len) {
        return Err(ProjectsError::Invalid(
            "Enter a reason of 3 to 2000 characters.".to_owned(),
        ));
    }
    if input.expected_version < 1 {
        return Err(ProjectsError::Invalid(
            "Reload the project task and try again.".to_owned(),
        ));
    }
    if !key_ok(&input.key) {
        return Err(ProjectsError::Invalid(
            "Reload the project tasks and try again.".to_owned(),
        ));
    }
    Ok(())
}

fn revise_project_task_body(input: &ReviseProjectTask) -> String {
    task_save_body(
        &input.title,
        &input.description,
        &input.assignee_user_id,
        &input.project_id,
        &input.due_at,
        &input.start_approvers,
        &input.completion_approvers,
        input.expected_version,
        &input.reason,
    )
}

fn update_project_task_body(input: &UpdateProjectTask) -> String {
    task_save_body(
        &input.title,
        &input.description,
        &input.assignee_user_id,
        &input.project_id,
        &input.due_at,
        &input.start_approvers,
        &input.completion_approvers,
        input.expected_version,
        "",
    )
}

fn save_task_state(start_approvers: &[String], completion_approvers: &[String]) -> &'static str {
    if start_approvers.is_empty() && completion_approvers.is_empty() {
        "ready"
    } else {
        "draft"
    }
}

fn transition_project_task_body(input: &TransitionProjectTask) -> String {
    let sets: Vec<String> = input
        .attachment_set_id
        .iter()
        .map(|found| js_trim(found).to_owned())
        .filter(|found| !found.is_empty())
        .collect();
    serde_json::json!({
        "action": input.action,
        "expectedVersion": input.expected_version,
        "note": js_trim(&input.note),
        "attachmentSetIds": sets,
    })
    .to_string()
}

fn delegate_project_task_body(input: &DelegateProjectTask) -> String {
    serde_json::json!({
        "delegateUserId": input.delegate_user_id,
        "expiresAt": input.expires_at,
        "expectedVersion": input.expected_version,
        "reason": js_trim(&input.reason),
    })
    .to_string()
}

fn revoke_project_task_delegation_body(
    input: &RevokeProjectTaskDelegation,
) -> String {
    serde_json::json!({
        "delegationId": input.delegation_id,
        "expectedVersion": input.expected_version,
        "reason": js_trim(&input.reason),
    })
    .to_string()
}

fn project_task_receipt_of(
    data: &Value,
    task_id: &str,
    expected_version: i64,
    states: &[&str],
    kind: &str,
) -> Result<ProjectTaskReceipt, ProjectsError> {
    let id = req_nonempty(data, "id", kind)?;
    let version = req_num(data, "version", kind)?;
    let state = req_text(data, "state", kind)?;
    if id != task_id
        || version != expected_version + 1
        || !states.iter().any(|seen| *seen == state)
    {
        return Err(malformed(kind));
    }
    Ok(ProjectTaskReceipt { id, version, state })
}

fn approver_json_list(row: &Value, key: &str, kind: &str) -> Result<Vec<String>, ProjectsError> {
    let raw = req_text(row, key, kind)?;
    let parsed: Vec<Value> = serde_json::from_str(&raw).map_err(|_| malformed(kind))?;
    let mut out: Vec<String> = Vec::new();
    for value in &parsed {
        let found = value
            .as_str()
            .filter(|seen| !seen.is_empty())
            .ok_or_else(|| malformed(kind))?;
        if out.iter().any(|seen| seen == found) {
            return Err(malformed(kind));
        }
        out.push(found.to_owned());
    }
    if out.len() > 20 {
        return Err(malformed(kind));
    }
    Ok(out)
}

fn project_task_detail_of(
    data: &Value,
    task_id: &str,
) -> Result<ProjectTaskDetail, ProjectsError> {
    let row = data.get("task").ok_or_else(|| malformed("project task"))?;
    let task = project_task_of(row)?;
    if task.id != task_id {
        return Err(malformed("project task"));
    }
    let start_approvers = approver_json_list(row, "start_approvers_json", "project task")?;
    let completion_approvers =
        approver_json_list(row, "completion_approvers_json", "project task")?;
    let has_start_approvers = !start_approvers.is_empty();
    let has_completion_approvers = !completion_approvers.is_empty();
    let raw_actions = data
        .get("permitted_actions")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed("project task"))?;
    let mut permitted_actions: Vec<String> = Vec::new();
    for found in raw_actions {
        let action = found
            .as_str()
            .filter(|value| {
                matches!(
                    *value,
                    "edit"
                        | "revise"
                        | "cancel"
                        | "delegate"
                        | "start"
                        | "save-progress"
                        | "complete"
                        | "submit"
                        | "approve"
                        | "reject"
                )
            })
            .ok_or_else(|| malformed("project task"))?;
        if permitted_actions.iter().any(|seen| seen == action) {
            return Err(malformed("project task"));
        }
        permitted_actions.push(action.to_owned());
    }
    let blocked_reason = match data.get("blocked_reason") {
        Some(Value::Null) => None,
        Some(Value::String(found)) => Some(found.clone()),
        _ => return Err(malformed("project task")),
    };
    let approval = data
        .get("approval")
        .ok_or_else(|| malformed("project task"))?;
    let can_decide = approval
        .get("can_decide")
        .and_then(Value::as_bool)
        .ok_or_else(|| malformed("project task"))?;
    let approval_state = req_nonempty(approval, "state", "project task")?;
    let approval_phase = approval_opt_text(approval, "phase", "project task")?;
    if approval_phase.as_deref() == Some("") {
        return Err(malformed("project task"));
    }
    let approval_blocked_reason =
        approval_opt_text(approval, "blocked_reason", "project task")?;
    let approval_steps = approval_steps_of(approval)?;
    let active_delegation = match data.get("delegation") {
        Some(Value::Null) => None,
        Some(found) => {
            let id = req_nonempty(found, "id", "project task")?;
            let delegate_user_id = req_nonempty(found, "delegate_user_id", "project task")?;
            let expires_at = req_num(found, "expires_at", "project task")?;
            let version = req_num(found, "version", "project task")?;
            if expires_at < 0 || version < 1 {
                return Err(malformed("project task"));
            }
            Some(ProjectTaskDelegation {
                id,
                delegate_user_id,
                expires_at,
                version,
            })
        }
        None => return Err(malformed("project task")),
    };
    let options = project_task_detail_options_of(data, &permitted_actions, &task.state)?;
    Ok(ProjectTaskDetail {
        task,
        permitted_actions,
        blocked_reason,
        can_decide,
        approval_state,
        approval_phase,
        approval_blocked_reason,
        approval_steps,
        has_start_approvers,
        has_completion_approvers,
        start_approvers,
        completion_approvers,
        active_delegation,
        options,
    })
}

fn approval_opt_text(
    row: &Value,
    key: &str,
    kind: &str,
) -> Result<Option<String>, ProjectsError> {
    match row.get(key) {
        Some(Value::Null) => Ok(None),
        Some(Value::String(found)) => Ok(Some(found.clone())),
        _ => Err(malformed(kind)),
    }
}

fn approval_steps_of(
    approval: &Value,
) -> Result<Vec<ProjectTaskApprovalStep>, ProjectsError> {
    let kind = "project task";
    let rows = approval
        .get("steps")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed(kind))?;
    if rows.len() > 100 {
        return Err(malformed(kind));
    }
    let mut steps = Vec::new();
    let mut ids = std::collections::BTreeSet::new();
    let mut ordinals = std::collections::BTreeSet::new();
    for row in rows {
        let ordinal = req_num(row, "ordinal", kind)?;
        let decided_at = match row.get("decidedAt") {
            Some(Value::Null) => None,
            Some(found) => Some(
                found
                    .as_i64()
                    .filter(|value| *value >= 0)
                    .ok_or_else(|| malformed(kind))?,
            ),
            None => return Err(malformed(kind)),
        };
        let decision = match row.get("decision") {
            Some(Value::Null) => None,
            Some(found) => Some(ProjectTaskApprovalDecision {
                action: req_nonempty(found, "action", kind)?,
                actor_user_id: req_nonempty(found, "actorUserId", kind)?,
                actor_name: approval_opt_text(found, "actorName", kind)?,
                reason: req_text(found, "reason", kind)?,
                created_at: req_num(found, "createdAt", kind)?,
            }),
            None => return Err(malformed(kind)),
        };
        if let Some(decision) = &decision {
            if decision.created_at < 0 || decided_at != Some(decision.created_at) {
                return Err(malformed(kind));
            }
        } else if decided_at.is_some() {
            return Err(malformed(kind));
        }
        let step = ProjectTaskApprovalStep {
            id: req_nonempty(row, "id", kind)?,
            ordinal,
            approver_user_id: req_nonempty(row, "approverUserId", kind)?,
            approver_name: approval_opt_text(row, "approverName", kind)?,
            authority: req_nonempty(row, "authority", kind)?,
            state: req_nonempty(row, "state", kind)?,
            required_role: approval_opt_text(row, "requiredRole", kind)?,
            stage: approval_opt_text(row, "stage", kind)?,
            route_snapshot_json: approval_opt_text(row, "routeSnapshotJson", kind)?,
            decided_at,
            decision,
        };
        if ordinal < 0 || !ids.insert(step.id.clone()) || !ordinals.insert(step.ordinal) {
            return Err(malformed(kind));
        }
        steps.push(step);
    }
    Ok(steps)
}

pub fn handoff_next_state(action: &str) -> Option<&'static str> {
    match action {
        "prepare-handoff" => Some("handoff_pending"),
        "accept-handoff" => Some("completed"),
        "reject-handoff" | "cancel-handoff" | "reopen" => Some("active"),
        _ => None,
    }
}

pub fn validate_prepare_handoff(input: &PrepareHandoff) -> Result<(), ProjectsError> {
    if !bare_id(&input.project_id) || !bare_id(&input.recipient_id) {
        return Err(ProjectsError::Invalid(
            "Choose a recipient from the project members.".to_owned(),
        ));
    }
    if input.expected_version < 1 {
        return Err(ProjectsError::Invalid(
            "Reload the project and try again.".to_owned(),
        ));
    }
    let evidence_len = js_trim(&input.evidence).chars().count();
    if !(3..=10_000).contains(&evidence_len) {
        return Err(ProjectsError::Invalid(
            "Enter evidence of 3 to 10000 characters.".to_owned(),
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
            "Reload the handoffs and try again.".to_owned(),
        ));
    }
    Ok(())
}

fn prepare_handoff_body(input: &PrepareHandoff) -> String {
    serde_json::json!({
        "action": "prepare-handoff",
        "expectedVersion": input.expected_version,
        "recipientId": input.recipient_id,
        "evidence": js_trim(&input.evidence),
        "reason": js_trim(&input.reason),
    })
    .to_string()
}

pub fn validate_decide_handoff(input: &DecideHandoff) -> Result<(), ProjectsError> {
    if !bare_id(&input.project_id) || !bare_id(&input.handoff_id) {
        return Err(ProjectsError::Invalid(
            "Reload the handoff and try again.".to_owned(),
        ));
    }
    if handoff_next_state(&input.action).is_none() || input.action == "prepare-handoff" {
        return Err(ProjectsError::Invalid(
            "Choose an action available for this handoff.".to_owned(),
        ));
    }
    if input.expected_version < 1 || input.handoff_version < 1 {
        return Err(ProjectsError::Invalid(
            "Reload the handoffs and try again.".to_owned(),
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
            "Reload the handoffs and try again.".to_owned(),
        ));
    }
    Ok(())
}

fn decide_handoff_body(input: &DecideHandoff) -> String {
    serde_json::json!({
        "action": input.action,
        "expectedVersion": input.expected_version,
        "handoffId": input.handoff_id,
        "handoffVersion": input.handoff_version,
        "reason": js_trim(&input.reason),
    })
    .to_string()
}

fn handoff_receipt_of(
    data: &Value,
    project_id: &str,
    want_handoff_id: &str,
    want_state: &str,
    expected_version: i64,
) -> Result<HandoffReceipt, ProjectsError> {
    let id = req_nonempty(data, "id", "handoff")?;
    let version = req_num(data, "version", "handoff")?;
    let state = req_text(data, "status", "handoff")?;
    let handoff_id = req_nonempty(data, "handoffId", "handoff")?;
    let snapshot_sha256 = sha256_of(data, "snapshotSha256", "handoff")?;
    let want_version = expected_version.checked_add(1).unwrap_or(-1);
    if id != project_id
        || version != want_version
        || state != want_state
        || handoff_id != want_handoff_id
    {
        return Err(malformed("handoff"));
    }
    Ok(HandoffReceipt {
        id,
        version,
        state,
        handoff_id,
        snapshot_sha256,
    })
}

fn structure_shape(
    project_id: &str,
    second_id: &str,
    milestone_id: &str,
) -> Result<(), ProjectsError> {
    if !bare_id(project_id) || !bare_id(second_id) || !bare_id(milestone_id) {
        return Err(ProjectsError::Invalid(
            "Review the selected task, work package, source and versions.".to_owned(),
        ));
    }
    Ok(())
}

fn structure_reason(reason: &str) -> Result<(), ProjectsError> {
    let reason_len = js_trim(reason).chars().count();
    if !(3..=2000).contains(&reason_len) {
        return Err(ProjectsError::Invalid(
            "Enter a reason of 3 to 2000 characters.".to_owned(),
        ));
    }
    Ok(())
}

fn structure_key(key: &str) -> Result<(), ProjectsError> {
    if !key_ok(key) {
        return Err(ProjectsError::Invalid(
            "Reload the work breakdown and try again.".to_owned(),
        ));
    }
    Ok(())
}

pub fn validate_assign_task(input: &AssignTask) -> Result<(), ProjectsError> {
    structure_shape(&input.project_id, &input.task_id, &input.milestone_id)?;
    if input.expected_version < 1
        || input.task_version < 1
        || input.milestone_version < 1
        || input.binding_version < 0
    {
        return Err(ProjectsError::Invalid(
            "Review the selected task, work package, source and versions.".to_owned(),
        ));
    }
    structure_reason(&input.reason)?;
    structure_key(&input.key)
}

fn assign_task_body(input: &AssignTask) -> String {
    serde_json::json!({
        "action": "assign-task",
        "expectedVersion": input.expected_version,
        "taskId": input.task_id,
        "taskVersion": input.task_version,
        "milestoneId": input.milestone_id,
        "milestoneVersion": input.milestone_version,
        "bindingVersion": input.binding_version,
        "reason": js_trim(&input.reason),
    })
    .to_string()
}

pub fn validate_unassign_task(input: &UnassignTask) -> Result<(), ProjectsError> {
    structure_shape(&input.project_id, &input.task_id, "milestone")?;
    if input.expected_version < 1 || input.task_version < 1 || input.binding_version < 1 {
        return Err(ProjectsError::Invalid(
            "Review the selected task, work package, source and versions.".to_owned(),
        ));
    }
    structure_reason(&input.reason)?;
    structure_key(&input.key)
}

fn unassign_task_body(input: &UnassignTask) -> String {
    serde_json::json!({
        "action": "unassign-task",
        "expectedVersion": input.expected_version,
        "taskId": input.task_id,
        "taskVersion": input.task_version,
        "bindingVersion": input.binding_version,
        "reason": js_trim(&input.reason),
    })
    .to_string()
}

pub fn validate_link_actual(input: &LinkActual) -> Result<(), ProjectsError> {
    structure_shape(&input.project_id, &input.source_id, &input.milestone_id)?;
    if !matches!(input.source_kind.as_str(), "work_log" | "cost_allocation") {
        return Err(ProjectsError::Invalid(
            "Choose an approved project time or cost source.".to_owned(),
        ));
    }
    if input.expected_version < 1 || input.milestone_version < 1 || input.source_version < 1 {
        return Err(ProjectsError::Invalid(
            "Review the selected task, work package, source and versions.".to_owned(),
        ));
    }
    structure_reason(&input.reason)?;
    structure_key(&input.key)
}

fn link_actual_body(input: &LinkActual) -> String {
    serde_json::json!({
        "action": "link-actual",
        "expectedVersion": input.expected_version,
        "milestoneId": input.milestone_id,
        "milestoneVersion": input.milestone_version,
        "sourceKind": input.source_kind,
        "sourceId": input.source_id,
        "sourceVersion": input.source_version,
        "reason": js_trim(&input.reason),
    })
    .to_string()
}

fn opt_nonempty(data: &Value, key: &str, kind: &str) -> Result<Option<String>, ProjectsError> {
    match data.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(found)) if !found.is_empty() => Ok(Some(found.clone())),
        _ => Err(malformed(kind)),
    }
}

fn structure_receipt_of(
    data: &Value,
    project_id: &str,
    expected_version: i64,
    want: &StructureReceipt,
) -> Result<StructureReceipt, ProjectsError> {
    let id = req_nonempty(data, "id", "structure")?;
    let version = req_num(data, "version", "structure")?;
    let status = req_text(data, "status", "structure")?;
    let task_id = opt_nonempty(data, "taskId", "structure")?;
    let binding_version = match data.get("bindingVersion") {
        None | Some(Value::Null) => None,
        Some(Value::Number(found)) => found
            .as_i64()
            .map(Some)
            .ok_or_else(|| malformed("structure"))?,
        _ => return Err(malformed("structure")),
    };
    let actual_id = opt_nonempty(data, "actualId", "structure")?;
    let want_version = expected_version.checked_add(1).unwrap_or(-1);
    if id != project_id
        || version != want_version
        || status != "active"
        || task_id != want.task_id
        || binding_version != want.binding_version
        || actual_id != want.actual_id
    {
        return Err(malformed("structure"));
    }
    Ok(StructureReceipt {
        id,
        version,
        status,
        task_id,
        binding_version,
        actual_id,
    })
}

pub fn validate_bind_attachment(input: &BindAttachment) -> Result<(), ProjectsError> {
    if !bare_id(&input.set_id) || input.expected_target_version < 1 || !key_ok(&input.key) {
        return Err(ProjectsError::Invalid(
            "Reload the attachment sets and try again.".to_owned(),
        ));
    }
    Ok(())
}

fn bind_attachment_body(input: &BindAttachment) -> String {
    serde_json::json!({
        "expectedTargetVersion": input.expected_target_version,
    })
    .to_string()
}

fn bind_receipt_of(
    data: &Value,
    set_id: &str,
    expected_target_version: i64,
) -> Result<BindReceipt, ProjectsError> {
    let id = req_nonempty(data, "id", "attachment bind")?;
    let version = req_num(data, "version", "attachment bind")?;
    let status = req_text(data, "status", "attachment bind")?;
    let owner_version = req_num(data, "ownerVersion", "attachment bind")?;
    let attachment_set_id = req_nonempty(data, "attachmentSetId", "attachment bind")?;
    let attachment_link_id = req_nonempty(data, "attachmentLinkId", "attachment bind")?;
    let echoed_set_id = req_nonempty(data, "setId", "attachment bind")?;
    let manifest = data
        .get("manifest")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed("attachment bind"))?;
    if manifest.is_empty() {
        return Err(malformed("attachment bind"));
    }
    for item in manifest {
        let bytes = req_num(item, "bytes", "attachment bind")?;
        if bytes < 1 {
            return Err(malformed("attachment bind"));
        }
        req_nonempty(item, "linkId", "attachment bind")?;
        req_nonempty(item, "sourceId", "attachment bind")?;
        req_nonempty(item, "purposeKey", "attachment bind")?;
        req_nonempty(item, "mediaType", "attachment bind")?;
        sha256_of(item, "checksumSha256", "attachment bind")?;
    }
    let first = &manifest[0];
    let first_link = req_nonempty(first, "linkId", "attachment bind")?;
    let first_source = req_nonempty(first, "sourceId", "attachment bind")?;
    let want_version = expected_target_version.checked_add(1).unwrap_or(-1);
    if version != want_version
        || owner_version != want_version
        || status != "bound"
        || attachment_set_id != set_id
        || echoed_set_id != set_id
        || first_link != attachment_link_id
        || first_source != id
    {
        return Err(malformed("attachment bind"));
    }
    Ok(BindReceipt {
        id,
        version,
        status,
        owner_version,
        attachment_set_id,
        attachment_link_id,
    })
}

const ATTACHMENT_PURPOSES: [&str; 3] = ["project_document", "deliverable", "handoff"];
const UPLOAD_MAX_BYTES: i64 = 10 * 1024 * 1024;

fn media_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 100
        && !value
            .chars()
            .any(|c| char::is_control(c) || char::is_whitespace(c))
}

pub fn validate_create_attachment_set(input: &CreateAttachmentSet) -> Result<(), ProjectsError> {
    let reload = || ProjectsError::Invalid("Reload the project and try again.".to_owned());
    if input.target_type != "project"
        || !bare_id(&input.target_id)
        || input.component_kind != "record"
        || !ATTACHMENT_PURPOSES.contains(&input.purpose_key.as_str())
        || input.expected_target_version < 1
        || !key_ok(&input.key)
    {
        return Err(reload());
    }
    if let Some(component_ref) = &input.component_ref {
        let trimmed = js_trim(component_ref);
        if trimmed.is_empty()
            || trimmed.encode_utf16().count() > 180
            || trimmed.chars().any(char::is_control)
        {
            return Err(reload());
        }
    }
    Ok(())
}

fn create_set_body(input: &CreateAttachmentSet) -> String {
    let mut body = serde_json::json!({
        "targetType": input.target_type,
        "targetId": input.target_id,
        "componentKind": input.component_kind,
        "purposeKey": input.purpose_key,
        "expectedTargetVersion": input.expected_target_version,
    });
    if let Some(component_ref) = &input.component_ref {
        body["componentRef"] = Value::String(js_trim(component_ref).to_owned());
    }
    body.to_string()
}

fn create_set_of(
    data: &Value,
    input: &CreateAttachmentSet,
) -> Result<AttachmentSet, ProjectsError> {
    let set = attachment_set_of(data)?;
    let want_ref = input
        .component_ref
        .as_deref()
        .map(js_trim)
        .filter(|value| !value.is_empty());
    if set.target_type != "project"
        || set.target_id != input.target_id
        || set.component_kind != "record"
        || set.purpose_key != input.purpose_key
        || set.expected_target_version != input.expected_target_version
        || set.component_ref.as_deref() != want_ref
        || set.state != "draft"
    {
        return Err(malformed("attachment set"));
    }
    Ok(set)
}

pub fn validate_reserve_attachment_file(
    input: &ReserveAttachmentFile,
) -> Result<(), ProjectsError> {
    let reload = || ProjectsError::Invalid("Reload the file set and try again.".to_owned());
    let filename = js_trim(&input.filename);
    if !bare_id(&input.set_id)
        || filename.is_empty()
        || filename.encode_utf16().count() > 255
        || filename.chars().any(char::is_control)
        || !media_ok(&input.media_type)
        || !(1..=UPLOAD_MAX_BYTES).contains(&input.bytes)
        || !key_ok(&input.key)
    {
        return Err(reload());
    }
    if let Some(caption) = &input.caption {
        if js_trim(caption).encode_utf16().count() > 1000 {
            return Err(reload());
        }
    }
    if let Some(supersedes) = &input.supersedes_link_id {
        if !bare_id(supersedes) {
            return Err(reload());
        }
    }
    Ok(())
}

fn reserve_file_body(input: &ReserveAttachmentFile) -> String {
    let mut body = serde_json::json!({
        "filename": input.filename,
        "mediaType": input.media_type,
        "bytes": input.bytes,
    });
    if let Some(caption) = &input.caption {
        body["caption"] = Value::String(caption.clone());
    }
    if let Some(supersedes) = &input.supersedes_link_id {
        body["supersedesLinkId"] = Value::String(supersedes.clone());
    }
    body.to_string()
}

fn reserve_receipt_of(
    data: &Value,
    slug: &str,
    base: &str,
) -> Result<ReserveReceipt, ProjectsError> {
    let upload_id = req_nonempty(data, "uploadIntentId", "attachment reserve")?;
    let link_id = req_nonempty(data, "attachmentLinkId", "attachment reserve")?;
    let upload_url = req_nonempty(data, "uploadUrl", "attachment reserve")?;
    let expires_at = req_num(data, "expiresAt", "attachment reserve")?;
    let path = format!(
        "/api/v1/holdings/{}/project-attachments/uploads/{}/content",
        escape(slug),
        escape(&upload_id)
    );
    let url_ok = upload_url == path || upload_url == format!("{base}{path}");
    if expires_at < 1 || !url_ok {
        return Err(malformed("attachment reserve"));
    }
    Ok(ReserveReceipt {
        upload_id,
        link_id,
        upload_url,
        expires_at,
    })
}

pub fn validate_complete_attachment_upload(
    input: &CompleteAttachmentUpload,
) -> Result<(), ProjectsError> {
    if !bare_id(&input.upload_id)
        || !media_ok(&input.media_type)
        || input.bytes.is_empty()
        || input.bytes.len() as i64 > UPLOAD_MAX_BYTES
    {
        return Err(ProjectsError::Invalid(
            "Reload the upload and try again.".to_owned(),
        ));
    }
    Ok(())
}

fn scan_attempts_of(row: &Value, kind: &str) -> Result<i64, ProjectsError> {
    let scan = row
        .get("scan")
        .and_then(Value::as_object)
        .ok_or_else(|| malformed(kind))?;
    let attempts = scan
        .get("attempts")
        .and_then(Value::as_i64)
        .ok_or_else(|| malformed(kind))?;
    if attempts < 0 {
        return Err(malformed(kind));
    }
    Ok(attempts)
}

fn complete_receipt_of(data: &Value, upload_id: &str) -> Result<CompleteReceipt, ProjectsError> {
    let kind = "attachment upload";
    let found_id = req_nonempty(data, "uploadIntentId", kind)?;
    let link_id = req_nonempty(data, "attachmentLinkId", kind)?;
    let set_id = req_nonempty(data, "attachmentSetId", kind)?;
    let source_id = req_nonempty(data, "sourceId", kind)?;
    let state = req_nonempty(data, "state", kind)?;
    let status = req_text(data, "status", kind)?;
    let replay = req_bool(data, "replay", kind)?;
    let scan_attempts = scan_attempts_of(data, kind)?;
    if found_id != upload_id
        || !matches!(
            status.as_str(),
            "scan_pending"
                | "available"
                | "scan_receipt_invalid"
                | "malware_rejected"
                | "scan_error"
                | "destroyed"
        )
    {
        return Err(malformed(kind));
    }
    Ok(CompleteReceipt {
        upload_id: found_id,
        link_id,
        set_id,
        source_id,
        state,
        status,
        scan_attempts,
        replay,
    })
}

fn upload_status_of(data: &Value, upload_id: &str) -> Result<UploadStatus, ProjectsError> {
    let kind = "attachment upload status";
    let found_id = req_nonempty(data, "uploadIntentId", kind)?;
    let link_id = req_nonempty(data, "attachmentLinkId", kind)?;
    let set_id = req_nonempty(data, "attachmentSetId", kind)?;
    let link_state = req_nonempty(data, "linkState", kind)?;
    let status = req_nonempty(data, "status", kind)?;
    let bindable = req_bool(data, "bindable", kind)?;
    let expires_at = req_num(data, "expiresAt", kind)?;
    let scan_attempts = scan_attempts_of(data, kind)?;
    let scanned_at = opt_num(data, "scannedAt", kind)?;
    if found_id != upload_id
        || expires_at < 1
        || scanned_at == Some(0)
        || (bindable && link_state != "draft")
    {
        return Err(malformed(kind));
    }
    Ok(UploadStatus {
        upload_id: found_id,
        link_id,
        set_id,
        source_id: opt_nonempty(data, "sourceId", kind)?,
        source_state: opt_nonempty(data, "sourceState", kind)?,
        link_state,
        status,
        scan_attempts,
        bindable,
        scanned_at,
        expires_at,
    })
}

fn attachment_link_status_of(
    data: &Value,
    link_id: &str,
) -> Result<AttachmentLinkStatus, ProjectsError> {
    let kind = "attachment link status";
    let found_id = req_nonempty(data, "linkId", kind)?;
    let set_id = req_nonempty(data, "setId", kind)?;
    let link_state = req_nonempty(data, "linkState", kind)?;
    let scan = data
        .get("scan")
        .and_then(Value::as_object)
        .ok_or_else(|| malformed(kind))?;
    let scan_row = Value::Object(scan.clone());
    let scan_attempts = scan_attempts_of(data, kind)?;
    let scan_last_result = opt_nonempty(&scan_row, "lastResult", kind)?;
    let scan_last_error = opt_nonempty(&scan_row, "lastError", kind)?;
    let scan_signature = opt_nonempty(&scan_row, "signature", kind)?;
    let scan_definition_updated_at = opt_num(&scan_row, "definitionUpdatedAt", kind)?;
    let scan_scanned_at = opt_num(&scan_row, "scannedAt", kind)?;
    let preview_available = req_bool(data, "previewAvailable", kind)?;
    let bindable = req_bool(data, "bindable", kind)?;
    let expires_at = req_num(data, "expiresAt", kind)?;
    let bound_at = opt_num(data, "boundAt", kind)?;
    let withdrawn_at = opt_num(data, "withdrawnAt", kind)?;
    let source_state = opt_nonempty(data, "sourceState", kind)?;
    if found_id != link_id
        || expires_at < 1
        || scan_definition_updated_at == Some(0)
        || scan_scanned_at == Some(0)
        || (bindable
            && (source_state.as_deref() != Some("available") || link_state != "draft"))
    {
        return Err(malformed(kind));
    }
    Ok(AttachmentLinkStatus {
        link_id: found_id,
        set_id,
        source_id: opt_nonempty(data, "sourceId", kind)?,
        source_state,
        link_state,
        scan_attempts,
        scan_last_result,
        scan_last_error,
        scan_signature,
        scan_definition_updated_at,
        scan_scanned_at,
        preview_available,
        bindable,
        expires_at,
        bound_at,
        withdrawn_at,
    })
}

fn worker_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 180
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn worker_hex64(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn worker_account_of(row: &Value, kind: &str) -> Result<WorkerAccount, ProjectsError> {
    Ok(WorkerAccount {
        id: req_nonempty(row, "id", kind)?,
        name: req_nonempty(row, "name", kind)?,
        email: req_nonempty(row, "email", kind)?,
    })
}

fn worker_accounts_of(data: &Value) -> Result<WorkerAccountsPage, ProjectsError> {
    let kind = "worker account";
    let company_id = req_nonempty(data, "companyId", kind)?;
    let items = worker_rows(data, "accounts", kind)?
        .iter()
        .map(|row| worker_account_of(row, kind))
        .collect::<Result<Vec<WorkerAccount>, ProjectsError>>()?;
    let mut seen = BTreeSet::new();
    if items.len() > 50 || items.iter().any(|found| !seen.insert(found.id.clone())) {
        return Err(malformed(kind));
    }
    Ok(WorkerAccountsPage { company_id, items })
}

fn worker_people_of(data: &Value) -> Result<WorkerPeoplePage, ProjectsError> {
    let kind = "worker profile";
    let company_id = req_nonempty(data, "companyId", kind)?;
    let rows = data
        .get("people")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed(kind))?;
    let mut items = Vec::with_capacity(rows.len());
    let mut seen = BTreeSet::new();
    for row in rows {
        let version = req_num(row, "version", kind)?;
        let engagement_version = req_num(row, "engagementVersion", kind)?;
        if version < 1 || engagement_version < 1 {
            return Err(malformed(kind));
        }
        let item = WorkerPersonOption {
            id: req_nonempty(row, "id", kind)?,
            legal_name: req_nonempty(row, "legalName", kind)?,
            version,
            engagement_id: req_nonempty(row, "engagementId", kind)?,
            engagement_version,
        };
        if !seen.insert(item.id.clone()) {
            return Err(malformed(kind));
        }
        items.push(item);
    }
    if items.len() > 50 {
        return Err(malformed(kind));
    }
    Ok(WorkerPeoplePage { company_id, items })
}

fn worker_rows<'a>(row: &'a Value, key: &str, kind: &str) -> Result<&'a [Value], ProjectsError> {
    row.get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| malformed(kind))
}

fn worker_startup_of(data: &Value) -> Result<WorkerStartupView, ProjectsError> {
    let kind = "worker startup";
    let readiness = req_text(data, "readiness", kind)?;
    if !matches!(
        readiness.as_str(),
        "selection-required"
            | "account-required"
            | "schema-required"
            | "person-required"
            | "link-required"
            | "placement-required"
            | "placement-pending"
            | "ready"
            | "ambiguous"
            | "unsupported-person"
            | "authority-required"
            | "purchase-required"
    ) {
        return Err(malformed(kind));
    }
    let context_key = match data.get("contextKey") {
        Some(Value::Null) => None,
        Some(Value::String(found)) if worker_hex64(found) => Some(found.clone()),
        _ => return Err(malformed(kind)),
    };
    let account = match data.get("account") {
        Some(Value::Null) => None,
        Some(row) => Some(worker_account_of(row, kind)?),
        None => return Err(malformed(kind)),
    };
    let person = match data.get("person") {
        Some(Value::Null) => None,
        Some(row) => {
            let version = req_num(row, "version", kind)?;
            if version < 1 {
                return Err(malformed(kind));
            }
            Some(WorkerPersonRef {
                id: req_nonempty(row, "id", kind)?,
                legal_name: req_nonempty(row, "legalName", kind)?,
                version,
            })
        }
        None => return Err(malformed(kind)),
    };
    let engagement = match data.get("engagement") {
        Some(Value::Null) => None,
        Some(row) => {
            let version = req_num(row, "version", kind)?;
            if version < 1 {
                return Err(malformed(kind));
            }
            Some(WorkerEngagement {
                id: req_nonempty(row, "id", kind)?,
                version,
                status: req_nonempty(row, "status", kind)?,
                branch_id: opt_nonempty(row, "branchId", kind)?,
                department_id: opt_nonempty(row, "departmentId", kind)?,
                position_id: opt_nonempty(row, "positionId", kind)?,
                level_id: opt_nonempty(row, "levelId", kind)?,
                manager_person_id: opt_nonempty(row, "managerPersonId", kind)?,
                start_date: req_nonempty(row, "startDate", kind)?,
                currency: req_nonempty(row, "currency", kind)?,
                job_title: req_nonempty(row, "jobTitle", kind)?,
            })
        }
        None => return Err(malformed(kind)),
    };
    let placement = match data.get("placement") {
        Some(Value::Null) => None,
        Some(row) => Some(WorkerPlacementRef {
            id: req_nonempty(row, "id", kind)?,
            status: req_nonempty(row, "status", kind)?,
            version: {
                let version = req_num(row, "version", kind)?;
                if version < 1 {
                    return Err(malformed(kind));
                }
                version
            },
            effective_at: req_num(row, "effectiveAt", kind)?,
        }),
        None => return Err(malformed(kind)),
    };
    let available = req_bool(data, "available", kind)?;
    let can_prepare = req_bool(data, "canPrepare", kind)?;
    let can_link = req_bool(data, "canLink", kind)?;
    let can_preview_placement = req_bool(data, "canPreviewPlacement", kind)?;
    let can_submit_placement = req_bool(data, "canSubmitPlacement", kind)?;
    let can_cancel_placement = req_bool(data, "canCancelPlacement", kind)?;
    let mut seen = BTreeSet::new();
    let mut branches = Vec::new();
    for row in worker_rows(data, "branches", kind)? {
        let item = WorkerBranch {
            id: req_nonempty(row, "id", kind)?,
            name: req_nonempty(row, "name", kind)?,
        };
        if !seen.insert(item.id.clone()) {
            return Err(malformed(kind));
        }
        branches.push(item);
    }
    let mut seen = BTreeSet::new();
    let mut departments = Vec::new();
    for row in worker_rows(data, "departments", kind)? {
        let item = WorkerDepartment {
            id: req_nonempty(row, "id", kind)?,
            branch_id: opt_nonempty(row, "branchId", kind)?,
            name: req_nonempty(row, "name", kind)?,
        };
        if !seen.insert(item.id.clone()) {
            return Err(malformed(kind));
        }
        departments.push(item);
    }
    let mut seen = BTreeSet::new();
    let mut levels = Vec::new();
    for row in worker_rows(data, "levels", kind)? {
        let item = WorkerLevel {
            id: req_nonempty(row, "id", kind)?,
            name: req_nonempty(row, "name", kind)?,
        };
        if !seen.insert(item.id.clone()) {
            return Err(malformed(kind));
        }
        levels.push(item);
    }
    let mut seen = BTreeSet::new();
    let mut positions = Vec::new();
    for row in worker_rows(data, "positions", kind)? {
        let item = WorkerPosition {
            id: req_nonempty(row, "id", kind)?,
            title: req_nonempty(row, "title", kind)?,
            branch_id: opt_nonempty(row, "branchId", kind)?,
            department_id: opt_nonempty(row, "departmentId", kind)?,
            level_id: req_nonempty(row, "levelId", kind)?,
            is_ceo: req_bool(row, "isCeo", kind)?,
        };
        if !seen.insert(item.id.clone()) {
            return Err(malformed(kind));
        }
        positions.push(item);
    }
    let mut seen = BTreeSet::new();
    let mut managers = Vec::new();
    for row in worker_rows(data, "managers", kind)? {
        let item = WorkerManager {
            id: req_nonempty(row, "id", kind)?,
            name: req_nonempty(row, "name", kind)?,
        };
        if !seen.insert(item.id.clone()) {
            return Err(malformed(kind));
        }
        managers.push(item);
    }
    let view = WorkerStartupView {
        company_id: req_nonempty(data, "companyId", kind)?,
        available,
        schema_available: req_bool(data, "schemaAvailable", kind)?,
        context_key,
        account,
        person,
        engagement,
        placement,
        readiness,
        can_prepare,
        can_link,
        can_preview_placement,
        can_submit_placement,
        can_cancel_placement,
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
        return Err(malformed(kind));
    }
    Ok(view)
}

fn worker_invalid(message: &str) -> ProjectsError {
    ProjectsError::Invalid(message.to_owned())
}

fn worker_email_ok(value: &str) -> bool {
    let mut parts = value.split('@');
    let local = parts.next();
    let domain = parts.next();
    if parts.next().is_some() {
        return false;
    }
    match (local, domain) {
        (Some(local), Some(domain)) => {
            !local.is_empty()
                && local.len() <= 64
                && !domain.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
                && value.len() <= 254
                && !value
                    .bytes()
                    .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
        }
        _ => false,
    }
}

fn worker_date_ok(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits =
        |range: std::ops::Range<usize>| bytes[range].iter().all(|byte| byte.is_ascii_digit());
    if !digits(0..4) || !digits(5..7) || !digits(8..10) {
        return false;
    }
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..10].parse().unwrap_or(0);
    (1..=12).contains(&month) && (1..=31).contains(&day)
}

fn worker_reason_len(value: &str) -> usize {
    js_trim(value).encode_utf16().count()
}

pub fn validate_worker_selection(selection: &WorkerSelection) -> Result<(), ProjectsError> {
    if selection
        .account_id
        .as_deref()
        .is_some_and(|found| !worker_id(found))
        || selection
            .person_id
            .as_deref()
            .is_some_and(|found| !worker_id(found))
    {
        return Err(worker_invalid("Use one exact Account or Person selection."));
    }
    Ok(())
}

pub fn validate_worker_query(query: &str) -> Result<(), ProjectsError> {
    if js_trim(query).encode_utf16().count() > 120 {
        return Err(worker_invalid("Use one bounded query."));
    }
    Ok(())
}

pub fn validate_worker_profile(input: &WorkerProfile) -> Result<(), ProjectsError> {
    let message = "Review the worker profile and try again.";
    if !(2..=200).contains(&worker_reason_len(&input.legal_name))
        || !worker_email_ok(&input.email)
        || input.country_code.len() != 2
        || !input
            .country_code
            .bytes()
            .all(|byte| byte.is_ascii_uppercase())
        || !worker_id(&input.branch_id)
        || !(2..=160).contains(&worker_reason_len(&input.job_title))
        || input.worker_type != "employee"
        || !matches!(
            input.employment_type.as_str(),
            "salaried" | "daily" | "hourly" | "shift" | "contractor"
        )
        || !worker_date_ok(&input.start_date)
        || !matches!(
            input.currency.as_str(),
            "USD" | "EUR" | "GBP" | "THB" | "SGD" | "CAD"
        )
    {
        return Err(worker_invalid(message));
    }
    if input
        .preferred_name
        .as_deref()
        .is_some_and(|found| worker_reason_len(found) > 160)
        || input
            .phone
            .as_deref()
            .is_some_and(|found| worker_reason_len(found) > 60)
        || input
            .work_phone
            .as_deref()
            .is_some_and(|found| worker_reason_len(found) > 60)
        || input
            .work_email
            .as_deref()
            .is_some_and(|found| !(found.is_empty() || worker_email_ok(found)))
        || input
            .department_id
            .as_deref()
            .is_some_and(|found| !worker_id(found))
        || input
            .manager_person_id
            .as_deref()
            .is_some_and(|found| !worker_id(found))
        || input
            .level_id
            .as_deref()
            .is_some_and(|found| !worker_id(found))
        || input
            .position_id
            .as_deref()
            .is_some_and(|found| !worker_id(found))
        || input
            .reason
            .as_deref()
            .is_some_and(|found| !(3..=1000).contains(&worker_reason_len(found)))
    {
        return Err(worker_invalid(message));
    }
    Ok(())
}

pub fn validate_prepare_worker(input: &PrepareWorker) -> Result<(), ProjectsError> {
    if !worker_id(&input.account_id) || !worker_hex64(&input.context_key) || !key_ok(&input.key) {
        return Err(worker_invalid(
            "Review the selected Company account and try again.",
        ));
    }
    match input.mode.as_str() {
        "create" => {
            if input.expected_version != 0
                || input.person_id.is_some()
                || input.expected_engagement_version.is_some()
                || input.reason.is_some()
            {
                return Err(worker_invalid(
                    "Review the worker preparation and try again.",
                ));
            }
            let profile = input
                .input
                .as_ref()
                .ok_or_else(|| worker_invalid("Review the worker profile and try again."))?;
            validate_worker_profile(profile)
        }
        "link" => {
            let person_ok = input
                .person_id
                .as_deref()
                .is_some_and(|found| worker_id(found));
            let reason_ok = input
                .reason
                .as_deref()
                .is_some_and(|found| (3..=1000).contains(&worker_reason_len(found)));
            if !person_ok
                || input.expected_version < 1
                || !input
                    .expected_engagement_version
                    .is_some_and(|found| found >= 1)
                || !reason_ok
                || input.input.is_some()
            {
                return Err(worker_invalid(
                    "Review the worker preparation and try again.",
                ));
            }
            Ok(())
        }
        _ => Err(worker_invalid(
            "Review the worker preparation and try again.",
        )),
    }
}

pub fn validate_worker_placement(
    person_id: &str,
    input: &WorkerPlacement,
    submit: bool,
) -> Result<(), ProjectsError> {
    let token_ok = if submit {
        input
            .token
            .as_deref()
            .is_some_and(|found| worker_hex64(found))
    } else {
        input.token.is_none()
    };
    if !worker_id(person_id)
        || !worker_id(&input.position_id)
        || input
            .manager_person_id
            .as_deref()
            .is_some_and(|found| !worker_id(found))
        || input.effective_at < 1
        || input.expected_version != 0
        || !worker_hex64(&input.context_key)
        || !(3..=1000).contains(&worker_reason_len(&input.reason))
        || input
            .timezone
            .as_deref()
            .is_some_and(|found| found.is_empty() || found.len() > 80)
        || !token_ok
    {
        return Err(worker_invalid("Review the placement and try again."));
    }
    Ok(())
}

pub fn validate_cancel_worker_placement(
    person_id: &str,
    case_id: &str,
    expected_version: i64,
    key: &str,
) -> Result<(), ProjectsError> {
    if !worker_id(person_id) || !worker_id(case_id) || expected_version < 1 || !key_ok(key) {
        return Err(worker_invalid("Reload the worker placement and try again."));
    }
    Ok(())
}

fn worker_put_text(map: &mut serde_json::Map<String, Value>, name: &str, value: &str) {
    map.insert(name.to_owned(), Value::String(js_trim(value).to_owned()));
}

fn worker_put_opt(map: &mut serde_json::Map<String, Value>, name: &str, value: &Option<String>) {
    if let Some(found) = value {
        let trimmed = js_trim(found);
        if !trimmed.is_empty() {
            map.insert(name.to_owned(), Value::String(trimmed.to_owned()));
        }
    }
}

fn worker_profile_body(input: &WorkerProfile) -> Value {
    let mut map = serde_json::Map::new();
    worker_put_text(&mut map, "legalName", &input.legal_name);
    worker_put_opt(&mut map, "preferredName", &input.preferred_name);
    worker_put_text(&mut map, "email", &input.email);
    worker_put_opt(&mut map, "phone", &input.phone);
    worker_put_opt(&mut map, "workEmail", &input.work_email);
    worker_put_opt(&mut map, "workPhone", &input.work_phone);
    worker_put_text(&mut map, "countryCode", &input.country_code);
    worker_put_text(&mut map, "branchId", &input.branch_id);
    worker_put_opt(&mut map, "departmentId", &input.department_id);
    worker_put_text(&mut map, "jobTitle", &input.job_title);
    worker_put_text(&mut map, "workerType", &input.worker_type);
    worker_put_text(&mut map, "employmentType", &input.employment_type);
    worker_put_text(&mut map, "startDate", &input.start_date);
    worker_put_text(&mut map, "currency", &input.currency);
    worker_put_opt(&mut map, "managerPersonId", &input.manager_person_id);
    worker_put_opt(&mut map, "levelId", &input.level_id);
    worker_put_opt(&mut map, "positionId", &input.position_id);
    map.insert("acceptRecommendedPay".to_owned(), Value::Bool(false));
    map.insert("acceptRecommendedLeave".to_owned(), Value::Bool(false));
    worker_put_opt(&mut map, "reason", &input.reason);
    Value::Object(map)
}

fn prepare_worker_body(input: &PrepareWorker) -> String {
    match input.mode.as_str() {
        "link" => serde_json::json!({
            "mode": "link",
            "accountId": input.account_id,
            "personId": input.person_id.as_deref().unwrap_or_default(),
            "expectedVersion": input.expected_version,
            "expectedEngagementVersion": input.expected_engagement_version.unwrap_or_default(),
            "contextKey": input.context_key,
            "reason": js_trim(input.reason.as_deref().unwrap_or_default()),
        })
        .to_string(),
        _ => serde_json::json!({
            "mode": "create",
            "accountId": input.account_id,
            "expectedVersion": input.expected_version,
            "contextKey": input.context_key,
            "input": input.input.as_ref().map(worker_profile_body).unwrap_or(Value::Null),
        })
        .to_string(),
    }
}

fn worker_placement_body(input: &WorkerPlacement) -> String {
    let mut map = serde_json::Map::new();
    map.insert(
        "positionId".to_owned(),
        Value::String(input.position_id.clone()),
    );
    if let Some(found) = &input.manager_person_id {
        map.insert("managerPersonId".to_owned(), Value::String(found.clone()));
    }
    map.insert("effectiveAt".to_owned(), Value::from(input.effective_at));
    if let Some(found) = &input.timezone {
        map.insert("timezone".to_owned(), Value::String(found.clone()));
    }
    map.insert(
        "reason".to_owned(),
        Value::String(js_trim(&input.reason).to_owned()),
    );
    map.insert(
        "expectedVersion".to_owned(),
        Value::from(input.expected_version),
    );
    map.insert(
        "contextKey".to_owned(),
        Value::String(input.context_key.clone()),
    );
    if let Some(found) = &input.token {
        map.insert("token".to_owned(), Value::String(found.clone()));
    }
    Value::Object(map).to_string()
}

fn cancel_worker_body(expected_version: i64) -> String {
    serde_json::json!({ "expectedVersion": expected_version }).to_string()
}

fn prepare_worker_receipt_of(
    data: &Value,
    input: &PrepareWorker,
) -> Result<PrepareWorkerReceipt, ProjectsError> {
    let kind = "worker preparation";
    let id = req_nonempty(data, "id", kind)?;
    let version = req_num(data, "version", kind)?;
    let want = match input.mode.as_str() {
        "link" => (
            input.person_id.as_deref().unwrap_or_default().to_owned(),
            input.expected_version + 1,
        ),
        _ => (format!("person-{}", input.key), 1),
    };
    if id != want.0 || version != want.1 {
        return Err(malformed(kind));
    }
    Ok(PrepareWorkerReceipt { id, version })
}

fn placement_preview_of(data: &Value) -> Result<PlacementPreview, ProjectsError> {
    let kind = "placement preview";
    let token = req_text(data, "token", kind)?;
    if !worker_hex64(&token) {
        return Err(malformed(kind));
    }
    Ok(PlacementPreview {
        token,
        ready: req_bool(data, "ready", kind)?,
        blockers: req_list(data, "blockers", kind)?,
    })
}

fn placement_receipt_of(data: &Value, key: &str) -> Result<PlacementReceipt, ProjectsError> {
    let kind = "placement";
    let id = req_nonempty(data, "id", kind)?;
    let version = req_num(data, "version", kind)?;
    let status = req_nonempty(data, "status", kind)?;
    if id != format!("lifecycle-{key}") || version != 1 || status != "scheduled" {
        return Err(malformed(kind));
    }
    Ok(PlacementReceipt {
        id,
        version,
        status,
    })
}

fn cancel_worker_receipt_of(
    data: &Value,
    case_id: &str,
) -> Result<CancelWorkerReceipt, ProjectsError> {
    let kind = "placement cancellation";
    let id = req_nonempty(data, "id", kind)?;
    let status = req_nonempty(data, "status", kind)?;
    if id != case_id || status != "cancelled" {
        return Err(malformed(kind));
    }
    Ok(CancelWorkerReceipt { id, status })
}

impl<T: Transport + Send + Sync> ProjectsPort for HttpProjectsPort<T> {
    fn scope_stamp(&self) -> String {
        HttpProjectsPort::scope_stamp(self)
    }

    fn list_projects<'a>(&'a self) -> Fut<'a, ProjectPage> {
        Box::pin(async move {
            let reply = self.get("")?;
            let data = data_of(&reply.body)?;
            let rows = rows_of(&data, "project")?;
            for row in rows {
                self.tenant_row(row, "project")?;
            }
            let items = rows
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
            self.tenant_row(&data, "project")?;
            let project = project_of(&data)?;
            if project.id != id {
                return Err(malformed("project"));
            }
            Ok(Some(project))
        })
    }

    fn project_access<'a>(&'a self, project_id: &'a str) -> Fut<'a, ProjectAccess> {
        Box::pin(async move {
            if project_id.is_empty() {
                return Err(ProjectsError::Invalid("project id is required".into()));
            }
            let suffix = format!("/{}", escape(project_id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Err(ProjectsError::NotFound);
            };
            project_access_of(
                &reply.body,
                project_id,
                self.context.as_ref().map(|found| found.company()),
            )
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
            let rows = rows_of(&data, "milestone")?;
            for row in rows {
                self.tenant_row(row, "milestone")?;
            }
            let items = rows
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
                    let want_version = input.expected_version.checked_add(1).unwrap_or(-1);
                    if receipt.id != *id || receipt.version != want_version {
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
            let reply = match self.post(&suffix, &transition_body(input), &input.key) {
                Ok(reply) => reply,
                Err(ProjectsError::Unavailable(message)) => {
                    return Err(ProjectsError::Unavailable(format!(
                        "{message}; milestone transition outcome unknown; retry with the same idempotency key"
                    )));
                }
                Err(error) => return Err(error),
            };
            let data = data_of(&reply.body)?;
            transition_receipt_of(&data, input)
        })
    }

    fn create_milestone<'a>(&'a self, input: &'a CreateMilestone) -> Fut<'a, CreateReceipt> {
        Box::pin(async move {
            validate_create(input)?;
            let suffix = format!("/{}/milestones", escape(&input.project_id));
            let reply = self.post(&suffix, &create_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            create_receipt_of(&data, input)
        })
    }

    fn revise_milestone<'a>(&'a self, input: &'a ReviseMilestone) -> Fut<'a, ReviseReceipt> {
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

    fn create_milestone_placed<'a>(
        &'a self,
        input: &'a CreateMilestone,
        placement: &'a MilestonePlacement,
    ) -> Fut<'a, CreateReceipt> {
        Box::pin(async move {
            validate_create(input)?;
            validate_milestone_placement(placement, None)?;
            let suffix = format!("/{}/milestones", escape(&input.project_id));
            let reply = self.post(&suffix, &create_placed_body(input, placement), &input.key)?;
            let data = data_of(&reply.body)?;
            create_receipt_of(&data, input)
        })
    }

    fn revise_milestone_placed<'a>(
        &'a self,
        input: &'a ReviseMilestone,
        placement: &'a MilestonePlacement,
    ) -> Fut<'a, ReviseReceipt> {
        Box::pin(async move {
            validate_revise(input)?;
            validate_milestone_placement(placement, Some(&input.milestone_id))?;
            let suffix = format!(
                "/{}/milestones/{}",
                escape(&input.project_id),
                escape(&input.milestone_id)
            );
            let reply = self.post(&suffix, &revise_placed_body(input, placement), &input.key)?;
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
            let rows = rows_of(&data, "work log")?;
            for row in rows {
                self.tenant_row_opt(row, "work log")?;
            }
            let items = rows
                .iter()
                .map(work_log_of)
                .collect::<Result<Vec<WorkLog>, ProjectsError>>()?;
            let mut seen = std::collections::BTreeSet::new();
            if items
                .iter()
                .any(|found| found.project_id != project_id || !seen.insert(found.id.clone()))
            {
                return Err(malformed("work log"));
            }
            Ok(WorkLogPage { items })
        })
    }

    fn list_cost_allocations<'a>(&'a self, project_id: &'a str) -> Fut<'a, CostAllocationPage> {
        Box::pin(async move {
            if project_id.is_empty() {
                return Err(ProjectsError::Invalid("project id is required".into()));
            }
            let suffix = format!("/{}/cost-allocations", escape(project_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let rows = rows_of(&data, "cost allocation")?;
            for row in rows {
                self.tenant_row_opt(row, "cost allocation")?;
            }
            let items = rows
                .iter()
                .map(cost_allocation_of)
                .collect::<Result<Vec<CostAllocation>, ProjectsError>>()?;
            let mut seen = std::collections::BTreeSet::new();
            if items
                .iter()
                .any(|found| found.project_id != project_id || !seen.insert(found.id.clone()))
            {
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

    fn decide_work_log<'a>(&'a self, input: &'a DecideWorkLog) -> Fut<'a, DecideReceipt> {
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

    fn list_cost_sources<'a>(&'a self, project_id: &'a str) -> Fut<'a, CostSourcePage> {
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

    fn create_cost_allocation<'a>(&'a self, input: &'a CreateCost) -> Fut<'a, CreateCostReceipt> {
        Box::pin(async move {
            validate_create_cost(input)?;
            let suffix = format!("/{}/cost-allocations", escape(&input.project_id));
            let reply = self.post(&suffix, &create_cost_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            create_cost_receipt_of(&data, input)
        })
    }

    fn list_project_tasks<'a>(&'a self, project_id: &'a str) -> Fut<'a, ProjectTaskPage> {
        Box::pin(async move {
            if project_id.is_empty() {
                return Err(ProjectsError::Invalid("project id is required".into()));
            }
            let url = format!(
                "{}?projectId={}",
                self.staff_tasks_url(),
                escape(project_id)
            );
            let reply = self.get_at(&url)?;
            let data = data_of(&reply.body)?;
            let rows = rows_of(&data, "project task")?;
            for row in rows {
                self.tenant_row(row, "project task")?;
            }
            let items = rows
                .iter()
                .map(project_task_of)
                .collect::<Result<Vec<ProjectTask>, ProjectsError>>()?;
            let mut seen = std::collections::BTreeSet::new();
            if items.iter().any(|found| {
                found.project_id.as_deref() != Some(project_id) || !seen.insert(found.id.clone())
            }) {
                return Err(malformed("project task"));
            }
            Ok(ProjectTaskPage { items })
        })
    }

    fn create_project_task<'a>(
        &'a self,
        input: &'a CreateProjectTask,
    ) -> Fut<'a, CreateProjectTaskReceipt> {
        Box::pin(async move {
            validate_create_project_task(input)?;
            let url = self.staff_tasks_url();
            let reply = self.post_task(&url, &create_project_task_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            create_project_task_receipt_of(&data, input)
        })
    }

    fn get_project_task<'a>(
        &'a self,
        task_id: &'a str,
    ) -> Fut<'a, Option<ProjectTaskDetail>> {
        Box::pin(async move {
            if !bare_id(task_id) {
                return Err(ProjectsError::Invalid(
                    "task id is required".into(),
                ));
            }
            let url = format!("{}/{}", self.staff_tasks_url(), escape(task_id));
            let reply = match self.get_at(&url) {
                Ok(found) => found,
                Err(ProjectsError::NotFound) => return Ok(None),
                Err(error) => return Err(error),
            };
            let data = data_of(&reply.body)?;
            let row = data.get("task").ok_or_else(|| malformed("project task"))?;
            self.tenant_row(row, "project task")?;
            Ok(Some(project_task_detail_of(&data, task_id)?))
        })
    }

    fn list_task_evidence_sets<'a>(
        &'a self,
        task_id: &'a str,
        task_version: i64,
    ) -> Fut<'a, AttachmentSetPage> {
        Box::pin(async move {
            if !bare_id(task_id) {
                return Err(ProjectsError::Invalid("task id is required".into()));
            }
            if task_version < 1 {
                return Err(ProjectsError::Invalid(
                    "Reload the project task and try again.".to_owned(),
                ));
            }
            if self.slug.is_empty() {
                return Err(ProjectsError::Invalid("holding slug is required".into()));
            }
            let url = format!(
                "{}/api/v1/holdings/{}/attachment-sets?targetType=staff_task&targetId={}&purposeKey=task_evidence&componentKind=action&expectedTargetVersion={}",
                self.base,
                escape(&self.slug),
                escape(task_id),
                task_version
            );
            let reply = self.get_at(&url)?;
            let data = data_of(&reply.body)?;
            task_evidence_page_of(&data, task_id, task_version)
        })
    }

    fn revise_project_task<'a>(
        &'a self,
        input: &'a ReviseProjectTask,
    ) -> Fut<'a, ProjectTaskReceipt> {
        Box::pin(async move {
            validate_revise_project_task(input)?;
            let url = format!(
                "{}/{}/revise",
                self.staff_tasks_url(),
                escape(&input.task_id)
            );
            let reply =
                self.post_task(&url, &revise_project_task_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            project_task_receipt_of(
                &data,
                &input.task_id,
                input.expected_version,
                &[save_task_state(
                    &input.start_approvers,
                    &input.completion_approvers,
                )],
                "project task revise",
            )
        })
    }

    fn update_project_task<'a>(
        &'a self,
        input: &'a UpdateProjectTask,
    ) -> Fut<'a, ProjectTaskReceipt> {
        Box::pin(async move {
            validate_update_project_task(input)?;
            let url = format!(
                "{}/{}",
                self.staff_tasks_url(),
                escape(&input.task_id)
            );
            let reply =
                self.post_task(&url, &update_project_task_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            project_task_receipt_of(
                &data,
                &input.task_id,
                input.expected_version,
                &[save_task_state(
                    &input.start_approvers,
                    &input.completion_approvers,
                )],
                "project task update",
            )
        })
    }

    fn transition_project_task<'a>(
        &'a self,
        input: &'a TransitionProjectTask,
    ) -> Fut<'a, ProjectTaskReceipt> {
        Box::pin(async move {
            validate_transition_project_task(input)?;
            let states = transition_task_states(
                &input.action,
                &input.from_state,
                input.has_start_approvers,
                input.has_completion_approvers,
            )
            .ok_or_else(|| {
                ProjectsError::Invalid("Choose an action available for this task.".to_owned())
            })?;
            let url = format!(
                "{}/{}/transition",
                self.staff_tasks_url(),
                escape(&input.task_id)
            );
            let reply =
                self.post_task(&url, &transition_project_task_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            let refs: Vec<&str> = states.iter().copied().collect();
            project_task_receipt_of(
                &data,
                &input.task_id,
                input.expected_version,
                &refs,
                "project task transition",
            )
        })
    }

    fn delegate_project_task<'a>(
        &'a self,
        input: &'a DelegateProjectTask,
    ) -> Fut<'a, ProjectTaskReceipt> {
        Box::pin(async move {
            validate_delegate_project_task(input)?;
            let url = format!(
                "{}/{}/delegate",
                self.staff_tasks_url(),
                escape(&input.task_id)
            );
            let reply =
                self.post_task(&url, &delegate_project_task_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            project_task_receipt_of(
                &data,
                &input.task_id,
                input.expected_version,
                &["delegated"],
                "project task delegate",
            )
        })
    }

    fn revoke_project_task_delegation<'a>(
        &'a self,
        input: &'a RevokeProjectTaskDelegation,
    ) -> Fut<'a, ProjectTaskReceipt> {
        Box::pin(async move {
            validate_revoke_project_task_delegation(input)?;
            let url = format!(
                "{}/{}/delegate/revoke/{}",
                self.staff_tasks_url(),
                escape(&input.task_id),
                escape(&input.delegation_id)
            );
            let reply = self.post_task(
                &url,
                &revoke_project_task_delegation_body(input),
                &input.key,
            )?;
            let data = data_of(&reply.body)?;
            project_task_receipt_of(
                &data,
                &input.task_id,
                input.expected_version,
                &["revoked"],
                "project task delegation revoke",
            )
        })
    }

    fn list_handoffs<'a>(&'a self, project_id: &'a str) -> Fut<'a, HandoffPage> {
        Box::pin(async move {
            if project_id.is_empty() {
                return Err(ProjectsError::Invalid("project id is required".into()));
            }
            let suffix = format!("/{}/handoffs", escape(project_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let rows = rows_of(&data, "handoff")?;
            for row in rows {
                self.tenant_row(row, "handoff")?;
            }
            let items = rows
                .iter()
                .map(handoff_of)
                .collect::<Result<Vec<HandoffView>, ProjectsError>>()?;
            let mut seen = std::collections::BTreeSet::new();
            if items
                .iter()
                .any(|found| found.project_id != project_id || !seen.insert(found.id.clone()))
            {
                return Err(malformed("handoff"));
            }
            Ok(HandoffPage { items })
        })
    }

    fn prepare_handoff<'a>(&'a self, input: &'a PrepareHandoff) -> Fut<'a, HandoffReceipt> {
        Box::pin(async move {
            validate_prepare_handoff(input)?;
            let suffix = format!("/{}/structure", escape(&input.project_id));
            let reply = self.post(&suffix, &prepare_handoff_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            let want_handoff = format!("project-handoff-{}", input.key);
            handoff_receipt_of(
                &data,
                &input.project_id,
                &want_handoff,
                "handoff_pending",
                input.expected_version,
            )
        })
    }

    fn decide_handoff<'a>(&'a self, input: &'a DecideHandoff) -> Fut<'a, HandoffReceipt> {
        Box::pin(async move {
            validate_decide_handoff(input)?;
            let suffix = format!("/{}/structure", escape(&input.project_id));
            let reply = self.post(&suffix, &decide_handoff_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            let want_state = handoff_next_state(&input.action).unwrap_or_default();
            handoff_receipt_of(
                &data,
                &input.project_id,
                &input.handoff_id,
                want_state,
                input.expected_version,
            )
        })
    }

    fn assign_task<'a>(&'a self, input: &'a AssignTask) -> Fut<'a, StructureReceipt> {
        Box::pin(async move {
            validate_assign_task(input)?;
            let suffix = format!("/{}/structure", escape(&input.project_id));
            let reply = self.post(&suffix, &assign_task_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            let want = StructureReceipt {
                id: input.project_id.clone(),
                version: input.expected_version + 1,
                status: "active".to_owned(),
                task_id: Some(input.task_id.clone()),
                binding_version: Some(input.binding_version + 1),
                actual_id: None,
            };
            structure_receipt_of(&data, &input.project_id, input.expected_version, &want)
        })
    }

    fn unassign_task<'a>(&'a self, input: &'a UnassignTask) -> Fut<'a, StructureReceipt> {
        Box::pin(async move {
            validate_unassign_task(input)?;
            let suffix = format!("/{}/structure", escape(&input.project_id));
            let reply = self.post(&suffix, &unassign_task_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            let want = StructureReceipt {
                id: input.project_id.clone(),
                version: input.expected_version + 1,
                status: "active".to_owned(),
                task_id: Some(input.task_id.clone()),
                binding_version: Some(0),
                actual_id: None,
            };
            structure_receipt_of(&data, &input.project_id, input.expected_version, &want)
        })
    }

    fn link_actual<'a>(&'a self, input: &'a LinkActual) -> Fut<'a, StructureReceipt> {
        Box::pin(async move {
            validate_link_actual(input)?;
            let suffix = format!("/{}/structure", escape(&input.project_id));
            let reply = self.post(&suffix, &link_actual_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            let want = StructureReceipt {
                id: input.project_id.clone(),
                version: input.expected_version + 1,
                status: "active".to_owned(),
                task_id: None,
                binding_version: None,
                actual_id: Some(format!("project-package-actual-{}", input.key)),
            };
            structure_receipt_of(&data, &input.project_id, input.expected_version, &want)
        })
    }

    fn list_attachment_sets<'a>(&'a self, project_id: &'a str) -> Fut<'a, AttachmentSetPage> {
        Box::pin(async move {
            if !bare_id(project_id) {
                return Err(ProjectsError::Invalid("project id is required".into()));
            }
            let suffix = format!("/{}/attachment-sets", escape(project_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "attachment set")?
                .iter()
                .map(attachment_set_of)
                .collect::<Result<Vec<AttachmentSet>, ProjectsError>>()?;
            let mut seen = std::collections::BTreeSet::new();
            if items.iter().any(|found| {
                found.target_type != "project"
                    || found.target_id != project_id
                    || !seen.insert(found.id.clone())
            }) {
                return Err(malformed("attachment set"));
            }
            Ok(AttachmentSetPage { items })
        })
    }

    fn bind_attachment<'a>(&'a self, input: &'a BindAttachment) -> Fut<'a, BindReceipt> {
        Box::pin(async move {
            validate_bind_attachment(input)?;
            let url = self.bind_url(&input.set_id);
            let reply = self.post_at(&url, &bind_attachment_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            bind_receipt_of(&data, &input.set_id, input.expected_target_version)
        })
    }

    fn create_attachment_set<'a>(
        &'a self,
        input: &'a CreateAttachmentSet,
    ) -> Fut<'a, AttachmentSet> {
        Box::pin(async move {
            validate_create_attachment_set(input)?;
            let url = self.intake_url("/attachment-sets");
            let reply = self.post_at(&url, &create_set_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            create_set_of(&data, input)
        })
    }

    fn reserve_attachment_file<'a>(
        &'a self,
        input: &'a ReserveAttachmentFile,
    ) -> Fut<'a, ReserveReceipt> {
        Box::pin(async move {
            validate_reserve_attachment_file(input)?;
            let suffix = format!("/attachment-sets/{}/files", escape(&input.set_id));
            let url = self.intake_url(&suffix);
            let reply = self.post_at(&url, &reserve_file_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            reserve_receipt_of(&data, &self.slug, &self.base)
        })
    }

    fn complete_attachment_upload<'a>(
        &'a self,
        input: &'a CompleteAttachmentUpload,
    ) -> Fut<'a, CompleteReceipt> {
        Box::pin(async move {
            validate_complete_attachment_upload(input)?;
            let suffix = format!("/uploads/{}/content", escape(&input.upload_id));
            let url = self.intake_url(&suffix);
            let reply = self.put_at(&url, &input.media_type, &input.bytes)?;
            let data = data_of(&reply.body)?;
            complete_receipt_of(&data, &input.upload_id)
        })
    }

    fn get_attachment_upload_status<'a>(&'a self, upload_id: &'a str) -> Fut<'a, UploadStatus> {
        Box::pin(async move {
            if !bare_id(upload_id) {
                return Err(ProjectsError::Invalid("upload id is required".into()));
            }
            let suffix = format!("/uploads/{}/status", escape(upload_id));
            let url = self.intake_url(&suffix);
            if self.slug.is_empty() {
                return Err(ProjectsError::Invalid("holding slug is required".into()));
            }
            let reply = self
                .transport
                .get(&url, &self.send_headers())
                .map_err(ProjectsError::Unavailable)?;
            if !(200..300).contains(&reply.status) {
                return Err(map_status(reply.status, &reply.body));
            }
            let data = data_of(&reply.body)?;
            upload_status_of(&data, upload_id)
        })
    }
    fn get_attachment_link_status<'a>(
        &'a self,
        project_id: &'a str,
        link_id: &'a str,
    ) -> Fut<'a, AttachmentLinkStatus> {
        Box::pin(async move {
            if !bare_id(project_id) {
                return Err(ProjectsError::Invalid("project id is required".into()));
            }
            if !bare_id(link_id) {
                return Err(ProjectsError::Invalid(
                    "attachment link id is required".into(),
                ));
            }
            let suffix = format!(
                "/{}/attachment-links/{}/status",
                escape(project_id),
                escape(link_id)
            );
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            attachment_link_status_of(&data, link_id)
        })
    }
    fn attachment_download_available(&self) -> bool {
        if self.slug.is_empty() || self.context.is_none() || self.context_user.is_none() {
            return false;
        }
        #[cfg(target_arch = "wasm32")]
        {
            true
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.upload_transport
                .as_ref()
                .is_some_and(|transport| transport.download_available())
        }
    }
    fn download_attachment_content<'a>(
        &'a self,
        project_id: &'a str,
        link: &'a AttachmentLink,
        variant: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            let invalid = || {
                ProjectsError::Invalid("Reload the attachment sets and try again.".to_owned())
            };
            if !bare_id(project_id)
                || !bare_id(&link.id)
                || !matches!(variant, "original" | "preview")
            {
                return Err(invalid());
            }
            let preview = variant == "preview";
            if preview && !link.preview_available {
                return Err(invalid());
            }
            let Some(name) = attachment_download_name(&link.filename) else {
                return Err(invalid());
            };
            if !self.attachment_download_available() {
                return Err(ProjectsError::Unavailable(
                    "attachment download is unavailable".to_owned(),
                ));
            }
            let suffix = format!(
                "/{}/attachment-links/{}/content?variant={variant}",
                escape(project_id),
                escape(&link.id)
            );
            #[cfg(target_arch = "wasm32")]
            {
                return save_attachment_wasm(
                    &self.url(&suffix),
                    &self.send_headers(),
                    link,
                    preview,
                    &name,
                )
                .await;
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let Some(transport) = self.upload_transport.as_ref() else {
                    return Err(ProjectsError::Unavailable(
                        "attachment download is unavailable".to_owned(),
                    ));
                };
                let mut headers = self.send_headers();
                headers.retain(|(name, _)| {
                    !name.eq_ignore_ascii_case("content-type")
                        && !name.eq_ignore_ascii_case("content-length")
                        && !name.eq_ignore_ascii_case("idempotency-key")
                });
                let reply = transport
                    .get_bytes(&self.url(&suffix), &headers)
                    .map_err(ProjectsError::Unavailable)?;
                if reply.status != 200 {
                    return Err(map_status(
                        reply.status,
                        &String::from_utf8_lossy(&reply.body),
                    ));
                }
                let expected = if preview {
                    None
                } else {
                    link.bytes
                        .filter(|bytes| *bytes > 0)
                        .map(|bytes| bytes as usize)
                };
                if !attachment_content_reply_ok(
                    &reply.headers,
                    reply.body.len(),
                    &link.media_type,
                    expected,
                    preview,
                ) {
                    return Err(ProjectsError::Unavailable(
                        "attachment download is unavailable".to_owned(),
                    ));
                }
                transport
                    .save_bytes(&name, &reply.body)
                    .map_err(ProjectsError::Unavailable)?;
                Ok(())
            }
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
            self.tenant_row(row, "project")?;
            let project = project_of(row)?;
            if project.id != project_id {
                return Err(malformed("project"));
            }
            let rows = data
                .get("milestones")
                .and_then(Value::as_array)
                .ok_or_else(|| malformed("wbs"))?;
            for row in rows {
                self.tenant_row(row, "milestone")?;
            }
            let milestones = rows
                .iter()
                .map(milestone_of)
                .collect::<Result<Vec<Milestone>, ProjectsError>>()?;
            if milestones
                .iter()
                .any(|found| found.project_id != project_id)
            {
                return Err(malformed("milestone"));
            }
            Ok(Some(Wbs {
                project,
                milestones,
            }))
        })
    }

    fn get_project_task_creation_workspace<'a>(
        &'a self,
        project_id: &'a str,
    ) -> Fut<'a, TaskCreationWorkspace> {
        Box::pin(async move {
            if project_id.is_empty() {
                return Err(ProjectsError::Invalid("project id is required".into()));
            }
            let suffix = format!("/{}/task-creation", escape(project_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let row = data
                .get("project")
                .ok_or_else(|| malformed("task creation workspace"))?;
            self.tenant_row(row, "project")?;
            let project = project_of(row)?;
            if project.id != project_id {
                return Err(malformed("project"));
            }
            let can_create = req_bool(&data, "can_create", "task creation workspace")?;
            let reason = match data.get("reason") {
                Some(Value::Null) => None,
                Some(Value::String(found)) if !found.is_empty() => Some(found.clone()),
                _ => return Err(malformed("task creation workspace")),
            };
            if can_create != reason.is_none() {
                return Err(malformed("task creation workspace"));
            }
            let options = task_creation_options_of(&data, can_create)?;
            Ok(TaskCreationWorkspace {
                project,
                can_create,
                reason,
                options,
            })
        })
    }

    fn get_project_graph<'a>(&'a self, project_id: &'a str) -> Fut<'a, Option<ProjectGraph>> {
        Box::pin(async move {
            if project_id.is_empty() {
                return Err(ProjectsError::Invalid("project id is required".into()));
            }
            let suffix = format!("/{}/graph", escape(project_id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(project_graph_of(
                &data,
                project_id,
                self.context.as_ref().map(|found| found.company()),
            )?))
        })
    }

    fn get_worker_startup<'a>(
        &'a self,
        selection: &'a WorkerSelection,
    ) -> Fut<'a, WorkerStartupView> {
        Box::pin(async move {
            validate_worker_selection(selection)?;
            let mut suffix = String::new();
            if let Some(account_id) = &selection.account_id {
                suffix.push_str("?accountId=");
                suffix.push_str(&escape(account_id));
            }
            if let Some(person_id) = &selection.person_id {
                suffix.push(if suffix.is_empty() { '?' } else { '&' });
                suffix.push_str("personId=");
                suffix.push_str(&escape(person_id));
            }
            let url = self.startup_url(&suffix);
            let reply = self.get_at(&url)?;
            let data = data_of(&reply.body)?;
            let view = worker_startup_of(&data)?;
            if let Some(company) = self.context.as_ref().map(|found| found.company()) {
                if view.company_id != company {
                    return Err(malformed("worker startup"));
                }
            }
            if let Some(person_id) = &selection.person_id {
                match &view.person {
                    Some(found) if found.id == *person_id => {}
                    Some(_) => return Err(malformed("worker startup")),
                    None
                        if matches!(
                            view.readiness.as_str(),
                            "account-required"
                                | "schema-required"
                                | "person-required"
                                | "authority-required"
                                | "purchase-required"
                        ) => {}
                    None => return Err(malformed("worker startup")),
                }
            }
            if let Some(account_id) = &selection.account_id {
                match &view.account {
                    Some(found) if found.id == *account_id => {}
                    Some(_) => return Err(malformed("worker startup")),
                    None
                        if matches!(
                            view.readiness.as_str(),
                            "account-required" | "authority-required" | "purchase-required"
                        ) => {}
                    None => return Err(malformed("worker startup")),
                }
            }
            Ok(view)
        })
    }

    fn list_worker_accounts<'a>(&'a self, query: &'a str) -> Fut<'a, WorkerAccountsPage> {
        Box::pin(async move {
            validate_worker_query(query)?;
            let trimmed = js_trim(query);
            let suffix = if trimmed.is_empty() {
                String::new()
            } else {
                format!("?query={}", escape(trimmed))
            };
            let url = self.startup_url(&format!("/accounts{suffix}"));
            let reply = self.get_at(&url)?;
            let data = data_of(&reply.body)?;
            let page = worker_accounts_of(&data)?;
            if let Some(company) = self.context.as_ref().map(|found| found.company()) {
                if page.company_id != company {
                    return Err(malformed("worker account"));
                }
            }
            Ok(page)
        })
    }

    fn list_worker_people<'a>(&'a self, query: &'a str) -> Fut<'a, WorkerPeoplePage> {
        Box::pin(async move {
            validate_worker_query(query)?;
            let trimmed = js_trim(query);
            let suffix = if trimmed.is_empty() {
                String::new()
            } else {
                format!("?query={}", escape(trimmed))
            };
            let url = self.startup_url(&format!("/people{suffix}"));
            let reply = self.get_at(&url)?;
            let data = data_of(&reply.body)?;
            let page = worker_people_of(&data)?;
            if let Some(company) = self.context.as_ref().map(|found| found.company()) {
                if page.company_id != company {
                    return Err(malformed("worker profile"));
                }
            }
            Ok(page)
        })
    }

    fn prepare_worker<'a>(&'a self, input: &'a PrepareWorker) -> Fut<'a, PrepareWorkerReceipt> {
        Box::pin(async move {
            validate_prepare_worker(input)?;
            let url = self.startup_url("/prepare");
            let reply = self.post_at(&url, &prepare_worker_body(input), &input.key)?;
            let data = data_of(&reply.body)?;
            prepare_worker_receipt_of(&data, input)
        })
    }

    fn preview_worker_placement<'a>(
        &'a self,
        person_id: &'a str,
        input: &'a WorkerPlacement,
    ) -> Fut<'a, PlacementPreview> {
        Box::pin(async move {
            validate_worker_placement(person_id, input, false)?;
            let suffix = format!("/{}/placement/preview", escape(person_id));
            let url = self.startup_url(&suffix);
            let reply = self.post_no_key(&url, &worker_placement_body(input))?;
            let data = data_of(&reply.body)?;
            placement_preview_of(&data)
        })
    }

    fn submit_worker_placement<'a>(
        &'a self,
        person_id: &'a str,
        input: &'a WorkerPlacement,
    ) -> Fut<'a, PlacementReceipt> {
        Box::pin(async move {
            validate_worker_placement(person_id, input, true)?;
            let key = placement_submit_key_of(input);
            let suffix = format!("/{}/placement/submit", escape(person_id));
            let url = self.startup_url(&suffix);
            let reply = self.post_at(&url, &worker_placement_body(input), &key)?;
            let data = data_of(&reply.body)?;
            placement_receipt_of(&data, &key)
        })
    }

    fn cancel_worker_placement<'a>(
        &'a self,
        person_id: &'a str,
        case_id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, CancelWorkerReceipt> {
        Box::pin(async move {
            validate_cancel_worker_placement(person_id, case_id, expected_version, key)?;
            let suffix = format!(
                "/{}/placements/{}/cancel",
                escape(person_id),
                escape(case_id)
            );
            let url = self.startup_url(&suffix);
            let reply = self.post_at(&url, &cancel_worker_body(expected_version), key)?;
            let data = data_of(&reply.body)?;
            cancel_worker_receipt_of(&data, case_id)
        })
    }
}

fn placement_submit_key_of(input: &WorkerPlacement) -> String {
    command_key(
        "projects-worker-placement",
        &[
            &input.position_id,
            &input.manager_person_id.clone().unwrap_or_default(),
            &input.effective_at.to_string(),
            &input.token.clone().unwrap_or_default(),
        ],
    )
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

    #[derive(Clone)]
    struct Rec {
        log: Arc<Mutex<Vec<String>>>,
        status: u16,
        body: String,
    }

    struct BytesRec {
        log: Arc<Mutex<Vec<(String, Vec<(String, String)>, Vec<u8>)>>>,
        status: u16,
        body: String,
    }

    impl BytesTransport for BytesRec {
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
                status: self.status,
                body: self.body.clone(),
            })
        }
        fn get_bytes(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<BinaryResponse, String> {
            self.log
                .lock()
                .expect("log lock")
                .push((url.to_owned(), headers.to_vec(), Vec::new()));
            Ok(BinaryResponse {
                status: self.status,
                headers: vec![
                    (
                        "content-type".to_owned(),
                        "application/pdf".to_owned(),
                    ),
                    (
                        "content-length".to_owned(),
                        self.body.len().to_string(),
                    ),
                    (
                        "cache-control".to_owned(),
                        "private, no-store".to_owned(),
                    ),
                    ("x-content-type-options".to_owned(), "nosniff".to_owned()),
                ],
                body: self.body.as_bytes().to_vec(),
            })
        }
        fn save_bytes(&self, name: &str, body: &[u8]) -> Result<(), String> {
            self.log.lock().expect("log lock").push((
                format!("save:{name}"),
                Vec::new(),
                body.to_vec(),
            ));
            Ok(())
        }
        fn download_available(&self) -> bool {
            true
        }
    }

    impl Transport for Rec {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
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

    struct FailPost {
        log: Arc<Mutex<Vec<String>>>,
    }

    impl Transport for FailPost {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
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
            Err("connection dropped".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("connection dropped".to_owned())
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
    fn session_expired_code_maps_unauthorized_on_any_status() {
        for (status, code) in [
            (401, None),
            (403, Some("SESSION_EXPIRED")),
            (409, Some("UNAUTHENTICATED")),
            (503, Some("SESSION_EXPIRED")),
        ] {
            let body = match code {
                Some(code) => format!(
                    r#"{{"error":{{"code":"{code}","message":"Sign in again."}}}}"#
                ),
                None => "not json".to_owned(),
            };
            assert_eq!(
                map_status(status, &body),
                ProjectsError::Unauthorized,
                "{status} {code:?}"
            );
        }
        assert_eq!(
            map_status(
                403,
                r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#
            ),
            ProjectsError::Forbidden("No access".to_owned())
        );
        assert_eq!(
            map_status(
                404,
                r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
            ),
            ProjectsError::Unavailable("Not found.".to_owned())
        );
        let expired = r#"{"error":{"code":"SESSION_EXPIRED","message":"Sign in again."}}"#;
        assert_eq!(
            run(http(mk_rec(503, expired)).list_projects()),
            Err(ProjectsError::Unauthorized)
        );
        assert_eq!(
            run(http(mk_rec(403, expired)).get_project("project-1")),
            Err(ProjectsError::Unauthorized)
        );
    }

    #[test]
    fn send_headers_replaces_stale_authority_and_preserves_auth() {
        fn values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
            headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        let stale: Vec<(String, String)> = [
            ("x-erpx-context-company", "stale-co"),
            ("x-erpx-context-assignment", "stale-as"),
            ("x-erpx-context-revision", "1"),
            ("x-erpx-context-assignment-version", "1"),
            ("x-erpx-workspace-branch", "stale-branch"),
            ("x-erpx-workspace-department", "stale-dept"),
            ("X-ERPX-CONTEXT-USER", "stale-user"),
            ("x-erpx-context-role", "stale-role"),
            ("x-erpx-context-roles", "stale-roles"),
            ("x-erpx-context-module", "stale-mod"),
            ("x-erpx-context-destination", "stale-dest"),
            ("x-erpx-context-proof", "stale-proof"),
            ("x-erpx-requested-company", "stale-req"),
            ("X-ERPX-CONTEXT-RECORD", "stale-record-1"),
            ("x-erpx-context-record", "stale-record-2"),
            ("X-ErPx-CoNtExT-ReCoRd", "stale-record-3"),
            ("authorization", "Bearer kept"),
            ("x-custom", "kept"),
        ]
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
        let rec = || Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: "{}".to_owned(),
        };
        let context =
            Context::new("co1", "as1", 7, 3, Some("main".to_owned()), None).expect("context");
        let scoped = HttpProjectsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            stale.clone(),
            rec(),
        )
        .with_context(context)
        .with_context_user("user-1")
        .send_headers();
        assert_eq!(values(&scoped, "x-erpx-context-company"), vec!["co1"]);
        assert_eq!(values(&scoped, "x-erpx-context-assignment"), vec!["as1"]);
        assert_eq!(values(&scoped, "x-erpx-context-revision"), vec!["7"]);
        assert_eq!(
            values(&scoped, "x-erpx-context-assignment-version"),
            vec!["3"]
        );
        assert_eq!(values(&scoped, "x-erpx-workspace-branch"), vec!["main"]);
        assert!(values(&scoped, "x-erpx-workspace-department").is_empty());
        assert_eq!(values(&scoped, "x-erpx-context-user"), vec!["user-1"]);
        for name in [
            "x-erpx-context-role",
            "x-erpx-context-roles",
            "x-erpx-context-module",
            "x-erpx-context-destination",
            "x-erpx-context-proof",
            "x-erpx-requested-company",
            "x-erpx-context-record",
        ] {
            assert!(values(&scoped, name).is_empty(), "{name}");
        }
        assert_eq!(values(&scoped, "authorization"), vec!["Bearer kept"]);
        assert_eq!(values(&scoped, "x-custom"), vec!["kept"]);
        assert_eq!(values(&scoped, "accept"), vec!["application/json"]);
        let bare =
            HttpProjectsPort::new("http://127.0.0.1:4100", "acme", stale, rec()).send_headers();
        for name in [
            "x-erpx-context-company",
            "x-erpx-context-assignment",
            "x-erpx-context-revision",
            "x-erpx-context-assignment-version",
            "x-erpx-workspace-branch",
            "x-erpx-workspace-department",
            "x-erpx-context-user",
            "x-erpx-context-role",
            "x-erpx-context-roles",
            "x-erpx-context-module",
            "x-erpx-context-destination",
            "x-erpx-context-proof",
            "x-erpx-requested-company",
            "x-erpx-context-record",
        ] {
            assert!(values(&bare, name).is_empty(), "{name}");
        }
        assert_eq!(values(&bare, "authorization"), vec!["Bearer kept"]);
        assert_eq!(values(&bare, "x-custom"), vec!["kept"]);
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
        fn rec() -> Rec {
            Rec {
                log: Arc::new(Mutex::new(Vec::new())),
                status: 200,
                body: "{}".to_owned(),
            }
        }
        fn base() -> Vec<(String, String)> {
            vec![
                ("authorization".to_owned(), "Bearer kept".to_owned()),
                ("X-ERPX-CONTEXT-USER".to_owned(), "stale-user".to_owned()),
                ("x-erpx-context-user".to_owned(), "stale-user-2".to_owned()),
                ("x-custom".to_owned(), "kept".to_owned()),
            ]
        }
        fn port() -> HttpProjectsPort<Rec> {
            HttpProjectsPort::new("http://127.0.0.1:4100", "acme", base(), rec())
        }
        let context =
            Context::new("co1", "as1", 7, 3, Some("main".to_owned()), None).expect("context");
        let long = "x".repeat(257);
        for invalid in ["", "bad\u{1}user", "bad\u{7f}user", long.as_str()] {
            let valid = port()
                .with_context(context.clone())
                .with_context_user("user-1");
            assert_eq!(
                values(&valid.send_headers(), "x-erpx-context-user"),
                vec!["user-1"]
            );
            let cleared = port()
                .with_context(context.clone())
                .with_context_user("user-1")
                .with_context_user(invalid);
            let headers = cleared.send_headers();
            assert!(values(&headers, "x-erpx-context-user").is_empty(), "{invalid:?}");
            assert_eq!(values(&headers, "authorization"), vec!["Bearer kept"]);
            assert_eq!(values(&headers, "x-custom"), vec!["kept"]);
            assert_eq!(values(&headers, "x-erpx-context-company"), vec!["co1"]);
            assert_ne!(cleared.scope_stamp(), valid.scope_stamp());
            let fresh = port().with_context(context.clone());
            assert_eq!(cleared.scope_stamp(), fresh.scope_stamp());
            assert!(values(&fresh.send_headers(), "x-erpx-context-user").is_empty());
        }
        let swapped = port()
            .with_context_user("user-1")
            .with_context(context.clone());
        assert_eq!(
            values(&swapped.send_headers(), "x-erpx-context-user"),
            vec!["user-1"]
        );
        let uploaded = port().with_context_user("user-1").with_upload_transport(Arc::new(
            BytesRec {
                log: Arc::new(Mutex::new(Vec::new())),
                status: 200,
                body: "{}".to_owned(),
            },
        ));
        assert_eq!(
            values(&uploaded.send_headers(), "x-erpx-context-user"),
            vec!["user-1"]
        );
        let recovered = port()
            .with_context(context)
            .with_context_user("user-1")
            .with_context_user("")
            .with_context_user("user-2");
        assert_eq!(
            values(&recovered.send_headers(), "x-erpx-context-user"),
            vec!["user-2"]
        );
    }

    #[test]
    fn stamp_guard_rejects_swapped_port_outcome() {
        fn rec() -> Rec {
            Rec {
                log: Arc::new(Mutex::new(Vec::new())),
                status: 200,
                body: r#"{"data":[]}"#.to_owned(),
            }
        }
        fn scoped(
            slug: &str,
            company: &str,
            assignment: &str,
            revision: u64,
            version: u64,
            branch: Option<String>,
            department: Option<String>,
            user: &str,
        ) -> HttpProjectsPort<Rec> {
            HttpProjectsPort::new("http://127.0.0.1:4100", slug, vec![], rec())
                .with_context(
                    Context::new(company, assignment, revision, version, branch, department)
                        .expect("context"),
                )
                .with_context_user(user)
        }
        let old_port = scoped(
            "acme",
            "co1",
            "asg1",
            7,
            3,
            Some("bkk".to_owned()),
            None,
            "user-1",
        );
        let new_port = scoped(
            "acme",
            "co2",
            "asg9",
            11,
            5,
            None,
            Some("ops".to_owned()),
            "user-2",
        );
        assert_ne!(old_port.scope_stamp(), new_port.scope_stamp());
        assert_eq!(
            old_port.scope_stamp(),
            scoped("acme", "co1", "asg1", 7, 3, Some("bkk".to_owned()), None, "user-1")
                .scope_stamp()
        );
        for switched in [
            scoped("northstar", "co1", "asg1", 7, 3, Some("bkk".to_owned()), None, "user-1"),
            scoped("acme", "co2", "asg1", 7, 3, Some("bkk".to_owned()), None, "user-1"),
            scoped("acme", "co1", "asg9", 7, 3, Some("bkk".to_owned()), None, "user-1"),
            scoped("acme", "co1", "asg1", 8, 3, Some("bkk".to_owned()), None, "user-1"),
            scoped("acme", "co1", "asg1", 7, 4, Some("bkk".to_owned()), None, "user-1"),
            scoped("acme", "co1", "asg1", 7, 3, None, None, "user-1"),
            scoped("acme", "co1", "asg1", 7, 3, Some("bkk".to_owned()), Some("ops".to_owned()), "user-1"),
            scoped("acme", "co1", "asg1", 7, 3, Some("bkk".to_owned()), None, "user-2"),
        ] {
            assert_ne!(old_port.scope_stamp(), switched.scope_stamp());
        }
        let swapped = stamp_guard(
            &old_port.scope_stamp(),
            &new_port.scope_stamp(),
            run(old_port.list_projects()),
        );
        assert!(
            matches!(swapped, Err(ProjectsError::Unavailable(ref text)) if text.contains("context changed")),
            "{swapped:?}"
        );
        let discarded_failure = stamp_guard(
            &old_port.scope_stamp(),
            &new_port.scope_stamp(),
            Err::<ProjectPage, _>(ProjectsError::Forbidden("prior-scope-detail".into())),
        );
        assert!(
            matches!(discarded_failure, Err(ProjectsError::Unavailable(ref text)) if !text.contains("prior-scope-detail")),
            "{discarded_failure:?}"
        );
        let discarded_receipt = stamp_guard(
            &old_port.scope_stamp(),
            &new_port.scope_stamp(),
            Ok(SaveReceipt {
                id: "project-1".to_owned(),
                version: 2,
            }),
        );
        assert!(matches!(discarded_receipt, Err(ProjectsError::Unavailable(_))));
        let fresh = stamp_guard(
            &new_port.scope_stamp(),
            &new_port.scope_stamp(),
            run(new_port.list_projects()),
        )
        .expect("fresh list");
        assert!(fresh.items.is_empty());
        let refused = stamp_guard(
            &new_port.scope_stamp(),
            &new_port.scope_stamp(),
            Err::<ProjectPage, _>(ProjectsError::Invalid("refused".into())),
        );
        assert!(matches!(refused, Err(ProjectsError::Invalid(_))));
    }

    #[test]
    fn scope_stamp_binds_effective_requested_company_selector() {
        fn rec() -> Rec {
            Rec {
                log: Arc::new(Mutex::new(Vec::new())),
                status: 200,
                body: "{}".to_owned(),
            }
        }
        fn plain(selector: Option<&str>) -> HttpProjectsPort<Rec> {
            let headers = selector
                .map(|value| {
                    vec![("x-erpx-requested-company".to_owned(), value.to_owned())]
                })
                .unwrap_or_default();
            HttpProjectsPort::new("http://127.0.0.1:4100", "acme", headers, rec())
        }
        assert_eq!(plain(None).scope_stamp(), "8:4:acme;||0|");
        for port in [
            plain(Some("")),
            plain(Some("co-a")),
            plain(Some("co-b")),
            plain(Some("a|1|1:b;")),
            plain(Some("0|")),
        ] {
            assert!(
                port.send_headers()
                    .iter()
                    .all(|(name, _)| !name.eq_ignore_ascii_case("x-erpx-requested-company"))
            );
            assert_eq!(port.scope_stamp(), plain(None).scope_stamp());
        }
        let upper = HttpProjectsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("X-ERPX-REQUESTED-COMPANY".to_owned(), "co-a".to_owned())],
            rec(),
        );
        assert_eq!(upper.scope_stamp(), plain(None).scope_stamp());
        let colliding_slug = HttpProjectsPort::new(
            "http://127.0.0.1:4100",
            "acme|1|1:co-a;",
            Vec::new(),
            rec(),
        );
        assert_ne!(colliding_slug.scope_stamp(), plain(None).scope_stamp());
        assert_ne!(
            colliding_slug.scope_stamp(),
            plain(Some("co-a")).scope_stamp()
        );
        let owned = |headers: &[(&str, &str)]| -> Vec<(String, String)> {
            headers
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect()
        };
        assert_eq!(
            ContextIdentity::stamp_with_selector("base", &owned(&[])),
            "4:base|0|"
        );
        assert_ne!(
            ContextIdentity::stamp_with_selector("base", &owned(&[])),
            ContextIdentity::stamp_with_selector(
                "base",
                &owned(&[("x-erpx-requested-company", "")])
            )
        );
        assert_ne!(
            ContextIdentity::stamp_with_selector("x|1|1:a;", &owned(&[])),
            ContextIdentity::stamp_with_selector(
                "x",
                &owned(&[("x-erpx-requested-company", "a")])
            )
        );
        let context =
            Context::new("co1", "as1", 7, 3, Some("bkk".to_owned()), None).expect("context");
        let with_raw = HttpProjectsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("x-erpx-requested-company".to_owned(), "co-a".to_owned())],
            rec(),
        )
        .with_context(context.clone())
        .with_context_user("user-1");
        let without_raw = HttpProjectsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            Vec::new(),
            rec(),
        )
        .with_context(context)
        .with_context_user("user-1");
        assert_eq!(with_raw.scope_stamp(), without_raw.scope_stamp());
        assert_ne!(with_raw.scope_stamp(), plain(None).scope_stamp());
    }

    #[test]
    fn envelope_context_rejects_stale_company_branch_assignment_and_user() {
        let context = Context::new(
            "co1",
            "asg1",
            7,
            3,
            Some("bkk".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let scoped = |body: String| {
            http(mk_rec(200, &body))
                .with_context(context.clone())
                .with_context_user("user-1")
        };
        let owned = r#"{"data":[],"context":{"userId":"user-1","holdingId":"holding-1","companyId":"co1","branchId":"branch-1","departmentId":"dept-1","branchSlug":"bkk","departmentSlug":"ops","assignmentId":"asg1","assignmentVersion":3,"revision":7,"role":"projects_admin"}}"#;
        assert!(
            run(scoped(owned.to_owned()).list_projects())
                .expect("owned envelope")
                .items
                .is_empty()
        );
        let stale =
            ProjectsError::Unavailable("stale work context in projects response".to_owned());
        for body in [
            owned.replace(r#""companyId":"co1""#, r#""companyId":"co2""#),
            owned.replace(r#""assignmentId":"asg1""#, r#""assignmentId":"asg9""#),
            owned.replace(r#""assignmentVersion":3"#, r#""assignmentVersion":4"#),
            owned.replace(r#""revision":7"#, r#""revision":8"#),
            owned.replace(r#""branchSlug":"bkk""#, r#""branchSlug":"other""#),
            owned.replace(r#""branchSlug":"bkk""#, r#""branchSlug":null"#),
            owned.replace(r#""departmentSlug":"ops""#, r#""departmentSlug":"sales""#),
            owned.replace(r#""departmentSlug":"ops""#, r#""departmentSlug":null"#),
            owned.replace(r#""userId":"user-1""#, r#""userId":"user-2""#),
        ] {
            assert_eq!(
                run(scoped(body.clone()).list_projects()).expect_err("stale envelope must fail"),
                stale,
                "{body}"
            );
        }
        let bad =
            ProjectsError::Unavailable("malformed context in projects response".to_owned());
        for body in [
            owned.replace(r#""companyId":"co1""#, r#""companyId":1"#),
            owned.replace(r#""branchSlug":"bkk""#, r#""branchSlug":2"#),
            owned.replace(r#""assignmentVersion":3"#, r#""assignmentVersion":"3""#),
            r#"{"data":[],"context":"stale"}"#.to_owned(),
        ] {
            assert_eq!(
                run(scoped(body.clone()).list_projects()).expect_err("malformed envelope must fail"),
                bad,
                "{body}"
            );
        }
        for body in [
            r#"{"data":[]}"#,
            r#"{"data":[],"context":null}"#,
            r#"{"data":[],"context":{}}"#,
        ] {
            assert!(
                run(scoped(body.to_owned()).list_projects())
                    .expect("absent envelope fields stay readable")
                    .items
                    .is_empty(),
                "{body}"
            );
        }
        assert!(
            run(http(mk_rec(200, owned)).list_projects())
                .expect("unscoped port reads any envelope")
                .items
                .is_empty()
        );
        let row = project_detail_json().replace(
            r#""id":"project-1""#,
            r#""id":"project-1","company_id":"co1""#,
        );
        let stale_branch = format!(
            r#"{{"data":{row},"context":{{"companyId":"co1","branchSlug":"other"}}}}"#
        );
        assert_eq!(
            run(scoped(stale_branch).get_project("project-1"))
                .expect_err("stale branch detail must fail"),
            stale
        );
        let stale_write =
            r#"{"data":{"id":"project-1","version":3},"context":{"companyId":"co1","revision":8}}"#;
        assert_eq!(
            run(scoped(stale_write.to_owned()).save_project(&sample_save()))
                .expect_err("stale write receipt must fail"),
            stale
        );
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
        let bad =
            ProjectsError::Unavailable("malformed member row in projects response".to_owned());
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

    fn attachment_page_json() -> String {
        r#"{"data":[{"id":"set-1","targetType":"project","targetId":"project-1","componentKind":"record","componentRef":null,"purposeKey":"handoff","expectedTargetVersion":4,"policyVersion":3,"classification":"internal","requiredCount":1,"maxFiles":10,"state":"draft","createdAt":1768435200000,"updatedAt":1768435200000,"links":[{"id":"link-1","sourceId":"source-1","filename":"site-photo.pdf","mediaType":"application/pdf","bytes":1234,"sourceState":"available","linkState":"draft","caption":null,"previewAvailable":true,"createdAt":1768435200000,"expiresAt":1769299200000,"boundAt":null}]}]}"#.to_owned()
    }

    fn sample_bind() -> BindAttachment {
        BindAttachment {
            set_id: "set-1".to_owned(),
            expected_target_version: 4,
            key: "proj-attach-bind-key-1".to_owned(),
        }
    }

    fn bind_receipt_json() -> String {
        format!(
            r#"{{"data":{{"id":"source-1","version":5,"status":"bound","ownerVersion":5,"attachmentSetId":"set-1","attachmentLinkId":"link-1","setId":"set-1","manifest":[{{"linkId":"link-1","sourceId":"source-1","purposeKey":"handoff","checksumSha256":"{}","mediaType":"application/pdf","bytes":1234}}]}}}}"#,
            "b".repeat(64)
        )
    }

    #[test]
    fn attachment_sets_reads_in_wire_order() {
        let page =
            run(http(mk_rec(200, &attachment_page_json())).list_attachment_sets("project-1"))
                .expect("attachment page");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "set-1");
        assert_eq!(page.items[0].links[0].id, "link-1");
        assert_eq!(page.items[0].expected_target_version, 4);
    }

    #[test]
    fn attachment_sets_rejects_malformed_and_duplicate_rows() {
        let bad = attachment_page_json().replace(r#""state":"draft""#, r#""state":"lost""#);
        let err = run(http(mk_rec(200, &bad)).list_attachment_sets("project-1"))
            .expect_err("bad state must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable(
                "malformed attachment set row in projects response".to_owned()
            )
        );
        let dup = r#"{"data":[{"id":"set-1","targetType":"project","targetId":"project-1","componentKind":"record","componentRef":null,"purposeKey":"handoff","expectedTargetVersion":4,"policyVersion":3,"classification":"internal","requiredCount":1,"maxFiles":10,"state":"draft","createdAt":1,"updatedAt":1,"links":[]},{"id":"set-1","targetType":"project","targetId":"project-1","componentKind":"record","componentRef":null,"purposeKey":"handoff","expectedTargetVersion":4,"policyVersion":3,"classification":"internal","requiredCount":1,"maxFiles":10,"state":"draft","createdAt":1,"updatedAt":1,"links":[]}]}"#.to_owned();
        let err = run(http(mk_rec(200, &dup)).list_attachment_sets("project-1"))
            .expect_err("duplicate set must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable(
                "malformed attachment set row in projects response".to_owned()
            )
        );
        let zero_max = attachment_page_json().replace(r#""maxFiles":10"#, r#""maxFiles":0"#);
        let err = run(http(mk_rec(200, &zero_max)).list_attachment_sets("project-1"))
            .expect_err("zero maxFiles must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable(
                "malformed attachment set row in projects response".to_owned()
            )
        );
    }

    #[test]
    fn attachment_sets_denied_never_empty() {
        let err = run(http(mk_rec(
            403,
            r#"{"error":{"code":"PACKAGE_REQUIRED","message":"No access"}}"#,
        ))
        .list_attachment_sets("project-1"))
        .expect_err("denied must fail");
        assert_eq!(err, ProjectsError::Forbidden("No access".to_owned()));
        let rec = mk_rec(200, &attachment_page_json());
        let log = rec.log.clone();
        let err = run(http(rec).list_attachment_sets("project/1"))
            .expect_err("slash project must fail before any request");
        assert_eq!(
            err,
            ProjectsError::Invalid("project id is required".to_owned())
        );
        assert!(log.lock().expect("log lock").is_empty());
    }

    #[test]
    fn bind_attachment_posts_and_reads_receipt() {
        let rec = mk_rec(200, &bind_receipt_json());
        let log = rec.log.clone();
        let receipt = run(http(rec).bind_attachment(&sample_bind())).expect("bind receipt");
        assert_eq!(receipt.attachment_set_id, "set-1");
        assert_eq!(receipt.version, 5);
        let calls = log.lock().expect("log lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].contains("/project-attachments/set-1/bind"));
        assert!(calls[0].contains(r#""expectedTargetVersion":4"#));
        assert!(calls[0].contains("idempotency-key:proj-attach-bind-key-1"));
    }

    #[test]
    fn bind_attachment_validates_before_any_request() {
        let rec = mk_rec(200, "{}");
        let log = rec.log.clone();
        let mut bad = sample_bind();
        bad.expected_target_version = 0;
        let err = run(http(rec).bind_attachment(&bad)).expect_err("bad version must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("Reload the attachment sets and try again.".to_owned())
        );
        assert!(log.lock().expect("log lock").is_empty());
    }

    #[test]
    fn bind_attachment_denied_conflict_and_malformed_never_succeed() {
        let err = run(http(mk_rec(
            403,
            r#"{"error":{"code":"PROJECTS_FORBIDDEN","message":"No file access"}}"#,
        ))
        .bind_attachment(&sample_bind()))
        .expect_err("denied must fail");
        assert_eq!(err, ProjectsError::Forbidden("No file access".to_owned()));
        let err = run(http(mk_rec(
            409,
            r#"{"error":{"code":"ATTACHMENT_SET_CHANGED","message":"Changed"}}"#,
        ))
        .bind_attachment(&sample_bind()))
        .expect_err("conflict must fail");
        assert_eq!(err, ProjectsError::Conflict("Changed".to_owned()));
        let stale = bind_receipt_json().replace(r#""version":5"#, r#""version":9"#);
        let err = run(http(mk_rec(200, &stale)).bind_attachment(&sample_bind()))
            .expect_err("stale receipt must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable(
                "malformed attachment bind row in projects response".to_owned()
            )
        );
    }

    fn sample_create_set() -> CreateAttachmentSet {
        CreateAttachmentSet {
            target_type: "project".to_owned(),
            target_id: "project-1".to_owned(),
            component_kind: "record".to_owned(),
            component_ref: None,
            purpose_key: "handoff".to_owned(),
            expected_target_version: 4,
            key: "proj-attach-create-key-1".to_owned(),
        }
    }

    fn create_set_json() -> String {
        r#"{"data":{"id":"set-new","targetType":"project","targetId":"project-1","componentKind":"record","componentRef":null,"purposeKey":"handoff","expectedTargetVersion":4,"policyVersion":3,"classification":"internal","requiredCount":1,"maxFiles":10,"state":"draft","createdAt":1768435200000,"updatedAt":1768435200000,"links":[]}}"#.to_owned()
    }

    fn sample_reserve() -> ReserveAttachmentFile {
        ReserveAttachmentFile {
            set_id: "set-1".to_owned(),
            filename: "site-photo.pdf".to_owned(),
            media_type: "application/pdf".to_owned(),
            bytes: 1234,
            caption: None,
            supersedes_link_id: None,
            key: "proj-attach-reserve-key-1".to_owned(),
        }
    }

    fn reserve_json() -> String {
        r#"{"data":{"uploadIntentId":"upload-1","attachmentLinkId":"link-9","uploadUrl":"/api/v1/holdings/acme/project-attachments/uploads/upload-1/content","expiresAt":1769299200000}}"#.to_owned()
    }

    fn sample_complete() -> CompleteAttachmentUpload {
        CompleteAttachmentUpload {
            upload_id: "upload-1".to_owned(),
            media_type: "application/pdf".to_owned(),
            bytes: vec![1, 2, 3],
        }
    }

    fn complete_json(replay: bool) -> String {
        format!(
            r#"{{"data":{{"uploadIntentId":"upload-1","attachmentLinkId":"link-9","attachmentSetId":"set-1","sourceId":"source-9","state":"quarantined","status":"scan_pending","scan":{{"attempts":1,"lastResult":null,"lastError":null,"signature":null,"definitionUpdatedAt":null,"scannedAt":null}},"replay":{replay}}}}}"#
        )
    }

    fn status_json() -> String {
        r#"{"data":{"uploadIntentId":"upload-1","attachmentLinkId":"link-9","attachmentSetId":"set-1","sourceId":"source-9","sourceState":"available","linkState":"draft","status":"available","scan":{"attempts":2,"lastResult":"OK","lastError":null,"signature":"sig-1","definitionUpdatedAt":1768435200000,"scannedAt":1768435200000},"bindable":true,"scannedAt":1768435200000,"expiresAt":1769299200000}}"#.to_owned()
    }

    fn bytes_http(rec: Rec, bytes: BytesRec) -> HttpProjectsPort<Rec> {
        http(rec).with_upload_transport(Arc::new(bytes))
    }

    #[test]
    fn create_attachment_set_posts_and_reads_set() {
        let rec = mk_rec(201, &create_set_json());
        let log = rec.log.clone();
        let set = run(http(rec).create_attachment_set(&sample_create_set())).expect("created set");
        assert_eq!(set.id, "set-new");
        assert_eq!(set.state, "draft");
        assert_eq!(set.purpose_key, "handoff");
        assert_eq!(set.expected_target_version, 4);
        let calls = log.lock().expect("log lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].contains("/project-attachments/attachment-sets"));
        assert!(calls[0].contains(r#""targetType":"project""#));
        assert!(calls[0].contains(r#""purposeKey":"handoff""#));
        assert!(calls[0].contains(r#""expectedTargetVersion":4"#));
        assert!(calls[0].contains("idempotency-key:proj-attach-create-key-1"));
    }

    #[test]
    fn create_attachment_set_validates_before_any_request() {
        let rec = mk_rec(201, "{}");
        let log = rec.log.clone();
        let mut bad = sample_create_set();
        bad.purpose_key = "everything".to_owned();
        let err =
            run(http(rec.clone()).create_attachment_set(&bad)).expect_err("bad purpose must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("Reload the project and try again.".to_owned())
        );
        let mut bad = sample_create_set();
        bad.expected_target_version = 0;
        let err =
            run(http(rec.clone()).create_attachment_set(&bad)).expect_err("bad version must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("Reload the project and try again.".to_owned())
        );
        assert!(log.lock().expect("log lock").is_empty());
    }

    #[test]
    fn create_attachment_set_denied_and_malformed_never_succeed() {
        let err = run(http(mk_rec(
            403,
            r#"{"error":{"code":"PROJECTS_FORBIDDEN","message":"No file access"}}"#,
        ))
        .create_attachment_set(&sample_create_set()))
        .expect_err("denied must fail");
        assert_eq!(err, ProjectsError::Forbidden("No file access".to_owned()));
        let wrong = create_set_json().replace("project-1", "project-9");
        let err = run(http(mk_rec(201, &wrong)).create_attachment_set(&sample_create_set()))
            .expect_err("wrong target must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable(
                "malformed attachment set row in projects response".to_owned()
            )
        );
        let bound = create_set_json().replace(r#""state":"draft""#, r#""state":"bound""#);
        let err = run(http(mk_rec(201, &bound)).create_attachment_set(&sample_create_set()))
            .expect_err("bound set must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable(
                "malformed attachment set row in projects response".to_owned()
            )
        );
    }

    #[test]
    fn reserve_attachment_file_posts_and_reads_receipt() {
        let rec = mk_rec(201, &reserve_json());
        let log = rec.log.clone();
        let receipt =
            run(http(rec).reserve_attachment_file(&sample_reserve())).expect("reserve receipt");
        assert_eq!(receipt.upload_id, "upload-1");
        assert_eq!(receipt.link_id, "link-9");
        assert_eq!(receipt.expires_at, 1_769_299_200_000);
        let calls = log.lock().expect("log lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].contains("/project-attachments/attachment-sets/set-1/files"));
        assert!(calls[0].contains(r#""filename":"site-photo.pdf""#));
        assert!(calls[0].contains(r#""bytes":1234"#));
        assert!(calls[0].contains("idempotency-key:proj-attach-reserve-key-1"));
    }

    #[test]
    fn reserve_attachment_file_validates_before_any_request() {
        let rec = mk_rec(201, "{}");
        let log = rec.log.clone();
        let mut bad = sample_reserve();
        bad.bytes = 0;
        let err =
            run(http(rec.clone()).reserve_attachment_file(&bad)).expect_err("empty file must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("Reload the file set and try again.".to_owned())
        );
        let mut bad = sample_reserve();
        bad.bytes = 10 * 1024 * 1024 + 1;
        let err =
            run(http(rec.clone()).reserve_attachment_file(&bad)).expect_err("oversize must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("Reload the file set and try again.".to_owned())
        );
        assert!(log.lock().expect("log lock").is_empty());
    }

    #[test]
    fn reserve_attachment_file_denied_and_malformed_never_succeed() {
        let err = run(http(mk_rec(
            403,
            r#"{"error":{"code":"PROJECTS_FORBIDDEN","message":"No file access"}}"#,
        ))
        .reserve_attachment_file(&sample_reserve()))
        .expect_err("denied must fail");
        assert_eq!(err, ProjectsError::Forbidden("No file access".to_owned()));
        let wrong = reserve_json().replace("uploads/upload-1", "uploads/upload-9");
        let err = run(http(mk_rec(201, &wrong)).reserve_attachment_file(&sample_reserve()))
            .expect_err("wrong upload url must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable(
                "malformed attachment reserve row in projects response".to_owned()
            )
        );
        let stale = reserve_json().replace(r#""expiresAt":1769299200000"#, r#""expiresAt":0"#);
        let err = run(http(mk_rec(201, &stale)).reserve_attachment_file(&sample_reserve()))
            .expect_err("epoch expiry must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable(
                "malformed attachment reserve row in projects response".to_owned()
            )
        );
    }

    #[test]
    fn complete_attachment_upload_puts_bytes_and_reads_receipt() {
        let bytes = BytesRec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 202,
            body: complete_json(false),
        };
        let log = bytes.log.clone();
        let receipt = run(
            bytes_http(mk_rec(200, "{}"), bytes).complete_attachment_upload(&sample_complete())
        )
        .expect("complete receipt");
        assert_eq!(receipt.upload_id, "upload-1");
        assert_eq!(receipt.link_id, "link-9");
        assert_eq!(receipt.set_id, "set-1");
        assert_eq!(receipt.source_id, "source-9");
        assert_eq!(receipt.status, "scan_pending");
        assert!(!receipt.replay);
        let calls = log.lock().expect("log lock");
        assert_eq!(calls.len(), 1);
        assert!(
            calls[0]
                .0
                .ends_with("/project-attachments/uploads/upload-1/content")
        );
        assert!(calls[0].1.iter().any(|(name, value)| {
            name.eq_ignore_ascii_case("content-type") && value == "application/pdf"
        }));
        assert_eq!(calls[0].2, vec![1, 2, 3]);
        let replayed = run(bytes_http(
            mk_rec(200, "{}"),
            BytesRec {
                log: Arc::new(Mutex::new(Vec::new())),
                status: 202,
                body: complete_json(true),
            },
        )
        .complete_attachment_upload(&sample_complete()))
        .expect("replay receipt");
        assert!(replayed.replay);
    }

    #[test]
    fn complete_attachment_upload_without_transport_fails_closed() {
        let rec = mk_rec(202, &complete_json(false));
        let log = rec.log.clone();
        let err = run(http(rec).complete_attachment_upload(&sample_complete()))
            .expect_err("missing transport must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable("attachment upload is unavailable".to_owned())
        );
        assert!(log.lock().expect("log lock").is_empty());
    }

    fn download_link() -> AttachmentLink {
        AttachmentLink {
            id: "link-1".to_owned(),
            source_id: Some("source-1".to_owned()),
            filename: "report.pdf".to_owned(),
            media_type: "application/pdf".to_owned(),
            bytes: Some(9),
            source_state: Some("available".to_owned()),
            link_state: "bound".to_owned(),
            caption: None,
            preview_available: true,
            created_at: 1,
            expires_at: 2,
            bound_at: Some(3),
        }
    }

    fn download_port(bytes: BytesRec) -> HttpProjectsPort<Rec> {
        let context =
            Context::new("co1", "as1", 7, 3, Some("main".to_owned()), None).expect("context");
        bytes_http(mk_rec(200, "{}"), bytes)
            .with_context(context)
            .with_context_user("user-1")
    }

    #[test]
    fn download_attachment_fetches_scoped_url_and_saves_verified_bytes() {
        let bytes = BytesRec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: "pdf-bytes".to_owned(),
        };
        let log = bytes.log.clone();
        let port = download_port(bytes);
        assert!(port.attachment_download_available());
        run(port.download_attachment_content("project-1", &download_link(), "original"))
            .expect("download");
        let calls = log.lock().expect("log lock");
        assert_eq!(calls.len(), 2);
        assert_eq!(
            calls[0].0,
            "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/attachment-links/link-1/content?variant=original"
        );
        assert!(calls[0].1.iter().any(|(name, value)| {
            name.eq_ignore_ascii_case("x-erpx-context-user") && value == "user-1"
        }));
        assert!(!calls[0]
            .1
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("content-type")));
        assert_eq!(calls[1].0, "save:report.pdf");
        assert_eq!(calls[1].2, b"pdf-bytes".to_vec());
    }

    #[test]
    fn download_attachment_preserves_denied_and_expired_responses() {
        let denied = BytesRec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 403,
            body: r#"{"error":{"code":"PROJECTS_FORBIDDEN","message":"No file access"}}"#
                .to_owned(),
        };
        let err = run(
            download_port(denied)
                .download_attachment_content("project-1", &download_link(), "original"),
        )
        .expect_err("denied must fail");
        assert_eq!(err, ProjectsError::Forbidden("No file access".to_owned()));
        let expired = BytesRec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 404,
            body: r#"{"error":{"code":"ATTACHMENT_LINK_NOT_FOUND","message":"Attachment link not found"}}"#
                .to_owned(),
        };
        let err = run(
            download_port(expired)
                .download_attachment_content("project-1", &download_link(), "preview"),
        )
        .expect_err("expired must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable("Attachment link not found".to_owned())
        );
    }

    #[test]
    fn download_attachment_fails_closed_without_context_or_transport() {
        let bytes = BytesRec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: "pdf-bytes".to_owned(),
        };
        let log = bytes.log.clone();
        let no_context = bytes_http(mk_rec(200, "{}"), bytes);
        assert!(!no_context.attachment_download_available());
        let err = run(
            no_context.download_attachment_content("project-1", &download_link(), "original"),
        )
        .expect_err("missing context must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable("attachment download is unavailable".to_owned())
        );
        assert!(log.lock().expect("log lock").is_empty());
        let bad_name = {
            let mut link = download_link();
            link.filename = "../report.pdf".to_owned();
            link
        };
        let bad_variant_port = download_port(BytesRec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: "pdf-bytes".to_owned(),
        });
        assert!(run(bad_variant_port.download_attachment_content(
            "project-1",
            &bad_name,
            "original"
        ))
        .is_err());
        let variant_port = download_port(BytesRec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: "pdf-bytes".to_owned(),
        });
        assert!(run(variant_port.download_attachment_content(
            "project-1",
            &download_link(),
            "other"
        ))
        .is_err());
    }

    #[test]
    fn attachment_content_reply_requires_exact_headers_and_length() {
        let good = vec![
            ("content-type".to_owned(), "application/pdf".to_owned()),
            ("content-length".to_owned(), "9".to_owned()),
            ("cache-control".to_owned(), "private, no-store".to_owned()),
            ("x-content-type-options".to_owned(), "nosniff".to_owned()),
        ];
        assert!(attachment_content_reply_ok(
            &good,
            9,
            "application/pdf",
            Some(9),
            false
        ));
        let preview_good = vec![
            ("content-type".to_owned(), "application/pdf".to_owned()),
            ("content-length".to_owned(), "4".to_owned()),
            ("cache-control".to_owned(), "private, no-store".to_owned()),
            ("x-content-type-options".to_owned(), "nosniff".to_owned()),
        ];
        assert!(attachment_content_reply_ok(
            &preview_good,
            4,
            "application/pdf",
            None,
            true
        ));
        assert!(!attachment_content_reply_ok(
            &good,
            4,
            "application/pdf",
            None,
            true
        ));
        let mut bad = good.clone();
        bad[0].1 = "text/html".to_owned();
        assert!(!attachment_content_reply_ok(
            &bad,
            9,
            "application/pdf",
            Some(9),
            false
        ));
        let mut bad = good.clone();
        bad[1].1 = "8".to_owned();
        assert!(!attachment_content_reply_ok(
            &bad,
            9,
            "application/pdf",
            Some(9),
            false
        ));
        assert!(!attachment_content_reply_ok(
            &good,
            8,
            "application/pdf",
            Some(9),
            false
        ));
        assert!(!attachment_content_reply_ok(
            &good,
            0,
            "application/pdf",
            Some(9),
            false
        ));
        let mut bad = good.clone();
        bad[2].1 = "public".to_owned();
        assert!(!attachment_content_reply_ok(
            &bad,
            9,
            "application/pdf",
            Some(9),
            false
        ));
        assert_eq!(
            attachment_download_name("report.pdf").as_deref(),
            Some("report.pdf")
        );
        assert_eq!(attachment_download_name("../report.pdf"), None);
        assert_eq!(attachment_download_name("a/b.pdf"), None);
        assert_eq!(attachment_download_name(""), None);
    }

    #[test]
    fn complete_attachment_upload_validates_and_denied_never_succeed() {
        let bytes = BytesRec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 202,
            body: complete_json(false),
        };
        let log = bytes.log.clone();
        let mut bad = sample_complete();
        bad.bytes = Vec::new();
        let err = run(bytes_http(mk_rec(200, "{}"), bytes).complete_attachment_upload(&bad))
            .expect_err("empty bytes must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("Reload the upload and try again.".to_owned())
        );
        assert!(log.lock().expect("log lock").is_empty());
        let denied = run(bytes_http(
            mk_rec(200, "{}"),
            BytesRec {
                log: Arc::new(Mutex::new(Vec::new())),
                status: 403,
                body: r#"{"error":{"code":"PROJECTS_FORBIDDEN","message":"No file access"}}"#
                    .to_owned(),
            },
        )
        .complete_attachment_upload(&sample_complete()))
        .expect_err("denied must fail");
        assert_eq!(
            denied,
            ProjectsError::Forbidden("No file access".to_owned())
        );
        let wrong = complete_json(false).replace("upload-1", "upload-9");
        let err = run(bytes_http(
            mk_rec(200, "{}"),
            BytesRec {
                log: Arc::new(Mutex::new(Vec::new())),
                status: 202,
                body: wrong,
            },
        )
        .complete_attachment_upload(&sample_complete()))
        .expect_err("wrong upload id must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable(
                "malformed attachment upload row in projects response".to_owned()
            )
        );
    }

    #[test]
    fn attachment_upload_status_reads_scan_state() {
        let rec = mk_rec(200, &status_json());
        let log = rec.log.clone();
        let status =
            run(http(rec).get_attachment_upload_status("upload-1")).expect("upload status");
        assert_eq!(status.upload_id, "upload-1");
        assert_eq!(status.link_id, "link-9");
        assert_eq!(status.set_id, "set-1");
        assert_eq!(status.source_id.as_deref(), Some("source-9"));
        assert_eq!(status.status, "available");
        assert!(status.bindable);
        assert_eq!(status.scan_attempts, 2);
        assert_eq!(status.scanned_at, Some(1_768_435_200_000));
        let calls = log.lock().expect("log lock");
        assert_eq!(
            calls.as_slice(),
            [
                "http://127.0.0.1:4100/api/v1/holdings/acme/project-attachments/uploads/upload-1/status"
            ]
        );
    }

    #[test]
    fn attachment_upload_status_denied_and_malformed_never_empty() {
        let err = run(http(mk_rec(
            403,
            r#"{"error":{"code":"PROJECTS_FORBIDDEN","message":"No file access"}}"#,
        ))
        .get_attachment_upload_status("upload-1"))
        .expect_err("denied must fail");
        assert_eq!(err, ProjectsError::Forbidden("No file access".to_owned()));
        let bad = status_json().replace(r#""bindable":true"#, r#""bindable":"yes""#);
        let err = run(http(mk_rec(200, &bad)).get_attachment_upload_status("upload-1"))
            .expect_err("malformed bindable must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable(
                "malformed attachment upload status row in projects response".to_owned()
            )
        );
        let err = run(http(mk_rec(200, &status_json())).get_attachment_upload_status(""))
            .expect_err("missing upload must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("upload id is required".to_owned())
        );
        let stale = status_json().replace(r#""expiresAt":1769299200000"#, r#""expiresAt":0"#);
        let err = run(http(mk_rec(200, &stale)).get_attachment_upload_status("upload-1"))
            .expect_err("epoch expiry must fail");
        assert!(matches!(err, ProjectsError::Unavailable(_)));
        let unscanned =
            status_json().replace(r#""scannedAt":1768435200000,"expiresAt""#, r#""scannedAt":0,"expiresAt""#);
        let err = run(http(mk_rec(200, &unscanned)).get_attachment_upload_status("upload-1"))
            .expect_err("epoch scan time must fail");
        assert!(matches!(err, ProjectsError::Unavailable(_)));
        let bound =
            status_json().replace(r#""linkState":"draft""#, r#""linkState":"bound""#);
        let err = run(http(mk_rec(200, &bound)).get_attachment_upload_status("upload-1"))
            .expect_err("bindable bound link must fail");
        assert!(matches!(err, ProjectsError::Unavailable(_)));
    }

    fn link_status_json() -> String {
        r#"{"data":{"linkId":"link-1","setId":"set-1","sourceId":"source-1","sourceState":"available","linkState":"bound","scan":{"attempts":2,"lastResult":"clean","lastError":null,"signature":"sig-1","definitionUpdatedAt":1768000000000,"scannedAt":1768435200000},"previewAvailable":true,"bindable":false,"expiresAt":1769299200000,"boundAt":1768435200000,"withdrawnAt":null}}"#.to_owned()
    }

    #[test]
    fn attachment_link_status_reads_scan_and_states() {
        let rec = mk_rec(200, &link_status_json());
        let log = rec.log.clone();
        let status =
            run(http(rec).get_attachment_link_status("project-1", "link-1")).expect("link status");
        assert_eq!(status.link_id, "link-1");
        assert_eq!(status.set_id, "set-1");
        assert_eq!(status.source_id.as_deref(), Some("source-1"));
        assert_eq!(status.source_state.as_deref(), Some("available"));
        assert_eq!(status.link_state, "bound");
        assert_eq!(status.scan_attempts, 2);
        assert_eq!(status.scan_last_result.as_deref(), Some("clean"));
        assert_eq!(status.scan_last_error, None);
        assert_eq!(status.scan_signature.as_deref(), Some("sig-1"));
        assert_eq!(status.scan_definition_updated_at, Some(1_768_000_000_000));
        assert_eq!(status.scan_scanned_at, Some(1_768_435_200_000));
        assert!(status.preview_available);
        assert!(!status.bindable);
        assert_eq!(status.expires_at, 1_769_299_200_000);
        assert_eq!(status.bound_at, Some(1_768_435_200_000));
        assert_eq!(status.withdrawn_at, None);
        let calls = log.lock().expect("log lock");
        assert_eq!(
            calls.as_slice(),
            [
                "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/attachment-links/link-1/status"
            ]
        );
    }

    #[test]
    fn attachment_link_status_denied_malformed_and_invalid_never_empty() {
        let err = run(http(mk_rec(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No file read"}}"#,
        ))
        .get_attachment_link_status("project-1", "link-1"))
        .expect_err("denied must fail");
        assert_eq!(err, ProjectsError::Forbidden("No file read".to_owned()));
        let wrong = link_status_json().replace(r#""linkId":"link-1""#, r#""linkId":"link-2""#);
        let err = run(http(mk_rec(200, &wrong)).get_attachment_link_status("project-1", "link-1"))
            .expect_err("wrong link must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable(
                "malformed attachment link status row in projects response".to_owned()
            )
        );
        let bad =
            link_status_json().replace(r#""previewAvailable":true"#, r#""previewAvailable":"yes""#);
        let err = run(http(mk_rec(200, &bad)).get_attachment_link_status("project-1", "link-1"))
            .expect_err("malformed preview flag must fail");
        assert!(matches!(err, ProjectsError::Unavailable(_)));
        let rec = mk_rec(200, &link_status_json());
        let log = rec.log.clone();
        let err = run(http(rec).get_attachment_link_status("project/1", "link-1"))
            .expect_err("slash project must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("project id is required".to_owned())
        );
        assert!(log.lock().expect("log lock").is_empty());
        let err =
            run(http(mk_rec(200, &link_status_json())).get_attachment_link_status("project-1", ""))
                .expect_err("missing link must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("attachment link id is required".to_owned())
        );
        let stale = link_status_json().replace(r#""expiresAt":1769299200000"#, r#""expiresAt":0"#);
        let err = run(http(mk_rec(200, &stale)).get_attachment_link_status("project-1", "link-1"))
            .expect_err("epoch expiry must fail");
        assert!(matches!(err, ProjectsError::Unavailable(_)));
        let unscanned = link_status_json()
            .replace(r#""scannedAt":1768435200000},"previewAvailable""#, r#""scannedAt":0},"previewAvailable""#);
        let err = run(http(mk_rec(200, &unscanned)).get_attachment_link_status("project-1", "link-1"))
            .expect_err("epoch scan time must fail");
        assert!(matches!(err, ProjectsError::Unavailable(_)));
        let inconsistent =
            link_status_json().replace(r#""bindable":false"#, r#""bindable":true"#);
        let err =
            run(http(mk_rec(200, &inconsistent)).get_attachment_link_status("project-1", "link-1"))
                .expect_err("bindable bound link must fail");
        assert!(matches!(err, ProjectsError::Unavailable(_)));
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
            body: r#"{"error":{"code":"PROJECT_SOURCE_CHANGED","message":"Reload it"}}"#.to_owned(),
        })
        .save_project(&sample_save()))
        .expect_err("conflict must fail");
        assert_eq!(conflict, ProjectsError::Conflict("Reload it".to_owned()));
        for body in [
            r#"{"data":{"id":"project-2","version":3}}"#,
            r#"{"data":{"id":"project-1","version":0}}"#,
            r#"{"data":{"id":"project-1","version":2}}"#,
            r#"{"data":{"id":"project-1","version":4}}"#,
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
                ProjectsError::Unavailable("malformed save row in projects response".to_owned()),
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

    #[test]
    fn save_project_overcapacity_and_inactive_staff_render_server_rejection() {
        let mut over = sample_save();
        over.member_user_ids = (0..201).map(|index| format!("user-{index}")).collect();
        assert!(validate_save(&over).is_ok());
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 422,
            body: r#"{"error":{"code":"PROJECT_INVALID","message":"Review the project title, brief, members and version."}}"#
                .to_owned(),
        };
        let log = rec.log.clone();
        let err = run(http(rec).save_project(&over)).expect_err("overcapacity must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid(
                "Review the project title, brief, members and version.".to_owned()
            )
        );
        assert_eq!(log.lock().expect("log lock").len(), 1);
        let mut inactive = sample_save();
        inactive.member_user_ids = vec!["user-9".to_owned()];
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 409,
            body: r#"{"error":{"code":"STAFF_LINK_REQUIRED","message":"An active employee or contractor engagement and account are required in this company."}}"#
                .to_owned(),
        };
        let log = rec.log.clone();
        let err = run(http(rec).save_project(&inactive)).expect_err("inactive staff must fail");
        assert_eq!(
            err,
            ProjectsError::Conflict(
                "An active employee or contractor engagement and account are required in this company."
                    .to_owned()
            )
        );
        assert_eq!(log.lock().expect("log lock").len(), 1);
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
            line.starts_with("POST http://127.0.0.1:4100/api/v1/holdings/acme/projects | "),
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
            body:
                r#"{"error":{"code":"PACKAGE_REQUIRED","message":"Purchased capability required"}}"#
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
                ProjectsError::Unavailable("malformed save row in projects response".to_owned())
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
        let receipt =
            run(http(rec).transition_milestone(&sample_transition())).expect("transition receipt");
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
    fn transition_rejects_owner_invalid_command_keys_without_dispatch() {
        for key in [
            "mile/trans-0123456789".to_owned(),
            "mile+trans-0123456789".to_owned(),
            "ก".repeat(61),
        ] {
            let mut bad = sample_transition();
            bad.key = key;
            assert_eq!(
                validate_transition(&bad),
                Err(ProjectsError::Invalid(
                    "Reload the milestone and try again.".to_owned()
                ))
            );
            let log = Arc::new(Mutex::new(Vec::new()));
            let err = run(http(Rec {
                log: log.clone(),
                status: 200,
                body: r#"{"data":{"id":"milestone-1","version":3,"state":"in_progress"},"context":{}}"#
                    .to_owned(),
            })
            .transition_milestone(&bad))
            .expect_err("owner-invalid key must fail");
            assert_eq!(
                err,
                ProjectsError::Invalid("Reload the milestone and try again.".to_owned())
            );
            assert!(log.lock().expect("log lock").is_empty());
        }
        assert!(key_ok("mile-trans-0123456789abcdef0123456789abcdef-v2"));
        assert!(!key_ok("mile/trans-0123456789"));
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
            body: r#"{"error":{"code":"PROJECT_MILESTONE_NOT_FOUND","message":"Gone"}}"#.to_owned(),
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
    fn transition_transport_failure_is_unknown_outcome_same_key() {
        let rec = FailPost {
            log: Arc::new(Mutex::new(Vec::new())),
        };
        let log = rec.log.clone();
        let port = HttpProjectsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            rec,
        );
        let err = run(port.transition_milestone(&sample_transition()))
            .expect_err("transport failure");
        assert_eq!(
            err,
            ProjectsError::Unavailable(
                "connection dropped; milestone transition outcome unknown; retry with the same idempotency key"
                    .to_owned()
            )
        );
        let seen = log.lock().expect("log lock").clone();
        assert_eq!(seen.len(), 1);
        assert!(
            seen[0]
                .contains("idempotency-key:mile-trans-0123456789abcdef0123456789abcdef-v2"),
            "{}",
            seen[0]
        );
    }

    #[test]
    fn transition_validates_before_any_request() {
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: r#"{"data":{"id":"milestone-1","version":3,"state":"in_progress"}}"#.to_owned(),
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
            body: r#"{"error":{"code":"PROJECT_OWNER_REQUIRED","message":"Only owner"}}"#
                .to_owned(),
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
            body: r#"{"error":{"code":"PROJECT_OWNER_REQUIRED","message":"Only owner"}}"#
                .to_owned(),
        })
        .revise_milestone(&sample_revise()))
        .expect_err("denied must fail");
        assert_eq!(denied, ProjectsError::Forbidden("Only owner".to_owned()));
        let conflict = run(http(Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 409,
            body: r#"{"error":{"code":"PROJECT_MILESTONE_CHANGED","message":"Reload it"}}"#
                .to_owned(),
        })
        .revise_milestone(&sample_revise()))
        .expect_err("conflict must fail");
        assert_eq!(conflict, ProjectsError::Conflict("Reload it".to_owned()));
        let missing = run(http(Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 404,
            body: r#"{"error":{"code":"PROJECT_MILESTONE_NOT_FOUND","message":"Gone"}}"#.to_owned(),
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

    fn sample_placement() -> MilestonePlacement {
        MilestonePlacement {
            parent_milestone_id: Some("milestone-0".to_owned()),
            parent_supplied: true,
            ordinal_position: Some(2),
            depends_on_milestone_ids: Some(vec![
                "milestone-0".to_owned(),
                "milestone-9".to_owned(),
            ]),
        }
    }

    #[test]
    fn placement_validation_mirrors_server_bounds() {
        assert!(validate_milestone_placement(&sample_placement(), None).is_ok());
        assert!(
            validate_milestone_placement(&MilestonePlacement::keep(), Some("milestone-1")).is_ok()
        );
        let mut self_parent = sample_placement();
        self_parent.parent_milestone_id = Some("milestone-1".to_owned());
        assert_eq!(
            validate_milestone_placement(&self_parent, Some("milestone-1")),
            Err(ProjectsError::Invalid(
                "Choose a different parent package in this project.".to_owned()
            ))
        );
        let mut self_dep = sample_placement();
        self_dep.depends_on_milestone_ids = Some(vec!["milestone-1".to_owned()]);
        assert_eq!(
            validate_milestone_placement(&self_dep, Some("milestone-1")),
            Err(ProjectsError::Invalid(
                "A milestone cannot depend on itself.".to_owned()
            ))
        );
        let mut dup = sample_placement();
        dup.depends_on_milestone_ids =
            Some(vec!["milestone-0".to_owned(), "milestone-0".to_owned()]);
        assert_eq!(
            validate_milestone_placement(&dup, None),
            Err(ProjectsError::Invalid(
                "Prerequisite milestones must be unique current project milestones.".to_owned()
            ))
        );
        let mut many = sample_placement();
        many.depends_on_milestone_ids =
            Some((0..51).map(|found| format!("milestone-{found}")).collect());
        assert_eq!(
            validate_milestone_placement(&many, None),
            Err(ProjectsError::Invalid(
                "Use at most fifty prerequisite milestones.".to_owned()
            ))
        );
        for ordinal in [-1, 1_000_001] {
            let mut bad = sample_placement();
            bad.ordinal_position = Some(ordinal);
            assert_eq!(
                validate_milestone_placement(&bad, None),
                Err(ProjectsError::Invalid(
                    "Enter an order between 0 and 1000000.".to_owned()
                ))
            );
        }
        let mut bad_parent = sample_placement();
        bad_parent.parent_milestone_id = Some("bad/id".to_owned());
        assert!(validate_milestone_placement(&bad_parent, None).is_err());
    }

    #[test]
    fn create_placed_posts_parent_ordinal_and_dependencies() {
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: r#"{"data":{"id":"milestone-mile-new-0123456789abcdef0123456789abcdef","version":1}}"#
                .to_owned(),
        };
        let log = rec.log.clone();
        let receipt = run(http(rec).create_milestone_placed(&sample_create(), &sample_placement()))
            .expect("placed create receipt");
        assert_eq!(receipt.version, 1);
        let seen = log.lock().expect("log lock").clone();
        assert_eq!(seen.len(), 1);
        for fragment in [
            r#""parentMilestoneId":"milestone-0""#,
            r#""ordinalPosition":2"#,
            r#""dependsOnMilestoneIds":["milestone-0","milestone-9"]"#,
        ] {
            assert!(seen[0].contains(fragment), "{}", seen[0]);
        }
    }

    #[test]
    fn create_placed_denied_and_invalid_never_post() {
        let denied = run(http(Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 403,
            body: r#"{"error":{"code":"PROJECT_OWNER_REQUIRED","message":"Only owner"}}"#
                .to_owned(),
        })
        .create_milestone_placed(&sample_create(), &sample_placement()))
        .expect_err("denied must fail");
        assert_eq!(denied, ProjectsError::Forbidden("Only owner".to_owned()));
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: r#"{"data":{"id":"milestone-mile-new-0123456789abcdef0123456789abcdef","version":1}}"#
                .to_owned(),
        };
        let log = rec.log.clone();
        let mut bad = sample_placement();
        bad.ordinal_position = Some(1_000_001);
        let err = run(http(rec).create_milestone_placed(&sample_create(), &bad))
            .expect_err("bad ordinal must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("Enter an order between 0 and 1000000.".to_owned())
        );
        assert!(log.lock().expect("log lock").is_empty());
    }

    #[test]
    fn revise_placed_keep_omits_and_top_level_sends_null() {
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: r#"{"data":{"id":"milestone-1","version":3}}"#.to_owned(),
        };
        let log = rec.log.clone();
        run(http(rec).revise_milestone_placed(&sample_revise(), &MilestonePlacement::keep()))
            .expect("keep revise receipt");
        let seen = log.lock().expect("log lock").clone();
        assert_eq!(seen.len(), 1);
        assert!(!seen[0].contains("parentMilestoneId"), "{}", seen[0]);
        assert!(!seen[0].contains("dependsOnMilestoneIds"), "{}", seen[0]);
        let rec = Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status: 200,
            body: r#"{"data":{"id":"milestone-1","version":3}}"#.to_owned(),
        };
        let log = rec.log.clone();
        let top = MilestonePlacement {
            parent_milestone_id: None,
            parent_supplied: true,
            ordinal_position: None,
            depends_on_milestone_ids: Some(Vec::new()),
        };
        run(http(rec).revise_milestone_placed(&sample_revise(), &top))
            .expect("top-level revise receipt");
        let seen = log.lock().expect("log lock").clone();
        assert!(
            seen[0].contains(r#""parentMilestoneId":null"#),
            "{}",
            seen[0]
        );
        assert!(
            seen[0].contains(r#""dependsOnMilestoneIds":[]"#),
            "{}",
            seen[0]
        );
    }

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
        let bad =
            ProjectsError::Unavailable("malformed work log row in projects response".to_owned());
        for body in [
            format!(
                r#"{{"data":[{}]}}"#,
                LOG_ROW.replace(r#""state":"submitted""#, r#""state":"open""#)
            ),
            format!(
                r#"{{"data":[{}]}}"#,
                LOG_ROW.replace(r#""minutes":480"#, r#""minutes":0"#)
            ),
            format!(
                r#"{{"data":[{}]}}"#,
                LOG_ROW.replace(r#""work_date":"2026-01-14""#, r#""work_date":"2026-02-30""#)
            ),
            format!(
                r#"{{"data":[{}]}}"#,
                LOG_ROW.replace(r#""can_review":true"#, r#""can_review":"yes""#)
            ),
            format!(
                r#"{{"data":[{}]}}"#,
                LOG_ROW.replace(r#""project_id":"project-1""#, r#""project_id":"project-2""#)
            ),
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
            format!(
                r#"{{"data":[{}]}}"#,
                COST_ROW.replace(r#""amount_minor":"15000""#, r#""amount_minor":"soon""#)
            ),
            format!(
                r#"{{"data":[{}]}}"#,
                COST_ROW.replace(r#""state":"draft""#, r#""state":"submitted""#)
            ),
            format!(
                r#"{{"data":[{}]}}"#,
                COST_ROW.replace(
                    r#""entry_date":"2026-01-10""#,
                    r#""entry_date":"10/01/2026""#
                )
            ),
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
            ProjectsError::Conflict("This allocation changed. Reload and try again.".to_owned())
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

    fn mk_rec(status: u16, body: &str) -> Rec {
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
        let holder = mk_rec(200, &body);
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
                    .replace(
                        r#""remaining_minor":"9000""#,
                        r#""remaining_minor":"15001""#
                    )
                    .replace(r#""remaining":"90""#, r#""remaining":"150.01""#)
            ),
            format!(
                r#"{{"data":[{}]}}"#,
                SOURCE_JSON.replace(r#""debit":"150""#, r#""debit":"151""#)
            ),
            format!(
                r#"{{"data":[{}]}}"#,
                SOURCE_JSON.replace(
                    r#""entry_date":"2026-01-10""#,
                    r#""entry_date":"2026-02-30""#
                )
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
            let err = run(http(mk_rec(200, &body)).list_cost_sources("project-1"))
                .expect_err("must fail");
            assert_eq!(err, bad_source(), "{body}");
        }
        let err =
            run(http(mk_rec(200, "{}")).list_cost_sources("")).expect_err("empty id must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("project id is required".to_owned())
        );
    }

    #[test]
    fn list_cost_sources_denied_and_absent_project() {
        let err = run(http(mk_rec(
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
        let err = run(http(mk_rec(
            404,
            r#"{"error":{"code":"PROJECT_NOT_FOUND","message":"Project not found."}}"#,
        ))
        .list_cost_sources("gone"))
        .expect_err("absent project must fail");
        assert_eq!(err, ProjectsError::NotFound);
        let err = run(http(mk_rec(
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
        let body =
            format!(r#"{{"data":{{"id":"project-cost-{key}","version":1,"state":"draft"}}}}"#);
        let holder = mk_rec(200, &body);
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
            let err = run(http(mk_rec(200, &body)).create_cost_allocation(&sample_create_cost()))
                .expect_err("malformed must fail");
            assert_eq!(
                err,
                ProjectsError::Unavailable(
                    "malformed cost allocation create row in projects response".to_owned()
                ),
                "{body}"
            );
        }
        let denied = run(http(mk_rec(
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
        let stale = run(http(mk_rec(
            409,
            r#"{"error":{"code":"PROJECT_COST_ALLOCATION_STALE","message":"This expense line changed. Reload and try again."}}"#,
        ))
        .create_cost_allocation(&sample_create_cost()))
        .expect_err("stale must fail");
        assert_eq!(
            stale,
            ProjectsError::Conflict("This expense line changed. Reload and try again.".to_owned())
        );
    }

    #[test]
    fn create_cost_revise_posts_expected_version() {
        let mut input = sample_create_cost();
        input.amount = "45.50".to_owned();
        input.expected_version = Some(2);
        input.expected_id = Some("alloc-1".to_owned());
        input.key = "proj-cost-revise-0123456789abcdef0123456789abcdef-v2".to_owned();
        let holder = mk_rec(
            200,
            r#"{"data":{"id":"alloc-1","version":3,"state":"draft"}}"#,
        );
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
        let err = run(http(mk_rec(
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

    fn graph_json() -> String {
        let task1 = r#"{"id":"task-1","title":"Pour slab","state":"ready","version":2,"assignee_user_id":"user-1","milestone_id":"ms-1","binding_version":3}"#;
        let task2 = r#"{"id":"task-2","title":"Order steel","state":"draft","version":1,"assignee_user_id":"user-2","milestone_id":null,"binding_version":null}"#;
        format!(
            r#"{{"data":{{"project":{{"id":"project-1","company_id":"co1","branch_id":null,"department_id":null,"title":"Alpha","description":"Site build","owner_user_id":"user-1","lifecycle_status":"active","version":2,"updated_at":1768435200000}},"packages":[{{"id":"ms-1","company_id":"co1","project_id":"project-1","parent_milestone_id":null,"ordinal_position":1,"title":"Foundation","description":"Pour slab","due_at":1768435200000,"owner_user_id":"user-1","owner_name":"Ada","state":"planned","is_overdue":false,"version":1,"created_by":"user-1","completed_at":null,"created_at":1768435200000,"updated_at":1768435200000,"depends_on_ids":[],"depends_on_titles":[],"blocked_by_titles":[],"blocked_by_count":0,"wbs":"1","depth":0,"tasks":[{task1}],"approvedMinutes":125,"costByCurrency":{{"THB":"7501"}}}}],"tasks":[{task1},{task2}],"actuals":[{{"id":"ga-1","milestone_id":"ms-1","source_kind":"work_log","source_id":"log-1","source_version":2,"minutes":125,"amount_minor":null,"currency":null,"user_id":"user-1","current_source_version":2,"source_state":"approved","journal_status":null,"journal_id":null}},{{"id":"ga-2","milestone_id":"ms-1","source_kind":"cost_allocation","source_id":"alloc-1","source_version":3,"minutes":null,"amount_minor":7501,"currency":"THB","user_id":"user-2","current_source_version":3,"source_state":"approved","journal_status":"posted","journal_id":"journal-1"}}],"edges":[{{"from":"ms-1","to":"task-1","kind":"task"}}],"unassignedTasks":[{task2}],"canReadCosts":true,"isProjectOwner":true,"totals":{{"approvedMinutes":125,"costByCurrency":{{"THB":"7501"}}}}}},"context":{{}}}}"#
        )
    }

    #[test]
    fn project_graph_reads_strict_detail() {
        let got = run(http(mk_rec(200, &graph_json())).get_project_graph("project-1"))
            .expect("graph")
            .expect("some graph");
        assert_eq!(got.project.title, "Alpha");
        assert_eq!(got.packages.len(), 1);
        assert_eq!(got.packages[0].wbs, "1");
        assert_eq!(got.packages[0].tasks.len(), 1);
        assert_eq!(
            got.packages[0].cost_by_currency,
            vec![("THB".to_owned(), 7501)]
        );
        assert_eq!(got.tasks.len(), 2);
        assert_eq!(got.unassigned_tasks[0].id, "task-2");
        assert_eq!(got.actuals.len(), 2);
        assert_eq!(got.totals.approved_minutes, 125);
        assert!(got.can_read_costs);
        assert!(got.is_project_owner);
    }

    #[test]
    fn project_graph_rejects_malformed_totals_and_edges() {
        let bad = graph_json().replace(
            r#""totals":{"approvedMinutes":125"#,
            r#""totals":{"approvedMinutes":124"#,
        );
        let err = run(http(mk_rec(200, &bad)).get_project_graph("project-1"))
            .expect_err("totals mismatch must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable(
                "malformed project graph row in projects response".to_owned()
            )
        );
        let bad = graph_json().replace(r#""kind":"task""#, r#""kind":"blocks""#);
        let err = run(http(mk_rec(200, &bad)).get_project_graph("project-1"))
            .expect_err("unknown edge kind must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable(
                "malformed project graph row in projects response".to_owned()
            )
        );
    }

    #[test]
    fn project_graph_denied_and_missing_never_empty() {
        let err = run(http(mk_rec(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
        ))
        .get_project_graph("project-1"))
        .expect_err("forbidden must fail");
        assert_eq!(err, ProjectsError::Forbidden("No access".to_owned()));
        assert_eq!(
            run(http(mk_rec(
                404,
                r#"{"error":{"code":"PROJECT_NOT_FOUND","message":"Project not found."}}"#,
            ))
            .get_project_graph("gone"))
            .expect("specific missing"),
            None
        );
        let err =
            run(http(mk_rec(200, &graph_json())).get_project_graph("")).expect_err("empty id");
        assert_eq!(
            err,
            ProjectsError::Invalid("project id is required".to_owned())
        );
    }

    fn project_detail_json() -> String {
        r#"{"id":"project-1","title":"Alpha","description":"Site build","owner_user_id":"user-1","lifecycle_status":"active","version":2,"updated_at":1768435200000}"#.to_owned()
    }

    fn wbs_detail_json() -> String {
        format!(
            r#"{{"data":{{"project":{},"milestones":[{{"id":"ms-1","project_id":"project-1","parent_milestone_id":null,"ordinal_position":1,"title":"Foundation","description":"Pour slab","due_at":1768435200000,"owner_user_id":"user-1","owner_name":"Ada","state":"planned","is_overdue":false,"version":1,"depends_on_ids":[],"depends_on_titles":[],"blocked_by_titles":[]}}]}}}}"#,
            project_detail_json()
        )
    }

    #[test]
    fn get_project_scope_isolation_mismatch_and_denied() {
        let rec = mk_rec(200, &format!(r#"{{"data":{}}}"#, project_detail_json()));
        let log = rec.log.clone();
        let got = run(http(rec).get_project("project-1"))
            .expect("project detail")
            .expect("some project");
        assert_eq!(got.id, "project-1");
        assert_eq!(got.title, "Alpha");
        assert_eq!(
            log.lock().expect("log lock").as_slice(),
            ["http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1"]
        );
        let wrong = format!(
            r#"{{"data":{}}}"#,
            project_detail_json().replace(r#""id":"project-1""#, r#""id":"project-2""#)
        );
        let err = run(http(mk_rec(200, &wrong)).get_project("project-1"))
            .expect_err("mismatched detail id must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable(
                "malformed project row in projects response".to_owned()
            )
        );
        for (code, message) in [
            (
                "PROJECTS_SCOPE_REQUIRED",
                "Choose the current authorized Company workspace.",
            ),
            ("FORBIDDEN", "No access"),
        ] {
            let body = format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#);
            let err = run(http(mk_rec(403, &body)).get_project("project-1"))
                .expect_err("denied must fail");
            assert_eq!(
                err,
                ProjectsError::Forbidden(message.to_owned()),
                "{code}"
            );
        }
        assert_eq!(
            run(http(mk_rec(
                404,
                r#"{"error":{"code":"PROJECT_NOT_FOUND","message":"Project not found."}}"#,
            ))
            .get_project("gone"))
            .expect("specific missing"),
            None
        );
        let err = run(http(mk_rec(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        ))
        .get_project("gone"))
        .expect_err("generic 404 must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable("Not found.".to_owned())
        );
        let rec = mk_rec(200, "{}");
        let log = rec.log.clone();
        let err = run(http(rec).get_project("")).expect_err("empty id must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("project id is required".to_owned())
        );
        assert!(log.lock().expect("log lock").is_empty());
    }

    #[test]
    fn get_wbs_scope_isolation_mismatch_and_denied() {
        let got = run(http(mk_rec(200, &wbs_detail_json())).get_wbs("project-1"))
            .expect("wbs detail")
            .expect("some wbs");
        assert_eq!(got.project.id, "project-1");
        assert_eq!(got.milestones.len(), 1);
        assert_eq!(got.milestones[0].id, "ms-1");
        assert_eq!(got.milestones[0].parent_milestone_id, None);
        assert_eq!(got.milestones[0].ordinal_position, 1);
        assert!(got.milestones[0].depends_on_ids.is_empty());
        let wrong_project =
            wbs_detail_json().replace(r#""id":"project-1""#, r#""id":"project-2""#);
        let err = run(http(mk_rec(200, &wrong_project)).get_wbs("project-1"))
            .expect_err("mismatched project id must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable(
                "malformed project row in projects response".to_owned()
            )
        );
        let wrong_milestone =
            wbs_detail_json().replace(r#""project_id":"project-1""#, r#""project_id":"project-2""#);
        let err = run(http(mk_rec(200, &wrong_milestone)).get_wbs("project-1"))
            .expect_err("milestone from another project must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable(
                "malformed milestone row in projects response".to_owned()
            )
        );
        for (code, message) in [
            (
                "PERMISSION_REQUIRED",
                "Your selected role does not grant project read access.",
            ),
            (
                "MODULE_FORBIDDEN",
                "Your current role cannot access Projects.",
            ),
            ("FORBIDDEN", "No access"),
        ] {
            let body = format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#);
            let err = run(http(mk_rec(403, &body)).get_wbs("project-1"))
                .expect_err("denied must fail");
            assert_eq!(
                err,
                ProjectsError::Forbidden(message.to_owned()),
                "{code}"
            );
        }
        assert_eq!(
            run(http(mk_rec(
                404,
                r#"{"error":{"code":"PROJECT_NOT_FOUND","message":"Project not found."}}"#,
            ))
            .get_wbs("gone"))
            .expect("specific missing"),
            None
        );
        let err = run(http(mk_rec(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        ))
        .get_wbs("gone"))
        .expect_err("generic 404 must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable("Not found.".to_owned())
        );
        let rec = mk_rec(200, "{}");
        let log = rec.log.clone();
        let err = run(http(rec).get_wbs("")).expect_err("empty id must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("project id is required".to_owned())
        );
        assert!(log.lock().expect("log lock").is_empty());
    }

    #[test]
    fn project_reads_reject_foreign_tenant_rows() {
        let context = Context::new("co1", "as1", 7, 3, None, None).expect("context");
        let with_company = |company: &str| {
            project_detail_json().replace(
                r#""id":"project-1""#,
                &format!(r#""id":"project-1","company_id":"{company}""#),
            )
        };
        let scoped = |body: String| http(mk_rec(200, &body)).with_context(context.clone());
        let owned = run(
            scoped(format!(r#"{{"data":{}}}"#, with_company("co1"))).get_project("project-1"),
        )
        .expect("owned project")
        .expect("some project");
        assert_eq!(owned.id, "project-1");
        for body in [
            format!(r#"{{"data":{}}}"#, with_company("co2")),
            format!(r#"{{"data":{}}}"#, project_detail_json()),
        ] {
            let err = run(scoped(body).get_project("project-1"))
                .expect_err("foreign project must fail");
            assert_eq!(
                err,
                ProjectsError::Unavailable(
                    "malformed project row in projects response".to_owned()
                )
            );
        }
        let list = format!(r#"{{"data":[{}]}}"#, with_company("co2"));
        let err = run(scoped(list).list_projects()).expect_err("foreign list row must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable("malformed project row in projects response".to_owned())
        );
        let wbs = wbs_detail_json()
            .replace(r#""id":"project-1""#, r#""id":"project-1","company_id":"co1""#)
            .replace(r#""id":"ms-1""#, r#""id":"ms-1","company_id":"co2""#);
        let err = run(scoped(wbs).get_wbs("project-1")).expect_err("foreign milestone must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable("malformed milestone row in projects response".to_owned())
        );
        let graph = graph_json().replacen(r#""company_id":"co1""#, r#""company_id":"co2""#, 1);
        let err = run(scoped(graph).get_project_graph("project-1"))
            .expect_err("foreign graph project must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable("malformed project row in projects response".to_owned())
        );
    }

    #[test]
    fn sibling_reads_reject_foreign_tenant_rows() {
        let context = Context::new("co1", "as1", 7, 3, None, None).expect("context");
        let scoped = |body: String| http(mk_rec(200, &body)).with_context(context.clone());
        let bad = |kind: &str| {
            ProjectsError::Unavailable(format!("malformed {kind} row in projects response"))
        };
        let owned_task = project_task_json("task-1", "ready", "null", "\"project-1\"");
        let tasks = format!(r#"{{"data":[{owned_task}]}}"#);
        assert_eq!(
            run(scoped(tasks).list_project_tasks("project-1"))
                .expect("owned tasks")
                .items
                .len(),
            1
        );
        for row in [
            owned_task.replace(r#""company_id":"co1""#, r#""company_id":"co2""#),
            owned_task.replace(r#""company_id":"co1","#, ""),
        ] {
            let err = run(
                scoped(format!(r#"{{"data":[{row}]}}"#)).list_project_tasks("project-1"),
            )
            .expect_err("foreign task must fail");
            assert_eq!(err, bad("project task"));
        }
        let detail = task_detail_body(r#"["start"]"#, "null")
            .replace(r#""company_id":"co1""#, r#""company_id":"co2""#);
        let err = run(scoped(detail).get_project_task("task-1"))
            .expect_err("foreign detail task must fail");
        assert_eq!(err, bad("project task"));
        let sha = "a".repeat(64);
        let handoff = format!(
            r#"{{"id":"handoff-1","company_id":"co1","project_id":"project-1","source_project_version":2,"recipient_id":"user-2","status":"pending","version":1,"snapshot_sha256":"{sha}","evidence":"Ready to hand over","prepared_by":"user-1","prepared_at":1768435200000,"decided_by":null,"decided_at":null,"decision_reason":null,"snapshot":{{"packages":[],"actuals":[],"canReadCosts":false,"isProjectOwner":true,"isRecipient":false,"isPreparer":true,"totals":{{"approvedMinutes":0,"costByCurrency":{{}}}}}}}}"#
        );
        let handoffs = format!(r#"{{"data":[{handoff}]}}"#);
        assert_eq!(
            run(scoped(handoffs).list_handoffs("project-1"))
                .expect("owned handoffs")
                .items
                .len(),
            1
        );
        for row in [
            handoff.replace(r#""company_id":"co1""#, r#""company_id":"co2""#),
            handoff.replace(r#""company_id":"co1","#, ""),
        ] {
            let err =
                run(scoped(format!(r#"{{"data":[{row}]}}"#)).list_handoffs("project-1"))
                    .expect_err("foreign handoff must fail");
            assert_eq!(err, bad("handoff"));
        }
        assert_eq!(
            run(scoped(format!(r#"{{"data":[{LOG_ROW}]}}"#)).list_work_logs("project-1"))
                .expect("unscoped-field work logs")
                .items
                .len(),
            1
        );
        for (body, kind) in [
            (
                format!(
                    r#"{{"data":[{}]}}"#,
                    LOG_ROW.replace(
                        r#""id":"log-1""#,
                        r#""id":"log-1","company_id":"co2""#
                    )
                ),
                "work log",
            ),
            (
                format!(
                    r#"{{"data":[{}]}}"#,
                    COST_ROW.replace(
                        r#""id":"alloc-1""#,
                        r#""id":"alloc-1","company_id":"co2""#
                    )
                ),
                "cost allocation",
            ),
        ] {
            let err = if kind == "work log" {
                run(scoped(body).list_work_logs("project-1")).map(|_| ())
            } else {
                run(scoped(body).list_cost_allocations("project-1")).map(|_| ())
            }
            .expect_err("foreign row must fail");
            assert_eq!(err, bad(kind));
        }
        assert!(
            run(scoped(graph_json()).get_project_graph("project-1"))
                .expect("owned graph")
                .is_some()
        );
        for (body, kind) in [
            (
                graph_json().replacen(
                    r#"{"id":"task-1","title""#,
                    r#"{"id":"task-1","company_id":"co2","title""#,
                    1,
                ),
                "graph task",
            ),
            (
                graph_json().replacen(
                    r#"{"id":"task-2","title""#,
                    r#"{"id":"task-2","company_id":"co2","title""#,
                    1,
                ),
                "graph task",
            ),
            (
                graph_json().replacen(
                    r#"{"id":"ga-1""#,
                    r#"{"id":"ga-1","company_id":"co2""#,
                    1,
                ),
                "graph actual",
            ),
        ] {
            let err = run(scoped(body).get_project_graph("project-1"))
                .expect_err("foreign graph row must fail");
            assert_eq!(err, bad(kind));
        }
    }

    fn worker_view_json() -> String {
        let key = "a".repeat(64);
        format!(
            r#"{{"data":{{"companyId":"company-1","available":true,"schemaAvailable":true,"contextKey":"{key}","account":{{"id":"account-1","name":"Ada Lovelace","email":"ada@example.com"}},"person":{{"id":"person-1","legalName":"Ada Lovelace","version":2}},"engagement":{{"id":"engagement-1","version":3,"status":"active","branchId":"branch-1","departmentId":null,"positionId":null,"levelId":null,"managerPersonId":null,"startDate":"2026-01-05","currency":"THB","jobTitle":"Builder"}},"placement":null,"readiness":"link-required","canPrepare":false,"canLink":true,"canPreviewPlacement":false,"canSubmitPlacement":false,"canCancelPlacement":false,"branches":[{{"id":"branch-1","name":"Bangkok"}}],"departments":[],"levels":[{{"id":"level-1","name":"Level 1"}}],"positions":[{{"id":"position-1","title":"Builder","branchId":"branch-1","departmentId":null,"levelId":"level-1","isCeo":false}}],"managers":[{{"id":"manager-1","name":"Grace Hopper"}}]}}}}"#
        )
    }

    const WORKER_CONTEXT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn worker_profile_w() -> WorkerProfile {
        WorkerProfile {
            legal_name: "Ada Lovelace".to_owned(),
            preferred_name: None,
            email: "ada@example.com".to_owned(),
            phone: None,
            work_email: None,
            work_phone: None,
            country_code: "TH".to_owned(),
            branch_id: "branch-1".to_owned(),
            department_id: None,
            job_title: "Builder".to_owned(),
            worker_type: "employee".to_owned(),
            employment_type: "salaried".to_owned(),
            start_date: "2026-01-05".to_owned(),
            currency: "THB".to_owned(),
            manager_person_id: None,
            level_id: None,
            position_id: None,
            reason: None,
        }
    }

    fn worker_create_w() -> PrepareWorker {
        PrepareWorker {
            mode: "create".to_owned(),
            account_id: "account-1".to_owned(),
            person_id: None,
            expected_version: 0,
            expected_engagement_version: None,
            context_key: WORKER_CONTEXT.to_owned(),
            reason: None,
            input: Some(worker_profile_w()),
            key: "proj-worker-prep-nonce-1".to_owned(),
        }
    }

    fn worker_link_w() -> PrepareWorker {
        PrepareWorker {
            mode: "link".to_owned(),
            account_id: "account-1".to_owned(),
            person_id: Some("person-1".to_owned()),
            expected_version: 2,
            expected_engagement_version: Some(3),
            context_key: WORKER_CONTEXT.to_owned(),
            reason: Some("Original employee profile.".to_owned()),
            input: None,
            key: "proj-worker-link-nonce-1".to_owned(),
        }
    }

    fn worker_placement_w() -> WorkerPlacement {
        WorkerPlacement {
            position_id: "position-1".to_owned(),
            manager_person_id: Some("manager-1".to_owned()),
            effective_at: 1_768_435_200_000,
            timezone: Some("Asia/Bangkok".to_owned()),
            reason: "Start the placement.".to_owned(),
            expected_version: 0,
            context_key: WORKER_CONTEXT.to_owned(),
            token: None,
        }
    }

    #[test]
    fn worker_startup_reads_view_with_selection_binding() {
        let rec = mk_rec(200, &worker_view_json());
        let log = rec.log.clone();
        let selection = WorkerSelection {
            account_id: Some("account-1".to_owned()),
            person_id: Some("person-1".to_owned()),
        };
        let view = run(http(rec).get_worker_startup(&selection)).expect("worker view");
        assert_eq!(view.company_id, "company-1");
        assert_eq!(view.readiness, "link-required");
        assert!(view.can_link && !view.can_prepare);
        assert_eq!(view.positions[0].title, "Builder");
        assert!(!view.positions[0].is_ceo);
        assert_eq!(view.engagement.expect("engagement").version, 3);
        let calls = log.lock().expect("log lock").clone();
        assert_eq!(
            calls,
            vec![
                "http://127.0.0.1:4100/api/v1/holdings/acme/people/project-worker-startup?accountId=account-1&personId=person-1"
                    .to_owned()
            ]
        );
        let wrong_person = WorkerSelection {
            account_id: None,
            person_id: Some("person-2".to_owned()),
        };
        let err = run(http(mk_rec(200, &worker_view_json())).get_worker_startup(&wrong_person))
            .expect_err("person binding");
        assert_eq!(
            err,
            ProjectsError::Unavailable(
                "malformed worker startup row in projects response".to_owned()
            )
        );
        let by_person = WorkerSelection {
            account_id: None,
            person_id: Some("person-9".to_owned()),
        };
        let missing_person = worker_view_json()
            .replace(
                r#""person":{"id":"person-1","legalName":"Ada Lovelace","version":2}"#,
                r#""person":null"#,
            )
            .replace("link-required", "person-required")
            .replace(r#""canLink":true"#, r#""canLink":false"#);
        let view = run(http(mk_rec(200, &missing_person)).get_worker_startup(&by_person))
            .expect("person-required view");
        assert_eq!(view.readiness, "person-required");
        assert!(view.person.is_none());
        let absent_account = missing_person
            .replace(
                r#""account":{"id":"account-1","name":"Ada Lovelace","email":"ada@example.com"}"#,
                r#""account":null"#,
            )
            .replace("person-required", "account-required");
        let by_both = WorkerSelection {
            account_id: Some("account-9".to_owned()),
            person_id: Some("person-9".to_owned()),
        };
        let view = run(http(mk_rec(200, &absent_account)).get_worker_startup(&by_both))
            .expect("account-required view");
        assert_eq!(view.readiness, "account-required");
        assert!(view.account.is_none() && view.person.is_none());
        let denied = r#"{"data":{"companyId":"company-1","available":false,"schemaAvailable":false,"contextKey":null,"account":null,"person":null,"engagement":null,"placement":null,"readiness":"authority-required","canPrepare":false,"canLink":false,"canPreviewPlacement":false,"canSubmitPlacement":false,"canCancelPlacement":false,"branches":[],"departments":[],"levels":[],"positions":[],"managers":[]}}"#;
        let view = run(http(mk_rec(200, denied)).get_worker_startup(&by_person))
            .expect("authority-required view");
        assert!(!view.available && view.person.is_none());
        let ready_without_person = worker_view_json()
            .replace(
                r#""person":{"id":"person-1","legalName":"Ada Lovelace","version":2}"#,
                r#""person":null"#,
            )
            .replace("link-required", "ready");
        assert!(
            run(http(mk_rec(200, &ready_without_person)).get_worker_startup(&by_person)).is_err()
        );
        let bad = worker_view_json().replace("link-required", "mystery");
        assert!(matches!(
            run(http(mk_rec(200, &bad)).get_worker_startup(&WorkerSelection::default()))
                .expect_err("readiness"),
            ProjectsError::Unavailable(_)
        ));
        let err = run(http(mk_rec(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
        ))
        .get_worker_startup(&WorkerSelection::default()))
        .expect_err("denied");
        assert_eq!(err, ProjectsError::Forbidden("No access".to_owned()));
        let rec = mk_rec(200, &worker_view_json());
        let log = rec.log.clone();
        let bad_selection = WorkerSelection {
            account_id: Some("bad account".to_owned()),
            person_id: None,
        };
        assert!(run(http(rec).get_worker_startup(&bad_selection)).is_err());
        assert!(log.lock().expect("log lock").is_empty());
    }

    #[test]
    fn worker_accounts_and_people_read_pages() {
        let body = r#"{"data":{"companyId":"company-1","accounts":[{"id":"account-1","name":"Ada","email":"ada@example.com"}]}}"#;
        let rec = mk_rec(200, body);
        let log = rec.log.clone();
        let page = run(http(rec).list_worker_accounts(" ada ")).expect("accounts");
        assert_eq!(page.items[0].email, "ada@example.com");
        let calls = log.lock().expect("log lock").clone();
        assert!(
            calls[0].ends_with("/people/project-worker-startup/accounts?query=ada"),
            "{calls:?}"
        );
        let body = r#"{"data":{"companyId":"company-1","people":[{"id":"person-1","legalName":"Ada","version":2,"engagementId":"engagement-1","engagementVersion":3}]}}"#;
        let page = run(http(mk_rec(200, body)).list_worker_people("")).expect("people");
        assert_eq!(page.items[0].engagement_version, 3);
        let dup = r#"{"data":{"companyId":"company-1","accounts":[{"id":"account-1","name":"Ada","email":"ada@example.com"},{"id":"account-1","name":"Ada Again","email":"ada2@example.com"}]}}"#;
        assert!(matches!(
            run(http(mk_rec(200, dup)).list_worker_accounts("")).expect_err("duplicate"),
            ProjectsError::Unavailable(_)
        ));
        let err = run(http(mk_rec(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
        ))
        .list_worker_people(""))
        .expect_err("denied people");
        assert_eq!(err, ProjectsError::Forbidden("No access".to_owned()));
        let rec = mk_rec(200, body);
        let log = rec.log.clone();
        let long = "x".repeat(121);
        assert!(run(http(rec).list_worker_accounts(&long)).is_err());
        assert!(log.lock().expect("log lock").is_empty());
    }

    #[test]
    fn prepare_worker_create_posts_and_replay_same_key() {
        let receipt = r#"{"data":{"id":"person-proj-worker-prep-nonce-1","version":1}}"#.to_owned();
        let rec = mk_rec(201, &receipt);
        let log = rec.log.clone();
        let port = http(rec);
        let input = worker_create_w();
        let got = run(port.prepare_worker(&input)).expect("create receipt");
        assert_eq!(got.id, "person-proj-worker-prep-nonce-1");
        assert_eq!(got.version, 1);
        let again = run(port.prepare_worker(&input)).expect("replay receipt");
        assert_eq!(again, got);
        let calls = log.lock().expect("log lock").clone();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0], calls[1]);
        assert!(
            calls[0].contains("/people/project-worker-startup/prepare"),
            "{calls:?}"
        );
        assert!(calls[0].contains(r#""mode":"create""#), "{calls:?}");
        assert!(calls[0].contains(r#""workerType":"employee""#), "{calls:?}");
        assert!(
            calls[0].contains(r#""acceptRecommendedPay":false"#),
            "{calls:?}"
        );
        assert!(!calls[0].contains("preferredName"), "{calls:?}");
        assert!(
            calls[0].contains("idempotency-key:proj-worker-prep-nonce-1"),
            "{calls:?}"
        );
        let mut bad = worker_create_w();
        bad.expected_version = 1;
        let rec = mk_rec(201, &receipt);
        let log = rec.log.clone();
        assert!(run(http(rec).prepare_worker(&bad)).is_err());
        assert!(log.lock().expect("log lock").is_empty());
        let mut bad_profile = worker_create_w();
        bad_profile.input.as_mut().expect("profile").email = "not-an-email".to_owned();
        assert!(validate_prepare_worker(&bad_profile).is_err());
        let err = run(http(mk_rec(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
        ))
        .prepare_worker(&worker_create_w()))
        .expect_err("denied create");
        assert_eq!(err, ProjectsError::Forbidden("No access".to_owned()));
        let wrong = r#"{"data":{"id":"person-other","version":1}}"#;
        assert!(matches!(
            run(http(mk_rec(201, wrong)).prepare_worker(&worker_create_w())).expect_err("receipt"),
            ProjectsError::Unavailable(_)
        ));
    }

    #[test]
    fn prepare_worker_link_posts_and_checks_version() {
        let receipt = r#"{"data":{"id":"person-1","version":3}}"#;
        let rec = mk_rec(201, receipt);
        let log = rec.log.clone();
        let got = run(http(rec).prepare_worker(&worker_link_w())).expect("link receipt");
        assert_eq!(got.version, 3);
        let calls = log.lock().expect("log lock").clone();
        assert!(
            calls[0].contains(r#""expectedEngagementVersion":3"#),
            "{calls:?}"
        );
        assert!(calls[0].contains(r#""personId":"person-1""#), "{calls:?}");
        let wrong = r#"{"data":{"id":"person-1","version":2}}"#;
        assert!(matches!(
            run(http(mk_rec(201, wrong)).prepare_worker(&worker_link_w())).expect_err("version"),
            ProjectsError::Unavailable(_)
        ));
        let conflict = run(http(mk_rec(
            409,
            r#"{"error":{"code":"PROJECT_WORKER_SOURCE_CHANGED","message":"Changed"}}"#,
        ))
        .prepare_worker(&worker_link_w()))
        .expect_err("conflict");
        assert_eq!(conflict, ProjectsError::Conflict("Changed".to_owned()));
    }

    #[test]
    fn worker_placement_preview_submit_and_cancel() {
        let token = "b".repeat(64);
        let preview_body =
            format!(r#"{{"data":{{"token":"{token}","ready":true,"blockers":[]}}}}"#);
        let rec = mk_rec(200, &preview_body);
        let log = rec.log.clone();
        let preview = run(http(rec).preview_worker_placement("person-1", &worker_placement_w()))
            .expect("preview");
        assert!(preview.ready);
        assert_eq!(preview.token, token);
        let calls = log.lock().expect("log lock").clone();
        assert!(
            calls[0].contains("/person-1/placement/preview"),
            "{calls:?}"
        );
        assert!(!calls[0].contains("idempotency-key"), "{calls:?}");
        assert!(!calls[0].contains(r#""token""#), "{calls:?}");
        let mut submit = worker_placement_w();
        submit.token = Some(token.clone());
        let key = placement_submit_key_of(&submit);
        let receipt =
            format!(r#"{{"data":{{"id":"lifecycle-{key}","version":1,"status":"scheduled"}}}}"#);
        let rec = mk_rec(201, &receipt);
        let log = rec.log.clone();
        let got = run(http(rec).submit_worker_placement("person-1", &submit)).expect("submit");
        assert_eq!(got.id, format!("lifecycle-{key}"));
        assert_eq!(got.status, "scheduled");
        let calls = log.lock().expect("log lock").clone();
        assert!(
            calls[0].contains(&format!("idempotency-key:{key}")),
            "{calls:?}"
        );
        assert!(
            calls[0].contains(&format!(r#""token":"{token}""#)),
            "{calls:?}"
        );
        let rec = mk_rec(200, &preview_body);
        let log = rec.log.clone();
        assert!(run(http(rec).submit_worker_placement("person-1", &worker_placement_w())).is_err());
        assert!(log.lock().expect("log lock").is_empty());
        let mut bad_preview = worker_placement_w();
        bad_preview.token = Some(token.clone());
        let rec = mk_rec(200, &preview_body);
        let log = rec.log.clone();
        assert!(run(http(rec).preview_worker_placement("person-1", &bad_preview)).is_err());
        assert!(log.lock().expect("log lock").is_empty());
        let cancel_body = r#"{"data":{"id":"case-1","status":"cancelled"}}"#;
        let rec = mk_rec(200, cancel_body);
        let log = rec.log.clone();
        let got = run(http(rec).cancel_worker_placement(
            "person-1",
            "case-1",
            2,
            "proj-worker-cancel-nonce-1-v2",
        ))
        .expect("cancel");
        assert_eq!(got.status, "cancelled");
        let calls = log.lock().expect("log lock").clone();
        assert!(
            calls[0].contains("/person-1/placements/case-1/cancel"),
            "{calls:?}"
        );
        assert!(calls[0].contains(r#""expectedVersion":2"#), "{calls:?}");
        let err = run(http(mk_rec(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
        ))
        .cancel_worker_placement("person-1", "case-1", 2, "proj-worker-cancel-nonce-1-v2"))
        .expect_err("denied cancel");
        assert_eq!(err, ProjectsError::Forbidden("No access".to_owned()));
        let blocked = format!(
            r#"{{"data":{{"token":"{token}","ready":false,"blockers":["Assign a manager."]}}}}"#
        );
        let preview =
            run(http(mk_rec(200, &blocked))
                .preview_worker_placement("person-1", &worker_placement_w()))
            .expect("blocked preview");
        assert!(!preview.ready);
        assert_eq!(preview.blockers, vec!["Assign a manager.".to_owned()]);
    }

    #[test]
    fn worker_reads_reject_foreign_company_and_count_utf16_lengths() {
        let context = Context::new("co1", "as1", 7, 3, None, None).expect("context");
        let scoped = |body: String| http(mk_rec(200, &body)).with_context(context.clone());
        let owned = worker_view_json().replace("company-1", "co1");
        assert!(run(scoped(owned).get_worker_startup(&WorkerSelection::default())).is_ok());
        let err = run(scoped(worker_view_json()).get_worker_startup(&WorkerSelection::default()))
            .expect_err("foreign worker view must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable(
                "malformed worker startup row in projects response".to_owned()
            )
        );
        let accounts = r#"{"data":{"companyId":"company-1","accounts":[]}}"#;
        assert!(matches!(
            run(scoped(accounts.to_owned()).list_worker_accounts("")).expect_err("foreign accounts"),
            ProjectsError::Unavailable(_)
        ));
        let people = r#"{"data":{"companyId":"company-1","people":[]}}"#;
        assert!(matches!(
            run(scoped(people.to_owned()).list_worker_people("")).expect_err("foreign people"),
            ProjectsError::Unavailable(_)
        ));
        let mut profile = worker_profile_w();
        profile.legal_name = "ก".repeat(100);
        assert!(validate_worker_profile(&profile).is_ok());
        assert!(validate_worker_query(&"ก".repeat(100)).is_ok());
        assert!(validate_worker_query(&"ก".repeat(121)).is_err());
    }

    fn project_task_json(id: &str, state: &str, due_at: &str, project_id: &str) -> String {
        format!(
            r#"{{"id":"{id}","company_id":"co1","branch_id":null,"department_id":null,"title":"Pour slab","description":"Site build","creator_user_id":"user-1","assignee_user_id":"user-2","due_at":{due_at},"project_id":{project_id},"source_post_id":null,"start_approvers_json":"[]","completion_approvers_json":"[]","state":"{state}","blocked_reason":null,"revision":1,"version":1,"template_id":null,"template_version":null,"schedule_id":null,"occurrence_at":null,"completion_note":"","active_delegation_id":null,"active_delegate_user_id":null,"active_delegate_name":null,"active_delegate_expires_at":null,"active_delegate_reason":null,"active_delegate_version":null,"created_at":1768435200000,"updated_at":1768435200000}}"#
        )
    }

    fn project_task_w() -> CreateProjectTask {
        CreateProjectTask {
            project_id: "project-1".to_owned(),
            title: "Pour slab".to_owned(),
            description: "Site build".to_owned(),
            assignee_user_id: "user-2".to_owned(),
            due_at: Some("2026-01-20T00:00:00Z".to_owned()),
            start_approvers: Vec::new(),
            completion_approvers: Vec::new(),
            key: "proj-task-new-nonce1234".to_owned(),
        }
    }

    #[test]
    fn list_project_tasks_reads_rows_in_wire_order() {
        let first = project_task_json("task-1", "ready", "1768867200000", "\"project-1\"");
        let second = project_task_json("task-2", "in_progress", "null", "\"project-1\"");
        let body = format!(r#"{{"data":[{first},{second}]}}"#);
        let rec = mk_rec(200, &body);
        let log = rec.log.clone();
        let page = run(http(rec).list_project_tasks("project-1")).expect("task page");
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].id, "task-1");
        assert_eq!(page.items[0].title, "Pour slab");
        assert_eq!(page.items[0].assignee_user_id, "user-2");
        assert_eq!(page.items[0].creator_user_id, "user-1");
        assert_eq!(page.items[0].due_at, Some(1_768_867_200_000));
        assert_eq!(page.items[0].project_id.as_deref(), Some("project-1"));
        assert_eq!(page.items[0].state, "ready");
        assert_eq!(page.items[1].id, "task-2");
        assert_eq!(page.items[1].due_at, None);
        assert_eq!(
            log.lock().expect("log lock").as_slice(),
            ["http://127.0.0.1:4100/api/v1/holdings/acme/staff-tasks?projectId=project-1"]
        );
        let empty = run(http(mk_rec(200, r#"{"data":[]}"#)).list_project_tasks("project-1"));
        assert!(empty.expect("empty page").items.is_empty());
        let denied = run(http(mk_rec(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
        ))
        .list_project_tasks("project-1"))
        .expect_err("denied must fail");
        assert_eq!(denied, ProjectsError::Forbidden("No access".to_owned()));
    }

    #[test]
    fn list_project_tasks_rejects_malformed_rows_before_any_page() {
        let bad = ProjectsError::Unavailable(
            "malformed project task row in projects response".to_owned(),
        );
        let wrong_project = project_task_json("task-1", "ready", "null", "\"project-2\"");
        let null_project = project_task_json("task-1", "ready", "null", "null");
        let bad_state = project_task_json("task-1", "mystery", "null", "\"project-1\"");
        let bad_due = project_task_json("task-1", "ready", "\"soon\"", "\"project-1\"");
        let one = project_task_json("task-1", "ready", "null", "\"project-1\"");
        for body in [
            format!(r#"{{"data":[{wrong_project}]}}"#),
            format!(r#"{{"data":[{null_project}]}}"#),
            format!(r#"{{"data":[{bad_state}]}}"#),
            format!(r#"{{"data":[{bad_due}]}}"#),
            format!(r#"{{"data":[{one},{one}]}}"#),
        ] {
            let err = run(http(mk_rec(200, &body)).list_project_tasks("project-1"))
                .expect_err("must fail");
            assert_eq!(err, bad, "{body}");
        }
        let idle = mk_rec(200, "{}");
        let log = idle.log.clone();
        let err = run(http(idle).list_project_tasks("")).expect_err("empty id");
        assert_eq!(
            err,
            ProjectsError::Invalid("project id is required".to_owned())
        );
        assert!(log.lock().expect("log lock").is_empty());
    }

    #[test]
    fn create_project_task_posts_and_reads_receipt() {
        let input = project_task_w();
        let body = format!(
            r#"{{"data":{{"id":"task-{}","state":"ready","version":1}},"context":{{}}}}"#,
            input.key
        );
        let rec = mk_rec(200, &body);
        let log = rec.log.clone();
        let receipt = run(http(rec).create_project_task(&input)).expect("task receipt");
        assert_eq!(receipt.id, format!("task-{}", input.key));
        assert_eq!(receipt.version, 1);
        assert_eq!(receipt.state, "ready");
        let calls = log.lock().expect("log lock").clone();
        assert_eq!(calls.len(), 1);
        assert!(
            calls[0].starts_with("POST http://127.0.0.1:4100/api/v1/holdings/acme/staff-tasks | ")
        );
        assert!(calls[0].contains(r#""title":"Pour slab""#), "{}", calls[0]);
        assert!(
            calls[0].contains(r#""assigneeUserId":"user-2""#),
            "{}",
            calls[0]
        );
        assert!(
            calls[0].contains(r#""projectId":"project-1""#),
            "{}",
            calls[0]
        );
        assert!(
            calls[0].contains(r#""dueAt":"2026-01-20T00:00:00Z""#),
            "{}",
            calls[0]
        );
        assert!(calls[0].contains(r#""expectedVersion":1"#), "{}", calls[0]);
        assert!(calls[0].contains(r#""startApprovers":[]"#), "{}", calls[0]);
        assert!(
            calls[0].contains(r#""completionApprovers":[]"#),
            "{}",
            calls[0]
        );
        assert_eq!(
            calls[0].matches("idempotency-key:").count(),
            1,
            "{}",
            calls[0]
        );
        assert_eq!(calls[0].matches("origin:").count(), 1, "{}", calls[0]);
        assert!(
            calls[0].contains("origin:http://127.0.0.1:4100"),
            "{}",
            calls[0]
        );
        assert_eq!(calls[0].matches("content-type:").count(), 1, "{}", calls[0]);
        let mut no_due = project_task_w();
        no_due.due_at = None;
        let rec = mk_rec(200, &body);
        let log = rec.log.clone();
        run(http(rec).create_project_task(&no_due)).expect("task receipt without due");
        let calls = log.lock().expect("log lock").clone();
        assert!(calls[0].contains(r#""dueAt":null"#), "{}", calls[0]);
        let headed = HttpProjectsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                (
                    "origin".to_owned(),
                    "https://acme.jesadakorn.com".to_owned(),
                ),
            ],
            mk_rec(200, &body),
        );
        let rec_log = headed.transport.log.clone();
        run(headed.create_project_task(&project_task_w())).expect("caller origin receipt");
        let calls = rec_log.lock().expect("log lock").clone();
        assert_eq!(calls[0].matches("origin:").count(), 1, "{}", calls[0]);
        assert!(
            calls[0].contains("origin:https://acme.jesadakorn.com"),
            "{}",
            calls[0]
        );
    }

    #[test]
    fn create_project_task_validates_before_any_request() {
        for case in 0..6 {
            let mut input = project_task_w();
            match case {
                0 => input.title = "x".to_owned(),
                1 => input.description = "x".repeat(10_001),
                2 => input.assignee_user_id = String::new(),
                3 => input.due_at = Some("2026-02-30T00:00:00Z".to_owned()),
                4 => input.key = "short".to_owned(),
                _ => input.project_id = "a/b".to_owned(),
            }
            let idle = mk_rec(200, "{}");
            let log = idle.log.clone();
            assert!(run(http(idle).create_project_task(&input)).is_err());
            assert!(log.lock().expect("log lock").is_empty());
        }
    }

    #[test]
    fn create_project_task_denied_conflict_and_malformed_never_succeed() {
        let input = project_task_w();
        let denied = run(http(mk_rec(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
        ))
        .create_project_task(&input))
        .expect_err("denied must fail");
        assert_eq!(denied, ProjectsError::Forbidden("No access".to_owned()));
        let conflict = run(http(mk_rec(
            409,
            r#"{"error":{"code":"TASK_VERSION_CHANGED","message":"Changed"}}"#,
        ))
        .create_project_task(&input))
        .expect_err("conflict must fail");
        assert_eq!(conflict, ProjectsError::Conflict("Changed".to_owned()));
        let missing = run(http(mk_rec(
            404,
            r#"{"error":{"code":"TASK_PROJECT_NOT_FOUND","message":"Project not found."}}"#,
        ))
        .create_project_task(&input))
        .expect_err("missing project must fail");
        assert_eq!(
            missing,
            ProjectsError::Unavailable("Project not found.".to_owned())
        );
        for body in [
            r#"{"data":{"id":"task-other","state":"ready","version":1}}"#.to_owned(),
            format!(
                r#"{{"data":{{"id":"task-{}","state":"draft","version":1}}}}"#,
                input.key
            ),
            format!(
                r#"{{"data":{{"id":"task-{}","state":"ready","version":2}}}}"#,
                input.key
            ),
        ] {
            let err = run(http(mk_rec(200, &body)).create_project_task(&input))
                .expect_err("malformed receipt must fail");
            assert_eq!(
                err,
                ProjectsError::Unavailable(
                    "malformed project task create row in projects response".to_owned()
                )
            );
        }
    }

    fn empty_creation_options() -> TaskCreationOptions {
        TaskCreationOptions {
            people: Vec::new(),
            levels: Vec::new(),
            departments: Vec::new(),
        }
    }

    fn task_creation_body(can_create: bool, reason: &str) -> String {
        format!(
            r#"{{"data":{{"project":{},"can_create":{can_create},"reason":{reason},"options":{{"people":[],"levels":[],"departments":[]}}}}}}"#,
            project_detail_json()
        )
    }

    fn task_creation_options_body(can_create: bool, reason: &str, options: &str) -> String {
        format!(
            r#"{{"data":{{"project":{},"can_create":{can_create},"reason":{reason},"options":{options}}}}}"#,
            project_detail_json()
        )
    }

    fn task_creation_project() -> Project {
        Project {
            id: "project-1".to_owned(),
            title: "Alpha".to_owned(),
            description: "Site build".to_owned(),
            owner: "user-1".to_owned(),
            state: "active".to_owned(),
            version: 2,
            updated_at: 1768435200000,
        }
    }

    #[test]
    fn task_creation_workspace_found_and_creation_denied() {
        let rec = mk_rec(200, &task_creation_body(true, "null"));
        let log = rec.log.clone();
        let got = run(http(rec).get_project_task_creation_workspace("project-1"))
            .expect("task creation workspace");
        assert_eq!(
            got,
            TaskCreationWorkspace {
                project: task_creation_project(),
                can_create: true,
                reason: None,
                options: empty_creation_options(),
            }
        );
        assert_eq!(
            log.lock().expect("log lock").as_slice(),
            ["http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/task-creation"]
        );
        let purchase_denied = run(http(mk_rec(
            200,
            &task_creation_body(
                false,
                r#""New tasks are unavailable for this Project under your current role and purchase.""#,
            ),
        ))
        .get_project_task_creation_workspace("project-1"))
        .expect("purchase denied workspace");
        assert_eq!(
            purchase_denied,
            TaskCreationWorkspace {
                project: task_creation_project(),
                can_create: false,
                reason: Some(
                    "New tasks are unavailable for this Project under your current role and purchase."
                        .to_owned(),
                ),
                options: empty_creation_options(),
            }
        );
        let staff_denied = run(http(mk_rec(
            200,
            &task_creation_body(
                false,
                r#""An active staff profile is required to own this Project task.""#,
            ),
        ))
        .get_project_task_creation_workspace("project-1"))
        .expect("staff denied workspace");
        assert_eq!(
            staff_denied,
            TaskCreationWorkspace {
                project: task_creation_project(),
                can_create: false,
                reason: Some(
                    "An active staff profile is required to own this Project task.".to_owned(),
                ),
                options: empty_creation_options(),
            }
        );
    }

    #[test]
    fn task_creation_workspace_missing_denied_malformed_and_invalid() {
        assert_eq!(
            run(http(mk_rec(
                404,
                r#"{"error":{"code":"PROJECT_NOT_FOUND","message":"Project not found."}}"#,
            ))
            .get_project_task_creation_workspace("gone")),
            Err(ProjectsError::NotFound)
        );
        let err = run(http(mk_rec(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        ))
        .get_project_task_creation_workspace("gone"))
        .expect_err("generic 404 must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable("Not found.".to_owned())
        );
        for (code, message) in [
            (
                "PERMISSION_REQUIRED",
                "Your selected role does not grant project write access.",
            ),
            ("FORBIDDEN", "No access"),
        ] {
            let body = format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#);
            let err = run(http(mk_rec(403, &body)).get_project_task_creation_workspace("project-1"))
                .expect_err("denied must fail");
            assert_eq!(
                err,
                ProjectsError::Forbidden(message.to_owned()),
                "{code}"
            );
        }
        let workspace_bad = ProjectsError::Unavailable(
            "malformed task creation workspace row in projects response".to_owned(),
        );
        for body in [
            format!(
                r#"{{"data":{{"project":{},"reason":null}}}}"#,
                project_detail_json()
            ),
            task_creation_body(true, "7"),
            task_creation_body(
                true,
                r#""New tasks are unavailable for this Project under your current role and purchase.""#,
            ),
            task_creation_body(false, "null"),
            task_creation_body(false, r#""""#),
            format!(
                r#"{{"data":{{"project":{},"can_create":true,"reason":null}}}}"#,
                project_detail_json()
            ),
            task_creation_options_body(
                false,
                r#""New tasks are unavailable for this Project under your current role and purchase.""#,
                r#"{"people":[{"user_id":"user-1","legal_name":"Ada Lovelace","department_id":null,"level_id":null,"level_name":null}],"levels":[],"departments":[]}"#,
            ),
        ] {
            let err = run(http(mk_rec(200, &body)).get_project_task_creation_workspace("project-1"))
                .expect_err("malformed workspace must fail");
            assert_eq!(err, workspace_bad, "{body}");
        }
        let wrong = task_creation_body(true, "null")
            .replace(r#""id":"project-1""#, r#""id":"project-2""#);
        let err = run(http(mk_rec(200, &wrong)).get_project_task_creation_workspace("project-1"))
            .expect_err("mismatched project must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable("malformed project row in projects response".to_owned())
        );
        let context = Context::new("co1", "as1", 7, 3, None, None).expect("context");
        let foreign = task_creation_body(true, "null")
            .replace(r#""id":"project-1""#, r#""id":"project-1","company_id":"co2""#);
        let err = run(
            http(mk_rec(200, &foreign))
                .with_context(context)
                .get_project_task_creation_workspace("project-1"),
        )
        .expect_err("foreign project must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable("malformed project row in projects response".to_owned())
        );
        let rec = mk_rec(200, "{}");
        let log = rec.log.clone();
        let err = run(http(rec).get_project_task_creation_workspace(""))
            .expect_err("empty id must fail");
        assert_eq!(
            err,
            ProjectsError::Invalid("project id is required".to_owned())
        );
        assert!(log.lock().expect("log lock").is_empty());
    }

    #[test]
    fn task_creation_workspace_options_are_typed_and_validated() {
        let options = r#"{"people":[{"user_id":"user-1","legal_name":"Ada Lovelace","department_id":"dept-1","level_id":null,"level_name":null},{"user_id":"user-2","legal_name":"Grace Hopper","department_id":null,"level_id":"level-1","level_name":"Engineer"}],"levels":[{"id":"level-1","name":"Engineer","rank":4}],"departments":[{"id":"dept-1","display_name":"Engineering"}]}"#;
        let got = run(http(mk_rec(
            200,
            &task_creation_options_body(true, "null", options),
        ))
        .get_project_task_creation_workspace("project-1"))
        .expect("task creation workspace with options");
        assert_eq!(
            got.options,
            TaskCreationOptions {
                people: vec![
                    TaskCreationPersonOption {
                        user_id: "user-1".to_owned(),
                        legal_name: "Ada Lovelace".to_owned(),
                        department_id: Some("dept-1".to_owned()),
                        level_id: None,
                        level_name: None,
                    },
                    TaskCreationPersonOption {
                        user_id: "user-2".to_owned(),
                        legal_name: "Grace Hopper".to_owned(),
                        department_id: None,
                        level_id: Some("level-1".to_owned()),
                        level_name: Some("Engineer".to_owned()),
                    },
                ],
                levels: vec![TaskCreationLevelOption {
                    id: "level-1".to_owned(),
                    name: "Engineer".to_owned(),
                    rank: 4,
                }],
                departments: vec![TaskCreationDepartmentOption {
                    id: "dept-1".to_owned(),
                    display_name: "Engineering".to_owned(),
                }],
            }
        );
        let option_bad = ProjectsError::Unavailable(
            "malformed task creation option row in projects response".to_owned(),
        );
        for bad in [
            r#"{"people":[{"user_id":"user-1","department_id":null,"level_id":null,"level_name":null}],"levels":[],"departments":[]}"#,
            r#"{"people":[{"user_id":"","legal_name":"Ada Lovelace","department_id":null,"level_id":null,"level_name":null}],"levels":[],"departments":[]}"#,
            r#"{"people":[{"user_id":"user-1","legal_name":"Ada Lovelace","department_id":"","level_id":null,"level_name":null}],"levels":[],"departments":[]}"#,
            r#"{"people":[{"user_id":"user-1","legal_name":"Ada Lovelace","department_id":7,"level_id":null,"level_name":null}],"levels":[],"departments":[]}"#,
            r#"{"people":[{"user_id":"user-1","legal_name":"Ada Lovelace","department_id":null,"level_id":null,"level_name":null},{"user_id":"user-1","legal_name":"Ada Again","department_id":null,"level_id":null,"level_name":null}],"levels":[],"departments":[]}"#,
            r#"{"people":[],"levels":[{"id":"level-1","name":"Engineer","rank":"4"}],"departments":[]}"#,
            r#"{"people":[],"levels":[{"id":"level-1","rank":4}],"departments":[]}"#,
            r#"{"people":[],"levels":[{"id":"level-1","name":"Engineer","rank":4},{"id":"level-1","name":"Other","rank":5}],"departments":[]}"#,
            r#"{"people":[],"levels":[],"departments":[{"id":"dept-1","display_name":""}]}"#,
            r#"{"people":[],"levels":[],"departments":[{"id":"dept-1","display_name":"Engineering"},{"id":"dept-1","display_name":"Other"}]}"#,
        ] {
            let err = run(http(mk_rec(
                200,
                &task_creation_options_body(true, "null", bad),
            ))
            .get_project_task_creation_workspace("project-1"))
            .expect_err("malformed options must fail");
            assert_eq!(err, option_bad, "{bad}");
        }
        let workspace_bad = ProjectsError::Unavailable(
            "malformed task creation workspace row in projects response".to_owned(),
        );
        for bad in [
            r#"{"people":{},"levels":[],"departments":[]}"#,
            r#"{"people":[],"levels":[]}"#,
        ] {
            let err = run(http(mk_rec(
                200,
                &task_creation_options_body(true, "null", bad),
            ))
            .get_project_task_creation_workspace("project-1"))
            .expect_err("malformed options container must fail");
            assert_eq!(err, workspace_bad, "{bad}");
        }
    }

    fn task_detail_body(permitted: &str, delegation: &str) -> String {
        let task = project_task_json("task-1", "in_progress", "null", "\"project-1\"");
        format!(
            r#"{{"data":{{"task":{task},"approval":{{"state":"none","phase":null,"can_decide":false,"blocked_reason":null,"steps":[]}},"permitted_actions":{permitted},"blocked_reason":null,"delegation":{delegation},"delegation_history":[],"attachments":[]}},"context":{{}}}}"#
        )
    }

    fn revise_task_w() -> ReviseProjectTask {
        ReviseProjectTask {
            task_id: "task-1".to_owned(),
            project_id: "project-1".to_owned(),
            title: "Pour slab level two".to_owned(),
            description: "Site build".to_owned(),
            assignee_user_id: "user-2".to_owned(),
            due_at: Some("2026-01-20T00:00:00Z".to_owned()),
            start_approvers: Vec::new(),
            completion_approvers: Vec::new(),
            expected_version: 3,
            reason: String::new(),
            key: "proj-task-revise-nonce1234-v3".to_owned(),
        }
    }

    fn update_task_w() -> UpdateProjectTask {
        UpdateProjectTask {
            task_id: "task-1".to_owned(),
            project_id: "project-1".to_owned(),
            title: "Pour slab level two".to_owned(),
            description: "Site build".to_owned(),
            assignee_user_id: "user-2".to_owned(),
            due_at: Some("2026-01-20T00:00:00Z".to_owned()),
            start_approvers: vec!["user-3".to_owned()],
            completion_approvers: Vec::new(),
            expected_version: 3,
            key: "proj-task-save-nonce1234-v3".to_owned(),
        }
    }

    fn transition_task_w() -> TransitionProjectTask {
        TransitionProjectTask {
            task_id: "task-1".to_owned(),
            action: "complete".to_owned(),
            expected_version: 3,
            note: "Done".to_owned(),
            attachment_set_id: None,
            from_state: "in_progress".to_owned(),
            has_start_approvers: false,
            has_completion_approvers: false,
            key: "proj-task-move-nonce1234-v3".to_owned(),
        }
    }

    #[test]
    fn get_project_task_parses_detail_and_approvers() {
        let body = task_detail_body(
            r#"["save-progress","complete"]"#,
            r#"{"id":"delegation-1","delegate_user_id":"user-3","delegate_name":"Bee","expires_at":1769000000000,"reason":"Cover","version":2}"#,
        );
        let rec = mk_rec(200, &body);
        let log = rec.log.clone();
        let got = run(http(rec).get_project_task("task-1"))
            .expect("detail")
            .expect("some detail");
        assert_eq!(got.task.id, "task-1");
        assert_eq!(got.task.state, "in_progress");
        assert_eq!(got.permitted_actions, vec!["save-progress", "complete"]);
        assert!(!got.can_decide);
        assert!(!got.has_start_approvers);
        assert!(!got.has_completion_approvers);
        let delegation = got.active_delegation.expect("active delegation");
        assert_eq!(delegation.id, "delegation-1");
        assert_eq!(delegation.delegate_user_id, "user-3");
        assert_eq!(delegation.version, 2);
        assert_eq!(
            log.lock().expect("log lock").as_slice(),
            ["http://127.0.0.1:4100/api/v1/holdings/acme/staff-tasks/task-1"]
        );
        let reviewed = project_task_json("task-1", "draft", "null", "\"project-1\"")
            .replace("\"[]\",\"completion_approvers_json\":\"[]\"", "\"[\\\"user-9\\\"]\",\"completion_approvers_json\":\"[]\"");
        let body = format!(
            r#"{{"data":{{"task":{reviewed},"approval":{{"state":"pending","phase":"start","can_decide":true,"blocked_reason":null,"steps":[]}},"permitted_actions":["approve","reject"],"blocked_reason":"Waiting","delegation":null,"delegation_history":[],"attachments":[]}}}}"#
        );
        let got = run(http(mk_rec(200, &body)).get_project_task("task-1"))
            .expect("reviewed detail")
            .expect("some detail");
        assert!(got.has_start_approvers);
        assert_eq!(got.start_approvers, vec!["user-9"]);
        assert!(got.completion_approvers.is_empty());
        assert!(got.can_decide);
        assert_eq!(got.blocked_reason.as_deref(), Some("Waiting"));
        assert_eq!(got.options, empty_creation_options());
    }

    #[test]
    fn get_project_task_parses_approval_steps() {
        let steps = r#"[{"id":"approval-1-0","ordinal":0,"approverUserId":"user-3","approverName":"Bee","authority":"named","state":"approved","requiredRole":null,"stage":null,"routeSnapshotJson":"{\"departmentPolicyVersion\":2}","decidedAt":1769000000000,"decision":{"action":"approve","actorUserId":"user-3","actorName":"Bee","reason":"Looks good","createdAt":1769000000000}},{"id":"approval-1-1","ordinal":1,"approverUserId":"user-9","approverName":null,"authority":"hr_admin","state":"pending","requiredRole":"hr","stage":null,"routeSnapshotJson":null,"decidedAt":null,"decision":null}]"#;
        let body = task_detail_body(r#"["approve"]"#, "null").replace(
            r#""state":"none","phase":null,"can_decide":false,"blocked_reason":null,"steps":[]"#,
            &format!(
                r#""state":"pending","phase":"start","can_decide":true,"blocked_reason":null,"steps":{steps}"#
            ),
        );
        let got = run(http(mk_rec(200, &body)).get_project_task("task-1"))
            .expect("detail with approval steps")
            .expect("some detail");
        assert_eq!(got.approval_state, "pending");
        assert_eq!(got.approval_phase.as_deref(), Some("start"));
        assert_eq!(got.approval_blocked_reason, None);
        assert_eq!(
            got.approval_steps,
            vec![
                ProjectTaskApprovalStep {
                    id: "approval-1-0".to_owned(),
                    ordinal: 0,
                    approver_user_id: "user-3".to_owned(),
                    approver_name: Some("Bee".to_owned()),
                    authority: "named".to_owned(),
                    state: "approved".to_owned(),
                    required_role: None,
                    stage: None,
                    route_snapshot_json: Some("{\"departmentPolicyVersion\":2}".to_owned()),
                    decided_at: Some(1_769_000_000_000),
                    decision: Some(ProjectTaskApprovalDecision {
                        action: "approve".to_owned(),
                        actor_user_id: "user-3".to_owned(),
                        actor_name: Some("Bee".to_owned()),
                        reason: "Looks good".to_owned(),
                        created_at: 1_769_000_000_000,
                    }),
                },
                ProjectTaskApprovalStep {
                    id: "approval-1-1".to_owned(),
                    ordinal: 1,
                    approver_user_id: "user-9".to_owned(),
                    approver_name: None,
                    authority: "hr_admin".to_owned(),
                    state: "pending".to_owned(),
                    required_role: Some("hr".to_owned()),
                    stage: None,
                    route_snapshot_json: None,
                    decided_at: None,
                    decision: None,
                },
            ]
        );
        let plain = run(http(mk_rec(
            200,
            &task_detail_body(r#"["complete"]"#, "null"),
        ))
        .get_project_task("task-1"))
        .expect("ordinary detail")
        .expect("some detail");
        assert_eq!(plain.approval_state, "none");
        assert!(plain.approval_steps.is_empty());
    }

    #[test]
    fn get_project_task_approval_steps_malformed_never_fake() {
        let bad = ProjectsError::Unavailable(
            "malformed project task row in projects response".to_owned(),
        );
        let pending = r#"{"id":"approval-1-0","ordinal":0,"approverUserId":"user-3","approverName":"Bee","authority":"named","state":"pending","requiredRole":null,"stage":null,"routeSnapshotJson":null,"decidedAt":null,"decision":null}"#;
        let with_steps = |steps: &str| {
            task_detail_body(r#"["approve"]"#, "null").replace(
                r#""state":"none","phase":null,"can_decide":false,"blocked_reason":null,"steps":[]"#,
                &format!(
                    r#""state":"pending","phase":"start","can_decide":true,"blocked_reason":null,"steps":{steps}"#
                ),
            )
        };
        let decided_step = pending.replace(
            r#""decidedAt":null,"decision":null"#,
            r#""decidedAt":1769000000000,"decision":{"action":"approve","actorUserId":"user-3","actorName":"Bee","reason":"Looks good","createdAt":1769000000000}"#,
        );
        let twin = pending.replace("approval-1-0", "approval-1-1");
        for body in [
            with_steps("{}"),
            with_steps(&format!(
                "[{}]",
                pending.replace(r#""approverName":"Bee","#, "")
            )),
            with_steps(&format!("[{pending},{pending}]")),
            with_steps(&format!("[{pending},{twin}]")),
            with_steps(&format!(
                "[{}]",
                pending.replace(r#""ordinal":0"#, r#""ordinal":-1"#)
            )),
            with_steps(&format!(
                "[{}]",
                pending.replace(r#""requiredRole":null"#, r#""requiredRole":7"#)
            )),
            with_steps(&format!(
                "[{}]",
                pending.replace(r#""decidedAt":null,"#, "")
            )),
            with_steps(&format!(
                "[{}]",
                decided_step.replace("1769000000000,\"decision\"", "1769000000001,\"decision\"")
            )),
            with_steps(&format!(
                "[{}]",
                decided_step.replace(r#""reason":"Looks good","#, "")
            )),
            with_steps(&format!(
                "[{}]",
                pending.replace(
                    r#""decidedAt":null,"decision":null"#,
                    r#""decision":{"action":"approve","actorUserId":"user-3","actorName":"Bee","reason":"Looks good","createdAt":1769000000000}"#
                )
            )),
            task_detail_body(r#"["approve"]"#, "null").replace(r#""state":"none","#, ""),
            task_detail_body(r#"["approve"]"#, "null").replace(r#","steps":[]"#, ""),
        ] {
            let err = run(http(mk_rec(200, &body)).get_project_task("task-1"))
                .expect_err("malformed approval steps must fail");
            assert_eq!(err, bad, "{body}");
        }
    }

    fn task_detail_options_body(permitted: &str, options: &str) -> String {
        let task = project_task_json("task-1", "in_progress", "null", "\"project-1\"");
        format!(
            r#"{{"data":{{"task":{task},"approval":{{"state":"pending","phase":"start","can_decide":false,"blocked_reason":null,"steps":[]}},"permitted_actions":{permitted},"blocked_reason":null,"delegation":null,"options":{options}}}}}"#
        )
    }

    #[test]
    fn get_project_task_detail_options_are_scoped_to_edit_or_revise() {
        let options = r#"{"people":[{"user_id":"user-2","legal_name":"Grace Hopper","department_id":"dept-1","level_id":null,"level_name":null},{"user_id":"user-9","legal_name":"Outside Staff","department_id":null,"level_id":"level-1","level_name":"Engineer"}],"levels":[{"id":"level-1","name":"Engineer","rank":4}],"departments":[{"id":"dept-1","display_name":"Engineering"}]}"#;
        let expected = TaskCreationOptions {
            people: vec![
                TaskCreationPersonOption {
                    user_id: "user-2".to_owned(),
                    legal_name: "Grace Hopper".to_owned(),
                    department_id: Some("dept-1".to_owned()),
                    level_id: None,
                    level_name: None,
                },
                TaskCreationPersonOption {
                    user_id: "user-9".to_owned(),
                    legal_name: "Outside Staff".to_owned(),
                    department_id: None,
                    level_id: Some("level-1".to_owned()),
                    level_name: Some("Engineer".to_owned()),
                },
            ],
            levels: vec![TaskCreationLevelOption {
                id: "level-1".to_owned(),
                name: "Engineer".to_owned(),
                rank: 4,
            }],
            departments: vec![TaskCreationDepartmentOption {
                id: "dept-1".to_owned(),
                display_name: "Engineering".to_owned(),
            }],
        };
        for permitted in [r#"["edit"]"#, r#"["revise"]"#] {
            let got = run(http(mk_rec(
                200,
                &task_detail_options_body(permitted, options),
            ))
            .get_project_task("task-1"))
            .expect("scoped detail")
            .expect("some detail");
            assert_eq!(got.options, expected, "{permitted}");
        }
        let task_bad =
            ProjectsError::Unavailable("malformed project task row in projects response".to_owned());
        for (permitted, options) in [
            (r#"["complete"]"#, options),
            (
                r#"["edit"]"#,
                r#"{"people":[{"user_id":"user-2","department_id":null,"level_id":null,"level_name":null}],"levels":[],"departments":[]}"#,
            ),
            (
                r#"["edit"]"#,
                r#"{"people":[{"user_id":"user-2","legal_name":"Grace Hopper","department_id":null,"level_id":null,"level_name":null},{"user_id":"user-2","legal_name":"Again","department_id":null,"level_id":null,"level_name":null}],"levels":[],"departments":[]}"#,
            ),
            (r#"["edit"]"#, "null"),
            (r#"["edit"]"#, r#"{"people":[],"levels":[]}"#),
        ] {
            let err = run(http(mk_rec(
                200,
                &task_detail_options_body(permitted, options),
            ))
            .get_project_task("task-1"))
            .expect_err("malformed or unscoped options must fail");
            assert_eq!(err, task_bad, "{permitted} {options}");
        }
        let got = run(http(mk_rec(
            200,
            &task_detail_options_body(
                r#"["complete"]"#,
                r#"{"people":[],"levels":[],"departments":[]}"#,
            ),
        ))
        .get_project_task("task-1"))
        .expect("empty options stay in scope")
        .expect("some detail");
        assert_eq!(got.options, empty_creation_options());
    }

    #[test]
    fn get_project_task_missing_denied_and_malformed_never_fake() {
        let missing = run(http(mk_rec(
            404,
            r#"{"error":{"code":"TASK_NOT_FOUND","message":"Task not found."}}"#,
        ))
        .get_project_task("task-1"))
        .expect("missing reads as none");
        assert!(missing.is_none());
        let denied = run(http(mk_rec(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
        ))
        .get_project_task("task-1"))
        .expect_err("denied must fail");
        assert_eq!(denied, ProjectsError::Forbidden("No access".to_owned()));
        let idle = mk_rec(200, "{}");
        let log = idle.log.clone();
        assert!(run(http(idle).get_project_task("")).is_err());
        assert!(log.lock().expect("log lock").is_empty());
        for body in [
            task_detail_body(r#"["explode"]"#, "null"),
            task_detail_body(r#"["start","start"]"#, "null"),
            task_detail_body(r#"["start"]"#, r#"{"id":"","delegate_user_id":"user-3","expires_at":1,"version":1}"#),
            r#"{"data":{"task":{},"permitted_actions":[],"blocked_reason":null,"delegation":null}}"#.to_owned(),
        ] {
            let err = run(http(mk_rec(200, &body)).get_project_task("task-1"))
                .expect_err("malformed detail must fail");
            assert_eq!(
                err,
                ProjectsError::Unavailable(
                    "malformed project task row in projects response".to_owned()
                ),
                "{body}"
            );
        }
    }

    #[test]
    fn revise_and_transition_post_and_read_receipts() {
        let rec = mk_rec(200, r#"{"data":{"id":"task-1","state":"ready","version":4}}"#);
        let log = rec.log.clone();
        let got = run(http(rec).revise_project_task(&revise_task_w())).expect("revise receipt");
        assert_eq!(got.state, "ready");
        assert_eq!(got.version, 4);
        let calls = log.lock().expect("log lock").clone();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].contains("/staff-tasks/task-1/revise"), "{}", calls[0]);
        assert!(calls[0].contains(r#""expectedVersion":3"#), "{}", calls[0]);
        assert!(calls[0].contains(r#""projectId":"project-1""#), "{}", calls[0]);
        assert_eq!(calls[0].matches("idempotency-key:").count(), 1, "{}", calls[0]);
        let wrong_state = run(http(mk_rec(
            200,
            r#"{"data":{"id":"task-1","state":"in_progress","version":4}}"#,
        ))
        .revise_project_task(&revise_task_w()))
        .expect_err("wrong revise state must fail");
        assert!(matches!(wrong_state, ProjectsError::Unavailable(_)));
        let rec = mk_rec(200, r#"{"data":{"id":"task-1","state":"completed","version":4}}"#);
        let log = rec.log.clone();
        let got = run(http(rec).transition_project_task(&transition_task_w()))
            .expect("transition receipt");
        assert_eq!(got.state, "completed");
        let calls = log.lock().expect("log lock").clone();
        assert!(calls[0].contains("/staff-tasks/task-1/transition"), "{}", calls[0]);
        assert!(calls[0].contains(r#""action":"complete""#), "{}", calls[0]);
        assert!(calls[0].contains(r#""attachmentSetIds":[]"#), "{}", calls[0]);
        let mut reviewed = transition_task_w();
        reviewed.has_completion_approvers = true;
        let err = run(http(mk_rec(200, r#"{"data":{"id":"task-1","state":"completed","version":4}}"#)).transition_project_task(&reviewed))
            .expect_err("reviewed completion must read completion_approval");
        assert!(matches!(err, ProjectsError::Unavailable(_)));
        let denied = run(http(mk_rec(
            403,
            r#"{"error":{"code":"TASK_ACTION_UNAVAILABLE","message":"Unavailable"}}"#,
        ))
        .transition_project_task(&transition_task_w()))
        .expect_err("denied transition must fail");
        assert_eq!(denied, ProjectsError::Forbidden("Unavailable".to_owned()));
        let conflict = run(http(mk_rec(
            409,
            r#"{"error":{"code":"TASK_VERSION_CHANGED","message":"Changed"}}"#,
        ))
        .transition_project_task(&transition_task_w()))
        .expect_err("conflict transition must fail");
        assert_eq!(conflict, ProjectsError::Conflict("Changed".to_owned()));
    }

    #[test]
    fn revise_and_transition_reject_duplicate_receipt_keys() {
        let revise = run(http(mk_rec(
            200,
            r#"{"data":{"id":"task-1","state":"in_progress","state":"ready","version":4}}"#,
        ))
        .revise_project_task(&revise_task_w()))
        .expect_err("duplicate revise state must fail");
        assert!(matches!(revise, ProjectsError::Unavailable(_)));
        let complete = run(http(mk_rec(
            200,
            r#"{"data":{"id":"task-2","id":"task-1","state":"completed","version":4}}"#,
        ))
        .transition_project_task(&transition_task_w()))
        .expect_err("duplicate completion id must fail");
        assert!(matches!(complete, ProjectsError::Unavailable(_)));
    }

    #[test]
    fn task_commands_validate_before_any_request() {
        let mut bad_revise = revise_task_w();
        bad_revise.title = "x".to_owned();
        let mut bad_move = transition_task_w();
        bad_move.action = "explode".to_owned();
        let mut cancel_no_note = transition_task_w();
        cancel_no_note.action = "cancel".to_owned();
        cancel_no_note.note = String::new();
        let mut complete_no_note = transition_task_w();
        complete_no_note.has_completion_approvers = true;
        complete_no_note.note = "  ".to_owned();
        let delegate = DelegateProjectTask {
            task_id: "task-1".to_owned(),
            delegate_user_id: "user-3".to_owned(),
            expires_at: "soon".to_owned(),
            expected_version: 3,
            reason: "Cover leave".to_owned(),
            key: "proj-task-delegate-nonce1234-v3".to_owned(),
        };
        let revoke = RevokeProjectTaskDelegation {
            task_id: "task-1".to_owned(),
            delegation_id: "delegation-1".to_owned(),
            expected_version: 3,
            reason: "x".to_owned(),
            key: "proj-task-revoke-nonce1234-v3".to_owned(),
        };
        for check in 0..6 {
            let idle = mk_rec(200, "{}");
            let log = idle.log.clone();
            let port = http(idle);
            let failed = match check {
                0 => run(port.revise_project_task(&bad_revise)).is_err(),
                1 => run(port.transition_project_task(&bad_move)).is_err(),
                2 => run(port.transition_project_task(&cancel_no_note)).is_err(),
                3 => run(port.transition_project_task(&complete_no_note)).is_err(),
                4 => run(port.delegate_project_task(&delegate)).is_err(),
                _ => run(port.revoke_project_task_delegation(&revoke)).is_err(),
            };
            assert!(failed, "case {check} must fail");
            assert!(log.lock().expect("log lock").is_empty(), "case {check}");
        }
    }

    fn task_evidence_body(target_id: &str) -> String {
        format!(
            r#"{{"data":[{{"id":"set-9","targetType":"staff_task","targetId":"{target_id}","componentKind":"action","componentRef":"task:in_progress","purposeKey":"task_evidence","expectedTargetVersion":3,"policyVersion":1,"classification":"internal","requiredCount":1,"maxFiles":10,"state":"draft","createdAt":1768435200000,"updatedAt":1768435200000,"links":[{{"id":"link-9","sourceId":"file-9","filename":"site.jpg","mediaType":"image/jpeg","bytes":4096,"sourceState":"available","linkState":"draft","caption":null,"previewAvailable":true,"createdAt":1768435200000,"expiresAt":1771113600000,"boundAt":null}}]}}],"context":{{}}}}"#
        )
    }

    #[test]
    fn list_task_evidence_sets_parses_and_binds_target() {
        let rec = mk_rec(200, &task_evidence_body("task-1"));
        let log = rec.log.clone();
        let got = run(http(rec).list_task_evidence_sets("task-1", 3)).expect("evidence page");
        assert_eq!(got.items.len(), 1);
        assert_eq!(got.items[0].id, "set-9");
        assert_eq!(got.items[0].links[0].source_state.as_deref(), Some("available"));
        let calls = log.lock().expect("log lock").clone();
        assert_eq!(calls.len(), 1);
        assert!(
            calls[0].contains(
                "/attachment-sets?targetType=staff_task&targetId=task-1&purposeKey=task_evidence&componentKind=action&expectedTargetVersion=3"
            ),
            "{}",
            calls[0]
        );
        let wrong = run(http(mk_rec(200, &task_evidence_body("task-2"))).list_task_evidence_sets("task-1", 3))
            .expect_err("wrong evidence target must fail");
        assert!(matches!(wrong, ProjectsError::Unavailable(_)));
        let denied = run(http(mk_rec(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
        ))
        .list_task_evidence_sets("task-1", 3))
        .expect_err("denied evidence must fail");
        assert_eq!(denied, ProjectsError::Forbidden("No access".to_owned()));
        let idle = mk_rec(200, "{}");
        let idle_log = idle.log.clone();
        let port = http(idle);
        assert!(run(port.list_task_evidence_sets("", 3)).is_err());
        assert!(run(port.list_task_evidence_sets("task-1", 0)).is_err());
        assert!(idle_log.lock().expect("log lock").is_empty());
    }

    #[test]
    fn transition_with_evidence_posts_set_and_rejects_other_actions() {
        let mut with_evidence = transition_task_w();
        with_evidence.attachment_set_id = Some("set-9".to_owned());
        let rec = mk_rec(200, r#"{"data":{"id":"task-1","state":"completed","version":4}}"#);
        let log = rec.log.clone();
        let got = run(http(rec).transition_project_task(&with_evidence)).expect("transition receipt");
        assert_eq!(got.version, 4);
        let calls = log.lock().expect("log lock").clone();
        assert!(calls[0].contains(r#""attachmentSetIds":["set-9"]"#), "{}", calls[0]);
        let mut cancel_evidence = transition_task_w();
        cancel_evidence.action = "cancel".to_owned();
        cancel_evidence.attachment_set_id = Some("set-9".to_owned());
        let idle = mk_rec(200, "{}");
        let idle_log = idle.log.clone();
        let failed = run(http(idle).transition_project_task(&cancel_evidence)).is_err();
        assert!(failed);
        assert!(idle_log.lock().expect("log lock").is_empty());
    }

    #[test]
    fn delegate_and_revoke_post_and_read_receipts() {
        let delegate = DelegateProjectTask {
            task_id: "task-1".to_owned(),
            delegate_user_id: "user-3".to_owned(),
            expires_at: "2026-02-01T00:00:00Z".to_owned(),
            expected_version: 3,
            reason: "Cover leave".to_owned(),
            key: "proj-task-delegate-nonce1234-v3".to_owned(),
        };
        let rec = mk_rec(200, r#"{"data":{"id":"task-1","state":"delegated","version":4}}"#);
        let log = rec.log.clone();
        let got = run(http(rec).delegate_project_task(&delegate)).expect("delegate receipt");
        assert_eq!(got.state, "delegated");
        let calls = log.lock().expect("log lock").clone();
        assert!(calls[0].contains("/staff-tasks/task-1/delegate"), "{}", calls[0]);
        assert!(calls[0].contains(r#""delegateUserId":"user-3""#), "{}", calls[0]);
        let revoke = RevokeProjectTaskDelegation {
            task_id: "task-1".to_owned(),
            delegation_id: "delegation-1".to_owned(),
            expected_version: 4,
            reason: "Back from leave".to_owned(),
            key: "proj-task-revoke-nonce1234-v4".to_owned(),
        };
        let rec = mk_rec(200, r#"{"data":{"id":"task-1","state":"revoked","version":5}}"#);
        let log = rec.log.clone();
        let got = run(http(rec).revoke_project_task_delegation(&revoke)).expect("revoke receipt");
        assert_eq!(got.state, "revoked");
        assert_eq!(got.version, 5);
        let calls = log.lock().expect("log lock").clone();
        assert!(
            calls[0].contains("/staff-tasks/task-1/delegate/revoke/delegation-1"),
            "{}",
            calls[0]
        );
        assert!(calls[0].contains(r#""delegationId":"delegation-1""#), "{}", calls[0]);
        let denied = run(http(mk_rec(
            403,
            r#"{"error":{"code":"TASK_DELEGATION_REQUIRED","message":"No access"}}"#,
        ))
        .delegate_project_task(&delegate))
        .expect_err("denied delegate must fail");
        assert_eq!(denied, ProjectsError::Forbidden("No access".to_owned()));
    }

    #[test]
    fn reviewed_task_create_posts_approvers_and_reads_draft_receipt() {
        let mut input = project_task_w();
        input.start_approvers = vec!["user-3".to_owned(), "user-4".to_owned()];
        input.completion_approvers = vec!["user-5".to_owned()];
        let body = format!(
            r#"{{"data":{{"id":"task-{}","state":"draft","version":1}},"context":{{}}}}"#,
            input.key
        );
        let rec = mk_rec(200, &body);
        let log = rec.log.clone();
        let receipt = run(http(rec).create_project_task(&input)).expect("reviewed receipt");
        assert_eq!(receipt.state, "draft");
        assert_eq!(receipt.version, 1);
        let calls = log.lock().expect("log lock").clone();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].contains(r#""startApprovers":["user-3","user-4"]"#), "{}", calls[0]);
        assert!(calls[0].contains(r#""completionApprovers":["user-5"]"#), "{}", calls[0]);
        let wrong = run(http(mk_rec(
            200,
            &body.replace("\"draft\"", "\"ready\""),
        ))
        .create_project_task(&input))
        .expect_err("ready receipt for reviewed create must fail");
        assert!(matches!(wrong, ProjectsError::Unavailable(_)));
    }

    #[test]
    fn task_approver_validation_fails_before_any_request() {
        let mut no_due = project_task_w();
        no_due.due_at = None;
        no_due.start_approvers = vec!["user-3".to_owned()];
        let mut assignee_approver = project_task_w();
        assignee_approver.start_approvers = vec!["user-2".to_owned()];
        let mut duplicate = project_task_w();
        duplicate.start_approvers = vec!["user-3".to_owned(), "user-3".to_owned()];
        let mut too_many = project_task_w();
        too_many.start_approvers = (1..=21).map(|n| format!("approver-{n}")).collect();
        let mut reviewed_revise = revise_task_w();
        reviewed_revise.start_approvers = vec!["user-3".to_owned()];
        let idle = mk_rec(200, "{}");
        let log = idle.log.clone();
        let port = http(idle);
        assert!(run(port.create_project_task(&no_due)).is_err());
        assert!(run(port.create_project_task(&assignee_approver)).is_err());
        assert!(run(port.create_project_task(&duplicate)).is_err());
        assert!(run(port.create_project_task(&too_many)).is_err());
        assert!(run(port.revise_project_task(&reviewed_revise)).is_err());
        assert!(log.lock().expect("log lock").is_empty());
        let no_due_err = run(http(mk_rec(200, "{}")).create_project_task(&no_due))
            .expect_err("approvers without due must fail");
        assert_eq!(
            no_due_err,
            ProjectsError::Invalid(
                "Set a due date for work that requires approval.".to_owned()
            )
        );
    }

    #[test]
    fn update_project_task_posts_to_task_and_reads_draft_receipt() {
        let input = update_task_w();
        let rec = mk_rec(200, r#"{"data":{"id":"task-1","state":"draft","version":4}}"#);
        let log = rec.log.clone();
        let got = run(http(rec).update_project_task(&input)).expect("update receipt");
        assert_eq!(got.state, "draft");
        assert_eq!(got.version, 4);
        let calls = log.lock().expect("log lock").clone();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].contains("POST http://127.0.0.1:4100/api/v1/holdings/acme/staff-tasks/task-1 | "), "{}", calls[0]);
        assert!(!calls[0].contains("/revise\""), "{}", calls[0]);
        assert!(calls[0].contains(r#""startApprovers":["user-3"]"#), "{}", calls[0]);
        assert!(calls[0].contains(r#""expectedVersion":3"#), "{}", calls[0]);
        assert!(calls[0].contains(r#""reason":"""#), "{}", calls[0]);
        assert_eq!(calls[0].matches("idempotency-key:").count(), 1, "{}", calls[0]);
        let denied = run(http(mk_rec(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access"}}"#,
        ))
        .update_project_task(&input))
        .expect_err("denied update must fail");
        assert_eq!(denied, ProjectsError::Forbidden("No access".to_owned()));
        let conflict = run(http(mk_rec(
            409,
            r#"{"error":{"code":"TASK_VERSION_CHANGED","message":"Changed"}}"#,
        ))
        .update_project_task(&input))
        .expect_err("conflict update must fail");
        assert_eq!(conflict, ProjectsError::Conflict("Changed".to_owned()));
        let wrong = run(http(mk_rec(
            200,
            r#"{"data":{"id":"task-1","state":"ready","version":4}}"#,
        ))
        .update_project_task(&input))
        .expect_err("ready receipt for reviewed update must fail");
        assert!(matches!(wrong, ProjectsError::Unavailable(_)));
    }

    #[test]
    fn reviewed_revise_posts_reason_and_reads_draft_receipt() {
        let mut input = revise_task_w();
        input.completion_approvers = vec!["user-3".to_owned()];
        input.reason = "Scope changed".to_owned();
        let rec = mk_rec(200, r#"{"data":{"id":"task-1","state":"draft","version":4}}"#);
        let log = rec.log.clone();
        let got = run(http(rec).revise_project_task(&input)).expect("revise receipt");
        assert_eq!(got.state, "draft");
        let calls = log.lock().expect("log lock").clone();
        assert!(calls[0].contains("/staff-tasks/task-1/revise"), "{}", calls[0]);
        assert!(calls[0].contains(r#""completionApprovers":["user-3"]"#), "{}", calls[0]);
        assert!(calls[0].contains(r#""reason":"Scope changed""#), "{}", calls[0]);
        let wrong = run(http(mk_rec(
            200,
            r#"{"data":{"id":"task-1","state":"ready","version":4}}"#,
        ))
        .revise_project_task(&input))
        .expect_err("ready receipt for reviewed revise must fail");
        assert!(matches!(wrong, ProjectsError::Unavailable(_)));
    }

    fn access_rec(status: u16, body: &str) -> Rec {
        Rec {
            log: Arc::new(Mutex::new(Vec::new())),
            status,
            body: body.to_owned(),
        }
    }

    #[test]
    fn access_envelope_proof_allows_owner_write() {
        let rec = access_rec(
            200,
            r#"{"data":{"id":"project-1"},"is_owner":true,"can_write":true}"#,
        );
        let log = rec.log.clone();
        let got = run(http(rec).project_access("project-1")).expect("access proof");
        assert_eq!(
            got,
            ProjectAccess {
                is_owner: true,
                can_write: true
            }
        );
        let calls = log.lock().expect("log lock").clone();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].contains("/project-1"), "{}", calls[0]);
    }

    #[test]
    fn access_row_proof_denies_member_write() {
        let rec = access_rec(
            200,
            r#"{"data":{"id":"project-1","is_owner":false,"can_write":false}}"#,
        );
        let got = run(http(rec).project_access("project-1")).expect("access proof");
        assert_eq!(
            got,
            ProjectAccess {
                is_owner: false,
                can_write: false
            }
        );
    }

    #[test]
    fn access_rejects_disagreeing_missing_and_wrong_id_proof() {
        let disagree = run(http(access_rec(
            200,
            r#"{"data":{"id":"project-1","is_owner":false,"can_write":false},"is_owner":true,"can_write":true}"#,
        ))
        .project_access("project-1"))
        .expect_err("disagreeing proof must fail");
        assert!(matches!(disagree, ProjectsError::Unavailable(_)));
        let missing = run(http(access_rec(200, r#"{"data":{"id":"project-1"}}"#))
            .project_access("project-1"))
            .expect_err("missing proof must fail");
        assert!(matches!(missing, ProjectsError::Unavailable(_)));
        let wrong_id = run(http(access_rec(
            200,
            r#"{"data":{"id":"project-2"},"is_owner":true,"can_write":true}"#,
        ))
        .project_access("project-1"))
        .expect_err("wrong project proof must fail");
        assert!(matches!(wrong_id, ProjectsError::Unavailable(_)));
        let impossible = run(http(access_rec(
            200,
            r#"{"data":{"id":"project-1","is_owner":false,"can_write":true}}"#,
        ))
        .project_access("project-1"))
        .expect_err("write without owner must fail");
        assert!(matches!(impossible, ProjectsError::Unavailable(_)));
    }

    #[test]
    fn access_rejects_foreign_or_missing_tenant_when_context_set() {
        let context = Context::new("co1", "as1", 7, 3, None, None).expect("context");
        let scoped = |body: &str| {
            http(access_rec(200, body)).with_context(context.clone())
        };
        let owned = run(scoped(
            r#"{"data":{"id":"project-1","company_id":"co1"},"is_owner":true,"can_write":true}"#,
        )
        .project_access("project-1"))
        .expect("owned access proof");
        assert_eq!(
            owned,
            ProjectAccess {
                is_owner: true,
                can_write: true
            }
        );
        for body in [
            r#"{"data":{"id":"project-1","company_id":"co2"},"is_owner":true,"can_write":true}"#,
            r#"{"data":{"id":"project-1"},"is_owner":true,"can_write":true}"#,
            r#"{"data":{"id":"project-1","company_id":"co2","is_owner":true,"can_write":true}}"#,
            r#"{"data":{"id":"project-1","is_owner":true,"can_write":true}}"#,
        ] {
            let err = run(scoped(body).project_access("project-1"))
                .expect_err("foreign or company-less access proof must fail");
            assert_eq!(
                err,
                ProjectsError::Unavailable(
                    "malformed project row in projects response".to_owned()
                )
            );
        }
    }

    #[test]
    fn access_validates_id_before_request_and_never_allows_on_error_status() {
        let rec = access_rec(200, "{}");
        let log = rec.log.clone();
        let invalid = run(http(rec).project_access(""))
            .expect_err("empty project id must fail locally");
        assert!(matches!(invalid, ProjectsError::Invalid(_)));
        assert!(log.lock().expect("log lock").is_empty());
        let missing = run(http(access_rec(
            404,
            r#"{"error":{"code":"PROJECT_NOT_FOUND","message":"gone"}}"#,
        ))
        .project_access("project-1"))
        .expect_err("missing project must fail");
        assert!(matches!(missing, ProjectsError::NotFound));
        let denied = run(http(access_rec(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#,
        ))
        .project_access("project-1"))
        .expect_err("forbidden access must fail");
        assert!(matches!(denied, ProjectsError::Forbidden(_)));
    }
}

pub mod port;
pub mod screens;

use std::sync::Arc;

use dioxus::prelude::*;

pub use port::{
    AssignTask, AttachmentLink, AttachmentLinkStatus, AttachmentSet, AttachmentSetPage,
    BindAttachment, BindReceipt, BinaryResponse, BytesTransport, CancelWorkerReceipt,
    CompleteAttachmentUpload,
    CompleteReceipt, CostAllocation, CostAllocationPage, CostSource, CostSourcePage,
    CreateAttachmentSet, CreateCost, CreateCostReceipt, CreateMilestone, CreateProjectTask,
    CreateProjectTaskReceipt, CreateReceipt, DecideCost, DecideCostReceipt, DecideHandoff,
    DecideReceipt, DecideWorkLog, DelegateProjectTask, GraphActual, GraphEdge, GraphPackage,
    GraphTask, GraphTotals, HandoffPage, HandoffReceipt, HandoffView, HttpProjectsPort,
    LinkActual, MemberPage, Milestone, MilestonePage, MilestonePlacement, PlacementPreview,
    PlacementReceipt, PrepareHandoff, PrepareWorker, PrepareWorkerReceipt, Project, ProjectAccess,
    ProjectGraph,
    ProjectMember, ProjectPage, ProjectTask, ProjectTaskApprovalDecision,
    ProjectTaskApprovalStep, ProjectTaskDelegation, ProjectTaskDetail,
    ProjectTaskPage, ProjectTaskReceipt, ProjectsError, ProjectsPort, ReserveAttachmentFile,
    ReserveReceipt, ReviseMilestone, ReviseProjectTask, ReviseReceipt, RevokeProjectTaskDelegation,
    SaveProject, SaveReceipt, SaveWorkLog, StructureReceipt, TransitionMilestone,
    TransitionProjectTask, TransitionReceipt, UnassignTask, UpdateProjectTask, UploadStatus, Wbs,
    WorkLog,
    WorkLogPage, WorkLogReceipt, WorkerAccount, WorkerAccountsPage, WorkerBranch,
    WorkerDepartment, WorkerEngagement, WorkerLevel, WorkerManager, WorkerPeoplePage,
    WorkerPersonOption, WorkerPersonRef, WorkerPlacement, WorkerPlacementRef, WorkerPosition,
    WorkerProfile, WorkerSelection, WorkerStartupView, attachment_download_name, filter_projects,
    handoff_next_state,
    transition_task_states, validate_cancel_worker_placement,
    validate_complete_attachment_upload, validate_create_attachment_set,
    validate_create_project_task, validate_delegate_project_task, validate_milestone_placement,
    validate_prepare_worker, validate_reserve_attachment_file, validate_revise_project_task,
    validate_revoke_project_task_delegation, validate_transition_project_task,
    validate_update_project_task, validate_worker_placement, validate_worker_profile,
    validate_worker_query,
    validate_worker_selection,
};
pub use screens::{
    ActualOption, MilestoneList, Opened, Pick, ProjectActuals, ProjectAttachments,
    ProjectGraphRecord, ProjectHandoffs, ProjectLink, ProjectList, ProjectMembers, ProjectRecord,
    ProjectRecordLink, ProjectRecordSection, ProjectStructure, ProjectTasks, ProjectWorkers,
    ProjectsHome, Row, SupersedeOption, TaskOption, UploadFile,
    WbsRecord, WorkerCancelDraft, WorkerFields, action_label, actual_label, actual_options, actuals_cost_totals_line,
    actuals_work_log_totals_line, assigned_task_readback_line,
    assign_options, assign_task_draft, assign_task_key, assign_task_option_draft, attachment_content_href, attachment_link_row,
    attachment_link_rows, attachment_purposes, attachment_set_row, attachment_set_rows,
    bind_attachment_draft, bind_attachment_key, cancel_worker_draft, cancel_worker_key,
    complete_upload_draft, cost_actions, cost_commit_readback_line, cost_decide_draft,
    cost_decide_key, cost_decide_readback_line, cost_revisable,
    cost_row, cost_rows, cost_source_row, cost_source_rows, create_cost_draft, create_cost_key,
    create_draft, create_key, create_project_draft, create_project_task_draft,
    create_project_task_key, create_set_draft, create_set_key, create_wbs_draft,
    delegate_task_draft, delegate_task_key, project_task_detail_row, task_action_label,
    task_can_delegate, task_can_revise, task_can_update, task_create_denied, task_workspace_visible,
    approval_current_line, approval_readback_line, approval_state_line, assignee_readback_line,
    task_close_readback_line,
    approval_step_decision_line, approval_step_line, approval_step_source,
    current_approval_step, pending_approval_actions, pending_approval_step,
    task_approval_visible, task_transition_actions,
    evidence_bindable, evidence_options, evidence_pending, evidence_ready_count,
    transition_binds_evidence, transition_task_draft_with_evidence, work_log_save_readback_line,
    transition_task_draft, transition_task_key, revise_task_draft, revise_task_key,
    revoke_task_draft, revoke_task_key, update_task_draft, update_task_key,
    create_worker_draft, decide_draft, decide_handoff_draft, decide_handoff_key, decide_key,
    decide_label, dependency_options, due_iso, due_iso_at, find_actual, find_attachment_set,
    find_cost, find_cost_source, find_graph_package, find_handoff, find_project_task,
    find_task_option, graph_scoped,
    find_supersede_option, find_work_log, find_worker_account, find_worker_person,
    graph_actual_href, graph_actual_row, graph_cost_line, graph_cost_locked, graph_edge_label, graph_edge_rows,
    graph_package_href, graph_package_row, graph_package_rows, graph_task_href, graph_task_row, graph_totals_line,
    graph_visible_actuals, handoff_actions,
    handoff_label, handoff_recipient_options, handoff_row, handoff_rows, link_actual_draft,
    link_actual_key, linked_actual_readback_line, link_open_hint, link_status_openable, link_status_row, link_worker_draft,
    link_worker_key, log_actions, log_revisable, member_ids, member_roster_readback_line, members_tab_after_saved_reload, milestone_actions, milestone_actions_for, milestone_move_readback_line, milestone_placed_readback_line,
    open_project,
    owner_options, parent_options, pick_attachment_set, pick_cost, pick_cost_source,
    pick_graph_package, pick_handoff, pick_project_task, pick_work_log, pick_worker_account,
    pick_worker_person, placement_draft, prepare_handoff_draft, prepare_handoff_key,
    handoff_prepare_readback_line, handoff_decide_readback_line,
    prepare_worker_key, project_href, project_link, project_link_of, project_record_back_href, project_record_link,
    detail_scope_changed, detail_reload_version_ok, project_record_visible, project_task_row,
    record_denied, record_link_href, record_link_of,
    record_section_href, record_section_of, default_record_section,
    project_task_rows, project_task_state_label, project_tabs, purpose_label, reserve_file_draft,
    reserve_file_key, reserve_supersede_draft, revise_cost_draft, revise_cost_key, revise_draft,
    revise_due_at, revise_key, revise_options, revise_wbs_draft, revise_work_log_draft, create_receipt_project_id, home_project_id, save_draft, save_resume_id, save_resume_receipt,
    save_work_log_draft, set_bindable, set_project_ready, source_allocatable,
    source_remaining_minor, step_tab, submit_placement_draft, supersede_option_row,
    supersede_options, tab_id, tab_label, transition_draft, transition_key, unassign_task_draft,
    unassign_options, unassign_task_key, unassign_task_option_draft, unassigned_task_readback_line, upload_file_ok, upload_media_type, upload_status_row, wbs_milestone_sub,
    work_log_key, work_log_row, work_log_rows, work_log_totals_line, worker_account_row, worker_account_rows,
    worker_action_label, worker_actions, worker_person_row, worker_person_rows,
    worker_denied, worker_prepare_href, worker_readiness_text, access_owner, access_write,
    cost_revise_display_line, link_panel_visible,
    linkable_actual_options, list_denied, owner_write_visible, project_edit_denied,
    section_fail_visible, write_denied, ROOT_UNAVAILABLE_TEXT, root_denied, root_visible,
    projects_root_href, projects_root_of,
};

#[derive(Clone)]
struct RootPort(Arc<dyn ProjectsPort>);

impl PartialEq for RootPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[allow(non_snake_case)]
pub fn ProjectsRoot(port: Arc<dyn ProjectsPort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}{}", holding_slug, port.scope_stamp());
    rsx! {
        div { key: "{scope}",
            ProjectsRootBodyView { port: RootPort(port), holding_slug: holding_slug }
        }
    }
}

#[component]
fn ProjectsRootBodyView(port: RootPort, holding_slug: String) -> Element {
    ProjectsHome(port.0, holding_slug)
}

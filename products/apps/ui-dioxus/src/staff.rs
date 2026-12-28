use std::collections::BTreeMap;
use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    AppsError, AppsPort, STAFF_MAX_VERSION, StaffApprovalStep, StaffReceipt, StaffSave, StaffTask,
    StaffTaskDetail, StaffTaskFlow, TASK_EVIDENCE_MAX_BYTES,
    TASK_EVIDENCE_MEDIA_TYPES, TaskEvidenceLink, TaskEvidenceReceipt, TaskEvidenceSet, TaskEvidenceUpload,
    staff_time_ok,
};
use crate::screens::{
    Row, browse_cleared, fail_block, latch_after, list_cleared, menu_stamp, showing_line,
};

const CSS: &str = include_str!("apps.css");

pub const STAFF_UNCERTAIN_LINE: &str = "Result unknown \u{2014} this staff task change may already have been recorded. Try again resends exactly this content under the same reference, so it cannot record a duplicate. Changes are locked until this resolves; changing workspace scope discards the held reference.";

pub const STAFF_TRANSITIONS: [&str; 7] = [
    "submit",
    "start",
    "save-progress",
    "complete",
    "approve",
    "reject",
    "cancel",
];

pub type StaffRecordKey = (String, String);

pub fn staff_record_key(stamp: &str, id: &str) -> StaffRecordKey {
    (stamp.to_owned(), id.to_owned())
}

pub fn staff_record_current(shown: Option<&StaffRecordKey>, want: &StaffRecordKey) -> bool {
    shown == Some(want)
}

pub fn staff_state_label(state: &str) -> &'static str {
    match state {
        "draft" => "Draft",
        "start_approval" => "Start approval",
        "ready" => "Ready",
        "in_progress" => "In progress",
        "completion_approval" => "Completion approval",
        "rework" => "Rework",
        "completed" => "Completed",
        "cancelled" => "Cancelled",
        _ => "Task",
    }
}

pub fn staff_action_label(action: &str) -> &'static str {
    match action {
        "submit" => "Submit task",
        "start" => "Start task",
        "save-progress" => "Save progress",
        "complete" => "Complete task",
        "approve" => "Approve",
        "reject" => "Reject",
        "cancel" => "Cancel task",
        "edit" => "Edit task",
        "revise" => "Revise task",
        "delegate" => "Delegate task",
        _ => "Task action",
    }
}

pub fn staff_row(task: &StaffTask) -> Row {
    Row {
        id: task.id.clone(),
        title: task.title.clone(),
        sub: if task.description.trim().is_empty() {
            format!("Assignee {}", task.assignee_user_id)
        } else {
            task.description.clone()
        },
        meta: staff_state_label(&task.state).to_owned(),
    }
}

pub fn staff_rows(tasks: &[StaffTask]) -> Vec<Row> {
    tasks.iter().map(staff_row).collect()
}

pub fn staff_hits(tasks: &[StaffTask], query: &str) -> Vec<StaffTask> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return tasks.to_vec();
    }
    tasks
        .iter()
        .filter(|task| {
            task.title.to_lowercase().contains(&needle)
                || task.state.to_lowercase().contains(&needle)
                || staff_state_label(&task.state)
                    .to_lowercase()
                    .contains(&needle)
                || task.assignee_user_id.to_lowercase().contains(&needle)
                || task.creator_user_id.to_lowercase().contains(&needle)
                || task
                    .project_id
                    .as_deref()
                    .is_some_and(|project| project.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub const STAFF_QUEUES: [&str; 4] = ["todo", "waiting", "completed", "all"];

pub fn staff_queue_of(state: &str) -> &'static str {
    match state {
        "start_approval" | "completion_approval" => "waiting",
        "completed" | "cancelled" => "completed",
        _ => "todo",
    }
}

pub fn staff_in_queue(state: &str, queue: &str) -> bool {
    queue == "all" || staff_queue_of(state) == queue
}

pub fn staff_queue_hits(tasks: &[StaffTask], query: &str, queue: &str) -> Vec<StaffTask> {
    staff_hits(tasks, query)
        .into_iter()
        .filter(|task| staff_in_queue(&task.state, queue))
        .collect()
}

pub fn staff_create_open(requested: bool, beta: bool) -> bool {
    requested && !beta
}

pub fn staff_due_text(task: &StaffTask) -> String {
    match task.due_at {
        Some(due) => format!("Due {due}"),
        None => "No due date".to_owned(),
    }
}

pub fn staff_can(detail: &StaffTaskDetail, action: &str) -> bool {
    detail.permitted_actions.iter().any(|seen| seen == action)
}

pub fn staff_flow_responsible(flow: &StaffTaskFlow) -> String {
    match &flow.current {
        Some(step) => match &step.primary_name {
            Some(name) if !name.is_empty() => name.clone(),
            _ if !step.team_name.is_empty() => step.team_name.clone(),
            _ => "Assignment required".to_owned(),
        },
        None => "No owner needed".to_owned(),
    }
}

pub fn staff_next_action_line(flow: &StaffTaskFlow, detail: &StaffTaskDetail) -> String {
    if flow.can_act && !detail.permitted_actions.is_empty() {
        return "Ready for you to continue below.".to_owned();
    }
    match &flow.current {
        Some(step) => format!(
            "Waiting for {}.",
            match &step.primary_name {
                Some(name) if !name.is_empty() => name.as_str(),
                _ => "an eligible owner",
            }
        ),
        None => "The recorded history is available below.".to_owned(),
    }
}

pub fn staff_approval_current(steps: &[StaffApprovalStep]) -> Option<&StaffApprovalStep> {
    steps.iter().find(|step| step.state == "pending")
}

pub fn staff_approval_step_name(step: &StaffApprovalStep) -> String {
    match &step.approver_name {
        Some(name) if !name.is_empty() => name.clone(),
        _ => step.approver_user_id.clone(),
    }
}

pub fn staff_decision_label(action: &str) -> String {
    match action {
        "override" => "Decision on behalf of assigned approver".to_owned(),
        "reroute" => "Approver changed".to_owned(),
        _ => action.to_owned(),
    }
}

pub fn staff_approval_source(snapshot: Option<&str>) -> Option<String> {
    let text = snapshot?;
    let parsed: serde_json::Value = serde_json::from_str(text).ok()?;
    if let Some(version) = parsed.get("departmentPolicyVersion") {
        let version = version.as_i64()?;
        let head = match parsed
            .get("departmentPolicyId")
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
        {
            Some(_) => format!("Department flow v{version}"),
            None => "Appointed department head".to_owned(),
        };
        let selector = if parsed
            .get("selector")
            .and_then(|selector| selector.get("kind"))
            .and_then(serde_json::Value::as_str)
            == Some("position")
        {
            "position"
        } else {
            "person"
        };
        let rerouted =
            parsed.get("rerouted").and_then(serde_json::Value::as_bool) == Some(true);
        return Some(if rerouted {
            format!("{head} \u{b7} {selector} \u{b7} approver changed")
        } else {
            format!("{head} \u{b7} {selector}")
        });
    }
    if parsed.get("appointmentKind").and_then(serde_json::Value::as_str) == Some("hr") {
        let appointed = parsed
            .get("appointedPersonId")
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty());
        return Some(if appointed.is_some() {
            "Appointed HR reviewer".to_owned()
        } else {
            "HR role".to_owned()
        });
    }
    None
}

pub fn staff_open_id(opened: &Option<String>, denied: bool) -> Option<String> {
    if denied {
        None
    } else {
        opened.clone()
    }
}

pub fn parse_staff_ids(text: &str) -> Vec<String> {
    text.split(',')
        .map(|part| part.trim().to_owned())
        .filter(|part| !part.is_empty())
        .collect()
}

fn staff_user_ok(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 160
}

pub fn staff_draft(
    title: &str,
    description: &str,
    assignee_user_id: &str,
    project_id: &str,
    start_approvers: &str,
    completion_approvers: &str,
    due_at: &str,
    reason: &str,
    revise: bool,
) -> Result<StaffSave, String> {
    let title = title.trim();
    if title.chars().count() < 2 || title.chars().count() > 200 {
        return Err("Write a task title of at least two characters.".to_owned());
    }
    if description.trim().chars().count() > 10_000 {
        return Err("Use a shorter task description.".to_owned());
    }
    let assignee = assignee_user_id.trim();
    if !staff_user_ok(assignee) {
        return Err("Choose a current active staff member as assignee.".to_owned());
    }
    let project = project_id.trim();
    if !project.is_empty() && project.chars().count() > 180 {
        return Err("Use a valid project reference.".to_owned());
    }
    let start = parse_staff_ids(start_approvers);
    let completion = parse_staff_ids(completion_approvers);
    for approvers in [&start, &completion] {
        if approvers.len() > 20 {
            return Err("Use at most twenty approvers for one task phase.".to_owned());
        }
        if approvers.iter().any(|value| !staff_user_ok(value)) {
            return Err("Choose current active staff members as approvers.".to_owned());
        }
    }
    let due = due_at.trim();
    if !due.is_empty() && !staff_time_ok(due) {
        return Err("Use an ISO-8601 due date with an explicit offset.".to_owned());
    }
    if due.is_empty() && !(start.is_empty() && completion.is_empty()) {
        return Err("Set a due date for work that requires approval.".to_owned());
    }
    if reason.trim().chars().count() > 2_000 {
        return Err("Use a shorter reason.".to_owned());
    }
    if revise
        && !(start.is_empty() && completion.is_empty())
        && reason.trim().is_empty()
    {
        return Err("Explain the material revision; approvals will restart.".to_owned());
    }
    Ok(StaffSave {
        title: title.to_owned(),
        description: description.trim().to_owned(),
        assignee_user_id: assignee.to_owned(),
        project_id: if project.is_empty() {
            None
        } else {
            Some(project.to_owned())
        },
        start_approvers: start,
        completion_approvers: completion,
        due_at: if due.is_empty() {
            None
        } else {
            Some(due.to_owned())
        },
        expected_version: 1,
        reason: reason.trim().to_owned(),
    })
}

pub fn staff_transition_note(note: &str) -> Result<String, String> {
    let note = note.trim();
    if note.chars().count() > 10_000 {
        return Err("Use a shorter note.".to_owned());
    }
    Ok(note.to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadFile {
    pub name: String,
    pub media_type: String,
    pub bytes: Arc<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffEvidenceUpload {
    pub task_id: String,
    pub task_state: String,
    pub expected_version: i64,
    pub set_id: String,
    pub filename: String,
    pub media_type: String,
    pub bytes: Arc<Vec<u8>>,
}

pub fn staff_evidence_media(name: &str, content_type: Option<&str>) -> Option<String> {
    if let Some(content_type) = content_type {
        let lowered = content_type.trim().to_lowercase();
        if TASK_EVIDENCE_MEDIA_TYPES.contains(&lowered.as_str()) {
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
    } else if lowered.ends_with(".csv") {
        "text/csv"
    } else {
        return None;
    };
    Some(media.to_owned())
}

pub fn staff_evidence_file_ok(file: &UploadFile) -> bool {
    let name = file.name.trim();
    !name.is_empty()
        && name.encode_utf16().count() <= 255
        && !name.chars().any(char::is_control)
        && staff_evidence_media(&file.name, Some(&file.media_type)).as_deref()
            == Some(file.media_type.as_str())
        && !file.bytes.is_empty()
        && file.bytes.len() as i64 <= TASK_EVIDENCE_MAX_BYTES
}

pub fn staff_evidence_binds(action: &str) -> bool {
    matches!(action, "submit" | "save-progress" | "complete")
}

pub fn staff_evidence_ready_count(set: &TaskEvidenceSet) -> i64 {
    set.links
        .iter()
        .filter(|link| {
            link.link_state == "draft" && link.source_state.as_deref() == Some("available")
        })
        .count() as i64
}

fn staff_evidence_active_count(set: &TaskEvidenceSet) -> i64 {
    set.links
        .iter()
        .filter(|link| link.link_state == "draft")
        .count() as i64
}

pub fn staff_evidence_bindable(set: &TaskEvidenceSet) -> bool {
    !set.id.is_empty()
        && set.state == "draft"
        && staff_evidence_active_count(set) >= 1
        && staff_evidence_active_count(set) >= set.required_count
        && staff_evidence_ready_count(set) == staff_evidence_active_count(set)
}

pub fn staff_evidence_options(sets: &[TaskEvidenceSet]) -> Vec<TaskEvidenceSet> {
    sets.iter()
        .filter(|set| staff_evidence_bindable(set))
        .cloned()
        .collect()
}

fn staff_evidence_link_blocked(link: &TaskEvidenceLink) -> bool {
    link.link_state == "draft"
        && link.source_state.as_deref() != Some("available")
        && !matches!(
            link.source_state.as_deref(),
            Some("malware_rejected" | "destroyed")
        )
}

fn staff_evidence_link_failed(link: &TaskEvidenceLink) -> bool {
    link.link_state == "draft" && link.source_state.as_deref() == Some("scan_error")
}

fn staff_evidence_link_rejected(link: &TaskEvidenceLink) -> bool {
    link.link_state == "draft"
        && matches!(
            link.source_state.as_deref(),
            Some("malware_rejected" | "destroyed")
        )
}

pub fn staff_evidence_set_blocked(set: &TaskEvidenceSet) -> bool {
    set.state == "draft" && set.links.iter().any(staff_evidence_link_blocked)
}

pub fn staff_evidence_set_failed(set: &TaskEvidenceSet) -> bool {
    set.state == "draft" && set.links.iter().any(staff_evidence_link_failed)
}

pub fn staff_evidence_set_rejected(set: &TaskEvidenceSet) -> bool {
    !staff_evidence_set_blocked(set)
        && set.state == "draft"
        && staff_evidence_active_count(set) >= 1
        && set.links.iter().any(staff_evidence_link_rejected)
}

pub fn staff_evidence_pending(sets: &[TaskEvidenceSet]) -> bool {
    sets.iter().any(staff_evidence_set_blocked)
}

pub fn staff_delegate_draft(
    delegate_user_id: &str,
    expires_at: &str,
    reason: &str,
) -> Result<(String, String, String), String> {
    let delegate = delegate_user_id.trim();
    if !staff_user_ok(delegate) {
        return Err("Choose a current active staff member to delegate to.".to_owned());
    }
    let expires = expires_at.trim();
    if !staff_time_ok(expires) {
        return Err("Use an ISO-8601 expiry date with an explicit offset.".to_owned());
    }
    let reason = reason.trim();
    if reason.chars().count() < 3 || reason.chars().count() > 2_000 {
        return Err("Write a delegation reason of at least three characters.".to_owned());
    }
    Ok((delegate.to_owned(), expires.to_owned(), reason.to_owned()))
}

pub fn staff_revoke_reason(reason: &str) -> Result<String, String> {
    let reason = reason.trim();
    if reason.chars().count() < 3 || reason.chars().count() > 2_000 {
        return Err("Write a revocation reason of at least three characters.".to_owned());
    }
    Ok(reason.to_owned())
}

pub fn staff_version_ok(version: i64) -> bool {
    (1..=STAFF_MAX_VERSION).contains(&version)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffSaveIntent {
    pub target: Option<String>,
    pub revise: bool,
    pub save: StaffSave,
}

pub fn same_staff_save_intent(
    held: &StaffSaveIntent,
    target: Option<&str>,
    revise: bool,
    save: &StaffSave,
) -> bool {
    held.target.as_deref() == target && held.revise == revise && held.save == *save
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffActionIntent {
    pub id: String,
    pub action: String,
    pub expected_version: i64,
    pub note: String,
    pub evidence_set_id: Option<String>,
}

pub fn same_staff_action_intent(
    held: &StaffActionIntent,
    id: &str,
    action: &str,
    expected_version: i64,
    note: &str,
    evidence_set_id: Option<&str>,
) -> bool {
    held.id == id
        && held.action == action
        && held.expected_version == expected_version
        && held.note == note
        && held.evidence_set_id.as_deref() == evidence_set_id
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffDelegateIntent {
    pub id: String,
    pub delegate_user_id: String,
    pub expires_at: String,
    pub expected_version: i64,
    pub reason: String,
}

pub fn same_staff_delegate_intent(
    held: &StaffDelegateIntent,
    id: &str,
    delegate_user_id: &str,
    expires_at: &str,
    expected_version: i64,
    reason: &str,
) -> bool {
    held.id == id
        && held.delegate_user_id == delegate_user_id
        && held.expires_at == expires_at
        && held.expected_version == expected_version
        && held.reason == reason
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffRevokeIntent {
    pub id: String,
    pub delegation_id: String,
    pub expected_version: i64,
    pub reason: String,
}

pub fn same_staff_revoke_intent(
    held: &StaffRevokeIntent,
    id: &str,
    delegation_id: &str,
    expected_version: i64,
    reason: &str,
) -> bool {
    held.id == id
        && held.delegation_id == delegation_id
        && held.expected_version == expected_version
        && held.reason == reason
}

pub fn staff_save_locked(
    held: Option<&StaffSaveIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn staff_action_locked(
    held: Option<&StaffActionIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn staff_delegate_locked(
    held: Option<&StaffDelegateIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn staff_revoke_locked(
    held: Option<&StaffRevokeIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn staff_saved_line(receipt: &StaffReceipt) -> String {
    format!(
        "Task saved as {} in state {}.",
        receipt.id,
        staff_state_label(&receipt.state)
    )
}

pub fn staff_action_line(action: &str, receipt: &StaffReceipt) -> String {
    format!(
        "{} done. Task is now {}.",
        staff_action_label(action),
        staff_state_label(&receipt.state)
    )
}

static STAFF_REVISIONS: GlobalSignal<BTreeMap<String, u64>> =
    GlobalSignal::new(|| BTreeMap::<String, u64>::new());

pub fn staff_revision_of(map: &BTreeMap<String, u64>, key: &str) -> u64 {
    map.get(key).copied().unwrap_or(0)
}

pub fn bump_staff_revision(map: &mut BTreeMap<String, u64>, key: &str) {
    let next = map.get(key).copied().unwrap_or(0) + 1;
    map.insert(key.to_owned(), next);
}

fn shared_staff_revision(key: &str) -> u64 {
    let store = STAFF_REVISIONS.read();
    staff_revision_of(&store, key)
}

fn bump_shared_staff_revision(key: &str) {
    let mut store = STAFF_REVISIONS.write();
    bump_staff_revision(&mut store, key);
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "app-head",
            p { class: "app-eyebrow", "Apps · {slug}" }
            h1 { class: "app-title", "{title}" }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "app-empty",
            p { class: "app-empty-title", "{title}" }
            p { class: "app-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

fn staff_task_next_action(flow: &StaffTaskFlow, detail: &StaffTaskDetail) -> Element {
    let next_action = flow
        .current
        .as_ref()
        .map(|step| step.action.clone())
        .unwrap_or_else(|| "No further action".to_owned());
    let current_step = flow
        .current
        .as_ref()
        .map(|step| step.action.clone())
        .unwrap_or_else(|| "No active step".to_owned());
    rsx! {
        section { class: "app-card", aria_label: "Next action",
            dl { class: "app-fields",
                div { class: "app-field", dt { "Next action" } dd { strong { "{next_action}" } } }
                if let Some(blocked) = &flow.blocker {
                    div { class: "app-field", dt { "Blocked" } dd { "{blocked}" } }
                }
                div { class: "app-field", dt { "Status" } dd { "{staff_state_label(&flow.state)}" } }
                div { class: "app-field", dt { "Responsible person" } dd { "{staff_flow_responsible(flow)}" } }
                div { class: "app-field", dt { "Current step" } dd { "{current_step}" } }
            }
            if flow.blocker.is_none() {
                p { class: "app-muted", "{staff_next_action_line(flow, detail)}" }
            }
        }
    }
}

fn staff_approval_history(detail: &StaffTaskDetail) -> Element {
    let current = staff_approval_current(&detail.approval_steps);
    let current_id = current.map(|step| step.id.clone());
    let current_line = current.map(|step| {
        let label = if step.authority == "hr_admin" {
            "HR review"
        } else if step.stage.as_deref() == Some("department_approval") {
            "Department review"
        } else {
            "Named review"
        };
        format!("{} \u{b7} {label}", staff_approval_step_name(step))
    });
    let step_lines: Vec<String> = detail
        .approval_steps
        .iter()
        .map(|step| {
            let label = if step.authority == "hr_admin" {
                "HR"
            } else if step.stage.as_deref() == Some("department_approval") {
                "Department approver"
            } else {
                "Named approver"
            };
            let mut line = format!(
                "{} \u{b7} {label} \u{b7} {}",
                staff_approval_step_name(step),
                step.state
            );
            if current_id.as_deref() == Some(step.id.as_str()) {
                line.push_str(" \u{b7} current step");
            }
            line
        })
        .collect();
    let step_sources: Vec<Option<String>> = detail
        .approval_steps
        .iter()
        .map(|step| staff_approval_source(step.route_snapshot_json.as_deref()))
        .collect();
    let decision_lines: Vec<Option<String>> = detail
        .approval_steps
        .iter()
        .map(|step| {
            step.decision_action.as_ref().map(|action| {
                let actor = match &step.decision_actor_name {
                    Some(name) if !name.is_empty() => name.clone(),
                    _ => step
                        .decision_actor_user_id
                        .clone()
                        .unwrap_or_else(|| "Previous approver".to_owned()),
                };
                let reason = match &step.decision_reason {
                    Some(reason) if !reason.is_empty() => reason.clone(),
                    _ => "No additional note".to_owned(),
                };
                let mut line = format!(
                    "{} \u{b7} {actor} \u{b7} {reason}",
                    staff_decision_label(action)
                );
                if let Some(created_at) = step.decision_created_at {
                    line.push_str(&format!(" \u{b7} {created_at}"));
                }
                line
            })
        })
        .collect();
    rsx! {
        section { class: "app-card", aria_label: "Approval",
            h2 { class: "app-h2", "Approval" }
            if let Some(blocked) = &detail.approval_blocked_reason {
                p { class: "app-muted", role: "status", "Blocked: {blocked}" }
            }
            if let Some(line) = &current_line {
                p { strong { "Current approver: {line}" } }
            }
            details {
                summary { "Approval route and history" }
                if let Some(phase) = &detail.approval_phase {
                    p { class: "app-muted", "Saved route at submission \u{b7} {phase} \u{b7} {detail.approval_state}" }
                }
                if !detail.approval_steps.is_empty() {
                    ol {
                        for (index, line) in step_lines.iter().enumerate() {
                            li { key: "{detail.approval_steps[index].id}",
                                "{line}"
                                if let Some(source) = &step_sources[index] {
                                    small { class: "app-muted", " \u{b7} {source}" }
                                }
                                if let Some(decision) = &decision_lines[index] {
                                    p { class: "app-muted", "{decision}" }
                                }
                            }
                        }
                    }
                }
                if detail.approval_phase.is_none() && detail.approval_steps.is_empty() {
                    p { class: "app-muted", "The route is captured when submitted." }
                }
            }
        }
    }
}

fn staff_detail_fields(detail: &StaffTaskDetail) -> Element {
    let task = &detail.task;
    rsx! {
        dl { class: "app-fields",
            div { class: "app-field", dt { "Title" } dd { "{task.title}" } }
            div { class: "app-field", dt { "State" } dd { "{staff_state_label(&task.state)}" } }
            if !task.description.trim().is_empty() {
                div { class: "app-field", dt { "Description" } dd { "{task.description}" } }
            }
            div { class: "app-field", dt { "Assignee" } dd { "{task.assignee_user_id}" } }
            div { class: "app-field", dt { "Creator" } dd { "{task.creator_user_id}" } }
            if let Some(project) = &task.project_id {
                div { class: "app-field", dt { "Project" } dd { "{project}" } }
            }
            div { class: "app-field", dt { "Due" } dd { "{staff_due_text(task)}" } }
            div { class: "app-field", dt { "Version" } dd { "{task.version}" } }
            if !task.start_approvers.is_empty() {
                div { class: "app-field", dt { "Start approvers" } dd { "{task.start_approvers.join(\", \")}" } }
            }
            if !task.completion_approvers.is_empty() {
                div { class: "app-field", dt { "Completion approvers" } dd { "{task.completion_approvers.join(\", \")}" } }
            }
            if let Some(blocked) = &detail.blocked_reason {
                div { class: "app-field", dt { "Blocked" } dd { "{blocked}" } }
            }
            if let Some(delegate) = &detail.delegate_user_id {
                div { class: "app-field", dt { "Delegate" } dd { "{delegate}" } }
            }
            div { class: "app-field", dt { "Actions for you" }
                dd { if detail.permitted_actions.is_empty() { "None" } else { "{detail.permitted_actions.iter().map(|action| staff_action_label(action)).collect::<Vec<_>>().join(\", \")}" } }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn StaffTaskCompose(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    surface: &'static str,
) -> Element {
    let mut title = use_signal(String::new);
    let mut description = use_signal(String::new);
    let mut assignee = use_signal(String::new);
    let mut project = use_signal(String::new);
    let mut start_approvers = use_signal(String::new);
    let mut completion_approvers = use_signal(String::new);
    let mut due = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<StaffSaveIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut saved_line = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let save = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                p.save_staff_task(&want.save, &held).await.map(Some)
            }
            None => Ok(None),
        }
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        title.set(String::new());
        description.set(String::new());
        assignee.set(String::new());
        project.set(String::new());
        start_approvers.set(String::new());
        completion_approvers.set(String::new());
        due.set(String::new());
        reason.set(String::new());
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
        let mut next = save;
        next.restart();
    });
    use_effect(move || {
        let got = save.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(receipt))) => {
                saved_line.set(staff_saved_line(receipt));
                title.set(String::new());
                description.set(String::new());
                assignee.set(String::new());
                project.set(String::new());
                start_approvers.set(String::new());
                completion_approvers.set(String::new());
                due.set(String::new());
                reason.set(String::new());
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                let _ = want;
                bump_shared_staff_revision(&key_stamp.read().clone());
            }
            Some(Err(error)) => {
                let was = *latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    latched.set(next);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = save.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if !title.read().is_empty() {
                title.set(String::new());
            }
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !validation.read().is_empty() {
                validation.set(String::new());
            }
            if !saved_line.read().is_empty() {
                saved_line.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let got_save = save.read();
    let intent_now = intent.read().clone();
    let save_error = match ((*got_save).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let denied = browse_cleared(save_error.as_ref());
    let submitting = intent_now.is_some() && (*got_save).is_none();
    let locked = staff_save_locked(
        intent_now.as_ref(),
        &held_key.read(),
        save_error.as_ref(),
        *latched.read(),
    );
    let validation_now = validation.read().clone();
    let saved_now = saved_line.read().clone();
    let do_save = {
        let locked_now = locked;
        let busy_now = submitting;
        Callback::new(move |_: ()| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = save;
                next.restart();
                return;
            }
            match staff_draft(
                &title.read(),
                &description.read(),
                &assignee.read(),
                &project.read(),
                &start_approvers.read(),
                &completion_approvers.read(),
                &due.read(),
                &reason.read(),
                false,
            ) {
                Err(message) => validation.set(message),
                Ok(draft) => {
                    let same = matches!(intent.read().as_ref(), Some(want) if same_staff_save_intent(want, None, false, &draft));
                    if !same || held_key.read().is_empty() {
                        match erpx_client::new_intent_nonce() {
                            Some(key) => held_key.set(key),
                            None => {
                                validation.set(
                                    "A secure saving key could not be created. Try again."
                                        .to_owned(),
                                );
                                return;
                            }
                        }
                    }
                    validation.set(String::new());
                    saved_line.set(String::new());
                    intent.set(Some(StaffSaveIntent {
                        target: None,
                        revise: false,
                        save: draft,
                    }));
                    let mut next = save;
                    next.restart();
                }
            }
        })
    };
    let retry_save = {
        let locked_now = locked;
        Callback::new(move |_: ()| {
            if locked_now {
                validation.set(String::new());
                let mut next = save;
                next.restart();
            }
        })
    };
    let title_now = title.read().clone();
    let description_now = description.read().clone();
    let assignee_now = assignee.read().clone();
    let project_now = project.read().clone();
    let start_now = start_approvers.read().clone();
    let completion_now = completion_approvers.read().clone();
    let due_now = due.read().clone();
    let reason_now = reason.read().clone();
    let is_invalid = matches!(&save_error, Some(AppsError::Invalid(_)));
    let is_forbidden = matches!(&save_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    let field = |id: String,
                 label: &'static str,
                 value: String,
                 placeholder: &'static str,
                 mut signal: Signal<String>| {
        rsx! {
            div { class: "app-form-field",
                label { r#for: "{id}", "{label}" }
                input {
                    id: "{id}",
                    class: "app-input",
                    r#type: "text",
                    placeholder: "{placeholder}",
                    value: "{value}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        signal.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
        }
    };
    rsx! {
        section { class: "app-card app-compose", aria_label: "New staff task",
            h2 { class: "app-h2", "New staff task" }
            {field(format!("app-staff-{surface}-title"), "Task title", title_now, "Inspect deliveries", title)}
            div { class: "app-form-field",
                label { r#for: "app-staff-{surface}-description", "Description" }
                textarea {
                    id: "app-staff-{surface}-description",
                    class: "app-input app-area",
                    rows: "3",
                    placeholder: "What should be done",
                    value: "{description_now}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        description.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
            {field(format!("app-staff-{surface}-assignee"), "Assignee user reference", assignee_now, "Person id", assignee)}
            {field(format!("app-staff-{surface}-project"), "Project reference (optional)", project_now, "Project id", project)}
            {field(format!("app-staff-{surface}-start"), "Start approvers (comma-separated, optional)", start_now, "Person ids", start_approvers)}
            {field(format!("app-staff-{surface}-completion"), "Completion approvers (comma-separated, optional)", completion_now, "Person ids", completion_approvers)}
            {field(format!("app-staff-{surface}-due"), "Due date (ISO-8601 with offset, optional)", due_now, "2026-12-31T09:00:00+07:00", due)}
            {field(format!("app-staff-{surface}-reason"), "Reason (optional)", reason_now, "Why this task is needed", reason)}
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if !saved_now.is_empty() {
                p { class: "app-muted", role: "status", "{saved_now}" }
            }
            if let Some(error) = &save_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{STAFF_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_save.clone())}
                if is_invalid {
                    p { class: "app-muted", "The server rejected this task, so it was not saved. Correct the fields above and try again." }
                }
                if is_forbidden {
                    p { class: "app-muted", "Your current role cannot create staff tasks. Staff work needs the operations module and write permission." }
                }
            }
            if denied {
                p { class: "app-muted", "Sign in again, then try again. A denied attempt was not saved." }
            }
            button {
                class: "app-btn",
                disabled: submitting,
                onclick: move |_| do_save.call(()),
                if submitting { "Saving\u{2026}" }
                if !submitting { "Save task" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn StaffTaskList(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    queue: &'static str,
    initial_query: String,
    create_requested: bool,
) -> Element {
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    let mut shown = use_signal(|| None::<(String, Vec<StaffTask>)>);
    let mut query = use_signal(|| initial_query.clone());
    let mut queue_sel = use_signal(|| queue.to_owned());
    let mut opened = use_signal(|| None::<String>);
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let stamp_key = stamp_now.clone();
    let mut seen_rev = use_signal(move || shared_staff_revision(&stamp_now));
    let list = use_resource(move || async move {
        let p = live_port.read().clone();
        let stamp = key_stamp.read().clone();
        let got = p.list_staff_tasks(None).await;
        (stamp, got)
    });
    use_effect(move || {
        let current = shared_staff_revision(&stamp_key);
        if *seen_rev.read() == current {
            return;
        }
        seen_rev.set(current);
        let mut next = list;
        next.restart();
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        if shown.read().is_some() {
            shown.set(None);
        }
        if opened.read().is_some() {
            opened.set(None);
        }
        query.set(initial_query.clone());
        queue_sel.set(queue.to_owned());
        let mut next = list;
        next.restart();
    });
    use_effect(move || {
        let got = list.read().clone();
        match got {
            Some((stamp, Ok(tasks))) => {
                shown.set(Some((stamp, tasks)));
            }
            Some((_, Err(error))) if list_cleared(Some(&error)) => {
                if shown.read().is_some() {
                    shown.set(None);
                }
                if opened.read().is_some() {
                    opened.set(None);
                }
            }
            _ => {}
        }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let current = key_stamp.read().clone();
    let shown_now = shown.read().clone();
    let got_list = list.read().clone();
    let fresh = match &shown_now {
        Some((stamp, tasks)) if *stamp == current => Some(tasks.clone()),
        _ => match &got_list {
            Some((stamp, Ok(tasks))) if *stamp == current => Some(tasks.clone()),
            _ => None,
        },
    };
    let fail = match &got_list {
        Some((stamp, Err(error))) if *stamp == current => Some(error.clone()),
        _ => None,
    };
    let denied = list_cleared(fail.as_ref());
    let opened_now = staff_open_id(&opened.read().clone(), denied);
    let query_now = query.read().clone();
    let queue_now = queue_sel.read().clone();
    let visible = fresh
        .as_ref()
        .map(|tasks| staff_queue_hits(tasks, &query_now, &queue_now));
    let tasks_line = visible.as_ref().map_or_else(String::new, |tasks| {
        showing_line(tasks.len(), fresh.as_ref().map(Vec::len), "task", "tasks")
    });
    let create_open = staff_create_open(create_requested, port.staff_beta());
    let show_compose = !create_requested || create_open;
    rsx! {
        div { class: "app-root",
            onkeydown: move |evt| {
                if evt.key() == Key::Named(NamedKey::Escape) {
                    if opened.read().is_some() {
                        opened.set(None);
                    }
                }
            },
            style { "{CSS}" }
            {head("Staff tasks", &holding_slug)}
            if show_compose {
                {StaffTaskCompose(port.clone(), holding_slug.clone(), "list")}
            }
            if create_requested && !create_open {
                p { class: "app-muted", role: "status", "This link asked to create a task. Beta workspaces start from the queue below." }
            }
            section { class: "app-card", aria_label: "Staff tasks",
                h2 { class: "app-h2", "Staff tasks" }
                div { class: "app-form-field",
                    label { r#for: "app-staff-list-search", "Search tasks" }
                    input {
                        id: "app-staff-list-search",
                        class: "app-input",
                        r#type: "text",
                        placeholder: "Title, state or assignee",
                        value: "{query_now}",
                        oninput: move |evt| query.set(evt.value()),
                    }
                }
                div { class: "app-form-field",
                    label { r#for: "app-staff-list-queue", "Queue" }
                    select {
                        id: "app-staff-list-queue",
                        class: "app-input",
                        value: "{queue_now}",
                        onchange: move |evt| queue_sel.set(evt.value()),
                        option { value: "todo", selected: queue_now == "todo", "To do" }
                        option { value: "waiting", selected: queue_now == "waiting", "Waiting" }
                        option { value: "completed", selected: queue_now == "completed", "Completed" }
                        option { value: "all", selected: queue_now == "all", "All work" }
                    }
                }
                if let Some(tasks) = &visible {
                    if !denied {
                        p { class: "app-muted", "{tasks_line}" }
                        if tasks.is_empty() {
                            p { class: "app-muted", "No staff tasks match. Tasks you create or are assigned to appear here." }
                        }
                        div { class: "app-rows",
                            for row in staff_rows(tasks) {
                                button {
                                    key: "{row.id}",
                                    class: if opened_now.as_ref() == Some(&row.id) { "app-row app-row-active" } else { "app-row" },
                                    aria_pressed: if opened_now.as_ref() == Some(&row.id) { "true" } else { "false" },
                                    onclick: move |_| opened.set(Some(row.id.clone())),
                                    span {
                                        span { class: "app-row-title", "{row.title}" }
                                        span { class: "app-row-sub", "{row.sub}" }
                                    }
                                    span { class: "app-row-amount", "{row.meta}" }
                                }
                            }
                        }
                    }
                }
                if let Some(error) = &fail {
                    {fail_block(error, retry)}
                } else if fresh.is_none() {
                    p { class: "app-muted", role: "status", "Loading\u{2026}" }
                }
            }
            if let Some(id) = &opened_now {
                {StaffTaskRecord(port.clone(), holding_slug.clone(), id.clone())}
                div { class: "app-compose-actions",
                    button {
                        class: "app-btn app-btn-ghost",
                        onclick: move |_| opened.set(None),
                        "Close staff task"
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn StaffTaskRecord(port: Arc<dyn AppsPort>, holding_slug: String, id: String) -> Element {
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut seeded = use_signal(|| staff_record_key(&stamp_now, &id));
    let mut applied_key = use_signal(|| staff_record_key(&stamp_now, &id));
    let mut seen_key = use_signal(|| staff_record_key(&stamp_now, &id));
    let mut seen_rev = use_signal(|| shared_staff_revision(&stamp_now));
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    let current_key = staff_record_key(&current_stamp, &id);
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    if *seeded.read() != current_key {
        seeded.set(current_key.clone());
    }
    if *applied_key.read() != current_key {
        applied_key.set(current_key.clone());
    }
    let record = use_resource(move || async move {
        let p = live_port.read().clone();
        let key = seeded.read().clone();
        let want = key.1.clone();
        let got = p.get_staff_task(&want).await;
        (key, got)
    });
    let flow_record = use_resource(move || async move {
        let p = live_port.read().clone();
        let key = seeded.read().clone();
        let want = key.1.clone();
        let got = p.get_staff_task_flow(&want).await;
        (key, got)
    });
    use_effect(move || {
        let current = applied_key.read().clone();
        if *seen_key.read() == current {
            return;
        }
        seen_key.set(current.clone());
        seen_rev.set(shared_staff_revision(&current.0));
        let mut next = record;
        next.restart();
        let mut next_flow = flow_record;
        next_flow.restart();
    });
    use_effect(move || {
        let current = shared_staff_revision(&key_stamp.read().clone());
        if *seen_rev.read() == current {
            return;
        }
        seen_rev.set(current);
        let mut next = record;
        next.restart();
        let mut next_flow = flow_record;
        next_flow.restart();
    });
    let got = record.read().clone();
    let shown_key = got.as_ref().map(|(key, _)| key.clone());
    let record_now = if staff_record_current(shown_key.as_ref(), &current_key) {
        got.as_ref().map(|(_, result)| result.clone())
    } else {
        None
    };
    let flow_got = flow_record.read().clone();
    let flow_shown_key = flow_got.as_ref().map(|(key, _)| key.clone());
    let flow_now = if staff_record_current(flow_shown_key.as_ref(), &current_key) {
        flow_got.as_ref().map(|(_, result)| result.clone())
    } else {
        None
    };
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut next_flow = flow_record;
        next_flow.restart();
    });
    rsx! {
        div { class: "app-root",
            style { "{CSS}" }
            {head("Staff task", &holding_slug)}
            section { class: "app-card", aria_label: "Staff task",
                h2 { class: "app-h2", "Staff task" }
                match record_now.as_ref() {
                    None => rsx! { p { class: "app-muted", "Loading\u{2026}" } },
                    Some(Err(error)) => fail_block(error, retry),
                    Some(Ok(Some(detail))) => rsx! {
                        {match &flow_now {
                            Some(Ok(Some(flow))) if flow.record_id == detail.task.id => staff_task_next_action(flow, detail),
                            Some(Ok(_)) | Some(Err(_)) => rsx! { p { class: "app-muted", "Next action is unavailable." } },
                            _ => rsx! {},
                        }}
                        {staff_detail_fields(detail)}
                        {StaffTaskUpdateForm(port.clone(), holding_slug.clone(), detail.clone())}
                        {StaffTaskActions(port.clone(), holding_slug.clone(), detail.clone())}
                        {staff_approval_history(detail)}
                    },
                    Some(Ok(None)) => not_found("Task not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn StaffTaskUpdateForm(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    detail: StaffTaskDetail,
) -> Element {
    let editable = staff_can(&detail, "edit");
    let revisable = staff_can(&detail, "revise");
    let revise = !editable;
    let task_id = detail.task.id.clone();
    let version_now = detail.task.version;
    let init_title = detail.task.title.clone();
    let init_description = detail.task.description.clone();
    let init_assignee = detail.task.assignee_user_id.clone();
    let init_project = detail.task.project_id.clone().unwrap_or_default();
    let init_start = detail.task.start_approvers.join(", ");
    let init_completion = detail.task.completion_approvers.join(", ");
    let mut title = use_signal(move || init_title.clone());
    let mut description = use_signal(move || init_description.clone());
    let mut assignee = use_signal(move || init_assignee.clone());
    let mut project = use_signal(move || init_project.clone());
    let mut start_approvers = use_signal(move || init_start.clone());
    let mut completion_approvers = use_signal(move || init_completion.clone());
    let mut due = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<StaffSaveIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut saved_line = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    let mut seeded = use_signal(|| (detail.task.id.clone(), stamp_now.clone()));
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    if seeded.read().0 != detail.task.id || seeded.read().1 != current_stamp {
        seeded.set((detail.task.id.clone(), current_stamp.clone()));
        title.set(detail.task.title.clone());
        description.set(detail.task.description.clone());
        assignee.set(detail.task.assignee_user_id.clone());
        project.set(detail.task.project_id.clone().unwrap_or_default());
        start_approvers.set(detail.task.start_approvers.join(", "));
        completion_approvers.set(detail.task.completion_approvers.join(", "));
        due.set(String::new());
        reason.set(String::new());
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
    }
    let save = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                let target = want.target.clone().unwrap_or_default();
                let got = if want.revise {
                    p.revise_staff_task(&target, &want.save, &held).await
                } else {
                    p.update_staff_task(&target, &want.save, &held).await
                };
                got.map(Some)
            }
            None => Ok(None),
        }
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
        let mut next = save;
        next.restart();
    });
    use_effect(move || {
        let got = save.read();
        let Some(_want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(receipt))) => {
                saved_line.set(staff_saved_line(receipt));
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                bump_shared_staff_revision(&key_stamp.read().clone());
            }
            Some(Err(error)) => {
                let was = *latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    latched.set(next);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = save.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !saved_line.read().is_empty() {
                saved_line.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let got_save = save.read();
    let intent_now = intent.read().clone();
    let save_error = match ((*got_save).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let submitting = intent_now.is_some() && (*got_save).is_none();
    let locked = staff_save_locked(
        intent_now.as_ref(),
        &held_key.read(),
        save_error.as_ref(),
        *latched.read(),
    );
    let validation_now = validation.read().clone();
    let saved_now = saved_line.read().clone();
    let do_save = {
        let locked_now = locked;
        let busy_now = submitting;
        let target = task_id.clone();
        Callback::new(move |_: ()| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = save;
                next.restart();
                return;
            }
            if !staff_version_ok(version_now) {
                validation.set("This task version is no longer valid. Reload the task.".to_owned());
                return;
            }
            match staff_draft(
                &title.read(),
                &description.read(),
                &assignee.read(),
                &project.read(),
                &start_approvers.read(),
                &completion_approvers.read(),
                &due.read(),
                &reason.read(),
                revise,
            ) {
                Err(message) => validation.set(message),
                Ok(mut draft) => {
                    draft.expected_version = version_now;
                    let same = matches!(intent.read().as_ref(), Some(want) if same_staff_save_intent(want, Some(&target), revise, &draft));
                    if !same || held_key.read().is_empty() {
                        match erpx_client::new_intent_nonce() {
                            Some(key) => held_key.set(key),
                            None => {
                                validation.set(
                                    "A secure saving key could not be created. Try again."
                                        .to_owned(),
                                );
                                return;
                            }
                        }
                    }
                    validation.set(String::new());
                    saved_line.set(String::new());
                    intent.set(Some(StaffSaveIntent {
                        target: Some(target.clone()),
                        revise,
                        save: draft,
                    }));
                    let mut next = save;
                    next.restart();
                }
            }
        })
    };
    let retry_save = {
        let locked_now = locked;
        Callback::new(move |_: ()| {
            if locked_now {
                validation.set(String::new());
                let mut next = save;
                next.restart();
            }
        })
    };
    let title_now = title.read().clone();
    let description_now = description.read().clone();
    let assignee_now = assignee.read().clone();
    let project_now = project.read().clone();
    let start_now = start_approvers.read().clone();
    let completion_now = completion_approvers.read().clone();
    let due_now = due.read().clone();
    let reason_now = reason.read().clone();
    let due_hint = match detail.task.due_at {
        Some(due_at) => format!("Current due value is {due_at}. Leave blank only when no due date is needed."),
        None => "No due date is set yet.".to_owned(),
    };
    let is_invalid = matches!(&save_error, Some(AppsError::Invalid(_)));
    let is_forbidden = matches!(&save_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    let field = |id: String,
                 label: &'static str,
                 value: String,
                 placeholder: &'static str,
                 mut signal: Signal<String>| {
        rsx! {
            div { class: "app-form-field",
                label { r#for: "{id}", "{label}" }
                input {
                    id: "{id}",
                    class: "app-input",
                    r#type: "text",
                    placeholder: "{placeholder}",
                    value: "{value}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        signal.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
        }
    };
    rsx! {
        if editable || revisable {
        section { class: "app-card app-compose", aria_label: "Update staff task",
            h2 { class: "app-h2", if revise { "Revise task" } else { "Edit task" } }
            p { class: "app-muted", "{due_hint}" }
            {field("app-staff-update-title".to_owned(), "Task title", title_now, "Inspect deliveries", title)}
            div { class: "app-form-field",
                label { r#for: "app-staff-update-description", "Description" }
                textarea {
                    id: "app-staff-update-description",
                    class: "app-input app-area",
                    rows: "3",
                    placeholder: "What should be done",
                    value: "{description_now}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        description.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
            {field("app-staff-update-assignee".to_owned(), "Assignee user reference", assignee_now, "Person id", assignee)}
            {field("app-staff-update-project".to_owned(), "Project reference (optional)", project_now, "Project id", project)}
            {field("app-staff-update-start".to_owned(), "Start approvers (comma-separated, optional)", start_now, "Person ids", start_approvers)}
            {field("app-staff-update-completion".to_owned(), "Completion approvers (comma-separated, optional)", completion_now, "Person ids", completion_approvers)}
            {field("app-staff-update-due".to_owned(), "Due date (ISO-8601 with offset, optional)", due_now, "2026-12-31T09:00:00+07:00", due)}
            {field("app-staff-update-reason".to_owned(), if revise { "Revision reason" } else { "Reason (optional)" }, reason_now, "Why this change is needed", reason)}
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if !saved_now.is_empty() {
                p { class: "app-muted", role: "status", "{saved_now}" }
            }
            if let Some(error) = &save_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{STAFF_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_save.clone())}
                if is_invalid {
                    p { class: "app-muted", "The server rejected this change, so the task was not updated. Correct the fields above and try again." }
                }
                if is_forbidden {
                    p { class: "app-muted", "Your current role cannot change this task. Only the creator or project owner manages task configuration." }
                }
            }
            button {
                class: "app-btn",
                disabled: submitting,
                onclick: move |_| do_save.call(()),
                if submitting { "Saving\u{2026}" }
                if !submitting {
                    if revise { "Save revision" } else { "Save changes" }
                }
            }
        }
        }
    }
}

#[allow(non_snake_case)]
pub fn StaffTaskActions(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    detail: StaffTaskDetail,
) -> Element {
    let task_id = detail.task.id.clone();
    let version_now = detail.task.version;
    let permitted = detail.permitted_actions.clone();
    let can_delegate = staff_can(&detail, "delegate");
    let has_delegation = detail.delegation_id.is_some();
    let mut note = use_signal(String::new);
    let mut intent = use_signal(|| None::<StaffActionIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut saved_line = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let mut picked_file = use_signal(|| None::<dioxus::html::FileData>);
    let mut upload_file = use_signal(|| None::<UploadFile>);
    let mut pick_error = use_signal(String::new);
    let mut upload_intent = use_signal(|| None::<StaffEvidenceUpload>);
    let mut upload_signature = use_signal(String::new);
    let mut evidence_set_key = use_signal(String::new);
    let mut evidence_reserve_key = use_signal(String::new);
    let mut completed_evidence = use_signal(|| None::<TaskEvidenceReceipt>);
    let mut chosen_evidence = use_signal(|| None::<String>);
    let mut evidence_version = use_signal(|| version_now);
    let mut evidence_state = use_signal(|| detail.task.state.clone());
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    if *evidence_version.read() != version_now {
        evidence_version.set(version_now);
        picked_file.set(None);
        upload_file.set(None);
        pick_error.set(String::new());
        upload_intent.set(None);
        upload_signature.set(String::new());
        evidence_set_key.set(String::new());
        evidence_reserve_key.set(String::new());
        completed_evidence.set(None);
        chosen_evidence.set(None);
    }
    if evidence_state.read().as_str() != detail.task.state.as_str() {
        evidence_state.set(detail.task.state.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let apply = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                p.transition_staff_task(
                    &want.id,
                    &want.action,
                    want.expected_version,
                    &want.note,
                    want.evidence_set_id.as_deref(),
                    &held,
                )
                .await
                .map(Some)
            }
            None => Ok(None),
        }
    });
    let evidence_task_id = task_id.clone();
    let evidence_task = evidence_task_id.clone();
    let evidence = use_resource(move || {
        let wanted = evidence_task.clone();
        async move {
            let p = live_port.read().clone();
            let version = *evidence_version.read();
            p.list_task_evidence_sets(&wanted, version).await
        }
    });
    let upload = use_resource(move || async move {
        let p = live_port.read().clone();
        match upload_intent.read().clone() {
            Some(want) => {
                let set_key = evidence_set_key.read().clone();
                let reserve_key = evidence_reserve_key.read().clone();
                let set_id = if want.set_id.is_empty() {
                    p.create_task_evidence_set(
                        &want.task_id,
                        &want.task_state,
                        want.expected_version,
                        &set_key,
                    )
                    .await?
                    .id
                } else {
                    want.set_id.clone()
                };
                let reserved = p
                    .reserve_task_evidence_file(
                        &set_id,
                        &want.filename,
                        &want.media_type,
                        want.bytes.len() as i64,
                        &reserve_key,
                    )
                    .await?;
                let input = TaskEvidenceUpload {
                    set_id,
                    upload_id: reserved.upload_id,
                    link_id: reserved.link_id,
                    media_type: want.media_type.clone(),
                    bytes: (*want.bytes).clone(),
                };
                p.complete_task_evidence_upload(&input).await.map(Some)
            }
            None => Ok(None),
        }
    });
    let picked_read = use_resource(move || {
        let picked = picked_file;
        async move {
            match picked.read().clone() {
                Some(data) => {
                    let name = data.name();
                    let size = data.size();
                    match staff_evidence_media(&name, data.content_type().as_deref()) {
                        Some(media_type)
                            if (1..=(TASK_EVIDENCE_MAX_BYTES as u64)).contains(&size) =>
                        {
                            match data.read_bytes().await {
                                Ok(bytes) => Ok(Some(UploadFile {
                                    name,
                                    media_type,
                                    bytes: Arc::new(bytes.to_vec()),
                                })),
                                Err(_) => {
                                    Err("The selected file could not be read.".to_owned())
                                }
                            }
                        }
                        _ => Err(
                            "Select a JPEG, PNG, WebP, HEIC, HEIF, PDF, or CSV file up to 10 MB."
                                .to_owned(),
                        ),
                    }
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || match &*picked_read.read() {
        Some(Ok(Some(file))) => {
            if upload_file.read().as_ref() != Some(file) {
                let mut current = upload_file;
                current.set(Some(file.clone()));
            }
            if !pick_error.read().is_empty() {
                pick_error.set(String::new());
            }
            let version_at_pick = *evidence_version.read();
            let signature = format!(
                "{}:{}:{}:{}:{}",
                evidence_task_id,
                version_at_pick,
                file.name,
                file.bytes.len(),
                file.media_type
            );
            if upload_signature.read().as_str() != signature.as_str() {
                match (
                    erpx_client::new_intent_nonce(),
                    erpx_client::new_intent_nonce(),
                ) {
                    (Some(set_key), Some(reserve_key)) => {
                        upload_signature.set(signature);
                        evidence_set_key.set(set_key);
                        evidence_reserve_key.set(reserve_key);
                        completed_evidence.set(None);
                        chosen_evidence.set(None);
                        upload_intent.set(Some(StaffEvidenceUpload {
                            task_id: evidence_task_id.clone(),
                            task_state: evidence_state.read().clone(),
                            expected_version: version_at_pick,
                            set_id: String::new(),
                            filename: file.name.clone(),
                            media_type: file.media_type.clone(),
                            bytes: file.bytes.clone(),
                        }));
                        let mut next = upload;
                        next.restart();
                    }
                    _ => pick_error.set(
                        "A secure saving key could not be created. Try again.".to_owned(),
                    ),
                }
            }
        }
        Some(Err(message)) => {
            if pick_error.read().as_str() != message.as_str() {
                pick_error.set(message.clone());
            }
        }
        _ => {}
    });
    use_effect(move || {
        let got = upload.read();
        match (*got).as_ref() {
            Some(Ok(Some(receipt))) => {
                completed_evidence.set(Some(receipt.clone()));
                upload_intent.set(None);
                evidence_set_key.set(String::new());
                evidence_reserve_key.set(String::new());
                let mut next = evidence;
                next.restart();
            }
            _ => {}
        }
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
        picked_file.set(None);
        upload_file.set(None);
        pick_error.set(String::new());
        upload_intent.set(None);
        upload_signature.set(String::new());
        evidence_set_key.set(String::new());
        evidence_reserve_key.set(String::new());
        completed_evidence.set(None);
        chosen_evidence.set(None);
        let mut next = apply;
        next.restart();
        let mut next_evidence = evidence;
        next_evidence.restart();
        let mut next_upload = upload;
        next_upload.restart();
    });
    use_effect(move || {
        let got = apply.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(receipt))) => {
                saved_line.set(staff_action_line(&want.action, receipt));
                note.set(String::new());
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                completed_evidence.set(None);
                chosen_evidence.set(None);
                upload_intent.set(None);
                upload_signature.set(String::new());
                evidence_set_key.set(String::new());
                evidence_reserve_key.set(String::new());
                let mut next_evidence = evidence;
                next_evidence.restart();
                bump_shared_staff_revision(&key_stamp.read().clone());
            }
            Some(Err(error)) => {
                let was = *latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    latched.set(next);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = apply.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !saved_line.read().is_empty() {
                saved_line.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let got_apply = apply.read();
    let intent_now = intent.read().clone();
    let apply_error = match ((*got_apply).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let submitting = intent_now.is_some() && (*got_apply).is_none();
    let locked = staff_action_locked(
        intent_now.as_ref(),
        &held_key.read(),
        apply_error.as_ref(),
        *latched.read(),
    );
    let validation_now = validation.read().clone();
    let saved_now = saved_line.read().clone();
    let note_now = note.read().clone();
    let do_action = {
        let locked_now = locked;
        let busy_now = submitting;
        let target = task_id.clone();
        let allowed = permitted.clone();
        Callback::new(move |action: String| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = apply;
                next.restart();
                return;
            }
            if !allowed.iter().any(|seen| seen == &action) {
                validation.set(
                    "Your role cannot run this action on this task.".to_owned(),
                );
                return;
            }
            if !staff_version_ok(version_now) {
                validation.set("This task version is no longer valid. Reload the task.".to_owned());
                return;
            }
            match staff_transition_note(&note.read()) {
                Err(message) => validation.set(message),
                Ok(note_text) => {
                    if upload_intent.read().is_some() {
                        validation.set(
                            "Finish the evidence upload, or retry it, before changing the task."
                                .to_owned(),
                        );
                        return;
                    }
                    let evidence_rows = match &*evidence.read() {
                        Some(Ok(page)) => page.clone(),
                        _ => Vec::new(),
                    };
                    let bindable_now = staff_evidence_options(&evidence_rows);
                    let evidence_set_id = if staff_evidence_binds(&action) {
                        match completed_evidence.read().clone() {
                            Some(done)
                                if bindable_now.iter().any(|set| set.id == done.set_id) =>
                            {
                                Some(done.set_id.clone())
                            }
                            Some(done)
                                if evidence_rows
                                    .iter()
                                    .find(|set| set.id == done.set_id)
                                    .is_some_and(staff_evidence_set_blocked) =>
                            {
                                let failed = evidence_rows
                                    .iter()
                                    .find(|set| set.id == done.set_id)
                                    .is_some_and(staff_evidence_set_failed);
                                validation.set(
                                    if failed {
                                        "The evidence scan failed. Check the scan status again, or upload a replacement file, before changing the task."
                                    } else {
                                        "Wait for every uploaded file to pass its security scan before changing the task."
                                    }
                                    .to_owned(),
                                );
                                return;
                            }
                            Some(_) => None,
                            None => chosen_evidence
                                .read()
                                .clone()
                                .filter(|id| bindable_now.iter().any(|set| &set.id == id)),
                        }
                    } else {
                        None
                    };
                    let same = matches!(intent.read().as_ref(), Some(want) if same_staff_action_intent(want, &target, &action, version_now, &note_text, evidence_set_id.as_deref()));
                    if !same || held_key.read().is_empty() {
                        match erpx_client::new_intent_nonce() {
                            Some(key) => held_key.set(key),
                            None => {
                                validation.set(
                                    "A secure saving key could not be created. Try again."
                                        .to_owned(),
                                );
                                return;
                            }
                        }
                    }
                    validation.set(String::new());
                    saved_line.set(String::new());
                    intent.set(Some(StaffActionIntent {
                        id: target.clone(),
                        action: action.clone(),
                        expected_version: version_now,
                        note: note_text,
                        evidence_set_id,
                    }));
                    let mut next = apply;
                    next.restart();
                }
            }
        })
    };
    let retry_action = {
        let locked_now = locked;
        Callback::new(move |_: ()| {
            if locked_now {
                validation.set(String::new());
                let mut next = apply;
                next.restart();
            }
        })
    };
    let retry_evidence = Callback::new(move |_: ()| {
        let mut next = evidence;
        next.restart();
    });
    let retry_upload = Callback::new(move |_: ()| {
        let mut next = upload;
        next.restart();
    });
    let any_transition = STAFF_TRANSITIONS
        .iter()
        .any(|action| permitted.iter().any(|seen| seen == action));
    let evidence_rows = match &*evidence.read() {
        Some(Ok(page)) => page.clone(),
        _ => Vec::new(),
    };
    let evidence_error = match (*evidence.read()).as_ref() {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let bindable_sets = staff_evidence_options(&evidence_rows);
    let evidence_pending_now = staff_evidence_pending(&evidence_rows);
    let evidence_failed_now = evidence_rows.iter().any(staff_evidence_set_failed);
    let evidence_rejected_now = evidence_rows.iter().any(staff_evidence_set_rejected);
    let completed_now = completed_evidence.read().clone();
    let completed_set_now = completed_now.as_ref().and_then(|done| {
        evidence_rows.iter().find(|set| set.id == done.set_id)
    });
    let completed_failed_now = completed_set_now.is_some_and(staff_evidence_set_failed);
    let completed_rejected_now = completed_set_now.is_some_and(staff_evidence_set_rejected);
    let scan_check = retry_evidence.clone();
    let scan_check_key = "staff-evidence-scan-check";
    let effective_evidence = match &completed_now {
        Some(done) if bindable_sets.iter().any(|set| set.id == done.set_id) => {
            Some(done.set_id.clone())
        }
        _ => chosen_evidence
            .read()
            .clone()
            .filter(|id| bindable_sets.iter().any(|set| &set.id == id)),
    };
    let upload_intent_now = upload_intent.read().clone();
    let upload_error = match ((*upload.read()).as_ref(), &upload_intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let upload_file_now = upload_file.read().clone();
    let pick_error_now = pick_error.read().clone();
    let show_evidence = permitted.iter().any(|action| staff_evidence_binds(action));
    let is_invalid = matches!(&apply_error, Some(AppsError::Invalid(_)));
    let is_forbidden = matches!(&apply_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    rsx! {
        div {
            if any_transition {
                div { class: "app-form-field",
                    label { r#for: "app-staff-action-note", "Note (optional)" }
                    textarea {
                        id: "app-staff-action-note",
                        class: "app-input app-area",
                        rows: "2",
                        placeholder: "Progress or decision note",
                        value: "{note_now}",
                        disabled: submitting || locked,
                        oninput: move |evt| {
                            if submitting || locked {
                                return;
                            }
                            note.set(evt.value());
                            held_key.set(String::new());
                            saved_line.set(String::new());
                        },
                    }
                }
            }
            if show_evidence {
                div { class: "app-form-field",
                    label { r#for: "app-staff-evidence-file", "Task evidence (optional)" }
                    input {
                        id: "app-staff-evidence-file",
                        class: "app-input",
                        r#type: "file",
                        accept: ".jpg,.jpeg,.png,.webp,.heic,.heif,.pdf,.csv",
                        disabled: submitting || locked || upload_intent_now.is_some(),
                        onchange: move |event| {
                            if submitting || locked || upload_intent.read().is_some() {
                                return;
                            }
                            if let Some(data) = event.files().into_iter().next() {
                                picked_file.set(Some(data));
                                held_key.set(String::new());
                                intent.set(None);
                            }
                        },
                    }
                    if let Some(file) = &upload_file_now {
                        p { class: "app-muted", "{file.name} · {file.bytes.len()} bytes" }
                    }
                    if !pick_error_now.is_empty() {
                        p { class: "app-error", role: "alert", "{pick_error_now}" }
                    }
                    if upload_intent_now.is_some() {
                        p { class: "app-muted", role: "status", "Uploading evidence…" }
                    }
                    if let Some(error) = &upload_error {
                        {fail_block(error, retry_upload.clone())}
                    }
                    if let Some(done) = &completed_now {
                        if bindable_sets.iter().any(|set| set.id == done.set_id) {
                            p { class: "app-muted", role: "status", "Evidence uploaded and ready to attach." }
                        } else if completed_failed_now {
                            p { class: "app-muted", role: "status", "Evidence uploaded. Its security scan failed; check again or upload a replacement file." }
                        } else if completed_rejected_now {
                            p { class: "app-muted", role: "status", "Evidence uploaded. The security scan rejected this file; upload a replacement file to attach evidence." }
                        } else {
                            p { class: "app-muted", role: "status", "Evidence uploaded. Waiting for its security scan." }
                        }
                    }
                    if let Some(error) = &evidence_error {
                        {fail_block(error, retry_evidence.clone())}
                    }
                    if !bindable_sets.is_empty() {
                        div { class: "app-compose-actions", role: "group", aria_label: "Task evidence",
                            button {
                                key: "staff-evidence-none",
                                class: if effective_evidence.is_none() { "app-btn" } else { "app-btn app-btn-ghost" },
                                disabled: submitting || locked,
                                onclick: move |_| {
                                    if submitting || locked {
                                        return;
                                    }
                                    chosen_evidence.set(None);
                                    held_key.set(String::new());
                                    intent.set(None);
                                },
                                "No evidence"
                            }
                            for set in bindable_sets.clone() {
                                button {
                                    key: "staff-evidence-{set.id}",
                                    class: if effective_evidence.as_deref() == Some(set.id.as_str()) { "app-btn" } else { "app-btn app-btn-ghost" },
                                    disabled: submitting || locked,
                                    onclick: move |_| {
                                        if submitting || locked {
                                            return;
                                        }
                                        chosen_evidence.set(Some(set.id.clone()));
                                        held_key.set(String::new());
                                        intent.set(None);
                                    },
                                    "{set.id} · {staff_evidence_ready_count(&set)} ready"
                                }
                            }
                        }
                    }
                    if evidence_failed_now {
                        p { class: "app-muted", role: "status", "An evidence security scan failed. Check the scan status again, or upload a replacement file." }
                    } else if evidence_pending_now {
                        p { class: "app-muted", role: "status", "Evidence files are waiting for their security scan." }
                    }
                    if evidence_rejected_now {
                        p { class: "app-muted", role: "status", "A security scan rejected an evidence file. Upload a replacement file to attach evidence." }
                    }
                    if (evidence_pending_now || evidence_failed_now) && upload_intent_now.is_none() {
                        button {
                            key: "{scan_check_key}",
                            class: "app-btn app-btn-ghost",
                            disabled: submitting || locked,
                            onclick: move |_| {
                                if submitting || locked {
                                    return;
                                }
                                scan_check.call(());
                            },
                            "Check scan status"
                        }
                    }
                }
            }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if !saved_now.is_empty() {
                p { class: "app-muted", role: "status", "{saved_now}" }
            }
            if let Some(error) = &apply_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{STAFF_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_action.clone())}
                if is_invalid {
                    p { class: "app-muted", "The server rejected this action, so the task did not change. Review the task and try again." }
                }
                if is_forbidden {
                    p { class: "app-muted", "Your current role cannot run this action on this task." }
                }
            }
            div { class: "app-compose-actions",
                for action in STAFF_TRANSITIONS {
                    if permitted.iter().any(|seen| seen.as_str() == action) {
                        button {
                            key: "{action}",
                            class: "app-btn",
                            disabled: submitting || locked,
                            onclick: move |_| do_action.call(action.to_owned()),
                            "{staff_action_label(action)}"
                        }
                    }
                }
            }
            if !any_transition && !can_delegate && !has_delegation {
                p { class: "app-muted", "No actions are available for your role on this task." }
            }
            {StaffTaskDelegateForm(port.clone(), holding_slug.clone(), detail.clone())}
            {StaffTaskRevokeForm(port.clone(), holding_slug.clone(), detail.clone())}
        }
    }
}

#[allow(non_snake_case)]
pub fn StaffTaskDelegateForm(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    detail: StaffTaskDetail,
) -> Element {
    let can_delegate = staff_can(&detail, "delegate");
    let task_id = detail.task.id.clone();
    let version_now = detail.task.version;
    let mut delegate = use_signal(String::new);
    let mut expires = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<StaffDelegateIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut saved_line = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let apply = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                p.delegate_staff_task(
                    &want.id,
                    &want.delegate_user_id,
                    &want.expires_at,
                    want.expected_version,
                    &want.reason,
                    &held,
                )
                .await
                .map(Some)
            }
            None => Ok(None),
        }
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
        let mut next = apply;
        next.restart();
    });
    use_effect(move || {
        let got = apply.read();
        let Some(_want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(receipt))) => {
                saved_line.set(format!(
                    "Delegated. Task is now {}.",
                    staff_state_label(&receipt.state)
                ));
                delegate.set(String::new());
                expires.set(String::new());
                reason.set(String::new());
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                bump_shared_staff_revision(&key_stamp.read().clone());
            }
            Some(Err(error)) => {
                let was = *latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    latched.set(next);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = apply.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !saved_line.read().is_empty() {
                saved_line.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let got_apply = apply.read();
    let intent_now = intent.read().clone();
    let apply_error = match ((*got_apply).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let submitting = intent_now.is_some() && (*got_apply).is_none();
    let locked = staff_delegate_locked(
        intent_now.as_ref(),
        &held_key.read(),
        apply_error.as_ref(),
        *latched.read(),
    );
    let validation_now = validation.read().clone();
    let saved_now = saved_line.read().clone();
    let delegate_now = delegate.read().clone();
    let expires_now = expires.read().clone();
    let reason_now = reason.read().clone();
    let do_apply = {
        let locked_now = locked;
        let busy_now = submitting;
        let target = task_id.clone();
        Callback::new(move |_: ()| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = apply;
                next.restart();
                return;
            }
            if !staff_version_ok(version_now) {
                validation.set("This task version is no longer valid. Reload the task.".to_owned());
                return;
            }
            match staff_delegate_draft(&delegate.read(), &expires.read(), &reason.read()) {
                Err(message) => validation.set(message),
                Ok((delegate_text, expires_text, reason_text)) => {
                    let same = matches!(intent.read().as_ref(), Some(want) if same_staff_delegate_intent(want, &target, &delegate_text, &expires_text, version_now, &reason_text));
                    if !same || held_key.read().is_empty() {
                        match erpx_client::new_intent_nonce() {
                            Some(key) => held_key.set(key),
                            None => {
                                validation.set(
                                    "A secure saving key could not be created. Try again."
                                        .to_owned(),
                                );
                                return;
                            }
                        }
                    }
                    validation.set(String::new());
                    saved_line.set(String::new());
                    intent.set(Some(StaffDelegateIntent {
                        id: target.clone(),
                        delegate_user_id: delegate_text,
                        expires_at: expires_text,
                        expected_version: version_now,
                        reason: reason_text,
                    }));
                    let mut next = apply;
                    next.restart();
                }
            }
        })
    };
    let retry_apply = {
        let locked_now = locked;
        Callback::new(move |_: ()| {
            if locked_now {
                validation.set(String::new());
                let mut next = apply;
                next.restart();
            }
        })
    };
    let is_invalid = matches!(&apply_error, Some(AppsError::Invalid(_)));
    let is_forbidden = matches!(&apply_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    let field = |id: String,
                 label: &'static str,
                 value: String,
                 placeholder: &'static str,
                 mut signal: Signal<String>| {
        rsx! {
            div { class: "app-form-field",
                label { r#for: "{id}", "{label}" }
                input {
                    id: "{id}",
                    class: "app-input",
                    r#type: "text",
                    placeholder: "{placeholder}",
                    value: "{value}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        signal.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
        }
    };
    rsx! {
        if can_delegate {
        section { class: "app-card app-compose", aria_label: "Delegate staff task",
            h2 { class: "app-h2", "Delegate task" }
            {field("app-staff-delegate-user".to_owned(), "Delegate user reference", delegate_now, "Person id", delegate)}
            {field("app-staff-delegate-expires".to_owned(), "Expiry (ISO-8601 with offset)", expires_now, "2026-12-31T09:00:00+07:00", expires)}
            {field("app-staff-delegate-reason".to_owned(), "Reason", reason_now, "Why delegate this task", reason)}
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if !saved_now.is_empty() {
                p { class: "app-muted", role: "status", "{saved_now}" }
            }
            if let Some(error) = &apply_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{STAFF_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_apply.clone())}
                if is_invalid {
                    p { class: "app-muted", "The server rejected this delegation, so the task did not change. Review the fields and try again." }
                }
                if is_forbidden {
                    p { class: "app-muted", "Your current role cannot delegate this task. Only the creator or project owner can delegate." }
                }
            }
            button {
                class: "app-btn",
                disabled: submitting,
                onclick: move |_| do_apply.call(()),
                if submitting { "Saving\u{2026}" }
                if !submitting { "Delegate task" }
            }
        }
        }
    }
}

#[allow(non_snake_case)]
pub fn StaffTaskRevokeForm(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    detail: StaffTaskDetail,
) -> Element {
    let has_delegation = detail.delegation_id.is_some();
    let task_id = detail.task.id.clone();
    let version_now = detail.task.version;
    let delegation_id = detail.delegation_id.clone().unwrap_or_default();
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<StaffRevokeIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut saved_line = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let apply = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                p.revoke_staff_delegation(
                    &want.id,
                    &want.delegation_id,
                    want.expected_version,
                    &want.reason,
                    &held,
                )
                .await
                .map(Some)
            }
            None => Ok(None),
        }
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
        let mut next = apply;
        next.restart();
    });
    use_effect(move || {
        let got = apply.read();
        let Some(_want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(receipt))) => {
                saved_line.set(format!(
                    "Delegation revoked. Task is now {}.",
                    staff_state_label(&receipt.state)
                ));
                reason.set(String::new());
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                bump_shared_staff_revision(&key_stamp.read().clone());
            }
            Some(Err(error)) => {
                let was = *latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    latched.set(next);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = apply.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !saved_line.read().is_empty() {
                saved_line.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let got_apply = apply.read();
    let intent_now = intent.read().clone();
    let apply_error = match ((*got_apply).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let submitting = intent_now.is_some() && (*got_apply).is_none();
    let locked = staff_revoke_locked(
        intent_now.as_ref(),
        &held_key.read(),
        apply_error.as_ref(),
        *latched.read(),
    );
    let validation_now = validation.read().clone();
    let saved_now = saved_line.read().clone();
    let reason_now = reason.read().clone();
    let do_apply = {
        let locked_now = locked;
        let busy_now = submitting;
        let target = task_id.clone();
        let delegation = delegation_id.clone();
        Callback::new(move |_: ()| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = apply;
                next.restart();
                return;
            }
            if delegation.is_empty() {
                validation.set("This task has no active delegation to revoke.".to_owned());
                return;
            }
            if !staff_version_ok(version_now) {
                validation.set("This task version is no longer valid. Reload the task.".to_owned());
                return;
            }
            match staff_revoke_reason(&reason.read()) {
                Err(message) => validation.set(message),
                Ok(reason_text) => {
                    let same = matches!(intent.read().as_ref(), Some(want) if same_staff_revoke_intent(want, &target, &delegation, version_now, &reason_text));
                    if !same || held_key.read().is_empty() {
                        match erpx_client::new_intent_nonce() {
                            Some(key) => held_key.set(key),
                            None => {
                                validation.set(
                                    "A secure saving key could not be created. Try again."
                                        .to_owned(),
                                );
                                return;
                            }
                        }
                    }
                    validation.set(String::new());
                    saved_line.set(String::new());
                    intent.set(Some(StaffRevokeIntent {
                        id: target.clone(),
                        delegation_id: delegation.clone(),
                        expected_version: version_now,
                        reason: reason_text,
                    }));
                    let mut next = apply;
                    next.restart();
                }
            }
        })
    };
    let retry_apply = {
        let locked_now = locked;
        Callback::new(move |_: ()| {
            if locked_now {
                validation.set(String::new());
                let mut next = apply;
                next.restart();
            }
        })
    };
    let is_invalid = matches!(&apply_error, Some(AppsError::Invalid(_)));
    let is_forbidden = matches!(&apply_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    rsx! {
        if has_delegation {
        section { class: "app-card app-compose", aria_label: "Revoke delegation",
            h2 { class: "app-h2", "Revoke delegation" }
            div { class: "app-form-field",
                label { r#for: "app-staff-revoke-reason", "Reason" }
                input {
                    id: "app-staff-revoke-reason",
                    class: "app-input",
                    r#type: "text",
                    placeholder: "Why revoke this delegation",
                    value: "{reason_now}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        reason.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if !saved_now.is_empty() {
                p { class: "app-muted", role: "status", "{saved_now}" }
            }
            if let Some(error) = &apply_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{STAFF_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_apply.clone())}
                if is_invalid {
                    p { class: "app-muted", "The server rejected this revocation, so the delegation did not change. Review the task and try again." }
                }
                if is_forbidden {
                    p { class: "app-muted", "Your current role cannot revoke this delegation." }
                }
            }
            button {
                class: "app-btn app-btn-ghost",
                disabled: submitting,
                onclick: move |_| do_apply.call(()),
                if submitting { "Saving\u{2026}" }
                if !submitting { "Revoke delegation" }
            }
        }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::{HttpAppsPort, TaskEvidenceLink};
    use erpx_client::{Transport, TransportResponse};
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

    struct Stub {
        calls: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        replies: Arc<Mutex<VecDeque<TransportResponse>>>,
    }

    impl Stub {
        fn new(replies: Vec<TransportResponse>) -> Self {
            Self {
                calls: Arc::new(Mutex::new(Vec::new())),
                replies: Arc::new(Mutex::new(replies.into_iter().collect())),
            }
        }

        fn next(
            &self,
            method: &str,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls.lock().expect("calls lock").push((
                method.to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            self.replies
                .lock()
                .expect("replies lock")
                .pop_front()
                .ok_or_else(|| "no stub reply".to_owned())
        }
    }

    impl Transport for Stub {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.next("GET", url, headers, "")
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.next("POST", url, headers, body)
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.next("PATCH", url, headers, body)
        }
    }

    fn reply(status: u16, body: &str) -> TransportResponse {
        TransportResponse {
            status,
            body: body.to_owned(),
        }
    }

    fn task(state: &str) -> StaffTask {
        StaffTask {
            id: "task-1".to_owned(),
            title: "Inspect deliveries".to_owned(),
            description: "Check the dock".to_owned(),
            creator_user_id: "creator".to_owned(),
            assignee_user_id: "assignee".to_owned(),
            state: state.to_owned(),
            project_id: Some("proj-1".to_owned()),
            due_at: Some(1_790_000_000_000),
            source_post_id: None,
            blocked_reason: None,
            revision: 1,
            version: 3,
            start_approvers: Vec::new(),
            completion_approvers: Vec::new(),
            active_delegation_id: None,
            created_at: 1_700_000_000_000,
            updated_at: 1_700_000_100_000,
        }
    }

    fn detail(actions: &[&str]) -> StaffTaskDetail {
        StaffTaskDetail {
            task: task("ready"),
            permitted_actions: actions.iter().map(|action| action.to_string()).collect(),
            blocked_reason: None,
            can_decide: false,
            delegation_id: None,
            delegate_user_id: None,
            approval_state: "not_required".to_owned(),
            approval_phase: None,
            approval_blocked_reason: None,
            approval_steps: Vec::new(),
        }
    }

    fn task_row(state: &str) -> String {
        format!(
            r#"{{"id":"task-1","company_id":"company","title":"Inspect deliveries","description":"Check the dock","creator_user_id":"creator","assignee_user_id":"assignee","due_at":1790000000000,"project_id":"proj-1","state":"{state}","revision":1,"version":3,"start_approvers_json":"[]","completion_approvers_json":"[\"approver\"]","created_at":1700000000000,"updated_at":1700000100000}}"#
        )
    }

    #[test]
    fn draft_rules_mirror_server_validation() {
        assert!(staff_draft("x", "", "assignee", "", "", "", "", "", false).is_err());
        assert!(
            staff_draft("Valid title", "", "assignee", "", "approver", "", "", "", false)
                .is_err()
        );
        assert!(
            staff_draft("Valid title", "", "assignee", "", "approver", "", "", "", true)
                .is_err()
        );
        let save = staff_draft(
            "Valid title",
            "Notes",
            "assignee",
            "",
            "approver",
            "",
            "2026-12-31T09:00:00+07:00",
            "needs review",
            true,
        )
        .expect("valid draft");
        assert_eq!(save.assignee_user_id, "assignee");
        assert_eq!(save.start_approvers, vec!["approver".to_owned()]);
        assert_eq!(save.project_id, None);
        let plain = staff_draft("Valid title", "", "assignee", "", "", "", "", "", false)
            .expect("ordinary draft");
        assert_eq!(plain.due_at, None);
    }

    #[test]
    fn delegate_and_revoke_drafts_validate() {
        assert!(staff_delegate_draft("", "2026-12-31T09:00:00Z", "because").is_err());
        assert!(staff_delegate_draft("user", "2026-12-31", "because").is_err());
        assert!(staff_delegate_draft("user", "2026-12-31T09:00:00Z", "no").is_err());
        assert_eq!(
            staff_delegate_draft(" user ", "2026-12-31T09:00:00Z", " because ")
                .expect("valid delegate"),
            (
                "user".to_owned(),
                "2026-12-31T09:00:00Z".to_owned(),
                "because".to_owned()
            )
        );
        assert!(staff_revoke_reason("no").is_err());
        assert_eq!(staff_revoke_reason(" done ").expect("reason"), "done");
        assert!(staff_transition_note("ok").is_ok());
    }

    #[test]
    fn rows_hits_and_can_follow_server_actions() {
        let ready = detail(&["start", "complete"]);
        assert!(staff_can(&ready, "start"));
        assert!(!staff_can(&ready, "cancel"));
        let tasks = vec![task("ready"), task("draft")];
        assert_eq!(staff_hits(&tasks, "").len(), 2);
        assert_eq!(staff_hits(&tasks, "DRAFT").len(), 1);
        assert_eq!(staff_rows(&tasks)[0].meta, "Ready");
        assert_eq!(staff_due_text(&tasks[0]), "Due 1790000000000");
        assert_eq!(staff_state_label("in_progress"), "In progress");
        assert_eq!(staff_state_label("unknown"), "Task");
    }

    #[test]
    fn queue_filters_states_and_beta_gate_blocks_link_create() {
        assert_eq!(staff_queue_of("draft"), "todo");
        assert_eq!(staff_queue_of("ready"), "todo");
        assert_eq!(staff_queue_of("in_progress"), "todo");
        assert_eq!(staff_queue_of("rework"), "todo");
        assert_eq!(staff_queue_of("start_approval"), "waiting");
        assert_eq!(staff_queue_of("completion_approval"), "waiting");
        assert_eq!(staff_queue_of("completed"), "completed");
        assert_eq!(staff_queue_of("cancelled"), "completed");
        assert!(staff_in_queue("ready", "all"));
        assert!(!staff_in_queue("ready", "waiting"));
        assert!(!staff_in_queue("ready", "bogus"));
        let tasks = vec![
            task("draft"),
            task("ready"),
            task("in_progress"),
            task("rework"),
            task("start_approval"),
            task("completion_approval"),
            task("completed"),
            task("cancelled"),
        ];
        assert_eq!(staff_queue_hits(&tasks, "", "todo").len(), 4);
        assert_eq!(staff_queue_hits(&tasks, "", "waiting").len(), 2);
        assert_eq!(staff_queue_hits(&tasks, "", "completed").len(), 2);
        assert_eq!(staff_queue_hits(&tasks, "", "all").len(), 8);
        assert_eq!(staff_queue_hits(&tasks, "inspect", "todo").len(), 4);
        assert_eq!(staff_queue_hits(&tasks, "inspect", "waiting").len(), 2);
        assert!(staff_create_open(true, false));
        assert!(!staff_create_open(true, true));
        assert!(!staff_create_open(false, false));
        assert!(!staff_create_open(false, true));
    }

    #[test]
    fn open_id_hides_on_denied_and_keeps_pick() {
        let picked = Some("task-1".to_owned());
        assert_eq!(staff_open_id(&picked, false), picked);
        assert_eq!(staff_open_id(&picked, true), None);
        assert_eq!(staff_open_id(&None, false), None);
        assert_eq!(staff_open_id(&None, true), None);
    }

    #[test]
    fn locks_hold_only_on_uncertain_outcomes() {
        let down = AppsError::Unavailable("down".to_owned());
        let bad = AppsError::Invalid("bad".to_owned());
        let save = StaffSaveIntent {
            target: None,
            revise: false,
            save: staff_draft("Valid title", "", "assignee", "", "", "", "", "", false)
                .expect("draft"),
        };
        assert!(staff_save_locked(Some(&save), "key-00000001", Some(&down), false));
        assert!(!staff_save_locked(Some(&save), "key-00000001", Some(&bad), false));
        assert!(staff_save_locked(Some(&save), "key-00000001", None, true));
        assert!(!staff_save_locked(Some(&save), "", Some(&down), true));
        assert!(!staff_save_locked(None, "key-00000001", Some(&down), true));
        let action = StaffActionIntent {
            id: "task-1".to_owned(),
            action: "start".to_owned(),
            expected_version: 3,
            note: String::new(),
            evidence_set_id: None,
        };
        assert!(same_staff_action_intent(&action, "task-1", "start", 3, "", None));
        assert!(!same_staff_action_intent(&action, "task-1", "start", 4, "", None));
        assert!(!same_staff_action_intent(
            &action,
            "task-1",
            "start",
            3,
            "",
            Some("set-1")
        ));
        assert!(staff_action_locked(Some(&action), "k", Some(&down), false));
    }

    #[test]
    fn list_parses_rows_and_rejects_malformed() {
        let body = format!(r#"{{"data":[{}]}}"#, task_row("ready"));
        let stub = Stub::new(vec![reply(200, &body)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let tasks = run(port.list_staff_tasks(None)).expect("list");
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].completion_approvers, vec!["approver".to_owned()]);
        assert_eq!(tasks[0].version, 3);
        {
            let calls = calls.lock().expect("calls lock");
            assert_eq!(calls[0].0, "GET");
            assert!(calls[0].1.ends_with("/api/v1/holdings/acme/staff-tasks"));
        }
        let bad = Stub::new(vec![reply(200, r#"{"data":[{"id":"x"}]}"#)]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], bad);
        assert_eq!(
            run(port.list_staff_tasks(None)),
            Err(AppsError::Unavailable("malformed staff task row".into()))
        );
    }

    #[test]
    fn detail_parses_permitted_actions_and_not_found_is_none() {
        let body = format!(
            r#"{{"data":{{"task":{},"approval":{{"state":"pending","phase":"start","can_decide":false,"blocked_reason":null,"steps":[{{"id":"step-1","ordinal":0,"approverUserId":"approver","approverName":"Approver User","authority":"named","state":"pending","requiredRole":null,"stage":null,"routeSnapshotJson":"{{\"departmentPolicyVersion\":2,\"departmentPolicyId\":\"dept-1\",\"selector\":{{\"kind\":\"position\"}},\"rerouted\":true}}","decidedAt":null,"decision":null}}]}},"permitted_actions":["start","complete"],"blocked_reason":null,"delegation":null,"delegation_history":[],"attachments":[]}}}}"#,
            task_row("ready")
        );
        let stub = Stub::new(vec![reply(200, &body)]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let got = run(port.get_staff_task("task-1"))
            .expect("detail")
            .expect("present");
        assert_eq!(got.permitted_actions, vec!["start".to_owned(), "complete".to_owned()]);
        assert!(!got.can_decide);
        assert_eq!(got.approval_state, "pending");
        assert_eq!(got.approval_phase.as_deref(), Some("start"));
        assert_eq!(got.approval_steps.len(), 1);
        assert_eq!(
            got.approval_steps[0].approver_name.as_deref(),
            Some("Approver User")
        );
        assert_eq!(got.approval_steps[0].decision_action, None);
        assert_eq!(
            staff_approval_source(got.approval_steps[0].route_snapshot_json.as_deref()).as_deref(),
            Some("Department flow v2 \u{b7} position \u{b7} approver changed")
        );
        assert_eq!(
            staff_approval_current(&got.approval_steps).map(|step| step.id.as_str()),
            Some("step-1")
        );
        let missing = Stub::new(vec![reply(
            404,
            r#"{"error":{"code":"TASK_NOT_FOUND","message":"Task not found."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], missing);
        assert_eq!(run(port.get_staff_task("task-1")), Ok(None));
        let bad_steps_body = format!(
            r#"{{"data":{{"task":{},"approval":{{"state":"pending","can_decide":false}},"permitted_actions":["start"],"blocked_reason":null,"delegation":null,"delegation_history":[],"attachments":[]}}}}"#,
            task_row("ready")
        );
        let bad_steps = Stub::new(vec![reply(200, &bad_steps_body)]);
        let bad_port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], bad_steps);
        assert_eq!(
            run(bad_port.get_staff_task("task-1")),
            Err(AppsError::Unavailable("malformed staff task".into()))
        );
    }

    #[test]
    fn detail_tolerates_multiline_decision_note() {
        let body = format!(
            r#"{{"data":{{"task":{},"approval":{{"state":"approved","can_decide":false,"blocked_reason":null,"steps":[{{"id":"step-1","ordinal":0,"approverUserId":"approver","approverName":"Approver User","authority":"named","state":"approved","requiredRole":null,"stage":null,"routeSnapshotJson":null,"decidedAt":1790000000000,"decision":{{"action":"approve","actorUserId":"approver","actorName":"Approver User","reason":"Checked\non site","createdAt":1790000000000}}}}]}},"permitted_actions":["start"],"blocked_reason":null,"delegation":null,"delegation_history":[],"attachments":[]}}}}"#,
            task_row("ready")
        );
        let stub = Stub::new(vec![reply(200, &body)]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let got = run(port.get_staff_task("task-1")).expect("present").expect("present");
        assert_eq!(got.approval_steps.len(), 1);
        assert_eq!(
            got.approval_steps[0].decision_action.as_deref(),
            Some("approve")
        );
        assert_eq!(
            got.approval_steps[0].decision_reason.as_deref(),
            Some("Checked on site")
        );
    }

    #[test]
    fn flow_parses_current_step_and_binds_record() {
        let body = r#"{"data":{"kind":"staff_task","recordId":"task-1","recordVersion":3,"version":1,"defaultsRevision":0,"state":"ready","steps":[],"current":{"key":"work","action":"Start / complete assigned work","role":"assignee","allowedRoles":[],"teamName":"","primary":{"userId":"assignee","name":"Assignee User","teamId":null,"teamName":""},"candidates":[],"status":"current","blocker":null},"next":null,"canAct":true,"canManage":false,"blocker":null,"history":[]}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let flow = run(port.get_staff_task_flow("task-1"))
            .expect("flow")
            .expect("present");
        assert_eq!(flow.record_id, "task-1");
        assert!(flow.can_act);
        assert_eq!(
            flow.current.as_ref().map(|step| step.action.as_str()),
            Some("Start / complete assigned work")
        );
        assert_eq!(staff_flow_responsible(&flow), "Assignee User");
        assert_eq!(
            staff_next_action_line(&flow, &detail(&["start"])),
            "Ready for you to continue below."
        );
        let calls = calls.lock().expect("calls lock");
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0]
            .1
            .ends_with("/api/v1/holdings/acme/flows/staff_task/task-1"));
        drop(calls);
        let wrong_body = body.replace(r#""recordId":"task-1""#, r#""recordId":"task-2""#);
        let wrong = Stub::new(vec![reply(200, &wrong_body)]);
        let wrong_port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], wrong);
        assert_eq!(
            run(wrong_port.get_staff_task_flow("task-1")),
            Err(AppsError::Unavailable(
                "malformed staff task flow".into()
            ))
        );
        let missing = Stub::new(vec![reply(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        )]);
        let missing_port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], missing);
        assert_eq!(run(missing_port.get_staff_task_flow("task-1")), Ok(None));
    }

    #[test]
    fn next_action_line_honors_permitted_actions() {
        let flow = StaffTaskFlow {
            record_id: "task-1".to_owned(),
            record_version: 3,
            state: "ready".to_owned(),
            can_act: true,
            can_manage: false,
            blocker: None,
            current: Some(crate::port::StaffTaskFlowStep {
                key: "work".to_owned(),
                action: "Start / complete assigned work".to_owned(),
                role: "assignee".to_owned(),
                team_name: String::new(),
                primary_user_id: Some("assignee".to_owned()),
                primary_name: Some("Assignee User".to_owned()),
                status: "current".to_owned(),
                blocker: None,
            }),
            next: None,
        };
        assert_eq!(
            staff_next_action_line(&flow, &detail(&[])),
            "Waiting for Assignee User."
        );
        assert_eq!(
            staff_next_action_line(&flow, &detail(&["start"])),
            "Ready for you to continue below."
        );
        let mut waiting = flow.clone();
        waiting.can_act = false;
        assert_eq!(
            staff_next_action_line(&waiting, &detail(&["start"])),
            "Waiting for Assignee User."
        );
        let mut done = flow.clone();
        done.current = None;
        assert_eq!(
            staff_next_action_line(&done, &detail(&[])),
            "The recorded history is available below."
        );
        assert_eq!(staff_flow_responsible(&done), "No owner needed");
        assert_eq!(
            staff_approval_source(Some(r#"{"appointmentKind":"hr"}"#)).as_deref(),
            Some("HR role")
        );
        assert_eq!(staff_approval_source(Some("not json")), None);
        assert_eq!(
            staff_decision_label("override"),
            "Decision on behalf of assigned approver"
        );
        assert_eq!(staff_decision_label("reroute"), "Approver changed");
        assert_eq!(staff_decision_label("approve"), "approve");
    }

    #[test]
    fn create_sends_origin_key_and_camel_case_body() {
        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"task-9","state":"draft","version":1}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let save = staff_draft("New task", "", "assignee", "", "", "", "", "", false)
            .expect("draft");
        let receipt = run(port.save_staff_task(&save, "key-00000001")).expect("receipt");
        assert_eq!(receipt.id, "task-9");
        assert_eq!(receipt.state, "draft");
        let calls = calls.lock().expect("calls lock");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0].1.ends_with("/staff-tasks"));
        assert!(
            calls[0]
                .2
                .iter()
                .any(|(name, value)| name == "idempotency-key" && value == "key-00000001")
        );
        assert!(
            calls[0]
                .2
                .iter()
                .any(|(name, value)| name == "origin" && value == "http://127.0.0.1:4100")
        );
        assert!(calls[0].3.contains(r#""assigneeUserId":"assignee""#));
        assert!(calls[0].3.contains(r#""expectedVersion":1"#));
    }

    #[test]
    fn invalid_save_never_calls_transport_and_forbidden_stays_forbidden() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let save = StaffSave {
            title: "Valid title".to_owned(),
            description: String::new(),
            assignee_user_id: "assignee".to_owned(),
            project_id: None,
            start_approvers: vec!["approver".to_owned()],
            completion_approvers: Vec::new(),
            due_at: None,
            expected_version: 1,
            reason: String::new(),
        };
        assert!(matches!(
            run(port.save_staff_task(&save, "key-00000001")),
            Err(AppsError::Invalid(_))
        ));
        assert!(calls.lock().expect("calls lock").is_empty());
        let denied = Stub::new(vec![reply(
            403,
            r#"{"error":{"code":"TASK_CREATOR_REQUIRED","message":"The creator or project owner manages task configuration."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], denied);
        let save_ok =
            staff_draft("Valid title", "", "assignee", "", "", "", "", "", false).expect("draft");
        assert!(matches!(
            run(port.save_staff_task(&save_ok, "key-00000002")),
            Err(AppsError::Forbidden(_))
        ));
    }

    #[test]
    fn transition_and_delegate_bodies_match_server_fields() {
        let stub = Stub::new(vec![
            reply(200, r#"{"data":{"id":"task-1","state":"in_progress","version":4}}"#),
            reply(200, r#"{"data":{"id":"task-1","state":"in_progress","version":5}}"#),
        ]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let first = run(port.transition_staff_task(
            "task-1",
            "start",
            3,
            "started",
            None,
            "key-00000003",
        ))
        .expect("transition");
        assert_eq!(first.version, 4);
        let second = run(port.delegate_staff_task(
            "task-1",
            "delegate",
            "2026-12-31T09:00:00Z",
            4,
            "covering leave",
            "key-00000004",
        ))
        .expect("delegate");
        assert_eq!(second.version, 5);
        let calls = calls.lock().expect("calls lock");
        assert!(calls[0].1.ends_with("/staff-tasks/task-1/transition"));
        assert!(calls[0].3.contains(r#""action":"start""#));
        assert!(calls[0].3.contains(r#""attachmentSetIds":[]"#));
        assert!(calls[1].1.ends_with("/staff-tasks/task-1/delegate"));
        assert!(calls[1].3.contains(r#""delegateUserId":"delegate""#));
    }

    struct BytesStub {
        calls: Arc<Mutex<Vec<(String, Vec<(String, String)>, Vec<u8>)>>>,
        replies: Arc<Mutex<VecDeque<TransportResponse>>>,
    }

    impl BytesStub {
        fn new(replies: Vec<TransportResponse>) -> Self {
            Self {
                calls: Arc::new(Mutex::new(Vec::new())),
                replies: Arc::new(Mutex::new(replies.into_iter().collect())),
            }
        }
    }

    impl crate::port::BytesTransport for BytesStub {
        fn put_bytes(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &[u8],
        ) -> Result<TransportResponse, String> {
            self.calls.lock().expect("calls lock").push((
                url.to_owned(),
                headers.to_vec(),
                body.to_vec(),
            ));
            self.replies
                .lock()
                .expect("replies lock")
                .pop_front()
                .ok_or_else(|| "no stub reply".to_owned())
        }
    }

    fn evidence_set_body(target_id: &str, component_ref: &str, source_state: &str) -> String {
        r#"{"id":"set-1","targetType":"staff_task","targetId":"TASKID","componentKind":"action","componentRef":"COMPONENTREF","purposeKey":"task_evidence","expectedTargetVersion":3,"policyVersion":1,"classification":"internal","requiredCount":1,"maxFiles":10,"state":"draft","createdAt":1768435200000,"updatedAt":1768435200000,"links":[{"id":"link-1","sourceId":"file-1","filename":"site.png","mediaType":"image/png","bytes":4096,"sourceState":"SOURCESTATE","linkState":"draft","caption":null,"previewAvailable":true,"createdAt":1768435200000,"expiresAt":1771113600000,"boundAt":null}]}"#
            .replace("TASKID", target_id)
            .replace("COMPONENTREF", component_ref)
            .replace("SOURCESTATE", source_state)
    }

    fn evidence_link(source_state: &str) -> TaskEvidenceLink {
        TaskEvidenceLink {
            id: "link-1".to_owned(),
            source_id: Some("file-1".to_owned()),
            filename: "site.png".to_owned(),
            media_type: "image/png".to_owned(),
            bytes: Some(4096),
            source_state: Some(source_state.to_owned()),
            link_state: "draft".to_owned(),
            caption: None,
            preview_available: true,
            created_at: 1,
            expires_at: 2,
            bound_at: None,
        }
    }

    fn evidence_set(links: Vec<TaskEvidenceLink>) -> TaskEvidenceSet {
        TaskEvidenceSet {
            id: "set-1".to_owned(),
            target_type: "staff_task".to_owned(),
            target_id: "task-1".to_owned(),
            component_kind: "action".to_owned(),
            component_ref: Some("task:in_progress".to_owned()),
            purpose_key: "task_evidence".to_owned(),
            expected_target_version: 3,
            policy_version: 1,
            classification: "internal".to_owned(),
            required_count: 1,
            max_files: 10,
            state: "draft".to_owned(),
            created_at: 1,
            updated_at: 2,
            links,
        }
    }

    fn evidence_upload() -> TaskEvidenceUpload {
        TaskEvidenceUpload {
            set_id: "set-1".to_owned(),
            upload_id: "up-1".to_owned(),
            link_id: "link-1".to_owned(),
            media_type: "image/png".to_owned(),
            bytes: vec![1, 2, 3],
        }
    }

    #[test]
    fn staff_evidence_helpers_classify_media_and_bindable_sets() {
        assert_eq!(
            staff_evidence_media("site.HEIC", None).as_deref(),
            Some("image/heic")
        );
        assert_eq!(
            staff_evidence_media("notes.csv", Some("text/csv")).as_deref(),
            Some("text/csv")
        );
        assert_eq!(
            staff_evidence_media("photo.png", Some("image/gif")).as_deref(),
            Some("image/png")
        );
        assert_eq!(staff_evidence_media("anim.gif", Some("image/gif")), None);
        let file = UploadFile {
            name: "site.pdf".to_owned(),
            media_type: "application/pdf".to_owned(),
            bytes: Arc::new(vec![1, 2, 3]),
        };
        assert!(staff_evidence_file_ok(&file));
        let empty = UploadFile {
            bytes: Arc::new(Vec::new()),
            ..file.clone()
        };
        assert!(!staff_evidence_file_ok(&empty));
        assert!(staff_evidence_binds("submit"));
        assert!(staff_evidence_binds("save-progress"));
        assert!(staff_evidence_binds("complete"));
        assert!(!staff_evidence_binds("start"));
        let ready = evidence_set(vec![evidence_link("available")]);
        assert!(staff_evidence_bindable(&ready));
        assert_eq!(staff_evidence_ready_count(&ready), 1);
        assert_eq!(staff_evidence_options(&[ready.clone()]).len(), 1);
        let waiting = evidence_set(vec![evidence_link("quarantined")]);
        assert!(!staff_evidence_bindable(&waiting));
        assert!(staff_evidence_pending(&[waiting]));
        let scanning = evidence_set(vec![evidence_link("scanning")]);
        assert!(!staff_evidence_bindable(&scanning));
        assert!(staff_evidence_set_blocked(&scanning));
        assert!(!staff_evidence_set_failed(&scanning));
        let failed = evidence_set(vec![evidence_link("scan_error")]);
        assert!(!staff_evidence_bindable(&failed));
        assert!(staff_evidence_set_blocked(&failed));
        assert!(staff_evidence_set_failed(&failed));
        assert!(staff_evidence_pending(&[failed]));
        let rejected = evidence_set(vec![evidence_link("malware_rejected")]);
        assert!(!staff_evidence_bindable(&rejected));
        assert!(staff_evidence_set_rejected(&rejected));
        assert!(!staff_evidence_set_blocked(&rejected));
        assert!(!staff_evidence_pending(&[rejected]));
        let destroyed = evidence_set(vec![evidence_link("destroyed")]);
        assert!(staff_evidence_set_rejected(&destroyed));
        let unscanned = evidence_set(vec![evidence_link("legacy_unscanned")]);
        assert!(staff_evidence_set_blocked(&unscanned));
    }

    #[test]
    fn list_task_evidence_sets_binds_task_scope() {
        let body = format!(
            r#"{{"data":[{set}],"context":{{}}}}"#,
            set = evidence_set_body("task-1", "task:in_progress", "available")
        );
        let stub = Stub::new(vec![reply(200, &body)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let sets = run(port.list_task_evidence_sets("task-1", 3)).expect("evidence sets");
        assert_eq!(sets.len(), 1);
        assert_eq!(sets[0].id, "set-1");
        assert!(staff_evidence_bindable(&sets[0]));
        let calls = calls.lock().expect("calls lock");
        assert!(calls[0]
            .1
            .ends_with("/attachment-sets?targetType=staff_task&targetId=task-1&purposeKey=task_evidence&componentKind=action&expectedTargetVersion=3"));
        let wrong_body = format!(
            r#"{{"data":[{set}],"context":{{}}}}"#,
            set = evidence_set_body("task-2", "task:in_progress", "available")
        );
        let wrong_port =
            HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![reply(200, &wrong_body)]));
        assert!(matches!(
            run(wrong_port.list_task_evidence_sets("task-1", 3)),
            Err(AppsError::Unavailable(_))
        ));
    }

    #[test]
    fn create_task_evidence_set_posts_scoped_body() {
        let body = format!(
            r#"{{"data":{set},"context":{{}}}}"#,
            set = evidence_set_body("task-1", "task:in_progress", "available")
        );
        let stub = Stub::new(vec![reply(201, &body)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let set = run(port.create_task_evidence_set(
            "task-1",
            "in_progress",
            3,
            "key-00000005",
        ))
        .expect("evidence set");
        assert_eq!(set.id, "set-1");
        let calls = calls.lock().expect("calls lock");
        assert!(calls[0].1.ends_with("/attachment-sets"));
        assert!(calls[0].3.contains(r#""targetType":"staff_task""#));
        assert!(calls[0].3.contains(r#""componentRef":"task:in_progress""#));
        assert!(calls[0].3.contains(r#""purposeKey":"task_evidence""#));
        let wrong_body = format!(
            r#"{{"data":{set},"context":{{}}}}"#,
            set = evidence_set_body("task-1", "task:draft", "available")
        );
        let wrong_port =
            HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![reply(201, &wrong_body)]));
        assert!(matches!(
            run(wrong_port.create_task_evidence_set("task-1", "in_progress", 3, "key-00000005")),
            Err(AppsError::Unavailable(_))
        ));
    }

    #[test]
    fn reserve_task_evidence_file_pins_bare_upload_url() {
        let body = r#"{"data":{"uploadIntentId":"up-1","attachmentLinkId":"link-1","uploadUrl":"/api/v1/holdings/acme/uploads/up-1/content","expiresAt":9999},"context":{}}"#;
        let stub = Stub::new(vec![reply(201, body)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let reserved = run(port.reserve_task_evidence_file(
            "set-1",
            "site.png",
            "image/png",
            4096,
            "key-00000007",
        ))
        .expect("reserve");
        assert_eq!(reserved.upload_id, "up-1");
        assert_eq!(reserved.link_id, "link-1");
        let calls = calls.lock().expect("calls lock");
        assert!(calls[0].1.ends_with("/attachment-sets/set-1/files"));
        assert!(calls[0].3.contains(r#""filename":"site.png""#));
        for foreign in [
            "/api/v1/holdings/northstar/uploads/up-1/content",
            "https://evil.example.test/api/v1/holdings/acme/uploads/up-1/content",
        ] {
            let bad = format!(
                r#"{{"data":{{"uploadIntentId":"up-1","attachmentLinkId":"link-1","uploadUrl":"{foreign}","expiresAt":9999}},"context":{{}}}}"#
            );
            let bad_port = HttpAppsPort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![],
                Stub::new(vec![reply(201, &bad)]),
            );
            assert!(matches!(
                run(bad_port.reserve_task_evidence_file(
                    "set-1",
                    "site.png",
                    "image/png",
                    4096,
                    "key-00000007",
                )),
                Err(AppsError::Unavailable(_))
            ));
        }
    }

    #[test]
    fn complete_task_evidence_upload_puts_bare_url_and_reads_receipt() {
        let body = r#"{"data":{"uploadIntentId":"up-1","attachmentLinkId":"link-1","sourceId":"src-1","state":"quarantined","status":"scan_pending"},"context":{"holdingSlug":"acme"}}"#;
        let bytes = BytesStub::new(vec![reply(202, body)]);
        let calls = bytes.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]))
            .with_upload_transport(Arc::new(bytes));
        let receipt =
            run(port.complete_task_evidence_upload(&evidence_upload())).expect("receipt");
        assert_eq!(receipt.upload_id, "up-1");
        assert_eq!(receipt.link_id, "link-1");
        assert_eq!(receipt.set_id, "set-1");
        assert_eq!(receipt.source_id, "src-1");
        let calls = calls.lock().expect("calls lock");
        assert_eq!(
            calls[0].0,
            "http://127.0.0.1:4100/api/v1/holdings/acme/uploads/up-1/content"
        );
        assert_eq!(calls[0].2, vec![1, 2, 3]);
        assert!(calls[0]
            .1
            .iter()
            .any(|(name, value)| name == "content-type" && value == "image/png"));
        let compat = r#"{"data":{"id":"src-1","uploadIntentId":"up-1","attachmentLinkId":"link-1","attachmentSetId":"set-1","sourceId":"src-1","state":"available","status":"scan_pending"},"context":{}}"#;
        let compat_port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![]),
        )
        .with_upload_transport(Arc::new(BytesStub::new(vec![reply(202, compat)])));
        assert!(run(compat_port.complete_task_evidence_upload(&evidence_upload())).is_ok());
        for bad_body in [
            r#"{"data":{"uploadIntentId":"up-1","attachmentLinkId":"link-1","attachmentSetId":"set-9","sourceId":"src-1","state":"available","status":"scan_pending"},"context":{}}"#,
            r#"{"data":{"uploadIntentId":"up-1","attachmentLinkId":"link-9","sourceId":"src-1","state":"quarantined","status":"scan_pending"},"context":{}}"#,
            r#"{"data":{"uploadIntentId":"up-9","attachmentLinkId":"link-1","sourceId":"src-1","state":"quarantined","status":"scan_pending"},"context":{}}"#,
            r#"{"data":{"uploadIntentId":"up-1","attachmentLinkId":"link-1","sourceId":"src-1","state":"available","status":"available"},"context":{}}"#,
        ] {
            let bad_port = HttpAppsPort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![],
                Stub::new(vec![]),
            )
            .with_upload_transport(Arc::new(BytesStub::new(vec![reply(202, bad_body)])));
            assert!(matches!(
                run(bad_port.complete_task_evidence_upload(&evidence_upload())),
                Err(AppsError::Unavailable(_))
            ));
        }
        let dry_port =
            HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]));
        assert!(matches!(
            run(dry_port.complete_task_evidence_upload(&evidence_upload())),
            Err(AppsError::Unavailable(message)) if message == "evidence upload is unavailable"
        ));
    }

    #[test]
    fn transition_with_evidence_binds_set_and_refuses_other_actions() {
        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"task-1","state":"completed","version":4}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let refused = run(port.transition_staff_task(
            "task-1",
            "start",
            3,
            "started",
            Some("set-1"),
            "key-00000008",
        ));
        assert!(matches!(refused, Err(AppsError::Invalid(_))));
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
        let receipt = run(port.transition_staff_task(
            "task-1",
            "complete",
            3,
            "done",
            Some("set-1"),
            "key-00000008",
        ))
        .expect("transition");
        assert_eq!(receipt.version, 4);
        let calls = calls.lock().expect("calls lock");
        assert!(calls[0].3.contains(r#""attachmentSetIds":["set-1"]"#));
    }

    #[test]
    fn staff_record_key_separates_task_and_scope() {
        let first = staff_record_key("acme|co1", "task1");
        assert!(staff_record_current(Some(&first), &first));
        assert!(!staff_record_current(
            Some(&first),
            &staff_record_key("acme|co1", "task2")
        ));
        assert!(!staff_record_current(
            Some(&first),
            &staff_record_key("acme|co2", "task1")
        ));
        assert!(!staff_record_current(None, &first));
    }

    #[test]
    fn revision_map_bumps_per_key() {
        let mut map = BTreeMap::new();
        assert_eq!(staff_revision_of(&map, "acme"), 0);
        bump_staff_revision(&mut map, "acme");
        bump_staff_revision(&mut map, "acme");
        bump_staff_revision(&mut map, "other");
        assert_eq!(staff_revision_of(&map, "acme"), 2);
        assert_eq!(staff_revision_of(&map, "other"), 1);
    }
}
